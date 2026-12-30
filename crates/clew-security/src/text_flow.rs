//! 명세 3.7절 "글이 흐르는 길"의 단일 스크립트 글 추출 · 전달 · 두 벌(본문/후보) 실행 함수.

use clew_contracts::{Policy, ReaderKind, Shell};

use crate::expand::ExpandState;
use crate::keywords::{apply_segment_state_for_flow, is_posix_assignment_arg};
use crate::matcher::normalize_program_name_cow;
use crate::name_flow_ps::is_ps_expression_head;
use crate::posix_word_split::expand_posix_tilde_in_word;
use crate::secret_read::find_reader;
use crate::syntax::{Arg, Heredoc, Node, Redir, RedirKind, Segment, Word};
use crate::text_flow_expand::strip_keywords_for_text;
pub(crate) use crate::text_flow_expand::{
    combine_script_texts, expand_arg_for_text, expand_arg_for_text_target, expand_args_for_text,
    expand_args_for_text_target, expand_parts_for_text, expand_word_for_text,
    expand_word_for_text_target,
};
use crate::text_flow_printf::eval_printf_texts;
use crate::text_flow_ps::eval_ps_expr_texts;
use crate::walks::skip_ps_assign_args;
use crate::wrap::{eval_shell_text_with_stdin, EvalOut};
use crate::wrap_peel::{peel_one_prefix, PrefixPeel, PrefixPeelEnv};
use crate::wrap_wrapper::{find_prefix, find_wrappers, resolve_program_token};

pub(crate) const MAX_SCRIPT_TEXTS: usize = 8;

/// 파이프 · 히어독 · 여기 문자열 · 치환 · 래퍼를 따라 흐르는 명령 글 조각.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptText {
    pub text: String,
    /// 다른 프로그램(`echo`, `printf`, `tr`, `sed`, `tee`, 모르는 프로그램 등)을 거친 글이면 참.
    pub transformed: bool,
    /// 이름 목록 후보를 대입한 글이면 참 (비밀 규칙 `secret-*` 결과만 반영하고 삭제·`walks`·`unbalanced-quote`는 버린다).
    pub secret_only: bool,
}

/// 구간 자체의 히어독과 `<<<`에서 표준 입력 글을 구한다. 없으면 바깥에서 물려받은 `inherited`를 쓴다.
pub(crate) fn resolve_segment_stdin(
    policy: &Policy,
    heredocs: &[Heredoc],
    redirs: &[Redir],
    inherited: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let has_own = !heredocs.is_empty()
        || redirs
            .iter()
            .any(|r| matches!(r.kind, RedirKind::HereString | RedirKind::Read));
    if !has_own {
        return inherited.to_vec();
    }
    let mut out = Vec::new();
    for hd in heredocs {
        if out.len() >= MAX_SCRIPT_TEXTS {
            break;
        }
        if hd.parts.is_empty() {
            if !hd.body.trim().is_empty() {
                push_script_text(
                    &mut out,
                    ScriptText {
                        text: hd.body.clone(),
                        transformed: false,
                        secret_only: false,
                    },
                );
            }
        } else {
            for st in expand_parts_for_text(policy, &hd.parts, inherited, state, depth + 1) {
                if !st.text.trim().is_empty() {
                    push_script_text(&mut out, st);
                }
            }
        }
    }
    for r in redirs {
        if out.len() >= MAX_SCRIPT_TEXTS {
            break;
        }
        if r.kind == RedirKind::HereString {
            for st in expand_word_for_text(policy, &r.target, inherited, state, depth + 1) {
                if !st.text.trim().is_empty() {
                    push_script_text(&mut out, st);
                }
            }
        }
    }
    out
}

/// 구문 나무 노드 하나가 표준 출력으로 내보내는 명령 글 목록을 구한다.
pub(crate) fn eval_node_texts(
    policy: &Policy,
    node: &Node,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    match node {
        Node::Empty => Vec::new(),
        Node::Simple(seg) => eval_segment_texts(policy, seg, stdin_texts, state, depth),
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            eval_node_texts(policy, body, stdin_texts, state, depth)
        }
        Node::Seq(items) => {
            let max_cmd = policy.safety.limits.max_command_bytes;
            let mut acc: Vec<ScriptText> = Vec::new();
            let mut seq_state: Option<ExpandState> = None;
            for (idx, item) in items.iter().enumerate() {
                let cur_st = seq_state.as_ref().unwrap_or(state);
                let item_out = eval_node_texts(policy, item, stdin_texts, cur_st, depth);
                if !item_out.is_empty() {
                    acc = if acc.is_empty() {
                        item_out
                    } else {
                        combine_script_texts(&acc, &item_out, "\n", max_cmd)
                    };
                }
                if idx + 1 < items.len() {
                    if let Node::Simple(seg) = item {
                        let st_mut = seq_state.get_or_insert_with(|| state.clone());
                        apply_segment_state_for_flow(policy, seg, st_mut, false, depth);
                    }
                }
            }
            acc
        }
        Node::AndOr { first, rest } => {
            let mut out = eval_node_texts(policy, first, stdin_texts, state, depth);
            for (_, rhs) in rest {
                for st in eval_node_texts(policy, rhs, stdin_texts, state, depth) {
                    push_script_text(&mut out, st);
                }
            }
            out
        }
        Node::Pipeline(stages) => {
            let mut cur = stdin_texts.to_vec();
            for stage in stages {
                cur = eval_node_texts(policy, stage, &cur, state, depth);
            }
            cur
        }
    }
}

fn eval_segment_texts(
    policy: &Policy,
    seg: &Segment,
    inherited_stdin: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if seg.redirs.iter().any(|r| r.kind == RedirKind::Write) {
        return Vec::new();
    }
    let seg_stdin = resolve_segment_stdin(
        policy,
        &seg.heredocs,
        &seg.redirs,
        inherited_stdin,
        state,
        depth,
    );
    let shell = state.shell;
    let mut args = skip_ps_assign_args(&seg.args, shell);
    args = strip_keywords_for_text(args, shell);
    if args.is_empty() {
        return Vec::new();
    }

    // PowerShell 식 구간(`-replace`, `.Replace`, `+`, `-f`, `-join`, 문자열, 변수 등)
    if shell == Shell::PowerShell && is_ps_expression_head(args) {
        return eval_ps_expr_texts(policy, args, &seg_stdin, state, depth);
    }

    // 접두 명령 벗기기 (접두에 걸릴 때만 지연 복제)
    let mut owned_state: Option<ExpandState> = None;
    let mut prefix_steps = 0usize;
    loop {
        if args.is_empty() {
            return Vec::new();
        }
        if matches!(shell, Shell::Posix | Shell::ClewSh)
            && args.len() > 1
            && is_posix_assignment_arg(&args[0])
        {
            args = &args[1..];
            continue;
        }
        let Some(fw) = args[0].words.first() else {
            return Vec::new();
        };
        let cur_st = owned_state.as_ref().unwrap_or(state);
        let Some(raw) = resolve_program_token(fw, cur_st, policy) else {
            return forward_transformed(&seg_stdin);
        };
        let verb = normalize_program_name_cow(&raw);
        let Some(pref) = find_prefix(policy, &verb, shell) else {
            break;
        };
        prefix_steps += 1;
        if depth + prefix_steps > policy.safety.limits.max_depth {
            return Vec::new();
        }
        let mut dummy = EvalOut::default();
        let mut_st = owned_state.get_or_insert_with(|| state.clone());
        let mut penv = PrefixPeelEnv {
            policy,
            stdin_texts: &seg_stdin,
            shell,
            depth: depth + prefix_steps,
            skip_rest_reparse: true,
        };
        match peel_one_prefix(&mut penv, pref, &verb, &args[1..], mut_st, &mut dummy) {
            PrefixPeel::StopAllow => return Vec::new(),
            PrefixPeel::Remaining(rem) => args = rem,
        }
    }

    let sub_state = owned_state.as_ref().unwrap_or(state);
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return Vec::new();
    };
    let Some(raw_prog) = resolve_program_token(first_w, sub_state, policy) else {
        return forward_transformed(&seg_stdin);
    };
    let verb = normalize_program_name_cow(&raw_prog);
    let rest = &args[1..];

    if matches!(
        verb.as_ref(),
        "true" | "false" | ":" | "for" | "select" | "case" | "fi" | "done" | "esac" | "}"
    ) {
        return Vec::new();
    }

    // 1) `cat` (파일 인자가 없거나 `-`만 있을 때 표준 입력 글을 내보낸다)
    if verb == "cat" {
        let only_stdin = rest.iter().all(|a| {
            a.words
                .first()
                .is_some_and(|w| w.surface_cow().starts_with('-'))
        });
        return if only_stdin { seg_stdin } else { Vec::new() };
    }

    // 2) `echo` · `Write-Output` (본문과 후보를 모두 조합해 내보낸다)
    if matches!(verb.as_ref(), "echo" | "write-output") {
        let mut start = 0usize;
        if verb == "echo" && shell != Shell::Cmd {
            while start < rest.len() {
                let s = rest[start]
                    .words
                    .first()
                    .map(Word::surface_cow)
                    .unwrap_or_default();
                if s.starts_with('-')
                    && s.len() > 1
                    && s[1..].bytes().all(|b| matches!(b, b'n' | b'e' | b'E'))
                {
                    start += 1;
                } else {
                    break;
                }
            }
        }
        let mut out = Vec::new();
        let need_tilde = matches!(shell, Shell::Posix | Shell::ClewSh)
            && rest[start..]
                .iter()
                .any(|a| a.words.iter().any(|w| w.surface_cow().starts_with('~')));
        let echo_args: std::borrow::Cow<'_, [Arg]> = if need_tilde {
            let mapped = rest[start..]
                .iter()
                .map(|a| Arg {
                    words: a
                        .words
                        .iter()
                        .map(|w| expand_posix_tilde_in_word(w, sub_state, false))
                        .collect(),
                })
                .collect();
            std::borrow::Cow::Owned(mapped)
        } else {
            std::borrow::Cow::Borrowed(&rest[start..])
        };
        for mut st in expand_args_for_text(policy, &echo_args, &seg_stdin, sub_state, depth + 1) {
            st.transformed = true;
            if !st.text.trim().is_empty() {
                push_script_text(&mut out, st);
            }
        }
        return out;
    }

    // 3) `printf` (`%s` 외의 형식 지정자는 dynamic 자리 글자로 남긴다)
    if verb == "printf" {
        return eval_printf_texts(policy, rest, &seg_stdin, sub_state, depth);
    }

    if seg_stdin.is_empty() {
        return Vec::new();
    }

    // 4) 셸 래퍼와 인터프리터는 받은 글을 그대로 넘기지 않는다.
    if find_wrappers(policy, &verb)
        .iter()
        .any(|w| w.shell.is_some())
        || find_reader(policy, &verb, shell)
            .is_some_and(|r| r.kind == Some(ReaderKind::Interpreter))
    {
        return Vec::new();
    }

    forward_transformed(&seg_stdin)
}

/// 추출된 스크립트 글들을 대상 셸 문법으로 중복 없이 실행한다 (`depth + 1`).
pub(crate) fn run_script_texts<'p>(
    policy: &'p Policy,
    texts: &[ScriptText],
    inner_shell: Shell,
    clear_cwd: bool,
    state: &mut ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    let spec = ScriptBatchSpec {
        sub_stdin: &[],
        inner_shell,
        clear_cwd,
        eval_depth: depth + 1,
    };
    run_script_texts_at_depth(policy, texts, &spec, state, out);
}

pub(crate) struct ScriptBatchSpec<'a> {
    pub sub_stdin: &'a [ScriptText],
    pub inner_shell: Shell,
    pub clear_cwd: bool,
    pub eval_depth: usize,
}

pub(crate) struct OneScriptSpec<'a> {
    pub cleaned: &'a str,
    pub transformed: bool,
    pub secret_only: bool,
    pub inner_shell: Shell,
    pub sub_stdin: &'a [ScriptText],
    pub eval_depth: usize,
}

/// 지정한 `eval_depth`와 `sub_stdin`으로 스크립트 글 목록을 중복 없이 실행한다.
pub(crate) fn run_script_texts_at_depth<'p>(
    policy: &'p Policy,
    texts: &[ScriptText],
    spec: &ScriptBatchSpec<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let ScriptBatchSpec {
        sub_stdin,
        inner_shell,
        clear_cwd,
        eval_depth,
    } = *spec;
    for st in texts {
        let trimmed = st.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let sh_id = inner_shell as u8;
        if st.secret_only
            && out
                .evaluated_scripts
                .contains(&(sh_id, clear_cwd, false, trimmed.to_string()))
        {
            continue;
        }
        if !out
            .evaluated_scripts
            .insert((sh_id, clear_cwd, st.secret_only, trimmed.to_string()))
        {
            continue;
        }
        let mut sub = if clear_cwd {
            state.cleared_cwd()
        } else {
            state.clone()
        };
        sub.shell = inner_shell;
        eval_one_script_with_state(
            policy,
            &OneScriptSpec {
                cleaned: trimmed,
                transformed: st.transformed,
                secret_only: st.secret_only,
                inner_shell,
                sub_stdin,
                eval_depth,
            },
            &mut sub,
            out,
        );
        if !clear_cwd && !st.secret_only {
            state.merge_renamed_secrets(&sub);
        }
    }
}

/// 본문(`!secret_only`)은 모든 규칙을, 후보(`secret_only`)는 비밀 규칙(`secret-*`)만 반영해 안쪽 글을 실행한다.
pub(crate) fn eval_one_script_with_state<'p>(
    policy: &'p Policy,
    spec: &OneScriptSpec<'_>,
    inner_state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let OneScriptSpec {
        cleaned,
        transformed,
        secret_only,
        inner_shell,
        sub_stdin,
        eval_depth,
    } = *spec;
    if !transformed && !secret_only {
        eval_shell_text_with_stdin(
            policy,
            cleaned,
            inner_shell,
            sub_stdin,
            inner_state,
            eval_depth,
            out,
        );
        return;
    }
    let mut sub_out = EvalOut {
        evaluated_scripts: std::mem::take(&mut out.evaluated_scripts),
        ..EvalOut::default()
    };
    eval_shell_text_with_stdin(
        policy,
        cleaned,
        inner_shell,
        sub_stdin,
        inner_state,
        eval_depth,
        &mut sub_out,
    );
    out.evaluated_scripts = sub_out.evaluated_scripts;
    for f in sub_out.findings {
        if secret_only {
            if f.rule.starts_with("secret-") {
                out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
            }
        } else if f.rule != "unbalanced-quote" {
            out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
        }
    }
    if !secret_only {
        for wk in sub_out.walks {
            out.push_walk(wk);
        }
    }
}

fn forward_transformed(seg_stdin: &[ScriptText]) -> Vec<ScriptText> {
    seg_stdin
        .iter()
        .map(|s| ScriptText {
            text: s.text.clone(),
            transformed: true,
            secret_only: s.secret_only,
        })
        .collect()
}

pub(crate) fn push_script_text(out: &mut Vec<ScriptText>, item: ScriptText) {
    if let Some(existing) = out.iter_mut().find(|cur| cur.text == item.text) {
        if !item.secret_only {
            existing.secret_only = false;
        }
        if !item.transformed {
            existing.transformed = false;
        }
        return;
    }
    if out.len() < MAX_SCRIPT_TEXTS {
        out.push(item);
    }
}
