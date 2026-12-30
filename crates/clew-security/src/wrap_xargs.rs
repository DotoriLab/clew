//! 명세 3.7절 "접두 명령과 래퍼": `xargs` 옵션 해석 및 받은 글·이름 목록을 넣은 안쪽 명령 두 벌 실행.

use clew_contracts::Policy;

use crate::expand::{ExpandState, FlowItem, DYN_PLACEHOLDER, MAX_VAR_VALUES};
use crate::pipe_emit::flow_item_probe;
use crate::secret_name::might_be_secret_token;
use crate::syntax::{Arg, Word, WordPart};
use crate::wrap::{CmdExecEnv, EvalOut};
use crate::wrap_find::{exec_built_inner, replace_literal_token_in_arg};

pub(crate) struct XargsParsedOpts<'a> {
    pub rep_tok: Option<String>,
    pub null_delim: bool,
    pub per_item: bool,
    pub template: &'a [Arg],
}

/// `xargs`의 분리된 값 옵션(다음 토큰 1개를 소비하는 옵션) 단일 판별기.
pub(crate) fn xargs_opt_takes_value(opt: &str) -> bool {
    matches!(
        opt,
        "-I" | "-n"
            | "-L"
            | "-P"
            | "-s"
            | "-a"
            | "-d"
            | "-E"
            | "-e"
            | "--max-args"
            | "--max-lines"
            | "--arg-file"
            | "--delimiter"
            | "--max-procs"
            | "--max-chars"
    )
}

/// `xargs` 인자 열에서 옵션을 해석하고 남은 명령 템플릿을 안전 슬라이스로 돌려준다.
pub(crate) fn parse_xargs_options(rest: &[Arg]) -> XargsParsedOpts<'_> {
    let mut rep_tok: Option<String> = None;
    let mut null_delim = false;
    let mut per_item = false;
    let mut k = 0usize;

    while k < rest.len() {
        let s = rest[k]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        if s == "--" {
            k += 1;
            break;
        }
        if !s.starts_with('-') || s == "-" {
            break;
        }
        if s == "-0" || s == "--null" {
            null_delim = true;
        } else if s == "-I" {
            if let Some(na) = rest.get(k + 1).and_then(|a| a.words.first()) {
                rep_tok = Some(na.surface_text());
            }
            k += 2;
            continue;
        } else if s == "-i" || s == "--replace" {
            rep_tok = Some("{}".to_string());
        } else if let Some(after) = s.strip_prefix("-I").filter(|r| !r.is_empty()) {
            rep_tok = Some(after.to_string());
        } else if let Some(after) = s.strip_prefix("-i").filter(|r| !r.is_empty()) {
            rep_tok = Some(after.to_string());
        } else if let Some(after) = s.strip_prefix("--replace=") {
            rep_tok = Some(if after.is_empty() {
                "{}".to_string()
            } else {
                after.to_string()
            });
        } else if matches!(s.as_ref(), "-n" | "-L" | "--max-args" | "--max-lines") {
            per_item = true;
            k += 2;
            continue;
        } else if ((s.starts_with("-n") || s.starts_with("-L") || s.starts_with("-l"))
            && s.len() > 2
            && s[2..].bytes().all(|b| b.is_ascii_digit()))
            || s.starts_with("--max-args=")
            || s.starts_with("--max-lines=")
        {
            per_item = true;
        } else if xargs_opt_takes_value(&s) {
            k += 2;
            continue;
        } else if !s.starts_with("--") && s[1..].contains('0') {
            null_delim = true;
        }
        k += 1;
    }

    XargsParsedOpts {
        rep_tok,
        null_delim,
        per_item,
        template: rest.get(k..).unwrap_or_default(),
    }
}

pub(crate) fn eval_xargs_command<'p>(
    env: &CmdExecEnv<'_, 'p>,
    rest: &[Arg],
    pipe_flow: &[FlowItem],
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let policy = env.policy;
    let stdin_texts = env.stdin_texts;
    let XargsParsedOpts {
        rep_tok,
        null_delim,
        per_item,
        template,
    } = parse_xargs_options(rest);
    if template.is_empty() {
        return;
    }
    let single_batch = rep_tok.is_none() && !per_item;
    let fb = state.name_cwd_fallback();

    if !stdin_texts.is_empty() {
        for st in stdin_texts {
            let raw_items: Vec<String> = if null_delim {
                let t = st.text.trim();
                if t.is_empty() {
                    Vec::new()
                } else {
                    vec![t.to_string()]
                }
            } else if rep_tok.is_some() {
                st.text
                    .lines()
                    .map(|l| l.trim_end_matches('\r').trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect()
            } else {
                st.text.split_whitespace().map(str::to_string).collect()
            };
            if raw_items.is_empty() {
                continue;
            }
            let capped = cap_xargs_items(policy, raw_items, fb, !st.secret_only);
            run_xargs_batch(
                env,
                &XargsBatch {
                    template,
                    placeholder: rep_tok.as_deref(),
                    single_batch,
                    secret_only: st.secret_only,
                },
                &capped,
                state,
                out,
            );
        }
        return;
    }

    let dyn_tok = vec![DYN_PLACEHOLDER.to_string()];
    run_xargs_batch(
        env,
        &XargsBatch {
            template,
            placeholder: rep_tok.as_deref(),
            single_batch,
            secret_only: false,
        },
        &dyn_tok,
        state,
        out,
    );

    let flow_probes: Vec<String> = pipe_flow.iter().filter_map(flow_item_probe).collect();
    if !flow_probes.is_empty() {
        let capped = cap_secret_candidates(policy, flow_probes, fb);
        if !capped.is_empty() {
            run_xargs_batch(
                env,
                &XargsBatch {
                    template,
                    placeholder: rep_tok.as_deref(),
                    single_batch,
                    secret_only: true,
                },
                &capped,
                state,
                out,
            );
        }
    }
}

struct XargsBatch<'a> {
    template: &'a [Arg],
    placeholder: Option<&'a str>,
    single_batch: bool,
    secret_only: bool,
}

fn run_xargs_batch<'p>(
    env: &CmdExecEnv<'_, 'p>,
    batch: &XargsBatch<'_>,
    items: &[String],
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let XargsBatch {
        template,
        placeholder,
        single_batch,
        secret_only,
    } = *batch;
    let (policy, shell, depth) = (env.policy, env.shell, env.depth);
    if single_batch {
        let mut built = template.to_vec();
        for tok in items {
            built.push(Arg::single(word_for_injected_item(tok)));
        }
        exec_built_inner(policy, &built, secret_only, shell, state, depth, out);
        return;
    }
    for tok in items {
        let built = match placeholder {
            Some(ph) if !ph.is_empty() => template
                .iter()
                .map(|a| replace_literal_token_in_arg(a, ph, tok))
                .collect(),
            _ => {
                let mut v = template.to_vec();
                v.push(Arg::single(word_for_injected_item(tok)));
                v
            }
        };
        exec_built_inner(policy, &built, secret_only, shell, state, depth, out);
    }
}

fn word_for_injected_item(tok: &str) -> Word {
    if tok == "\x01" {
        return Word::single_part(WordPart::Dynamic {
            expr: None,
            quoted: false,
        });
    }
    if tok.chars().any(char::is_whitespace) {
        let mut parts = Vec::new();
        Word::push_quoted_with_dyn(&mut parts, tok.to_string(), true);
        return Word::from_parts(parts);
    }
    Word::from_script_token(tok)
}

fn cap_xargs_items(
    policy: &Policy,
    items: Vec<String>,
    fb: Option<&str>,
    keep_path_hazards: bool,
) -> Vec<String> {
    if items.len() <= MAX_VAR_VALUES {
        return items;
    }
    let mut kept: Vec<String> = Vec::new();
    for it in items {
        let is_interesting = might_be_secret_token(policy, &it, fb)
            || (keep_path_hazards
                && (it.starts_with(['/', '~', '*', '.'])
                    || it.contains(':')
                    || it.contains(char::is_whitespace)));
        if is_interesting && !kept.contains(&it) {
            kept.push(it);
            if kept.len() >= MAX_VAR_VALUES {
                break;
            }
        }
    }
    if keep_path_hazards {
        let dyn_s = DYN_PLACEHOLDER.to_string();
        if !kept.contains(&dyn_s) {
            kept.push(dyn_s);
        }
    }
    kept
}

fn cap_secret_candidates(policy: &Policy, items: Vec<String>, fb: Option<&str>) -> Vec<String> {
    let mut dedup: Vec<String> = Vec::new();
    let over = items.len() > MAX_VAR_VALUES;
    for it in items {
        if dedup.contains(&it) {
            continue;
        }
        if !over || might_be_secret_token(policy, &it, fb) {
            dedup.push(it);
            if dedup.len() >= MAX_VAR_VALUES {
                break;
            }
        }
    }
    dedup
}
