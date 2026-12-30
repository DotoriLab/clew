//! `find -exec` · `fd -x`의 `{}` 비밀 이름 추출 및 안쪽 명령 두 벌(본문/후보) 판정.
//! `xargs` 처리는 `wrap_xargs.rs`가 맡는다.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, DYN_PLACEHOLDER, MAX_VAR_VALUES};
use crate::secret_name::{check_secret_file_with_cwd, check_secret_glob, GlobSecretCheck};
use crate::syntax::{Arg, Word, WordPart};
use crate::wrap::{CmdExecEnv, EvalOut};
use crate::wrap_cmd::eval_command_tokens_with_posix_hints;
pub(crate) use crate::wrap_xargs::eval_xargs_command;

pub(crate) fn eval_find_exec<'p>(
    policy: &'p Policy,
    args: &[Arg],
    shell: Shell,
    (word_split_done, open_no_brace): (bool, bool),
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    let mut pos = 0usize;
    while pos < args.len() {
        let s = args[pos]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        if matches!(s.as_ref(), "-exec" | "-execdir" | "-ok" | "-okdir") {
            let brace_secrets = collect_find_brace_secrets(policy, &args[..pos], state);
            let start = pos + 1;
            if open_no_brace {
                if start < args.len() {
                    exec_built_inner_with_hints(
                        policy,
                        &args[start..],
                        (false, word_split_done, true),
                        (shell, depth),
                        state,
                        out,
                    );
                }
                break;
            }
            let mut end = args.len();
            let mut has_brace = false;
            for (rel, a) in args[start..].iter().enumerate() {
                if a.words
                    .first()
                    .is_some_and(|w| matches!(w.surface_cow().as_ref(), ";" | "\\;" | "+"))
                {
                    end = start + rel;
                    break;
                }
                if !has_brace
                    && a.words.iter().any(|w| {
                        w.parts.iter().any(
                            |p| matches!(p, WordPart::Literal { text, .. } if text.contains("{}")),
                        )
                    })
                {
                    has_brace = true;
                }
            }
            if start < end {
                if end == args.len() && !has_brace {
                    exec_built_inner_with_hints(
                        policy,
                        &args[start..],
                        (false, word_split_done, true),
                        (shell, depth),
                        state,
                        out,
                    );
                } else {
                    run_find_or_fd_inner(
                        policy,
                        &args[start..end],
                        &brace_secrets,
                        shell,
                        state,
                        depth,
                        out,
                    );
                }
            }
            pos = end + 1;
        } else {
            pos += 1;
        }
    }
}

pub(crate) fn eval_fd_exec<'p>(
    policy: &'p Policy,
    args: &[Arg],
    shell: Shell,
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    let mut k = 0usize;
    let mut exec_pos: Option<usize> = None;
    let mut candidate_words: Vec<&Word> = Vec::new();
    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let s = w.surface_cow();
        if matches!(s.as_ref(), "-x" | "--exec" | "-X" | "--exec-batch")
            || (s.starts_with('-')
                && !s.starts_with("--")
                && s.len() > 2
                && s[1..].ends_with(['x', 'X']))
        {
            exec_pos = Some(k + 1);
            break;
        }
        if matches!(s.as_ref(), "-E" | "--exclude") {
            k += 2;
            continue;
        }
        if s.starts_with("--exclude=")
            || (s.starts_with("-E") && !s.starts_with("--") && s.len() > 2)
        {
            k += 1;
            continue;
        }
        if matches!(
            s.as_ref(),
            "-t" | "--type"
                | "-e"
                | "--extension"
                | "-d"
                | "--max-depth"
                | "--min-depth"
                | "-S"
                | "--size"
                | "-c"
                | "--color"
                | "-j"
                | "--threads"
                | "-o"
                | "--owner"
        ) {
            k += 2;
            continue;
        }
        if !s.starts_with('-') {
            candidate_words.extend(args[k].words.iter());
        }
        k += 1;
    }
    let Some(start) = exec_pos else { return };
    let end = args[start..]
        .iter()
        .position(|a| {
            a.words
                .first()
                .is_some_and(|w| matches!(w.surface_cow().as_ref(), ";" | "\\;"))
        })
        .map_or(args.len(), |rel| start + rel);
    if start >= end {
        return;
    }
    let mut brace_secrets = Vec::new();
    for cw in candidate_words {
        push_secret_brace_candidate(policy, cw, state, &mut brace_secrets);
    }
    let has_explicit_brace = args[start..end]
        .iter()
        .any(|a| a.words.iter().any(|w| w.surface_cow().contains("{}")));
    let mut raw_inner: Vec<Arg> = args[start..end].to_vec();
    if !has_explicit_brace {
        raw_inner.push(Arg::single(Word::literal("{}", false)));
    }
    run_find_or_fd_inner(policy, &raw_inner, &brace_secrets, shell, state, depth, out);
}

fn run_find_or_fd_inner<'p>(
    policy: &'p Policy,
    template: &[Arg],
    brace_secrets: &[String],
    shell: Shell,
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    let has_brace = depth < policy.safety.limits.max_depth
        && template.iter().any(|a| {
            a.words.iter().any(|w| {
                w.parts
                    .iter()
                    .any(|p| matches!(p, WordPart::Literal { text, .. } if text.contains("{}")))
            })
        });
    if !has_brace {
        exec_built_inner(policy, template, false, shell, state, depth, out);
        return;
    }
    let dyn_str = DYN_PLACEHOLDER.to_string();
    let prim_args: Vec<Arg> = template
        .iter()
        .map(|a| replace_literal_token_in_arg(a, "{}", &dyn_str))
        .collect();
    exec_built_inner(policy, &prim_args, false, shell, state, depth, out);

    for sec in brace_secrets.iter().take(MAX_VAR_VALUES) {
        let cand_args: Vec<Arg> = template
            .iter()
            .map(|a| replace_literal_token_in_arg(a, "{}", sec))
            .collect();
        exec_built_inner(policy, &cand_args, true, shell, state, depth, out);
    }
}

pub(crate) fn exec_built_inner<'p>(
    policy: &'p Policy,
    built: &[Arg],
    secret_only: bool,
    shell: Shell,
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    exec_built_inner_with_hints(
        policy,
        built,
        (secret_only, false, false),
        (shell, depth),
        state,
        out,
    );
}

fn exec_built_inner_with_hints<'p>(
    policy: &'p Policy,
    built: &[Arg],
    (secret_only, word_split_done, open_no_brace): (bool, bool, bool),
    (shell, depth): (Shell, usize),
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let hints = (word_split_done, open_no_brace);
    let mut sub = state.clone();
    sub.active_pipe_flow.clear();
    let cenv = CmdExecEnv {
        policy,
        stdin_texts: &[],
        shell,
        depth: depth + 1,
        has_pipe_input: false,
        from_xargs: true,
        cmd_direct_tail_ok: false,
    };
    if !secret_only {
        eval_command_tokens_with_posix_hints(&cenv, built, hints, &mut sub, out);
        return;
    }
    let mut sub_out = EvalOut {
        evaluated_scripts: std::mem::take(&mut out.evaluated_scripts),
        ..EvalOut::default()
    };
    eval_command_tokens_with_posix_hints(&cenv, built, hints, &mut sub, &mut sub_out);
    out.evaluated_scripts = sub_out.evaluated_scripts;
    for f in sub_out.findings {
        if f.rule.starts_with("secret-") {
            out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
        }
    }
}

pub(crate) fn replace_literal_token_in_arg(arg: &Arg, ph: &str, replacement: &str) -> Arg {
    Arg {
        words: arg
            .words
            .iter()
            .map(|w| {
                let mut parts = Vec::with_capacity(w.parts.len());
                for p in &w.parts {
                    if let WordPart::Literal { text, quoted } = p {
                        if text.contains(ph) {
                            let replaced = text.replace(ph, replacement);
                            Word::push_quoted_with_dyn(&mut parts, replaced, *quoted);
                            continue;
                        }
                    }
                    parts.push(p.clone());
                }
                Word::from_parts(parts)
            })
            .collect(),
    }
}

fn collect_find_brace_secrets(
    policy: &Policy,
    pre_args: &[Arg],
    state: &ExpandState,
) -> Vec<String> {
    let mut secrets = Vec::new();
    let (mut k, mut neg, mut in_paths) = (0usize, false, true);
    while k < pre_args.len() {
        let Some(w) = pre_args[k].words.first() else {
            k += 1;
            continue;
        };
        let s = w.surface_cow();
        if in_paths && matches!(s.as_ref(), "-H" | "-L" | "-P") {
            k += 1;
            continue;
        }
        if in_paths && !s.starts_with('-') && !matches!(s.as_ref(), "!" | "(" | ")") {
            push_secret_brace_candidate(policy, w, state, &mut secrets);
            k += 1;
            continue;
        }
        in_paths = false;
        if matches!(s.as_ref(), "!" | "-not") {
            neg = !neg;
            k += 1;
            continue;
        }
        if matches!(
            s.as_ref(),
            "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-iwholename"
        ) {
            let pruned_out = pre_args
                .get(k + 2)
                .and_then(|a| a.words.first())
                .is_some_and(|pw| pw.surface_cow() == "-prune")
                && pre_args
                    .get(k + 3)
                    .and_then(|a| a.words.first())
                    .is_some_and(|ow| matches!(ow.surface_cow().as_ref(), "-o" | "-or"));
            if !neg && !pruned_out {
                if let Some(pat_w) = pre_args.get(k + 1).and_then(|a| a.words.first()) {
                    push_secret_brace_candidate(policy, pat_w, state, &mut secrets);
                }
            }
            neg = false;
            k += 2;
            continue;
        }
        neg = false;
        k += 1;
    }
    secrets
}

fn push_secret_brace_candidate(
    policy: &Policy,
    word: &Word,
    state: &ExpandState,
    out: &mut Vec<String>,
) {
    let name_cwd = state.name_cwd_fallback();
    for ew in state.expand_word_secret(policy, word) {
        let Some(probe) = ew.to_secret_probe_string() else {
            continue;
        };
        let is_sec =
            check_secret_file_with_cwd(policy, &probe, name_cwd, state.workspace_has_drive)
                .is_some()
                || matches!(
                    check_secret_glob(policy, &probe),
                    GlobSecretCheck::SecretOnly(_)
                );
        if is_sec && !out.contains(&probe) {
            out.push(probe);
        }
    }
}
