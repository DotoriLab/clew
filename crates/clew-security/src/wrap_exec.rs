//! 접두 제거 뒤의 동사 실행 분기, 복수 래퍼 · 표준 입력 스크립트 실행, 중복 파이프 구간 건너뛰기.
//! `find -exec` · `fd -x` `{}` 추적은 `wrap_find.rs`가 맡는다.

use clew_contracts::{Policy, ReaderKind, Shell};

use crate::destructive::{check_destructive_segment, is_destructive_program};
use crate::expand::{ExpandState, FlowItem, ResolvedVal};
use crate::keywords::{apply_posix_printf_v, StripEnv};
use crate::keywords_ps::{assign_ps_targets_values, peel_ps_assignments};
use crate::matcher::is_fd_verb;
use crate::name_flow_ps::probe_to_resolved_val;
use crate::pipe_emit::{apply_one_pipe_stage, eval_node_names, eval_pipeline_stage_names};
use crate::pipe_secret::check_pipeline_secrets;
use crate::policy_index::lookup_verb_indexed;
use crate::secret_read::{check_reader_segment, find_reader};
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::text_flow::{eval_node_texts, run_script_texts, ScriptText};
use crate::wrap::{eval_node, CmdExecEnv, EvalOut, NodeEnv};
use crate::wrap_find::{eval_fd_exec, eval_find_exec};
use crate::wrap_unknown::scan_after_unknown_program;
use crate::wrap_wrapper::{eval_wrapper, find_wrappers, is_stdin_path_token};

pub(crate) fn eval_verb_tail<'p>(
    exec_env: &CmdExecEnv<'_, 'p>,
    raw_prog: &str,
    verb: &str,
    rest_args: &[Arg],
    posix_hints: (bool, bool),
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
        ..
    } = *exec_env;
    if state.apply_cd_command(verb, rest_args, shell, policy.safety.limits.max_value_bytes) {
        return;
    }
    if matches!(shell, Shell::Posix | Shell::ClewSh) && verb == "printf" {
        let env = StripEnv {
            policy,
            shell,
            depth,
            has_pipe_input,
            redirs: &[],
            stdin_texts,
            pipe_flow: &[],
        };
        if apply_posix_printf_v(&env, rest_args, state, false) {
            return;
        }
    }
    // `source /dev/stdin <<'E'` 및 `source <(cat <<'E' ...)` 스크립트 실행
    if matches!(shell, Shell::Posix | Shell::ClewSh) && matches!(verb, "source" | ".") {
        if let Some(first_w) = rest_args.first().and_then(|a| a.words.first()) {
            let surf = first_w.surface_cow();
            if is_stdin_path_token(&surf) {
                run_script_texts(policy, stdin_texts, shell, false, state, depth, out);
                return;
            }
            for p in &first_w.parts {
                if let WordPart::ProcSubst { body, .. } = p {
                    let p_texts = eval_node_texts(policy, body, stdin_texts, state, depth + 1);
                    run_script_texts(policy, &p_texts, shell, false, state, depth, out);
                    return;
                }
            }
        }
    }
    if verb == "find" {
        eval_find_exec(policy, rest_args, shell, posix_hints, state, depth, out);
    } else if is_fd_verb(verb) {
        eval_fd_exec(policy, rest_args, shell, state, depth, out);
    }

    let fast = lookup_verb_indexed(policy, verb, shell);
    let (mut any_payload_ran, mut any_stop_matched, mut any_blocked_stdin) = (false, false, false);
    let mut tail_scan: Option<usize> = None;

    if let Some(ref lk) = fast {
        for &wi in lk.wrappers {
            let wrap_spec = &policy.safety.wrappers[wi];
            let res = eval_wrapper(exec_env, wrap_spec, verb, rest_args, state, out);
            any_payload_ran |= res.payload_ran;
            any_stop_matched |= res.stop_matched;
            any_blocked_stdin |= res.blocks_stdin_script;
            if let Some(tf) = res.scan_tail_from {
                tail_scan = Some(tail_scan.map_or(tf, |cur| cur.min(tf)));
            }
        }
        if !stdin_texts.is_empty() && !any_payload_ran && !any_blocked_stdin {
            if let Some((ws, inner_shell)) = lk
                .wrappers
                .iter()
                .map(|&wi| &policy.safety.wrappers[wi])
                .find(|w| w.subcommands.is_empty())
                .and_then(|w| w.shell.map(|s| (w, s)))
            {
                run_script_texts(
                    policy,
                    stdin_texts,
                    inner_shell,
                    ws.clear_cwd,
                    state,
                    depth,
                    out,
                );
                any_payload_ran = true;
            }
        }
        if lk.has_program {
            check_destructive_segment(
                policy,
                verb,
                rest_args,
                shell,
                state,
                has_pipe_input || from_xargs,
                out,
            );
        }
        if verb == "tar"
            || lk
                .reader
                .is_some_and(|r| r.kind != Some(ReaderKind::Emit) || verb == "find")
        {
            check_reader_segment(policy, verb, rest_args, shell, state, out);
        }
        let is_known_reader = verb == "tar" || lk.reader.is_some();
        let is_ps_special =
            shell == Shell::PowerShell && (raw_prog.contains("::") || verb == "new-object");
        if let Some(tf) = tail_scan {
            scan_after_unknown_program(policy, &rest_args[tf..], &[], shell, state, depth, out);
        } else if !any_payload_ran
            && (any_stop_matched || (!is_known_reader && !lk.has_program && !is_ps_special))
        {
            scan_after_unknown_program(policy, rest_args, stdin_texts, shell, state, depth, out);
        }
        return;
    }

    let matching_wrappers = find_wrappers(policy, verb);
    for wrap_spec in &matching_wrappers {
        let res = eval_wrapper(exec_env, wrap_spec, verb, rest_args, state, out);
        any_payload_ran |= res.payload_ran;
        any_stop_matched |= res.stop_matched;
        any_blocked_stdin |= res.blocks_stdin_script;
        if let Some(tf) = res.scan_tail_from {
            tail_scan = Some(tail_scan.map_or(tf, |cur| cur.min(tf)));
        }
    }
    if !stdin_texts.is_empty() && !any_payload_ran && !any_blocked_stdin {
        if let Some((ws, inner_shell)) = matching_wrappers
            .iter()
            .find(|w| w.subcommands.is_empty())
            .and_then(|w| w.shell.map(|s| (*w, s)))
        {
            run_script_texts(
                policy,
                stdin_texts,
                inner_shell,
                ws.clear_cwd,
                state,
                depth,
                out,
            );
            any_payload_ran = true;
        }
    }
    check_destructive_segment(
        policy,
        verb,
        rest_args,
        shell,
        state,
        has_pipe_input || from_xargs,
        out,
    );
    check_reader_segment(policy, verb, rest_args, shell, state, out);

    let is_known_reader = verb == "tar" || find_reader(policy, verb, shell).is_some();
    let is_known_dest = is_destructive_program(policy, verb, shell);
    let is_ps_special =
        shell == Shell::PowerShell && (raw_prog.contains("::") || verb == "new-object");
    if let Some(tf) = tail_scan {
        scan_after_unknown_program(policy, &rest_args[tf..], &[], shell, state, depth, out);
    } else if !any_payload_ran
        && (any_stop_matched || (!is_known_reader && !is_known_dest && !is_ps_special))
    {
        scan_after_unknown_program(policy, rest_args, stdin_texts, shell, state, depth, out);
    }
}

pub(crate) fn same_idempotent_pipe_stage(prev: &Node, curr: &Node) -> bool {
    let (Node::Simple(a), Node::Simple(b)) = (prev, curr) else {
        return false;
    };
    if !a.redirs.is_empty()
        || !b.redirs.is_empty()
        || !a.heredocs.is_empty()
        || !b.heredocs.is_empty()
        || a.args.len() != b.args.len()
        || a.args.is_empty()
    {
        return false;
    }
    let Some(v0) = a.args[0].words.first().and_then(Word::as_single_lit) else {
        return false;
    };
    if v0.contains('=')
        || [
            "cd",
            "chdir",
            "pushd",
            "popd",
            "sl",
            "set-location",
            "push-location",
            "pop-location",
            "mv",
            "move",
            "ren",
            "move-item",
            "mi",
            "rename-item",
            "rni",
            "cp",
            "copy",
            "copy-item",
            "cpi",
            "set",
            "export",
            "read",
            "tee",
            "tee-object",
        ]
        .iter()
        .any(|s| v0.eq_ignore_ascii_case(s))
    {
        return false;
    }
    a.args.iter().zip(b.args.iter()).all(|(xa, xb)| {
        if xa.words.len() != 1 || xb.words.len() != 1 {
            return false;
        }
        if let (Some(sa), Some(sb)) = (xa.words[0].as_single_lit(), xb.words[0].as_single_lit()) {
            return sa == sb;
        }
        if (v0 == "?" || v0.eq_ignore_ascii_case("where") || v0.eq_ignore_ascii_case("where-object"))
            && xa.words[0].parts.len() == 1
            && xb.words[0].parts.len() == 1
        {
            if let (
                WordPart::Dynamic {
                    expr: Some(na),
                    quoted: false,
                },
                WordPart::Dynamic {
                    expr: Some(nb),
                    quoted: false,
                },
            ) = (&xa.words[0].parts[0], &xb.words[0].parts[0])
            {
                if let (Node::Group { body: ba, .. }, Node::Group { body: bb, .. }) =
                    (na.as_ref(), nb.as_ref())
                {
                    let no_assign = matches!(ba.as_ref(), Node::Simple(s) if !s.args.iter().any(|arg| arg.words.first().and_then(Word::unquoted_literal).is_some_and(|l| matches!(l, "=" | "+="))));
                    return no_assign && same_simple_seq_stmt(ba, bb);
                }
            }
        }
        false
    })
}

pub(crate) fn same_simple_seq_stmt(a: &Node, b: &Node) -> bool {
    let (Node::Simple(sa), Node::Simple(sb)) = (a, b) else {
        return false;
    };
    if !sa.redirs.is_empty()
        || !sb.redirs.is_empty()
        || !sa.heredocs.is_empty()
        || !sb.heredocs.is_empty()
        || sa.args.len() != sb.args.len()
        || crate::keywords::posix_compound_delta(a) != (0, 0)
    {
        return false;
    }
    sa.args.iter().zip(sb.args.iter()).all(|(aa, ab)| {
        aa.words.len() == ab.words.len()
            && aa.words.iter().zip(ab.words.iter()).all(|(wa, wb)| {
                wa.parts.len() == wb.parts.len()
                    && wa
                        .parts
                        .iter()
                        .zip(wb.parts.iter())
                        .all(|(pa, pb)| match (pa, pb) {
                            (
                                WordPart::Literal {
                                    text: ta,
                                    quoted: qa,
                                },
                                WordPart::Literal {
                                    text: tb,
                                    quoted: qb,
                                },
                            ) => qa == qb && ta == tb,
                            (
                                WordPart::Var {
                                    name: na,
                                    case_insensitive: ca,
                                    quoted: qa,
                                },
                                WordPart::Var {
                                    name: nb,
                                    case_insensitive: cb,
                                    quoted: qb,
                                },
                            ) => ca == cb && qa == qb && na == nb,
                            (
                                WordPart::Dynamic {
                                    expr: None,
                                    quoted: qa,
                                },
                                WordPart::Dynamic {
                                    expr: None,
                                    quoted: qb,
                                },
                            ) => qa == qb,
                            _ => false,
                        })
            })
    })
}

pub(crate) fn eval_pipeline_node<'p>(
    policy: &'p Policy,
    stages: &[Node],
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    if env.shell == Shell::PowerShell {
        if let Some(Node::Simple(seg0)) = stages.first() {
            if let Some((targets, rem0)) = peel_ps_assignments(&seg0.args) {
                let mut clean_stages = Vec::with_capacity(stages.len());
                clean_stages.push(Node::Simple(Segment {
                    args: rem0.iter().cloned().collect(),
                    redirs: seg0.redirs.clone(),
                    heredocs: seg0.heredocs.clone(),
                }));
                clean_stages.extend(stages[1..].iter().cloned());
                eval_pipeline_stages_core(policy, &clean_stages, env, state, out);
                if !targets.is_empty() {
                    let mut flow_st = state.clone();
                    flow_st.shell = Shell::PowerShell;
                    let mut flow_out =
                        eval_pipeline_stage_names(policy, &clean_stages, &flow_st, env.depth);
                    let pipe_node = Node::Pipeline(clean_stages);
                    let pipe_texts =
                        eval_node_texts(policy, &pipe_node, env.stdin_texts, &flow_st, env.depth);
                    let mut exact_vals = Vec::new();
                    for pst in &pipe_texts {
                        let rv = probe_to_resolved_val(&pst.text);
                        if !pst.secret_only && !matches!(rv, ResolvedVal::Dynamic) {
                            exact_vals.push(rv);
                        } else if pst.secret_only && !matches!(rv, ResolvedVal::Dynamic) {
                            flow_out.push(FlowItem {
                                val: rv,
                                ps_emit: true,
                                file_info: false,
                            });
                        }
                    }
                    if exact_vals.is_empty() {
                        exact_vals.push(ResolvedVal::Dynamic);
                    }
                    let has_dyn = exact_vals
                        .iter()
                        .any(|v| !matches!(v, ResolvedVal::Static(_)));
                    assign_ps_targets_values(
                        policy,
                        &targets,
                        &exact_vals,
                        &flow_out,
                        has_dyn,
                        state,
                        env.append_only,
                    );
                }
                return;
            }
        }
    }
    eval_pipeline_stages_core(policy, stages, env, state, out);
}

fn eval_pipeline_stages_core<'p>(
    policy: &'p Policy,
    stages: &[Node],
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    check_pipeline_secrets(policy, stages, env.shell, state, out);
    let is_posix_sub = matches!(env.shell, Shell::Posix | Shell::ClewSh);
    let is_ps = env.shell == Shell::PowerShell;
    let mut prev_piped: Option<&Node> = None;
    let mut cur_texts: Vec<ScriptText> = env.stdin_texts.to_vec();
    let mut cur_flow: Vec<FlowItem> = Vec::new();

    for (idx, stage) in stages.iter().enumerate() {
        let same_as_prev =
            idx >= 2 && prev_piped.is_some_and(|p| same_idempotent_pipe_stage(p, stage));
        if idx >= 1 && !same_as_prev {
            prev_piped = Some(stage);
        }
        if !same_as_prev {
            let st_env = NodeEnv {
                append_only: if is_posix_sub { env.append_only } else { true },
                has_pipe_input: idx > 0 || !cur_texts.is_empty(),
                stdin_texts: &cur_texts,
                pipe_flow: if idx > 0 { &cur_flow } else { env.pipe_flow },
                ..*env
            };
            if is_posix_sub {
                let mut sub = state.clone();
                if idx > 0 {
                    sub.active_pipe_flow.clone_from(&cur_flow);
                }
                eval_node(policy, stage, &st_env, &mut sub, out);
            } else {
                if idx > 0 {
                    state.active_pipe_flow.clone_from(&cur_flow);
                }
                if is_ps && idx > 0 {
                    state.bind_pipe_underscore_with_texts(&cur_flow, &cur_texts, policy);
                }
                eval_node(policy, stage, &st_env, state, out);
                state.active_pipe_flow.clear();
            }
        }
        if idx + 1 < stages.len() && !same_as_prev {
            cur_texts = eval_node_texts(policy, stage, &cur_texts, state, env.depth);
            if idx == 0 {
                cur_flow = eval_node_names(policy, stage, state, env.depth);
            } else {
                apply_one_pipe_stage(policy, stage, &mut cur_flow, state, env.depth);
            }
        }
    }
}
