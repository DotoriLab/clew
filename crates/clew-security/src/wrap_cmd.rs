//! 단순 명령 구간 실행, 접두 명령 벗기기 루프, 프로그램 자리 비따옴표 변수 · 치환 낱말 분할.

use clew_contracts::{Policy, Shell};

use crate::expand::ExpandState;
use crate::keywords::{
    is_posix_assignment_arg, strip_keywords_and_assignments, StripEnv, StripOutcome,
};
use crate::keywords_ps::eval_ps_segment;
use crate::matcher::normalize_program_name_cow;
use crate::posix_word_split::try_split_posix_unquoted_args;
use crate::secret_read::{check_reader_segment, check_redir_secrets};
use crate::syntax::{Arg, Segment, Word, WordPart};
use crate::text_flow::{expand_word_for_text, resolve_segment_stdin, ScriptText};
use crate::wrap::{EvalOut, NodeEnv};
use crate::wrap_exec::eval_verb_tail;
use crate::wrap_find::eval_xargs_command;
use crate::wrap_peel::{peel_one_prefix, PrefixPeel, PrefixPeelEnv};
use crate::wrap_unknown::{
    check_ps_invoked_block_args, eval_parts_exprs, eval_word_exprs, scan_after_unknown_program,
};
use crate::wrap_wrapper::{eval_wrapper, find_prefix, find_wrappers, resolve_program_token};

pub(crate) fn eval_segment_redirs_only<'p>(
    policy: &'p Policy,
    seg: &Segment,
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let is_posix = matches!(env.shell, Shell::Posix | Shell::ClewSh);
    for r in &seg.redirs {
        eval_word_exprs(policy, &r.target, env, is_posix, state, out);
    }
    check_redir_secrets(policy, &seg.redirs, state, out);
    for hd in &seg.heredocs {
        if !hd.parts.is_empty() {
            let hd_env = NodeEnv {
                stdin_texts: &[],
                pipe_flow: &[],
                has_pipe_input: false,
                ..*env
            };
            eval_parts_exprs(policy, &hd.parts, &hd_env, is_posix, state, out);
        }
    }
}

pub(crate) fn eval_segment<'p>(
    policy: &'p Policy,
    seg: &Segment,
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let is_posix = matches!(env.shell, Shell::Posix | Shell::ClewSh);
    let mut append_only = env.append_only;
    let owned_stdin = if seg.heredocs.is_empty() && seg.redirs.is_empty() {
        None
    } else {
        Some(resolve_segment_stdin(
            policy,
            &seg.heredocs,
            &seg.redirs,
            env.stdin_texts,
            state,
            env.depth,
        ))
    };
    let seg_stdin: &[ScriptText] = owned_stdin.as_deref().unwrap_or(env.stdin_texts);
    let expr_env = NodeEnv {
        stdin_texts: seg_stdin,
        ..*env
    };
    if env.shell == Shell::PowerShell {
        if !seg.redirs.is_empty() || !seg.heredocs.is_empty() {
            eval_segment_redirs_only(policy, seg, &expr_env, state, out);
        }
        eval_ps_segment(policy, seg, &expr_env, state, out);
        return;
    }
    if env.shell != Shell::Cmd {
        for a in &seg.args {
            for w in &a.words {
                eval_word_exprs(policy, w, &expr_env, is_posix, state, out);
            }
        }
    }
    if !seg.redirs.is_empty() || !seg.heredocs.is_empty() {
        eval_segment_redirs_only(policy, seg, &expr_env, state, out);
    }

    let strip_env = StripEnv {
        policy,
        shell: env.shell,
        depth: env.depth,
        has_pipe_input: env.has_pipe_input || !seg_stdin.is_empty(),
        redirs: &seg.redirs,
        stdin_texts: seg_stdin,
        pipe_flow: env.pipe_flow,
    };
    let args =
        match strip_keywords_and_assignments(&strip_env, &seg.args, state, &mut append_only, out) {
            StripOutcome::Done => return,
            StripOutcome::Continue(rem) => rem,
        };
    if !args.is_empty() {
        eval_command_tokens(
            &CmdExecEnv {
                policy,
                stdin_texts: seg_stdin,
                shell: env.shell,
                depth: env.depth,
                has_pipe_input: env.has_pipe_input || !seg_stdin.is_empty(),
                from_xargs: false,
                cmd_direct_tail_ok: false,
            },
            args,
            state,
            out,
        );
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CmdExecEnv<'a, 'p> {
    pub policy: &'p Policy,
    pub stdin_texts: &'a [ScriptText],
    pub shell: Shell,
    pub depth: usize,
    pub has_pipe_input: bool,
    pub from_xargs: bool,
    pub cmd_direct_tail_ok: bool,
}

struct CmdStepCtx<'a, 'p> {
    policy: &'p Policy,
    stdin_texts: &'a [ScriptText],
    shell: Shell,
    depth: usize,
    has_pipe_input: bool,
    from_xargs: bool,
    peeled_ps_call_op: bool,
}

pub(crate) fn eval_command_tokens<'p>(
    env: &CmdExecEnv<'_, 'p>,
    args: &[Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    eval_command_tokens_inner(env, args, (false, false), state, out);
}

pub(crate) fn eval_command_tokens_with_posix_hints<'p>(
    env: &CmdExecEnv<'_, 'p>,
    args: &[Arg],
    hints: (bool, bool),
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    eval_command_tokens_inner(env, args, hints, state, out);
}

fn eval_command_tokens_inner<'p>(
    env: &CmdExecEnv<'_, 'p>,
    mut args: &[Arg],
    (mut word_split_done, find_open_no_brace): (bool, bool),
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let CmdExecEnv {
        policy,
        stdin_texts,
        shell,
        depth,
        has_pipe_input,
        from_xargs,
        cmd_direct_tail_ok,
    } = *env;
    if depth > policy.safety.limits.max_depth {
        out.push_finding(
            policy.safety.limits.over_limit,
            "too-deep",
            "중첩 깊이가 허용 한도를 넘었습니다.",
            &format!("depth={depth}"),
        );
        return;
    }

    let mut prefix_steps = 0usize;
    let mut peeled_ps_call_op = false;
    let mut skip_rest_reparse = false;
    loop {
        if args.is_empty() {
            return;
        }
        if matches!(shell, Shell::Posix | Shell::ClewSh)
            && args.len() > 1
            && is_posix_assignment_arg(&args[0])
        {
            args = &args[1..];
            continue;
        }
        let Some(first_word) = args[0].words.first() else {
            return;
        };
        let step_ctx = CmdStepCtx {
            policy,
            stdin_texts,
            shell,
            depth: depth + prefix_steps,
            has_pipe_input,
            from_xargs,
            peeled_ps_call_op,
        };
        if !word_split_done
            && try_split_unquoted_prog_word(&step_ctx, first_word, &args[1..], state, out)
        {
            return;
        }
        if !word_split_done {
            if let Some(split) =
                try_split_posix_unquoted_args(policy, args, shell, state, depth + prefix_steps)
            {
                let sub_env = CmdExecEnv {
                    depth: depth + prefix_steps + 1,
                    cmd_direct_tail_ok: false,
                    ..*env
                };
                for p_args in &split.primary {
                    eval_command_tokens_inner(&sub_env, p_args, (true, false), state, out);
                }
                for s_args in &split.secret_only {
                    let mut sub = state.clone();
                    let mut sub_out = EvalOut {
                        evaluated_scripts: std::mem::take(&mut out.evaluated_scripts),
                        ..EvalOut::default()
                    };
                    eval_command_tokens_inner(
                        &sub_env,
                        s_args,
                        (true, false),
                        &mut sub,
                        &mut sub_out,
                    );
                    out.evaluated_scripts = sub_out.evaluated_scripts;
                    for f in sub_out.findings {
                        if f.rule.starts_with("secret-") {
                            out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
                        }
                    }
                }
                return;
            }
            word_split_done = true;
        }
        let Some(raw_prog) = resolve_program_token(first_word, state, policy) else {
            if peeled_ps_call_op {
                check_ps_invoked_block_args(policy, first_word, &args[1..], state, out);
            }
            out.push_finding(
                policy.safety.uncertain.dynamic_program,
                "internal-error",
                "프로그램 이름을 확정할 수 없습니다.",
                &first_word.surface_text(),
            );
            scan_after_unknown_program(
                policy,
                &args[1..],
                stdin_texts,
                shell,
                state,
                depth + prefix_steps,
                out,
            );
            return;
        };
        let verb = normalize_program_name_cow(&raw_prog);

        let Some(pref) = find_prefix(policy, &verb, shell) else {
            break;
        };
        if shell == Shell::PowerShell && matches!(raw_prog.as_ref(), "&" | ".") {
            peeled_ps_call_op = true;
        }
        check_reader_segment(policy, &verb, &args[1..], shell, state, out);
        prefix_steps += 1;
        if depth + prefix_steps > policy.safety.limits.max_depth {
            out.push_finding(
                policy.safety.limits.over_limit,
                "too-deep",
                "중첩 깊이가 허용 한도를 넘었습니다.",
                &verb,
            );
            return;
        }
        let cur_env = CmdExecEnv {
            depth: depth + prefix_steps,
            cmd_direct_tail_ok,
            ..*env
        };
        if verb == "xargs" {
            let p_flow = state.active_pipe_flow.clone();
            eval_xargs_command(&cur_env, &args[1..], &p_flow, state, out);
            return;
        }
        let mut penv = PrefixPeelEnv {
            policy,
            stdin_texts,
            shell,
            depth: depth + prefix_steps,
            skip_rest_reparse,
        };
        match peel_one_prefix(&mut penv, pref, &verb, &args[1..], state, out) {
            PrefixPeel::StopAllow => return,
            PrefixPeel::Remaining(next_args) => {
                skip_rest_reparse = penv.skip_rest_reparse;
                for wrap_spec in find_wrappers(policy, &verb) {
                    let _ = eval_wrapper(&cur_env, wrap_spec, &verb, &args[1..], state, out);
                }
                args = next_args;
            }
        }
    }

    let Some(first_word) = args.first().and_then(|a| a.words.first()) else {
        return;
    };
    let step_ctx = CmdStepCtx {
        policy,
        stdin_texts,
        shell,
        depth: depth + prefix_steps,
        has_pipe_input,
        from_xargs,
        peeled_ps_call_op,
    };
    if try_split_unquoted_prog_word(&step_ctx, first_word, &args[1..], state, out) {
        return;
    }
    let Some(raw_prog) = resolve_program_token(first_word, state, policy) else {
        out.push_finding(
            policy.safety.uncertain.dynamic_program,
            "internal-error",
            "프로그램 이름을 확정할 수 없습니다.",
            &first_word.surface_text(),
        );
        scan_after_unknown_program(policy, &args[1..], stdin_texts, shell, state, depth, out);
        return;
    };
    let verb = normalize_program_name_cow(&raw_prog);
    let tail_env = CmdExecEnv {
        depth: depth + prefix_steps,
        cmd_direct_tail_ok,
        ..*env
    };
    eval_verb_tail(
        &tail_env,
        &raw_prog,
        &verb,
        &args[1..],
        (word_split_done, find_open_no_brace),
        state,
        out,
    );
}

/// 명세 3.5 · 3.7절: 프로그램 자리의 따옴표 없는 변수나 치환 값이 글자면 낱말로 나눠 명령으로 판정한다.
fn try_split_unquoted_prog_word<'p>(
    ctx: &CmdStepCtx<'_, 'p>,
    first_word: &Word,
    tail_args: &[Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> bool {
    if first_word.has_quotes() || (ctx.shell == Shell::PowerShell && !ctx.peeled_ps_call_op) {
        return false;
    }
    let has_var_or_subst = first_word.parts.iter().any(|p| {
        matches!(
            p,
            WordPart::Var { .. } | WordPart::ParamMod { .. } | WordPart::CommandSubst { .. }
        )
    });
    if !has_var_or_subst {
        return false;
    }
    let texts: Vec<ScriptText> =
        expand_word_for_text(ctx.policy, first_word, ctx.stdin_texts, state, ctx.depth)
            .into_iter()
            .filter(|st| {
                let t = st.text.trim();
                !t.is_empty() && t != "\x01"
            })
            .collect();
    let should_split =
        texts.len() > 1 || (texts.len() == 1 && texts[0].text.chars().any(char::is_whitespace));
    if !should_split {
        return false;
    }
    for st in texts {
        let mut split_args: Vec<Arg> = st
            .text
            .split_whitespace()
            .map(|tok| Arg::single(Word::from_script_token(tok)))
            .collect();
        if split_args.is_empty() {
            continue;
        }
        split_args.extend(tail_args.iter().cloned());
        let sub_env = CmdExecEnv {
            policy: ctx.policy,
            stdin_texts: ctx.stdin_texts,
            shell: ctx.shell,
            depth: ctx.depth + 1,
            has_pipe_input: ctx.has_pipe_input,
            from_xargs: ctx.from_xargs,
            cmd_direct_tail_ok: false,
        };
        if st.secret_only {
            let mut sub_st = state.clone();
            let mut sub_out = EvalOut {
                evaluated_scripts: std::mem::take(&mut out.evaluated_scripts),
                ..EvalOut::default()
            };
            eval_command_tokens(&sub_env, &split_args, &mut sub_st, &mut sub_out);
            out.evaluated_scripts = sub_out.evaluated_scripts;
            for f in sub_out.findings {
                if f.rule.starts_with("secret-") {
                    out.push_finding(f.verdict, f.rule, f.message, &f.evidence);
                }
            }
        } else {
            eval_command_tokens(&sub_env, &split_args, state, out);
        }
    }
    true
}
