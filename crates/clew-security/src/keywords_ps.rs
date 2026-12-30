//! PowerShell 단일 문장 해석기(예약어 · 대입 · `foreach` · `switch` · `if`), 블록 평가 및 변수 갱신.

use clew_contracts::{Policy, Shell};

use crate::dotnet::{check_ps_dotnet_and_scriptblock, paren_expr_of_arg};
use crate::expand::{ExpandState, FlowItem, ResolvedVal};
use crate::keywords::{StripEnv, StripOutcome};
use crate::keywords_ps_assign::{
    apply_ps_rhs_to_targets, assign_ps_targets_values_ext, compute_ps_node_exact_vals,
    try_apply_ps_static_lit, PsAssignedRhs,
};
pub(crate) use crate::keywords_ps_assign::{assign_ps_targets_values, peel_ps_assignments};
use crate::keywords_ps_bind::{
    apply_ps_cmdlet_var_bindings, bind_ps_foreach_var, eval_ps_if_chain, eval_ps_switch_stmt,
    is_ps_attr_only_arg, is_ps_stmt_keyword, parse_ps_foreach_header, try_apply_ps_list_add,
};
use crate::matcher::is_ps_where_object;
use crate::name_flow_ps::eval_ps_expr_names;
use crate::pipe_emit::eval_node_names;
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::text_flow_ps::is_ps_pure_value_expr;
use crate::wrap::{eval_command_tokens, eval_node, CmdExecEnv, EvalOut, NodeEnv};
use crate::wrap_unknown::eval_word_exprs;

#[derive(Debug, Clone)]
pub(crate) struct PsAssignTarget {
    pub name: String,
    pub is_plus: bool,
    pub is_member: bool,
    pub cast_file_info: bool,
}

#[derive(Default)]
pub(crate) struct PsStmtVal {
    pub exact_vals: Vec<ResolvedVal>,
    pub flow_items: Vec<FlowItem>,
    pub transformed: bool,
    pub computed: bool,
}

/// PowerShell 구간 실행 진입점 (혼자 있는 문과 대입·해시 표 우변 문이 모두 이 경로를 공유한다).
pub(crate) fn eval_ps_segment<'p>(
    policy: &'p Policy,
    seg: &Segment,
    expr_env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    if let Some(kw) = seg
        .args
        .first()
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
    {
        if is_ps_where_object(kw)
            && seg.redirs.is_empty()
            && seg.heredocs.is_empty()
            && !seg.args[1..].iter().any(|a| {
                a.words.first().is_some_and(|w| {
                    let s = w.surface_cow();
                    s.contains("::") || (s.starts_with('-') && s.len() >= 3)
                })
            })
        {
            for a in &seg.args[1..] {
                for w in &a.words {
                    eval_word_exprs(policy, w, expr_env, false, state, out);
                }
            }
            return;
        }
    }
    let _ = eval_ps_stmt_args(
        policy,
        &seg.args,
        expr_env,
        PsStmtMode::new(expr_env.append_only, false),
        state,
        out,
    );
}

pub(crate) fn strip_powershell<'a, 'p>(
    env: &StripEnv<'_, 'p>,
    args: &'a [Arg],
    state: &mut ExpandState,
    append_only: &mut bool,
    out: &mut EvalOut<'p>,
) -> StripOutcome<'a> {
    let ps_env = NodeEnv {
        shell: Shell::PowerShell,
        depth: env.depth,
        append_only: *append_only,
        has_pipe_input: env.has_pipe_input,
        stdin_texts: env.stdin_texts,
        pipe_flow: env.pipe_flow,
    };
    let _ = eval_ps_stmt_args(
        env.policy,
        args,
        &ps_env,
        PsStmtMode::new(*append_only, false),
        state,
        out,
    );
    StripOutcome::Done
}

#[derive(Clone, Copy)]
struct PsStmtMode {
    append_only: bool,
    want_expr_flow: bool,
}

impl PsStmtMode {
    const fn new(append_only: bool, want_expr_flow: bool) -> Self {
        Self {
            append_only,
            want_expr_flow,
        }
    }
}

fn eval_ps_stmt_args<'p>(
    policy: &'p Policy,
    mut args: &[Arg],
    expr_env: &NodeEnv<'_>,
    mode: PsStmtMode,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> PsStmtVal {
    let mut append_only = mode.append_only;
    let want_expr_flow = mode.want_expr_flow;
    if expr_env.depth > policy.safety.limits.max_depth {
        out.push_finding(
            policy.safety.limits.over_limit,
            "too-deep",
            "중첩 깊이가 허용 한도를 넘었습니다.",
            &format!("depth={}", expr_env.depth),
        );
        return PsStmtVal::default();
    }

    if let Some((targets, rhs)) = peel_ps_assignments(args) {
        if try_apply_ps_static_lit(policy, &targets, rhs, state, append_only) {
            return PsStmtVal {
                computed: true,
                ..PsStmtVal::default()
            };
        }
        if !rhs.is_empty() {
            let rhs_val = eval_ps_stmt_args(
                policy,
                rhs,
                expr_env,
                PsStmtMode::new(append_only, true),
                state,
                out,
            );
            if !targets.is_empty() {
                if rhs_val.computed {
                    let has_dyn = rhs_val
                        .exact_vals
                        .iter()
                        .any(|v| !matches!(v, ResolvedVal::Static(_)));
                    assign_ps_targets_values_ext(
                        policy,
                        &targets,
                        &PsAssignedRhs {
                            exact_vals: &rhs_val.exact_vals,
                            rhs_flow: &rhs_val.flow_items,
                            has_dyn,
                            transformed: rhs_val.transformed,
                        },
                        state,
                        append_only,
                    );
                } else {
                    apply_ps_rhs_to_targets(policy, expr_env, &targets, rhs, state, append_only);
                }
            }
        }
        return PsStmtVal {
            computed: true,
            ..PsStmtVal::default()
        };
    }

    while args.first().is_some_and(is_ps_attr_only_arg) && args.len() > 1 {
        let next_is_kw = args[1]
            .words
            .first()
            .and_then(Word::unquoted_literal)
            .is_some_and(is_ps_stmt_keyword);
        if next_is_kw {
            args = &args[1..];
        } else {
            break;
        }
    }
    let Some(first) = args.first() else {
        return PsStmtVal::default();
    };

    if first.words.len() == 1 {
        if let Some(kw) = first.words[0].unquoted_literal() {
            if kw.eq_ignore_ascii_case("foreach") {
                if let Some(pnode) = args.get(1).and_then(paren_expr_of_arg) {
                    if let Some((var_name, list_node, is_static)) = parse_ps_foreach_header(pnode) {
                        let list_env = NodeEnv {
                            depth: expr_env.depth + 1,
                            append_only: false,
                            ..*expr_env
                        };
                        eval_node(policy, &list_node, &list_env, state, out);
                        bind_ps_foreach_var(
                            policy,
                            &var_name,
                            &list_node,
                            is_static,
                            state,
                            expr_env.depth,
                        );
                        let mut body_flow = Vec::new();
                        let body_env = NodeEnv {
                            depth: expr_env.depth + 1,
                            append_only: true,
                            ..*expr_env
                        };
                        eval_dynamic_groups(
                            policy,
                            &args[2..],
                            &body_env,
                            state,
                            want_expr_flow.then_some(&mut body_flow),
                            out,
                        );
                        return PsStmtVal {
                            exact_vals: vec![ResolvedVal::Dynamic],
                            flow_items: body_flow,
                            transformed: false,
                            computed: true,
                        };
                    }
                }
            }
            if kw.eq_ignore_ascii_case("switch") {
                return eval_ps_switch_stmt(policy, &args[1..], expr_env, state, out);
            }
            if is_ps_stmt_keyword(kw) {
                append_only = true;
                let mut rest = &args[1..];
                if kw.eq_ignore_ascii_case("function") || kw.eq_ignore_ascii_case("filter") {
                    rest = if !rest.is_empty() { &rest[1..] } else { &[] };
                }
                let is_if_like = kw.eq_ignore_ascii_case("if") || kw.eq_ignore_ascii_case("elseif");
                if ![
                    "return", "throw", "else", "do", "try", "finally", "begin", "process", "end",
                ]
                .iter()
                .any(|k| kw.eq_ignore_ascii_case(k))
                {
                    while rest
                        .first()
                        .is_some_and(|a| paren_expr_of_arg(a).is_some() || is_ps_attr_only_arg(a))
                    {
                        for w in &rest[0].words {
                            eval_word_exprs(policy, w, expr_env, false, state, out);
                        }
                        rest = &rest[1..];
                    }
                }
                if is_if_like {
                    return eval_ps_if_chain(policy, rest, expr_env, state, want_expr_flow, out);
                }
                if rest.is_empty() {
                    return PsStmtVal {
                        computed: true,
                        ..PsStmtVal::default()
                    };
                }
                if rest.len() == 1
                    && rest[0].words.len() == 1
                    && matches!(
                        rest[0].words[0].parts.first(),
                        Some(WordPart::Dynamic {
                            expr: Some(grp),
                            ..
                        }) if matches!(grp.as_ref(), Node::Group { .. })
                    )
                {
                    let mut b_flow = Vec::new();
                    let b_env = NodeEnv {
                        depth: expr_env.depth + 1,
                        append_only: true,
                        ..*expr_env
                    };
                    eval_dynamic_groups(
                        policy,
                        rest,
                        &b_env,
                        state,
                        want_expr_flow.then_some(&mut b_flow),
                        out,
                    );
                    return PsStmtVal {
                        exact_vals: vec![ResolvedVal::Dynamic],
                        flow_items: b_flow,
                        transformed: false,
                        computed: true,
                    };
                }
                return eval_ps_stmt_args(
                    policy,
                    rest,
                    expr_env,
                    PsStmtMode::new(append_only, want_expr_flow),
                    state,
                    out,
                );
            }
        }
    }

    if try_apply_ps_list_add(policy, args, expr_env, state, out) {
        return PsStmtVal {
            computed: true,
            ..PsStmtVal::default()
        };
    }

    for a in args {
        for w in &a.words {
            eval_word_exprs(policy, w, expr_env, false, state, out);
        }
    }
    check_ps_dotnet_and_scriptblock(policy, args, state, expr_env.depth, out);

    if is_ps_pure_value_expr(args) {
        if want_expr_flow {
            let flow = eval_ps_expr_names(policy, args, state, expr_env.depth);
            let rhs_node = Node::Simple(Segment {
                args: args.iter().cloned().collect(),
                redirs: Vec::new(),
                heredocs: Vec::new(),
            });
            let (exact_vals, tr, _) =
                compute_ps_node_exact_vals(policy, args, &rhs_node, expr_env, state);
            return PsStmtVal {
                exact_vals,
                flow_items: flow,
                transformed: tr,
                computed: true,
            };
        }
        return PsStmtVal::default();
    }

    let strip_env = StripEnv {
        policy,
        shell: Shell::PowerShell,
        depth: expr_env.depth,
        has_pipe_input: expr_env.has_pipe_input || !expr_env.stdin_texts.is_empty(),
        redirs: &[],
        stdin_texts: expr_env.stdin_texts,
        pipe_flow: expr_env.pipe_flow,
    };
    apply_ps_cmdlet_var_bindings(&strip_env, args, state, append_only);
    eval_command_tokens(
        &CmdExecEnv {
            policy,
            stdin_texts: expr_env.stdin_texts,
            shell: Shell::PowerShell,
            depth: expr_env.depth,
            has_pipe_input: expr_env.has_pipe_input || !expr_env.stdin_texts.is_empty(),
            from_xargs: false,
            cmd_direct_tail_ok: false,
        },
        args,
        state,
        out,
    );
    PsStmtVal::default()
}

pub(crate) fn eval_dynamic_groups<'p>(
    policy: &'p Policy,
    args: &[Arg],
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    mut flow_out: Option<&mut Vec<FlowItem>>,
    out: &mut EvalOut<'p>,
) {
    for a in args {
        for w in &a.words {
            for p in &w.parts {
                if let WordPart::Dynamic {
                    expr: Some(grp), ..
                } = p
                {
                    eval_ps_block_node(policy, grp, env, state, flow_out.as_deref_mut(), out);
                }
            }
        }
    }
}

fn eval_ps_block_node<'p>(
    policy: &'p Policy,
    node: &Node,
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    mut flow_out: Option<&mut Vec<FlowItem>>,
    out: &mut EvalOut<'p>,
) {
    match node {
        Node::Group { body, .. } => eval_ps_block_node(policy, body, env, state, flow_out, out),
        Node::Seq(items) => {
            for item in items {
                eval_ps_block_node(policy, item, env, state, flow_out.as_deref_mut(), out);
            }
        }
        Node::Simple(seg) if seg.redirs.is_empty() && seg.heredocs.is_empty() => {
            let want_flow = flow_out.is_some();
            let val = eval_ps_stmt_args(
                policy,
                &seg.args,
                env,
                PsStmtMode::new(true, want_flow),
                state,
                out,
            );
            if let Some(fout) = flow_out {
                if val.computed {
                    for fi in val.flow_items {
                        if !fout.contains(&fi) {
                            fout.push(fi);
                        }
                    }
                } else {
                    for fi in eval_node_names(policy, node, state, env.depth) {
                        if !fout.contains(&fi) {
                            fout.push(fi);
                        }
                    }
                }
            }
        }
        other => {
            eval_node(policy, other, env, state, out);
            if let Some(fout) = flow_out {
                for fi in eval_node_names(policy, other, state, env.depth) {
                    if !fout.contains(&fi) {
                        fout.push(fi);
                    }
                }
            }
        }
    }
}
