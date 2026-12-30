//! 명세 3.4절 `payload_opt` 규칙 1~5의 `cmd.exe` 명령줄 단일 조립기와 `if` 조건 원문 길이 판별.

use std::borrow::Cow;

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, DYN_PLACEHOLDER};
use crate::lex_cmd::lex_cmd;
use crate::lex_cmd_word::part_is_quoted;
pub(crate) use crate::lex_cmd_word::{
    cmd_quoted_word_surface, find_unquoted_cmd_eq_eq, reconstruct_cmd_node_quoted,
};
use crate::pipe_emit::flow_item_probe;
use crate::syntax::{Arg, LexError, Word, WordPart};
use crate::text_flow::{
    combine_script_texts, expand_arg_for_text_target, push_script_text, ScriptText,
    MAX_SCRIPT_TEXTS,
};
use crate::text_flow_expand::{push_clamped, render_resolved_val};
use crate::wrap_peel::{extract_slash_tail_word, TextExpandCtx};

/// `cmd /c` 뒤 인자가 따옴표·연산자·예약어 없는 단순 리터럴 토큰 열이어서 문자열 재파싱 없이 바로 평가 가능한지 확인한다.
pub(crate) fn can_direct_eval_cmd_tail(tail_args: &[Arg]) -> bool {
    !tail_args.is_empty()
        && tail_args.iter().all(|a| {
            if a.words.len() != 1 {
                return false;
            }
            let [WordPart::Literal {
                text,
                quoted: false,
            }] = &a.words[0].parts[..]
            else {
                return false;
            };
            !text.is_empty()
                && text.is_ascii()
                && !text.as_bytes()[1..].contains(&b'/')
                && !["if", "else", "for", "set", "rem", "cd..", "chdir.."]
                    .iter()
                    .any(|kw| text.eq_ignore_ascii_case(kw))
                && !text.starts_with("cd\\")
                && !text.starts_with("cd/")
                && text.bytes().all(|b| {
                    b.is_ascii()
                        && !matches!(
                            b,
                            b' ' | b'\t'
                                | b'\r'
                                | b'\n'
                                | b'&'
                                | b'|'
                                | b'<'
                                | b'>'
                                | b'('
                                | b')'
                                | b','
                                | b';'
                                | b'='
                                | b'"'
                                | b'\''
                                | b'^'
                                | b'%'
                                | b'$'
                                | b'`'
                                | b'@'
                                | b':'
                                | b'\x01'
                        )
                })
        })
}

/// `cmd` 래퍼의 `/c` · `/k` · `/r` 옵션과 뒤 인자 전체에서 `cmd`가 받는 명령줄(본문 + 후보)을 만든다.
pub(crate) fn extract_cmd_payload_lines(
    patterns: &[String],
    args: &[Arg],
    idx: usize,
    outer_shell: Shell,
    ctx: &TextExpandCtx<'_, '_>,
) -> Option<Vec<ScriptText>> {
    let w = args.get(idx)?.words.first()?;
    if !w.surface_cow().starts_with('/') {
        return None;
    }
    let attached = extract_slash_tail_word(patterns, w, true)?;
    let tail_args = args.get(idx + 1..).unwrap_or(&[]);
    Some(build_cmd_command_lines(
        ctx.policy,
        attached.as_ref(),
        tail_args,
        outer_shell,
        ctx.stdin_texts,
        ctx.state,
        ctx.depth,
    ))
}

/// 명세 3.4절 규칙 1~5: 바깥 셸 종류에 맞춰 `cmd.exe`가 실행할 명령줄(두 벌)을 조립한다.
pub(crate) fn build_cmd_command_lines(
    policy: &Policy,
    attached_head: Option<&Word>,
    tail_args: &[Arg],
    outer_shell: Shell,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let max_rem_depth = policy.safety.limits.max_depth.saturating_sub(depth + 1);
    let mut acc: Vec<ScriptText> = Vec::new();

    if let Some(hw) = attached_head {
        acc = expand_one_word_for_cmd(policy, hw, outer_shell, true, stdin_texts, state, depth);
    }
    for arg in tail_args {
        // 1만 개 인자 입력에서도 선형 시간을 유지하기 위한 무할당 빠른 경로
        // (`outer_shell == Shell::Cmd`일 때는 따옴표가 없던 순수 리터럴에만 적용한다)
        let fast_lit = if arg.words.len() != 1 {
            None
        } else if outer_shell == Shell::Cmd {
            match &arg.words[0].parts[..] {
                [WordPart::Literal {
                    text,
                    quoted: false,
                }] => Some(text.as_str()),
                _ => None,
            }
        } else {
            arg.words[0].as_single_lit()
        };
        if let Some(lit) = fast_lit {
            if !lit.contains(DYN_PLACEHOLDER) && acc.len() <= 1 {
                let needs_q =
                    outer_shell != Shell::Cmd && (lit.is_empty() || lit.contains([' ', '\t']));
                let add_len = lit.len() + if needs_q { 2 } else { 0 };
                if acc.is_empty() {
                    let mut s = String::with_capacity((tail_args.len() * 2 + add_len).min(max_cmd));
                    push_non_cmd_piece(&mut s, lit, needs_q);
                    acc.push(ScriptText {
                        text: s,
                        transformed: false,
                        secret_only: false,
                    });
                } else if acc[0].text.len() + 1 + add_len <= max_cmd {
                    if !acc[0].text.is_empty() {
                        acc[0].text.push(' ');
                    }
                    push_non_cmd_piece(&mut acc[0].text, lit, needs_q);
                } else {
                    acc[0].text.clear();
                    acc[0].text.push(DYN_PLACEHOLDER);
                }
                continue;
            }
        }

        let next = expand_one_arg_for_cmd(policy, arg, outer_shell, stdin_texts, state, depth);
        if next.is_empty() {
            continue;
        }
        if acc.is_empty() {
            acc = next;
        } else if acc.len() == 1
            && next.len() == 1
            && acc[0].transformed == next[0].transformed
            && acc[0].secret_only == next[0].secret_only
        {
            if acc[0].text.len() + 1 + next[0].text.len() <= max_cmd {
                if !acc[0].text.is_empty() && !next[0].text.is_empty() {
                    acc[0].text.push(' ');
                }
                acc[0].text.push_str(&next[0].text);
            } else {
                acc[0].text.clear();
                acc[0].text.push(DYN_PLACEHOLDER);
            }
        } else {
            acc = combine_script_texts(&acc, &next, " ", max_cmd);
        }
    }

    if acc.is_empty() {
        return vec![ScriptText {
            text: String::new(),
            transformed: false,
            secret_only: false,
        }];
    }
    for st in &mut acc {
        let stripped = strip_cmd_outer_quotes(&st.text, max_rem_depth);
        if stripped.as_ref() != st.text.as_str() {
            st.text = stripped.into_owned();
        }
    }
    acc
}

/// 명세 3.4절 규칙 3: `"`로 시작하면 첫 따옴표와 마지막 따옴표를 떼고, 짝이 맞지 않으면 원래 글을 쓴다.
pub(crate) fn strip_cmd_outer_quotes(raw: &str, max_rem_depth: usize) -> Cow<'_, str> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('"') {
        return Cow::Borrowed(trimmed);
    }
    let Some(last_q) = trimmed.rfind('"') else {
        return Cow::Borrowed(trimmed);
    };
    if last_q == 0 {
        return Cow::Borrowed(trimmed);
    }
    let first_close = 1 + trimmed[1..].find('"').unwrap_or(last_q - 1);
    if first_close == last_q
        && last_q + 1 < trimmed.len()
        && !trimmed[1..first_close].contains(['&', '|', '<', '>', '(', ')', '^'])
    {
        return Cow::Borrowed(trimmed);
    }
    let cand: Cow<'_, str> = if last_q + 1 == trimmed.len() {
        Cow::Borrowed(&trimmed[1..last_q])
    } else {
        Cow::Owned(format!("{}{}", &trimmed[1..last_q], &trimmed[last_q + 1..]))
    };
    if matches!(
        lex_cmd(&cand, max_rem_depth),
        Err(LexError::UnbalancedQuote)
    ) {
        Cow::Borrowed(trimmed)
    } else {
        cand
    }
}

fn expand_one_arg_for_cmd(
    policy: &Policy,
    arg: &Arg,
    outer_shell: Shell,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if outer_shell == Shell::Cmd {
        let Some(w) = arg.words.first() else {
            return Vec::new();
        };
        return expand_cmd_word_preserving_quotes(policy, w, state);
    }
    let mut sts =
        expand_arg_for_text_target(policy, arg, Some(Shell::Cmd), stdin_texts, state, depth);
    for st in &mut sts {
        if st.text.is_empty() || st.text.contains([' ', '\t']) {
            st.text = format!("\"{}\"", st.text);
        }
    }
    sts
}

fn expand_one_word_for_cmd(
    policy: &Policy,
    word: &Word,
    outer_shell: Shell,
    is_attached: bool,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if outer_shell == Shell::Cmd {
        return expand_cmd_word_preserving_quotes(policy, word, state);
    }
    let arg = Arg::single(word.clone());
    let mut sts =
        expand_arg_for_text_target(policy, &arg, Some(Shell::Cmd), stdin_texts, state, depth);
    if !is_attached || !word.parts.is_empty() {
        for st in &mut sts {
            if st.text.is_empty() || st.text.contains([' ', '\t']) {
                st.text = format!("\"{}\"", st.text);
            }
        }
    }
    sts
}

fn expand_cmd_word_preserving_quotes(
    policy: &Policy,
    word: &Word,
    state: &ExpandState,
) -> Vec<ScriptText> {
    if word
        .parts
        .iter()
        .all(|p| matches!(p, WordPart::Literal { .. }))
    {
        return vec![ScriptText {
            text: cmd_quoted_word_surface(word),
            transformed: false,
            secret_only: false,
        }];
    }
    let max_cmd = policy.safety.limits.max_command_bytes;
    let mut prim: Vec<String> = vec![String::new()];
    let mut cands: Vec<(String, bool)> = Vec::new();
    let mut in_q = false;

    for p in &word.parts {
        let pq = part_is_quoted(p);
        if pq && !in_q {
            append_all(&mut prim, &mut cands, "\"", max_cmd);
            in_q = true;
        } else if !pq && in_q {
            append_all(&mut prim, &mut cands, "\"", max_cmd);
            in_q = false;
        }
        match p {
            WordPart::Literal { text, quoted } => {
                if *quoted && text.contains('"') {
                    append_all(&mut prim, &mut cands, &text.replace('"', "\"\""), max_cmd);
                } else {
                    append_all(&mut prim, &mut cands, text, max_cmd);
                }
            }
            WordPart::Var {
                name,
                case_insensitive,
                ..
            } => {
                if name.starts_with('%') && state.lookup_var(name, false).is_none() {
                    append_all(&mut prim, &mut cands, name, max_cmd);
                    continue;
                }
                let Some(slot) = state.lookup_var(name, *case_insensitive) else {
                    let mut buf = [0u8; 4];
                    append_all(
                        &mut prim,
                        &mut cands,
                        DYN_PLACEHOLDER.encode_utf8(&mut buf),
                        max_cmd,
                    );
                    continue;
                };
                let p_vals: Vec<String> = if slot.overflowed || slot.values.is_empty() {
                    vec![DYN_PLACEHOLDER.to_string()]
                } else {
                    slot.values.iter().map(render_resolved_val).collect()
                };
                let c_vals: Vec<String> = slot
                    .flow_items
                    .iter()
                    .filter_map(flow_item_probe)
                    .filter(|s| !p_vals.contains(s))
                    .collect();
                step_cmd_cands(&mut prim, &mut cands, &p_vals, &c_vals, max_cmd);
            }
            _ => {
                let s = cmd_quoted_word_surface(&Word::single_part(p.clone()));
                append_all(&mut prim, &mut cands, &s, max_cmd);
            }
        }
    }
    if in_q {
        append_all(&mut prim, &mut cands, "\"", max_cmd);
    }

    let mut out = Vec::new();
    for text in prim {
        push_script_text(
            &mut out,
            ScriptText {
                text,
                transformed: false,
                secret_only: false,
            },
        );
    }
    for (text, used) in cands {
        if used {
            push_script_text(
                &mut out,
                ScriptText {
                    text,
                    transformed: false,
                    secret_only: true,
                },
            );
        }
    }
    out
}

fn push_non_cmd_piece(out: &mut String, lit: &str, needs_q: bool) {
    if needs_q {
        out.push('"');
        out.push_str(lit);
        out.push('"');
    } else {
        out.push_str(lit);
    }
}

fn append_all(prim: &mut [String], cands: &mut [(String, bool)], s: &str, max_cmd: usize) {
    if s.is_empty() {
        return;
    }
    for b in prim.iter_mut() {
        push_clamped(b, s, max_cmd);
    }
    for (b, _) in cands.iter_mut() {
        push_clamped(b, s, max_cmd);
    }
}

fn step_cmd_cands(
    prim: &mut Vec<String>,
    cands: &mut Vec<(String, bool)>,
    p_vals: &[String],
    c_vals: &[String],
    max_cmd: usize,
) {
    if !c_vals.is_empty() && cands.is_empty() {
        *cands = prim.iter().map(|s| (s.clone(), false)).collect();
    }
    if !cands.is_empty() {
        let mut next_c = Vec::new();
        'cl: for (base, used) in cands.iter() {
            for cv in c_vals {
                if next_c.len() >= MAX_SCRIPT_TEXTS {
                    break 'cl;
                }
                let mut b = base.clone();
                push_clamped(&mut b, cv, max_cmd);
                next_c.push((b, true));
            }
            if *used {
                for pv in p_vals {
                    if next_c.len() >= MAX_SCRIPT_TEXTS {
                        break 'cl;
                    }
                    let mut b = base.clone();
                    push_clamped(&mut b, pv, max_cmd);
                    next_c.push((b, true));
                }
            }
        }
        *cands = next_c;
    }
    let mut next_p = Vec::new();
    'pl: for base in prim.iter() {
        for pv in p_vals {
            if next_p.len() >= MAX_SCRIPT_TEXTS {
                break 'pl;
            }
            let mut b = base.clone();
            push_clamped(&mut b, pv, max_cmd);
            next_p.push(b);
        }
    }
    *prim = next_p;
}
