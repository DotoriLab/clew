//! 래퍼(`wrappers`) 하위 명령 · 옵션 매칭 및 안쪽 재귀 판정.
//! `payload_operand` 인자 스캔과 안쪽 문자열 실행은 `wrap_payload.rs`가 맡는다.

use std::borrow::Cow;

use clew_contracts::{Policy, PrefixSpec, Shell, WrapperSpec};

use crate::cmd_line::{can_direct_eval_cmd_tail, extract_cmd_payload_lines};
use crate::expand::ExpandState;
use crate::policy_index::{find_prefix_indexed, find_wrappers_indexed};
use crate::syntax::{Arg, Word};
use crate::text_flow::{
    expand_arg_for_text_target, expand_args_for_text_target, run_script_texts,
    run_script_texts_at_depth, ScriptText,
};
use crate::wrap::{eval_command_tokens, EvalOut};
use crate::wrap_payload::{
    finish_payload_operand_wrapper, run_wrapper_payload_list, word_has_shell_chain_operator,
    word_has_shell_meta, PayloadEvalEnv,
};
use crate::wrap_peel::{
    extract_payload_opt_texts, extract_slash_tail_word, is_wrapper_opt_token, match_opt_step,
    opt_matches_with_bundle, wrapper_has_slash_opts,
};

#[derive(Clone, Copy, Default)]
pub(crate) struct WrapperOutcome {
    pub sub_matched: bool,
    pub payload_ran: bool,
    pub stop_matched: bool,
    pub blocks_stdin_script: bool,
    pub scan_tail_from: Option<usize>,
}

pub(crate) fn resolve_program_token<'a>(
    word: &'a Word,
    state: &ExpandState,
    policy: &Policy,
) -> Option<Cow<'a, str>> {
    if let Some(lit) = word.as_single_lit() {
        return Some(Cow::Borrowed(lit));
    }
    word.static_text().map(Cow::Owned).or_else(|| {
        let expanded = state.expand_word(word, policy.safety.limits.max_value_bytes, false);
        (expanded.len() == 1)
            .then(|| expanded[0].as_static().map(Cow::Owned))
            .flatten()
    })
}

pub(crate) fn find_prefix<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p PrefixSpec> {
    find_prefix_indexed(policy, verb, shell)
}

pub(crate) fn find_wrappers<'p>(policy: &'p Policy, verb: &str) -> Vec<&'p WrapperSpec> {
    find_wrappers_indexed(policy, verb)
}

pub(crate) fn is_stdin_path_token(s: &str) -> bool {
    matches!(
        s.trim(),
        "-" | "/dev/stdin" | "/dev/fd/0" | "/proc/self/fd/0"
    )
}

pub(crate) fn eval_wrapper<'p>(
    exec_env: &crate::wrap::CmdExecEnv<'_, 'p>,
    wrap: &'p WrapperSpec,
    verb: &str,
    args: &[Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> WrapperOutcome {
    let policy = exec_env.policy;
    let stdin_texts = exec_env.stdin_texts;
    let outer_shell = exec_env.shell;
    let depth = exec_env.depth;
    let from_xargs = exec_env.from_xargs;
    let inner_shell = wrap.shell.unwrap_or(outer_shell);
    let has_slash_opts = wrapper_has_slash_opts(wrap);
    let ci = has_slash_opts || matches!(inner_shell, Shell::PowerShell | Shell::Cmd);
    let no_dd = wrap.slash || inner_shell == Shell::PowerShell;
    let allow_colon = outer_shell == Shell::PowerShell || inner_shell == Shell::PowerShell;
    let opt_flags = crate::wrap_peel::OptScanFlags {
        bundle: wrap.bundle,
        slash: wrap.slash,
        allow_ps_colon: allow_colon,
        ci,
    };
    let prog_val_opts: &[String] = policy
        .safety
        .programs
        .get(verb)
        .map_or(&[], |p| p.value_opts.as_slice());

    let p_env = PayloadEvalEnv {
        policy,
        wrap,
        verb,
        stdin_texts,
        inner_shell,
        ci,
        depth,
        from_xargs,
    };

    let (mut k, mut in_opts, mut skipped) = (0usize, true, 0usize);
    let mut matched_sub = wrap.subcommands.is_empty();
    let scan_past_operands =
        !wrap.payload_opt.is_empty() && !wrap.bare_payload && !wrap.payload_operand;
    let mut leading_ops: Vec<Arg> = Vec::new();
    let mut bare_start: Option<usize> = None;
    let mut payload_ran = false;

    if matched_sub && wrap.payload_operand {
        return finish_payload_operand_wrapper(&p_env, args, 0, state, out);
    }

    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if in_opts && !no_dd && surf == "--" {
            if !(matched_sub && scan_past_operands) {
                in_opts = false;
            }
            k += 1;
            continue;
        }
        if in_opts && is_wrapper_opt_token(&surf, wrap.slash, has_slash_opts) {
            if !matched_sub {
                let step = match_opt_step(prog_val_opts, args, k, opt_flags)
                    .or_else(|| match_opt_step(&wrap.value_opts, args, k, opt_flags))
                    .unwrap_or(1);
                k += step;
                continue;
            }

            if opt_matches_with_bundle(&wrap.stop_if, &surf, wrap.bundle, wrap.slash, ci) {
                return WrapperOutcome {
                    sub_matched: true,
                    stop_matched: true,
                    blocks_stdin_script: true,
                    ..WrapperOutcome::default()
                };
            }
            if opt_matches_with_bundle(&wrap.encoded_opt, &surf, wrap.bundle, wrap.slash, ci) {
                out.push_finding(
                    policy.safety.uncertain.encoded_command,
                    "encoded-command",
                    "인코딩된 명령은 해석할 수 없어 확인이 필요합니다.",
                    &surf,
                );
                return WrapperOutcome {
                    sub_matched: true,
                    payload_ran: true,
                    blocks_stdin_script: true,
                    ..WrapperOutcome::default()
                };
            }
            let tctx = crate::wrap_peel::TextExpandCtx {
                policy,
                stdin_texts,
                state,
                depth,
            };
            if verb == "cmd" {
                let tail_args = args.get(k + 1..).unwrap_or(&[]);
                if surf.starts_with('/') {
                    if let Some(attached) = extract_slash_tail_word(&wrap.payload_opt, w, true) {
                        if depth >= policy.safety.limits.max_depth {
                            out.push_finding(
                                policy.safety.limits.over_limit,
                                "too-deep",
                                "중첩 깊이가 허용 한도를 넘었습니다.",
                                &format!("depth={}", depth + 1),
                            );
                            return WrapperOutcome {
                                sub_matched: true,
                                payload_ran: true,
                                blocks_stdin_script: true,
                                ..WrapperOutcome::default()
                            };
                        }
                        if attached.is_none()
                            && leading_ops.is_empty()
                            && (exec_env.cmd_direct_tail_ok || can_direct_eval_cmd_tail(tail_args))
                        {
                            let mut inner_state = if wrap.clear_cwd {
                                state.cleared_cwd()
                            } else {
                                state.clone()
                            };
                            inner_state.shell = Shell::Cmd;
                            eval_command_tokens(
                                &crate::wrap::CmdExecEnv {
                                    policy,
                                    stdin_texts,
                                    shell: Shell::Cmd,
                                    depth: depth + 1,
                                    has_pipe_input: !stdin_texts.is_empty(),
                                    from_xargs: false,
                                    cmd_direct_tail_ok: true,
                                },
                                tail_args,
                                &mut inner_state,
                                out,
                            );
                            if !wrap.clear_cwd {
                                state.merge_renamed_secrets(&inner_state);
                            }
                            return WrapperOutcome {
                                sub_matched: true,
                                payload_ran: true,
                                blocks_stdin_script: true,
                                ..WrapperOutcome::default()
                            };
                        }
                    }
                }
                if let Some(cmd_scripts) =
                    extract_cmd_payload_lines(&wrap.payload_opt, args, k, outer_shell, &tctx)
                {
                    let mut regular_heads = Vec::new();
                    for p_st in cmd_scripts {
                        if p_st.text.trim().is_empty() && from_xargs && !stdin_texts.is_empty() {
                            run_script_texts(
                                policy,
                                stdin_texts,
                                inner_shell,
                                wrap.clear_cwd,
                                state,
                                depth,
                                out,
                            );
                        } else {
                            regular_heads.push(p_st);
                        }
                    }
                    if !regular_heads.is_empty() {
                        run_wrapper_payload_list(
                            &p_env,
                            &regular_heads,
                            &[],
                            &leading_ops,
                            state,
                            out,
                        );
                    }
                    return WrapperOutcome {
                        sub_matched: true,
                        payload_ran: true,
                        blocks_stdin_script: true,
                        ..WrapperOutcome::default()
                    };
                }
            }
            if let Some((payload_scripts, step)) = extract_payload_opt_texts(
                &wrap.payload_opt,
                args,
                k,
                opt_flags,
                Some(inner_shell),
                &tctx,
            ) {
                let tail_args = &args[k + step..];
                let mut regular_heads = Vec::new();
                for p_st in payload_scripts {
                    let trimmed_h = p_st.text.trim();
                    if (trimmed_h == "-" && inner_shell == Shell::PowerShell)
                        || (trimmed_h.is_empty() && from_xargs && !stdin_texts.is_empty())
                    {
                        run_script_texts(
                            policy,
                            stdin_texts,
                            inner_shell,
                            wrap.clear_cwd,
                            state,
                            depth,
                            out,
                        );
                    } else {
                        regular_heads.push(p_st);
                    }
                }
                if !regular_heads.is_empty() {
                    run_wrapper_payload_list(
                        &p_env,
                        &regular_heads,
                        tail_args,
                        &leading_ops,
                        state,
                        out,
                    );
                }
                payload_ran = true;
                if !wrap.rest && scan_past_operands {
                    k += step;
                    continue;
                }
                return WrapperOutcome {
                    sub_matched: true,
                    payload_ran: true,
                    blocks_stdin_script: true,
                    ..WrapperOutcome::default()
                };
            }
            if let Some(step) = match_opt_step(&wrap.value_opts, args, k, opt_flags) {
                k += step;
                continue;
            }
            k += 1;
            continue;
        }

        if !matched_sub {
            let sub_match = if ci {
                wrap.subcommands
                    .iter()
                    .any(|sc| sc.eq_ignore_ascii_case(&surf))
            } else {
                wrap.subcommands.iter().any(|sc| sc == surf.as_ref())
            };
            if sub_match {
                matched_sub = true;
                k += 1;
                if wrap.payload_operand {
                    return finish_payload_operand_wrapper(&p_env, args, k, state, out);
                }
                continue;
            }
            return WrapperOutcome::default();
        }
        if skipped < wrap.skip_operands {
            skipped += 1;
            leading_ops.push(args[k].clone());
            k += 1;
            continue;
        }
        if scan_past_operands {
            k += 1;
            continue;
        }
        bare_start = Some(k);
        break;
    }

    if matched_sub && wrap.bare_payload {
        if let Some(start_idx) = bare_start {
            let rem = &args[start_idx..];
            if rem.len() == 1 {
                if inner_shell == Shell::PowerShell
                    && rem[0].words.first().is_some_and(|w| w.surface_cow() == "-")
                {
                    run_script_texts(
                        policy,
                        stdin_texts,
                        inner_shell,
                        wrap.clear_cwd,
                        state,
                        depth,
                        out,
                    );
                    return WrapperOutcome {
                        sub_matched: true,
                        payload_ran: true,
                        blocks_stdin_script: true,
                        ..WrapperOutcome::default()
                    };
                }
                let heads: Vec<ScriptText> = expand_arg_for_text_target(
                    policy,
                    &rem[0],
                    Some(inner_shell),
                    stdin_texts,
                    state,
                    depth,
                )
                .into_iter()
                .filter(|st| !st.text.trim().is_empty())
                .collect();
                if !heads.is_empty() {
                    run_wrapper_payload_list(&p_env, &heads, &[], &leading_ops, state, out);
                    payload_ran = true;
                }
            } else if !rem.is_empty() {
                let has_chain_op = verb == "wsl"
                    && rem.len() <= 128
                    && rem
                        .iter()
                        .any(|a| a.words.iter().any(word_has_shell_chain_operator));
                let use_only_shell_text =
                    matches!(verb, "eval" | "iex" | "invoke-expression" | "ssh")
                        && rem.len() <= 128
                        && rem.iter().any(|a| a.words.iter().any(word_has_shell_meta));

                if !use_only_shell_text {
                    let mut st_a = if wrap.clear_cwd {
                        state.cleared_cwd()
                    } else {
                        state.clone()
                    };
                    st_a.shell = inner_shell;
                    eval_command_tokens(
                        &crate::wrap::CmdExecEnv {
                            policy,
                            stdin_texts,
                            shell: inner_shell,
                            depth: depth + 1,
                            has_pipe_input: !stdin_texts.is_empty(),
                            from_xargs: false,
                            cmd_direct_tail_ok: false,
                        },
                        rem,
                        &mut st_a,
                        out,
                    );
                    if !wrap.clear_cwd {
                        state.merge_renamed_secrets(&st_a);
                    }
                    payload_ran = true;
                }
                if use_only_shell_text || (verb == "wsl" && has_chain_op && rem.len() <= 128) {
                    let joined = expand_args_for_text_target(
                        policy,
                        rem,
                        Some(inner_shell),
                        stdin_texts,
                        state,
                        depth,
                    );
                    if joined.iter().any(|st| !st.text.trim().is_empty()) {
                        run_script_texts_at_depth(
                            policy,
                            &joined,
                            &crate::text_flow::ScriptBatchSpec {
                                sub_stdin: stdin_texts,
                                inner_shell,
                                clear_cwd: wrap.clear_cwd,
                                eval_depth: depth + 1,
                            },
                            state,
                            out,
                        );
                        payload_ran = true;
                    }
                }
            }
        }
    }
    WrapperOutcome {
        sub_matched: matched_sub,
        payload_ran,
        ..WrapperOutcome::default()
    }
}
