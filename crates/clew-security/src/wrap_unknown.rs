//! 명세 3.7절 "모르는 프로그램 뒤의 명령", 단어 내 부분식 평가, PowerShell 블록 인자 판정.

use clew_contracts::{ArgRole, Policy, Shell};

use crate::destructive::{check_destructive_segment, is_destructive_program};
use crate::dotnet::{ps_args_have_dotnet_reader, reader_reads_content};
use crate::expand::ExpandState;
use crate::matcher::normalize_program_name_cow;
use crate::secret_read::{
    check_reader_segment, check_word_with_role, find_reader, find_reader_secondary, RoleCheckOpts,
};
use crate::syntax::{Arg, Node, RedirKind, Word, WordPart};
use crate::text_flow::{run_script_texts, ScriptText};
use crate::wrap::{eval_node, CmdExecEnv, EvalOut, NodeEnv};
use crate::wrap_wrapper::{eval_wrapper, find_wrappers, resolve_program_token};

const MAX_SECONDARY_WRAPPER_TRIES: usize = 4;
const MAX_SECONDARY_READER_TRIES: usize = 8;

pub(crate) fn eval_word_exprs<'p>(
    policy: &'p Policy,
    word: &Word,
    env: &NodeEnv<'_>,
    is_posix: bool,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    eval_parts_exprs(policy, &word.parts, env, is_posix, state, out);
}

pub(crate) fn eval_parts_exprs<'p>(
    policy: &'p Policy,
    parts: &[WordPart],
    env: &NodeEnv<'_>,
    is_posix: bool,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    for part in parts {
        if let WordPart::ParamMod { pattern, arg, .. } = part {
            if let Some(pw) = pattern {
                eval_word_exprs(policy, pw, env, is_posix, state, out);
            }
            eval_word_exprs(policy, arg, env, is_posix, state, out);
            continue;
        }
        let (Some(body), pipe) = (match part {
            WordPart::CommandSubst { body, .. } | WordPart::ProcSubst { body, .. } => {
                (Some(body.as_ref()), !env.stdin_texts.is_empty())
            }
            WordPart::Dynamic {
                expr: Some(body), ..
            } => (Some(body.as_ref()), env.has_pipe_input),
            _ => (None, false),
        }) else {
            continue;
        };
        let sub_env = NodeEnv {
            depth: env.depth + 1,
            append_only: false,
            has_pipe_input: pipe,
            pipe_flow: &[],
            ..*env
        };
        if is_posix {
            let mut sub = state.clone();
            eval_node(policy, body, &sub_env, &mut sub, out);
        } else {
            eval_node(policy, body, &sub_env, state, out);
        }
    }
}

pub(crate) fn scan_after_unknown_program<'p>(
    policy: &'p Policy,
    rest_args: &[Arg],
    stdin_texts: &[ScriptText],
    shell: Shell,
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    let mut found_reader = false;
    let mut reader_tries = 0usize;
    let mut found_destructive = false;
    let mut found_wrapper = false;
    let mut wrapper_tries = 0usize;
    let mut skip_lits: [Option<&str>; 16] = [None; 16];
    let mut skip_idx = 0usize;
    let mut reader_state: Option<ExpandState> = None;
    let base_renamed_len = state.renamed_secrets.len();

    for (idx, arg) in rest_args.iter().enumerate() {
        let reader_budget_left = !found_reader && reader_tries < MAX_SECONDARY_READER_TRIES;
        let wrapper_budget_left = !found_wrapper && wrapper_tries < MAX_SECONDARY_WRAPPER_TRIES;
        if !reader_budget_left && found_destructive && !wrapper_budget_left {
            break;
        }
        let Some(w) = arg.words.first() else {
            continue;
        };
        let single_lit = (arg.words.len() == 1).then(|| w.as_single_lit()).flatten();
        if single_lit.is_some() && skip_lits.contains(&single_lit) {
            continue;
        }
        let Some(raw) = resolve_program_token(w, state, policy) else {
            continue;
        };
        if raw.is_empty() || raw.starts_with('-') || raw.chars().any(char::is_whitespace) {
            continue;
        }
        let cand_verb = normalize_program_name_cow(&raw);
        if cand_verb.is_empty()
            || (cand_verb != "tar" && !crate::policy_index::is_any_indexed_verb(policy, &cand_verb))
        {
            continue;
        }
        let tail = &rest_args[idx + 1..];

        let mut tried_reader_here = false;
        if reader_budget_left
            && (cand_verb == "tar" || find_reader_secondary(policy, &cand_verb, shell).is_some())
        {
            tried_reader_here = true;
            reader_tries += 1;
            let findings_before = out.findings.len();
            let walks_before = out.walks.len();
            let rs = reader_state.get_or_insert_with(|| state.clone());
            if rs.renamed_secrets.len() != base_renamed_len {
                rs.renamed_secrets = state.renamed_secrets.clone();
            }
            check_reader_segment(policy, &cand_verb, tail, shell, rs, out);
            out.walks.truncate(walks_before);
            if out.findings.len() > findings_before {
                found_reader = true;
            }
        }

        if !found_destructive && is_destructive_program(policy, &cand_verb, shell) {
            found_destructive = true;
            check_destructive_segment(policy, &cand_verb, tail, shell, state, false, out);
        }

        if wrapper_budget_left {
            let wrappers = find_wrappers(policy, &cand_verb);
            if !wrappers.is_empty() {
                wrapper_tries += 1;
                let (mut any_sub, mut any_ran, mut blocked_stdin) = (false, false, false);
                // 명세 3.7절: 모르는 프로그램 뒤에서 찾은 래퍼는 안쪽 해석 실패(`unbalanced-quote`)만 버린다.
                let mut wrap_out = EvalOut {
                    evaluated_scripts: std::mem::take(&mut out.evaluated_scripts),
                    ..EvalOut::default()
                };
                let wenv = CmdExecEnv {
                    policy,
                    stdin_texts,
                    shell,
                    depth,
                    has_pipe_input: !stdin_texts.is_empty(),
                    from_xargs: false,
                    cmd_direct_tail_ok: false,
                };
                let mut local_st = state.clone();
                for ws in &wrappers {
                    let res =
                        eval_wrapper(&wenv, ws, &cand_verb, tail, &mut local_st, &mut wrap_out);
                    any_sub |= res.sub_matched;
                    any_ran |= res.payload_ran;
                    blocked_stdin |= res.blocks_stdin_script;
                }
                if any_sub && !stdin_texts.is_empty() && !any_ran && !blocked_stdin {
                    if let Some((ws, inner_sh)) = wrappers
                        .iter()
                        .find(|w| w.subcommands.is_empty())
                        .and_then(|w| w.shell.map(|s| (*w, s)))
                    {
                        run_script_texts(
                            policy,
                            stdin_texts,
                            inner_sh,
                            ws.clear_cwd,
                            &mut local_st,
                            depth,
                            &mut wrap_out,
                        );
                        any_ran = true;
                    }
                }
                out.evaluated_scripts = wrap_out.evaluated_scripts;
                for f in wrap_out.findings {
                    if f.rule != "unbalanced-quote" {
                        out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
                    }
                }
                for wk in wrap_out.walks {
                    out.push_walk(wk);
                }
                if any_ran {
                    found_wrapper = true;
                }
            }
        }
        let reader_done =
            found_reader || reader_tries >= MAX_SECONDARY_READER_TRIES || !tried_reader_here;
        let wrapper_done = found_wrapper
            || wrapper_tries >= MAX_SECONDARY_WRAPPER_TRIES
            || find_wrappers(policy, &cand_verb).is_empty();
        if reader_done
            && wrapper_done
            && (found_destructive || !is_destructive_program(policy, &cand_verb, shell))
            && single_lit.is_some()
        {
            skip_lits[skip_idx] = single_lit;
            skip_idx = (skip_idx + 1) & 15;
        }
    }
}

/// 명세 3.7절 PowerShell: `&`나 `.`로 부른 스크립트 블록 안에 읽기 도구(`emit` 및 비읽기 제외)가 있으면 뒤 토큰을 `skip`으로 본다.
pub(crate) fn check_ps_invoked_block_args<'p>(
    policy: &'p Policy,
    first_word: &Word,
    tail_args: &[Arg],
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    if tail_args.is_empty() || first_word.parts.len() != 1 {
        return;
    }
    let WordPart::Dynamic {
        expr: Some(ref grp),
        ..
    } = first_word.parts[0]
    else {
        return;
    };
    let Node::Group { ref body, .. } = grp.as_ref() else {
        return;
    };
    if !ps_node_has_non_emit_reader(policy, body, state) {
        return;
    }
    for arg in tail_args {
        for w in &arg.words {
            check_word_with_role(
                policy,
                w,
                RoleCheckOpts::plain(ArgRole::Skip, None),
                state,
                out,
            );
        }
    }
}

fn ps_node_has_non_emit_reader(policy: &Policy, node: &Node, state: &ExpandState) -> bool {
    match node {
        Node::Empty => false,
        Node::Seq(items) | Node::Pipeline(items) => items
            .iter()
            .any(|n| ps_node_has_non_emit_reader(policy, n, state)),
        Node::AndOr { first, rest } => {
            ps_node_has_non_emit_reader(policy, first, state)
                || rest
                    .iter()
                    .any(|(_, n)| ps_node_has_non_emit_reader(policy, n, state))
        }
        Node::Subshell(inner) | Node::Background(inner) | Node::Group { body: inner, .. } => {
            ps_node_has_non_emit_reader(policy, inner, state)
        }
        Node::Simple(seg) => {
            if seg.redirs.iter().any(|r| r.kind == RedirKind::Read) {
                return true;
            }
            for w in seg
                .args
                .iter()
                .flat_map(|a| a.words.iter())
                .chain(seg.redirs.iter().map(|r| &r.target))
            {
                for p in &w.parts {
                    match p {
                        WordPart::CommandSubst { body, .. }
                        | WordPart::ProcSubst { body, .. }
                        | WordPart::Dynamic {
                            expr: Some(body), ..
                        } if ps_node_has_non_emit_reader(policy, body, state) => return true,
                        _ => {}
                    }
                }
            }
            ps_args_have_non_emit_reader(policy, &seg.args, state)
        }
    }
}

fn ps_args_have_non_emit_reader(policy: &Policy, mut args: &[Arg], state: &ExpandState) -> bool {
    if ps_args_have_dotnet_reader(args) {
        return true;
    }
    loop {
        while args.first().is_some_and(|a| {
            a.words.len() == 1
                && (matches!(
                    a.words[0].parts.first(),
                    Some(WordPart::Dynamic { expr: Some(_), .. })
                ) || a.words[0]
                    .unquoted_literal()
                    .is_some_and(|s| s.starts_with('[') && s.ends_with(']')))
        }) {
            args = &args[1..];
        }
        let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
            return false;
        };
        if let Some(kw) = first_w.unquoted_literal() {
            if [
                "if", "elseif", "else", "while", "do", "until", "switch", "try", "catch",
                "finally", "trap", "return", "throw", "param", "begin", "process", "end",
                "foreach", "for", "&", ".",
            ]
            .iter()
            .any(|k| kw.eq_ignore_ascii_case(k))
            {
                args = &args[1..];
                continue;
            }
            if kw.eq_ignore_ascii_case("function") || kw.eq_ignore_ascii_case("filter") {
                args = if args.len() >= 2 { &args[2..] } else { &[] };
                continue;
            }
        }
        if args.get(1).and_then(|a| a.words.first()).is_some_and(|w| {
            w.unquoted_literal()
                .is_some_and(|op| matches!(op, "=" | "+="))
        }) {
            args = &args[2..];
            continue;
        }
        if ps_args_have_dotnet_reader(args) {
            return true;
        }
        let Some(raw) = resolve_program_token(first_w, state, policy) else {
            return false;
        };
        let verb = normalize_program_name_cow(&raw);
        return verb == "tar"
            || find_reader(policy, &verb, Shell::PowerShell).is_some_and(reader_reads_content);
    }
}
