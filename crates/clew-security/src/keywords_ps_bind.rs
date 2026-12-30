//! PowerShell `foreach` · `switch` · `$x.Add` · `Set-Variable` · `-OutVariable` · `Tee-Object` 바인딩 보조.

use clew_contracts::{ArgRole, Policy};

use crate::dotnet::{
    check_ps_dotnet_and_scriptblock, paren_expr_of_arg, split_ps_call_args,
    split_trailing_dot_method,
};
use crate::expand::{ExpandState, FlowItem, ResolvedVal};
use crate::keywords::StripEnv;
use crate::keywords_ps::{eval_dynamic_groups, PsStmtVal};
use crate::matcher::normalize_program_name_cow;
use crate::pipe_emit::{eval_arg_flow, eval_node_names, is_ps_outvariable_flag};
use crate::secret_read::{check_word_with_role, RoleCheckOpts};
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::wrap::{eval_node, EvalOut, NodeEnv};
use crate::wrap_unknown::eval_word_exprs;

pub(crate) fn parse_ps_foreach_header(paren_node: &Node) -> Option<(String, Node, bool)> {
    match paren_node {
        Node::Simple(seg) => {
            let var_name = extract_foreach_var_and_in(&seg.args)?;
            let tail = &seg.args[2..];
            let is_static = tail.len() == 1
                && tail[0].words.iter().all(|w| {
                    w.has_quotes()
                        || matches!(&w.parts[..], [WordPart::Var { .. }])
                        || w.unquoted_literal()
                            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                });
            let list_node = Node::Simple(Segment {
                args: tail.iter().cloned().collect(),
                redirs: Vec::new(),
                heredocs: Vec::new(),
            });
            Some((var_name, list_node, is_static))
        }
        Node::Pipeline(stages) => {
            let Node::Simple(seg0) = stages.first()? else {
                return None;
            };
            let var_name = extract_foreach_var_and_in(&seg0.args)?;
            let mut new_stages = Vec::with_capacity(stages.len());
            new_stages.push(Node::Simple(Segment {
                args: seg0.args[2..].iter().cloned().collect(),
                redirs: seg0.redirs.clone(),
                heredocs: seg0.heredocs.clone(),
            }));
            new_stages.extend(stages[1..].iter().cloned());
            Some((var_name, Node::Pipeline(new_stages), false))
        }
        _ => None,
    }
}

fn extract_foreach_var_and_in(args: &[Arg]) -> Option<String> {
    let WordPart::Var { name, .. } = args.first()?.words.first()?.parts.first()? else {
        return None;
    };
    let is_in = args
        .get(1)?
        .words
        .first()?
        .unquoted_literal()
        .is_some_and(|s| s.eq_ignore_ascii_case("in"));
    is_in.then(|| name.to_string())
}

pub(crate) fn bind_ps_foreach_var(
    policy: &Policy,
    var_name: &str,
    list_node: &Node,
    is_static_list: bool,
    state: &mut ExpandState,
    depth: usize,
) {
    let flow = eval_node_names(policy, list_node, state, depth + 1);
    let max_val = policy.safety.limits.max_value_bytes;
    let exact_vals: Vec<ResolvedVal> = if is_static_list {
        if let Node::Simple(seg) = list_node {
            seg.args
                .iter()
                .flat_map(|a| a.words.iter())
                .flat_map(|w| state.expand_word(w, max_val, false))
                .map(|ew| ew.into_resolved_val(max_val))
                .collect()
        } else {
            vec![ResolvedVal::Dynamic]
        }
    } else {
        vec![ResolvedVal::Dynamic]
    };
    let has_dyn = exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)));
    state.set_var_with_flow(
        var_name,
        true,
        exact_vals,
        flow,
        (has_dyn, false),
        Some(policy),
    );
}

pub(crate) fn eval_ps_switch_stmt<'p>(
    policy: &'p Policy,
    rest: &[Arg],
    expr_env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> PsStmtVal {
    let mut k = 0usize;
    let mut file_mode = false;
    while k < rest.len() {
        let Some(lit) = rest[k].words.first().and_then(Word::unquoted_literal) else {
            break;
        };
        if !lit.starts_with('-') || lit.len() < 2 {
            break;
        }
        let opt = lit[1..].to_ascii_lowercase();
        if "file".starts_with(&opt) {
            file_mode = true;
            k += 1;
            break;
        }
        if ["regex", "wildcard", "exact", "casesensitive", "parallel"]
            .iter()
            .any(|f| f.starts_with(&opt))
        {
            k += 1;
            continue;
        }
        break;
    }

    let mut sw_flow = Vec::new();
    if let Some(cond_arg) = rest.get(k) {
        for w in &cond_arg.words {
            eval_word_exprs(policy, w, expr_env, false, state, out);
            if file_mode {
                check_word_with_role(
                    policy,
                    w,
                    RoleCheckOpts::plain(ArgRole::Read, Some("switch")),
                    state,
                    out,
                );
            }
        }
        if !file_mode {
            sw_flow = eval_arg_flow(policy, cond_arg, state, expr_env.depth);
        }
        k += 1;
    }

    state.bind_pipe_underscore(&sw_flow, policy);
    let mut body_flow = Vec::new();
    let branch_env = NodeEnv {
        depth: expr_env.depth + 1,
        append_only: true,
        ..*expr_env
    };
    for arg in &rest[k..] {
        for w in &arg.words {
            for p in &w.parts {
                if let WordPart::Dynamic {
                    expr: Some(grp), ..
                } = p
                {
                    eval_switch_clauses(policy, grp, &branch_env, state, &mut body_flow, out);
                }
            }
        }
    }
    PsStmtVal {
        exact_vals: vec![ResolvedVal::Dynamic],
        flow_items: body_flow,
        transformed: false,
        computed: true,
    }
}

fn eval_switch_clauses<'p>(
    policy: &'p Policy,
    node: &Node,
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    flow_out: &mut Vec<FlowItem>,
    out: &mut EvalOut<'p>,
) {
    match node {
        Node::Group { body, .. } => eval_switch_clauses(policy, body, env, state, flow_out, out),
        Node::Seq(items) => {
            for it in items {
                eval_switch_clauses(policy, it, env, state, flow_out, out);
            }
        }
        Node::Simple(seg) => {
            for a in &seg.args {
                for w in &a.words {
                    for p in &w.parts {
                        if let WordPart::Dynamic {
                            expr: Some(clause_grp),
                            ..
                        } = p
                        {
                            eval_node(policy, clause_grp, env, state, out);
                            for fi in eval_node_names(policy, clause_grp, state, env.depth) {
                                if !flow_out.contains(&fi) {
                                    flow_out.push(fi);
                                }
                            }
                        }
                    }
                }
            }
        }
        other => eval_node(policy, other, env, state, out),
    }
}

/// `$x.Add(...)` · `$x.AddRange(...)` (앞에 `[void]`가 붙은 꼴 포함) 호출이면 `$x`의 이름 목록에 더한다.
pub(crate) fn try_apply_ps_list_add<'p>(
    policy: &'p Policy,
    mut args: &[Arg],
    expr_env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> bool {
    while args.first().is_some_and(is_ps_attr_only_arg) {
        args = &args[1..];
    }
    if args.len() != 2 || args[0].words.len() != 1 {
        return false;
    }
    let Some((recv_w, method)) = split_trailing_dot_method(&args[0].words[0]) else {
        return false;
    };
    let (eff_recv, _) =
        crate::expand_mod::effective_word_parts(&recv_w, clew_contracts::Shell::PowerShell);
    if !matches!(method.as_str(), "add" | "addrange") || eff_recv.len() != 1 {
        return false;
    }
    let WordPart::Var {
        ref name,
        quoted: false,
        ..
    } = eff_recv[0]
    else {
        return false;
    };
    let Some(pnode) = paren_expr_of_arg(&args[1]) else {
        return false;
    };
    for w in &args[1].words {
        eval_word_exprs(policy, w, expr_env, false, state, out);
    }
    check_ps_dotnet_and_scriptblock(policy, args, state, expr_env.depth, out);
    let mut added = Vec::new();
    for ca in split_ps_call_args(pnode) {
        for fi in eval_node_names(policy, &ca, state, expr_env.depth + 1) {
            if !added.contains(&fi) {
                added.push(fi);
            }
        }
    }
    state.set_var_with_flow(
        name,
        true,
        vec![ResolvedVal::Dynamic],
        added,
        (true, true),
        Some(policy),
    );
    true
}

pub(crate) fn apply_ps_cmdlet_var_bindings(
    env: &StripEnv<'_, '_>,
    args: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
) {
    let policy = env.policy;
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return;
    };
    let sc = first_w.surface_cow();
    let verb = normalize_program_name_cow(&sc);

    if matches!(verb.as_ref(), "set-variable" | "sv" | "new-variable" | "nv") {
        let (mut v_name, mut val_arg, mut pos_idx, mut k) = (None, None, 0usize, 1usize);
        while k < args.len() {
            let s = args[k]
                .words
                .first()
                .map(Word::surface_cow)
                .unwrap_or_default();
            if let Some(opt) = s.strip_prefix('-').filter(|o| !o.is_empty()) {
                let (head, col) = match opt.split_once(':') {
                    Some((h, c)) => (h.to_ascii_lowercase(), Some(c)),
                    None => (opt.to_ascii_lowercase(), None),
                };
                if "name".starts_with(&head) {
                    if let Some(c) = col {
                        v_name = Some(c.trim_matches(['\'', '"', '$']).to_string());
                    } else if let Some(na) = args.get(k + 1).and_then(|a| a.words.first()) {
                        v_name = Some(na.surface_text().trim_matches(['\'', '"', '$']).to_string());
                        k += 1;
                    }
                } else if head.starts_with('v') && "value".starts_with(&head) && col.is_none() {
                    val_arg = args.get(k + 1);
                    k += 1;
                }
                k += 1;
                continue;
            }
            if pos_idx == 0 && v_name.is_none() {
                v_name = args[k]
                    .words
                    .first()
                    .map(|w| w.surface_text().trim_matches(['\'', '"', '$']).to_string());
            } else if pos_idx == 1 && val_arg.is_none() {
                val_arg = Some(&args[k]);
            }
            pos_idx += 1;
            k += 1;
        }
        if let (Some(vn), Some(va)) = (v_name.filter(|s| !s.is_empty()), val_arg) {
            let flow = eval_arg_flow(policy, va, state, env.depth);
            state.set_var_with_flow(
                &vn,
                true,
                vec![ResolvedVal::Dynamic],
                flow,
                (true, append_only),
                Some(policy),
            );
        }
        return;
    }

    if matches!(verb.as_ref(), "tee-object" | "tee") {
        for (k, a) in args[1..].iter().enumerate() {
            let s = a.words.first().map(Word::surface_cow).unwrap_or_default();
            if let Some(opt) = s.strip_prefix('-') {
                let (head, col) = match opt.split_once(':') {
                    Some((h, c)) => (h.to_ascii_lowercase(), Some(c)),
                    None => (opt.to_ascii_lowercase(), None),
                };
                if head.len() >= 2 && "variable".starts_with(&head) {
                    let vn_opt = col.map(str::to_string).or_else(|| {
                        args.get(k + 2)
                            .and_then(|na| na.words.first())
                            .map(Word::surface_text)
                    });
                    if let Some(clean) = vn_opt
                        .as_deref()
                        .map(|r| r.trim_matches(['\'', '"', '$']))
                        .filter(|c| !c.is_empty())
                    {
                        state.set_var_with_flow(
                            clean,
                            true,
                            vec![ResolvedVal::Dynamic],
                            env.pipe_flow.to_vec(),
                            (true, append_only),
                            Some(policy),
                        );
                    }
                    break;
                }
            }
        }
    }

    for (k, a) in args[1..].iter().enumerate() {
        let s = a.words.first().map(Word::surface_cow).unwrap_or_default();
        if is_ps_outvariable_flag(&s) {
            let vn_opt = s.split_once(':').map(|(_, c)| c.to_string()).or_else(|| {
                args.get(k + 2)
                    .and_then(|na| na.words.first())
                    .map(Word::surface_text)
            });
            if let Some(raw_vn) = vn_opt {
                let trimmed = raw_vn.trim_matches(['\'', '"', '$']);
                let (is_add, clean) = match trimmed.strip_prefix('+') {
                    Some(r) => (true, r),
                    None => (false, trimmed),
                };
                if !clean.is_empty() {
                    let seg_node = Node::Simple(Segment {
                        args: args.iter().cloned().collect(),
                        redirs: Vec::new(),
                        heredocs: Vec::new(),
                    });
                    let mut flow = eval_node_names(policy, &seg_node, state, env.depth);
                    for pf in env.pipe_flow {
                        if !flow.contains(pf) {
                            flow.push(pf.clone());
                        }
                    }
                    state.set_var_with_flow(
                        clean,
                        true,
                        vec![ResolvedVal::Dynamic],
                        flow,
                        (true, append_only || is_add),
                        Some(policy),
                    );
                }
            }
            break;
        }
    }
}

pub(crate) fn is_ps_attr_only_arg(arg: &Arg) -> bool {
    arg.words.len() == 1
        && arg.words[0]
            .unquoted_literal()
            .is_some_and(|s| s.starts_with('[') && s.ends_with(']') && !s.contains("::"))
}

pub(crate) fn is_ps_stmt_keyword(kw: &str) -> bool {
    [
        "if", "elseif", "else", "while", "do", "until", "for", "try", "catch", "finally", "trap",
        "return", "throw", "param", "begin", "process", "end", "function", "filter",
    ]
    .iter()
    .any(|k| kw.eq_ignore_ascii_case(k))
}

pub(crate) fn eval_ps_if_chain<'p>(
    policy: &'p Policy,
    rest: &[Arg],
    expr_env: &NodeEnv<'_>,
    state: &mut ExpandState,
    want_flow: bool,
    out: &mut EvalOut<'p>,
) -> PsStmtVal {
    let mut branch_flow = Vec::new();
    let b_env = NodeEnv {
        depth: expr_env.depth + 1,
        append_only: true,
        ..*expr_env
    };
    let mut k = 0usize;
    while k < rest.len() {
        if let Some(sub_kw) = rest[k].words.first().and_then(Word::unquoted_literal) {
            if sub_kw.eq_ignore_ascii_case("elseif") {
                k += 1;
                if let Some(ca) = rest.get(k).filter(|a| paren_expr_of_arg(a).is_some()) {
                    for w in &ca.words {
                        eval_word_exprs(policy, w, expr_env, false, state, out);
                    }
                    k += 1;
                }
                continue;
            }
            if sub_kw.eq_ignore_ascii_case("else") {
                k += 1;
                continue;
            }
        }
        eval_dynamic_groups(
            policy,
            &rest[k..=k],
            &b_env,
            state,
            want_flow.then_some(&mut branch_flow),
            out,
        );
        k += 1;
    }
    PsStmtVal {
        exact_vals: vec![ResolvedVal::Dynamic],
        flow_items: branch_flow,
        transformed: false,
        computed: true,
    }
}
