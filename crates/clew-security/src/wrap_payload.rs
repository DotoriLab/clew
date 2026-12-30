//! `payload_operand` 셸 래퍼 인자 스캔 및 래퍼 안쪽 두 벌(본문/후보) 문자열 실행 보조.

use clew_contracts::{ArgRole, Policy, Shell, WrapperSpec};

use crate::expand::ExpandState;
use crate::matcher::opt_list_matches;
use crate::secret_read::{check_word_with_role, RoleCheckOpts};
use crate::syntax::{Arg, Word, WordPart};
use crate::text_flow::{
    combine_script_texts, eval_node_texts, eval_one_script_with_state, expand_arg_for_text_target,
    expand_args_for_text_target, run_script_texts, OneScriptSpec, ScriptText,
};
use crate::wrap::EvalOut;
use crate::wrap_wrapper::{is_stdin_path_token, WrapperOutcome};

pub(crate) enum PayloadOperandScan {
    Stop {
        tail_start: usize,
        missing_c_operand: bool,
    },
    Encoded(String),
    Payload {
        cmd_idx: usize,
        leading_ops: Vec<Arg>,
    },
    ScriptFile {
        script_idx: usize,
    },
    StdinScript {
        arg_start: usize,
    },
}

pub(crate) struct PayloadEvalEnv<'a, 'p> {
    pub policy: &'p Policy,
    pub wrap: &'p WrapperSpec,
    pub verb: &'a str,
    pub stdin_texts: &'a [ScriptText],
    pub inner_shell: Shell,
    pub ci: bool,
    pub depth: usize,
    pub from_xargs: bool,
}

pub(crate) fn scan_payload_operand_args(
    wrap: &WrapperSpec,
    args: &[Arg],
    start_k: usize,
    ci: bool,
) -> PayloadOperandScan {
    let mut k = start_k;
    let mut saw_c = false;
    let mut saw_s = false;
    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if surf == "--" || surf == "-" {
            k += 1;
            break;
        }
        if (surf.starts_with('-') || surf.starts_with('+')) && surf.len() > 1 {
            if surf.starts_with("--") {
                if opt_list_matches(&wrap.stop_if, &surf, ci) {
                    return PayloadOperandScan::Stop {
                        tail_start: k + 1,
                        missing_c_operand: false,
                    };
                }
                if opt_list_matches(&wrap.encoded_opt, &surf, ci) {
                    return PayloadOperandScan::Encoded(surf.into_owned());
                }
                if opt_list_matches(&wrap.payload_opt, &surf, ci) {
                    saw_c = true;
                }
                let extra = usize::from(
                    !surf.contains('=') && opt_list_matches(&wrap.value_opts, &surf, ci),
                );
                k = (k + 1 + extra).min(args.len());
                continue;
            }
            let prefix_b = surf.as_bytes()[0];
            let mut extra = 0usize;
            for ch in surf[1..].chars() {
                let mut minus_buf = [0u8; 8];
                minus_buf[0] = b'-';
                let clen = ch.encode_utf8(&mut minus_buf[1..]).len();
                let minus_s = std::str::from_utf8(&minus_buf[..1 + clen]).unwrap_or("");

                let mut actual_buf = [0u8; 8];
                actual_buf[0] = prefix_b;
                ch.encode_utf8(&mut actual_buf[1..]);
                let actual_s = std::str::from_utf8(&actual_buf[..1 + clen]).unwrap_or("");

                if prefix_b == b'-' && ch == 's' {
                    saw_s = true;
                }
                if (prefix_b == b'-' && opt_list_matches(&wrap.stop_if, minus_s, ci))
                    || opt_list_matches(&wrap.stop_if, actual_s, ci)
                {
                    return PayloadOperandScan::Stop {
                        tail_start: k + 1,
                        missing_c_operand: false,
                    };
                }
                if (prefix_b == b'-' && opt_list_matches(&wrap.encoded_opt, minus_s, ci))
                    || opt_list_matches(&wrap.encoded_opt, actual_s, ci)
                {
                    return PayloadOperandScan::Encoded(surf.into_owned());
                }
                if (prefix_b == b'-' && opt_list_matches(&wrap.payload_opt, minus_s, ci))
                    || opt_list_matches(&wrap.payload_opt, actual_s, ci)
                {
                    saw_c = true;
                }
                if opt_list_matches(&wrap.value_opts, minus_s, ci)
                    || opt_list_matches(&wrap.value_opts, actual_s, ci)
                {
                    extra += 1;
                }
            }
            k = (k + 1 + extra).min(args.len());
            continue;
        }
        break;
    }

    let mut leading_ops = Vec::new();
    let mut skipped = 0usize;
    while skipped < wrap.skip_operands && k < args.len() {
        skipped += 1;
        leading_ops.push(args[k].clone());
        k += 1;
    }
    if saw_c {
        if k < args.len() {
            PayloadOperandScan::Payload {
                cmd_idx: k,
                leading_ops,
            }
        } else {
            PayloadOperandScan::Stop {
                tail_start: k,
                missing_c_operand: true,
            }
        }
    } else if k < args.len() && !saw_s {
        PayloadOperandScan::ScriptFile { script_idx: k }
    } else {
        PayloadOperandScan::StdinScript { arg_start: k }
    }
}

pub(crate) fn finish_payload_operand_wrapper<'p>(
    env: &PayloadEvalEnv<'_, 'p>,
    args: &[Arg],
    start_k: usize,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> WrapperOutcome {
    match scan_payload_operand_args(env.wrap, args, start_k, env.ci) {
        PayloadOperandScan::Stop {
            tail_start,
            missing_c_operand,
        } => {
            if missing_c_operand && env.from_xargs && !env.stdin_texts.is_empty() {
                run_script_texts(
                    env.policy,
                    env.stdin_texts,
                    env.inner_shell,
                    env.wrap.clear_cwd,
                    state,
                    env.depth,
                    out,
                );
                return WrapperOutcome {
                    sub_matched: true,
                    payload_ran: true,
                    blocks_stdin_script: true,
                    ..WrapperOutcome::default()
                };
            }
            WrapperOutcome {
                sub_matched: true,
                stop_matched: true,
                blocks_stdin_script: true,
                scan_tail_from: (tail_start < args.len()).then_some(tail_start),
                ..WrapperOutcome::default()
            }
        }
        PayloadOperandScan::ScriptFile { script_idx } => {
            if let Some(first_w) = args[script_idx].words.first() {
                let surf = first_w.surface_cow();
                if is_stdin_path_token(&surf) {
                    run_script_texts(
                        env.policy,
                        env.stdin_texts,
                        env.inner_shell,
                        env.wrap.clear_cwd,
                        state,
                        env.depth,
                        out,
                    );
                    return WrapperOutcome {
                        sub_matched: true,
                        payload_ran: true,
                        blocks_stdin_script: true,
                        scan_tail_from: (script_idx + 1 < args.len()).then_some(script_idx + 1),
                        ..WrapperOutcome::default()
                    };
                }
                for p in &first_w.parts {
                    if let WordPart::ProcSubst { body, .. } = p {
                        let p_texts = eval_node_texts(
                            env.policy,
                            body,
                            env.stdin_texts,
                            state,
                            env.depth + 1,
                        );
                        run_script_texts(
                            env.policy,
                            &p_texts,
                            env.inner_shell,
                            env.wrap.clear_cwd,
                            state,
                            env.depth,
                            out,
                        );
                        return WrapperOutcome {
                            sub_matched: true,
                            payload_ran: true,
                            blocks_stdin_script: true,
                            scan_tail_from: (script_idx + 1 < args.len()).then_some(script_idx + 1),
                            ..WrapperOutcome::default()
                        };
                    }
                }
            }
            for w in &args[script_idx].words {
                check_word_with_role(
                    env.policy,
                    w,
                    RoleCheckOpts::plain(ArgRole::Skip, Some(env.verb)),
                    state,
                    out,
                );
            }
            WrapperOutcome {
                sub_matched: true,
                blocks_stdin_script: true,
                scan_tail_from: (script_idx + 1 < args.len()).then_some(script_idx + 1),
                ..WrapperOutcome::default()
            }
        }
        PayloadOperandScan::StdinScript { arg_start } => WrapperOutcome {
            sub_matched: true,
            scan_tail_from: (arg_start < args.len()).then_some(arg_start),
            ..WrapperOutcome::default()
        },
        PayloadOperandScan::Encoded(ev) => {
            out.push_finding(
                env.policy.safety.uncertain.encoded_command,
                "encoded-command",
                "인코딩된 명령은 해석할 수 없어 확인이 필요합니다.",
                &ev,
            );
            WrapperOutcome {
                sub_matched: true,
                payload_ran: true,
                blocks_stdin_script: true,
                ..WrapperOutcome::default()
            }
        }
        PayloadOperandScan::Payload {
            cmd_idx,
            leading_ops,
        } => {
            let tail_args = &args[cmd_idx + 1..];
            let heads = expand_arg_for_text_target(
                env.policy,
                &args[cmd_idx],
                Some(env.inner_shell),
                env.stdin_texts,
                state,
                env.depth,
            );
            run_wrapper_payload_list(env, &heads, tail_args, &leading_ops, state, out);
            WrapperOutcome {
                sub_matched: true,
                payload_ran: true,
                blocks_stdin_script: true,
                scan_tail_from: (cmd_idx + 1 < args.len()).then_some(cmd_idx + 1),
                ..WrapperOutcome::default()
            }
        }
    }
}

pub(crate) fn run_wrapper_payload_list<'p>(
    env: &PayloadEvalEnv<'_, 'p>,
    payload_heads: &[ScriptText],
    tail_args: &[Arg],
    leading_ops: &[Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let max_cmd = env.policy.safety.limits.max_command_bytes;
    let payloads: Vec<ScriptText> = if env.wrap.rest && !tail_args.is_empty() {
        let tail_sts = expand_args_for_text_target(
            env.policy,
            tail_args,
            Some(env.inner_shell),
            env.stdin_texts,
            state,
            env.depth,
        );
        combine_script_texts(payload_heads, &tail_sts, " ", max_cmd)
    } else if !leading_ops.is_empty() && matches!(env.verb, "start-process" | "saps" | "start") {
        let lead_sts = expand_args_for_text_target(
            env.policy,
            leading_ops,
            Some(env.inner_shell),
            env.stdin_texts,
            state,
            env.depth,
        );
        combine_script_texts(&lead_sts, payload_heads, " ", max_cmd)
    } else {
        payload_heads.to_vec()
    };

    for p_st in &payloads {
        let cleaned = p_st.text.trim();
        let mut inner_state = if env.wrap.clear_cwd {
            state.cleared_cwd()
        } else {
            state.clone()
        };
        inner_state.shell = env.inner_shell;
        if !env.wrap.rest
            && matches!(env.inner_shell, Shell::Posix | Shell::ClewSh)
            && !tail_args.is_empty()
        {
            inner_state.bind_positional_arg_words(env.policy, tail_args, state, env.depth);
        }
        eval_one_script_with_state(
            env.policy,
            &OneScriptSpec {
                cleaned,
                transformed: p_st.transformed,
                secret_only: p_st.secret_only,
                inner_shell: env.inner_shell,
                sub_stdin: env.stdin_texts,
                eval_depth: env.depth + 1,
            },
            &mut inner_state,
            out,
        );
        if !env.wrap.clear_cwd && !p_st.secret_only {
            state.merge_renamed_secrets(&inner_state);
        }
    }
}

pub(crate) fn word_has_shell_meta(w: &Word) -> bool {
    w.parts.iter().any(|p| match p {
        WordPart::Literal { text, .. } => text.contains([
            ' ', '\t', '\n', ';', '|', '&', '<', '>', '`', '$', '(', ')', '\'', '"', '\\',
        ]),
        _ => true,
    })
}

pub(crate) fn word_has_shell_chain_operator(w: &Word) -> bool {
    w.parts.iter().any(|p| match p {
        WordPart::Literal { text, .. } => text.contains([';', '|', '&', '<', '>']),
        _ => false,
    })
}

/// `watch` 등 `pref.rest` 접두에서 남은 인자 열이 문자열 재해석 시 구문 구조가 바뀔 수 있는지 확인한다.
pub(crate) fn rem_needs_shell_reparse(rem: &[Arg]) -> bool {
    rem.iter().any(|a| {
        if a.words.len() != 1 {
            return true;
        }
        let [WordPart::Literal {
            text,
            quoted: false,
        }] = &a.words[0].parts[..]
        else {
            return true;
        };
        text.is_empty()
            || text.bytes().any(|b| {
                !b.is_ascii()
                    || matches!(
                        b,
                        b' ' | b'\t'
                            | b'\r'
                            | b'\n'
                            | b';'
                            | b'|'
                            | b'&'
                            | b'<'
                            | b'>'
                            | b'('
                            | b')'
                            | b'{'
                            | b'}'
                            | b'$'
                            | b'`'
                            | b'\''
                            | b'"'
                            | b'\\'
                            | b'*'
                            | b'?'
                            | b'['
                            | b'~'
                            | b'#'
                            | b'='
                            | b'!'
                            | b'^'
                            | b'%'
                            | b'\x01'
                    )
            })
    })
}
