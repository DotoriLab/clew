//! PowerShell 연쇄·형식·속성 대입(`$f =`, `[array]$p =`, `$p +=`, `[형식]::속성 =`) 파싱 및 값 바인딩.

use clew_contracts::Policy;

use crate::expand::{ExpandState, FlowItem, ResolvedVal, MAX_VAR_VALUES};
use crate::expand_mod::{
    is_ps_leading_type_cast, is_ps_trailing_member_or_index, normalize_var_name,
};
use crate::keywords::concat_resolved_lists;
use crate::keywords_ps::PsAssignTarget;
use crate::keywords_ps_bind::is_ps_attr_only_arg;
use crate::name_flow_ps::probe_to_resolved_val;
use crate::pipe_emit::eval_node_names;
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::text_flow::eval_node_texts;
use crate::wrap::NodeEnv;

/// PowerShell 파이프 첫 구간이나 문장 앞머리에 붙은 대입(`$f = ...`, `$null = ...`)을 떼어낸다.
pub(crate) fn peel_ps_assignments(mut args: &[Arg]) -> Option<(Vec<PsAssignTarget>, &[Arg])> {
    let mut all_targets = Vec::new();
    let mut matched_any = false;
    let mut pending_type_fi: Option<bool> = None;

    loop {
        if args.first().is_some_and(is_ps_attr_only_arg) {
            let fi = args[0].words[0]
                .unquoted_literal()
                .is_some_and(|s| s.to_ascii_lowercase().contains("fileinfo"));
            if args.len() >= 3
                && args[2]
                    .words
                    .first()
                    .and_then(Word::unquoted_literal)
                    .is_some_and(|op| matches!(op, "=" | "+="))
            {
                pending_type_fi = Some(fi);
                args = &args[1..];
                continue;
            }
        }
        let Some(lhs_arg) = args.first() else {
            break;
        };
        let Some(op_str) = args
            .get(1)
            .filter(|a| a.words.len() == 1)
            .and_then(|a| a.words[0].unquoted_literal())
            .filter(|op| matches!(*op, "=" | "+="))
        else {
            break;
        };
        let Some(mut step_targets) = parse_ps_lhs_arg(lhs_arg, op_str == "+=") else {
            break;
        };
        if let Some(fi) = pending_type_fi.take() {
            for t in &mut step_targets {
                t.cast_file_info |= fi;
            }
        }
        all_targets.extend(step_targets);
        matched_any = true;
        args = &args[2..];
    }

    matched_any.then_some((all_targets, args))
}

fn parse_ps_lhs_arg(arg: &Arg, is_plus: bool) -> Option<Vec<PsAssignTarget>> {
    if arg.words.is_empty() {
        return None;
    }
    if arg.words.len() == 1
        && arg.words[0]
            .unquoted_literal()
            .is_some_and(|lit| lit.starts_with('[') && lit.contains("::"))
    {
        return Some(Vec::new());
    }
    let mut targets = Vec::with_capacity(arg.words.len());
    for w in &arg.words {
        let mut idx = 0usize;
        let mut cast_fi = false;
        if let Some(fi) = w.parts.get(idx).and_then(is_ps_leading_type_cast) {
            cast_fi = fi;
            idx += 1;
        }
        let Some(WordPart::Var {
            name,
            quoted: false,
            ..
        }) = w.parts.get(idx)
        else {
            return None;
        };
        idx += 1;
        let mut is_member = false;
        while idx < w.parts.len() {
            if is_ps_trailing_member_or_index(&w.parts[idx]) {
                is_member = true;
                idx += 1;
            } else {
                return None;
            }
        }
        let norm = normalize_var_name(name, true);
        if !norm.eq_ignore_ascii_case("null") {
            targets.push(PsAssignTarget {
                name: norm.to_string(),
                is_plus,
                is_member,
                cast_file_info: cast_fi,
            });
        }
    }
    Some(targets)
}

pub(crate) fn try_apply_ps_static_lit(
    policy: &Policy,
    targets: &[PsAssignTarget],
    rhs: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
) -> bool {
    if rhs.len() != 1 || rhs[0].words.len() != 1 || !rhs[0].words[0].has_quotes() {
        return false;
    }
    let Some(lit) = rhs[0].words[0].static_text() else {
        return false;
    };
    if targets.is_empty() {
        return true;
    }
    let max_val = policy.safety.limits.max_value_bytes;
    if targets.len() == 1
        && targets[0].is_plus
        && !targets[0].cast_file_info
        && lit.len() <= max_val
    {
        let low = normalize_var_name(&targets[0].name, true).to_ascii_lowercase();
        if state.ci_vars.get(&low).is_some_and(|s| {
            s.concat_steps >= 8
                && s.flow_items
                    .iter()
                    .any(|f| matches!(&f.val, ResolvedVal::Static(v) if v == &lit))
        }) {
            return true;
        }
    }
    let (rv, flow, has_dyn) = if lit.len() <= max_val {
        let r = ResolvedVal::Static(lit.clone());
        let f = if lit.is_empty() {
            Vec::new()
        } else {
            vec![FlowItem {
                val: r.clone(),
                ps_emit: true,
                file_info: false,
            }]
        };
        (r, f, false)
    } else {
        (ResolvedVal::Dynamic, Vec::new(), true)
    };
    assign_ps_targets_values(policy, targets, &[rv], &flow, has_dyn, state, append_only);
    true
}

pub(crate) fn compute_ps_node_exact_vals(
    policy: &Policy,
    rhs: &[Arg],
    rhs_node: &Node,
    expr_env: &NodeEnv<'_>,
    state: &ExpandState,
) -> (Vec<ResolvedVal>, bool, Vec<crate::text_flow::ScriptText>) {
    let max_val = policy.safety.limits.max_value_bytes;
    let is_single_val = rhs.len() == 1
        && rhs[0].words.iter().all(|w| {
            w.has_quotes()
                || matches!(&w.parts[..], [WordPart::Var { .. }])
                || w.unquoted_literal()
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        });
    let mut exact_vals: Vec<ResolvedVal> = if is_single_val {
        rhs[0]
            .words
            .iter()
            .flat_map(|w| state.expand_word(w, max_val, false))
            .map(|ew| ew.into_resolved_val(max_val))
            .collect()
    } else {
        vec![ResolvedVal::Dynamic]
    };
    let mut any_tr = false;
    let mut texts_out = Vec::new();
    if exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)))
    {
        texts_out = eval_node_texts(
            policy,
            rhs_node,
            expr_env.stdin_texts,
            state,
            expr_env.depth,
        );
        let prim_rvs: Vec<ResolvedVal> = texts_out
            .iter()
            .filter(|st| !st.secret_only)
            .map(|st| {
                any_tr |= st.transformed;
                if st.text.len() <= max_val {
                    probe_to_resolved_val(&st.text)
                } else {
                    ResolvedVal::Dynamic
                }
            })
            .collect();
        if prim_rvs
            .iter()
            .any(|rv| !matches!(rv, ResolvedVal::Dynamic))
        {
            exact_vals = prim_rvs;
        }
    }
    (exact_vals, any_tr, texts_out)
}

fn is_pure_overflowed_ps_var_plus(
    targets: &[PsAssignTarget],
    rhs: &[Arg],
    state: &ExpandState,
) -> bool {
    if targets.len() != 1 || targets[0].is_plus || rhs.len() < 3 {
        return false;
    }
    rhs.iter().enumerate().all(|(idx, a)| {
        if a.words.len() != 1 {
            return false;
        }
        if idx % 2 == 1 {
            return a.words[0].unquoted_literal() == Some("+");
        }
        match &a.words[0].parts[..] {
            [WordPart::Var { name, .. }] => state.lookup_var(name, true).is_some_and(|s| {
                s.values.as_slice() == [ResolvedVal::Dynamic] && s.flow_items.is_empty()
            }),
            _ => false,
        }
    })
}

pub(crate) fn apply_ps_rhs_to_targets(
    policy: &Policy,
    expr_env: &NodeEnv<'_>,
    targets: &[PsAssignTarget],
    rhs: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
) {
    if !append_only && is_pure_overflowed_ps_var_plus(targets, rhs, state) {
        return;
    }
    let rhs_node = Node::Simple(Segment {
        args: rhs.iter().cloned().collect(),
        redirs: Vec::new(),
        heredocs: Vec::new(),
    });
    let mut rhs_flow = eval_node_names(policy, &rhs_node, state, expr_env.depth);
    let (exact_vals, any_tr, texts) =
        compute_ps_node_exact_vals(policy, rhs, &rhs_node, expr_env, state);
    let max_val = policy.safety.limits.max_value_bytes;
    for st in texts
        .iter()
        .filter(|st| st.secret_only && st.text.len() <= max_val)
    {
        let rv = probe_to_resolved_val(&st.text);
        if !matches!(rv, ResolvedVal::Dynamic) && rhs_flow.len() < MAX_VAR_VALUES {
            let fi = FlowItem {
                val: rv,
                ps_emit: true,
                file_info: false,
            };
            if !rhs_flow.contains(&fi) {
                rhs_flow.push(fi);
            }
        }
    }
    let has_dyn = exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)));
    assign_ps_targets_values_ext(
        policy,
        targets,
        &PsAssignedRhs {
            exact_vals: &exact_vals,
            rhs_flow: &rhs_flow,
            has_dyn,
            transformed: any_tr,
        },
        state,
        append_only,
    );
}

pub(crate) struct PsAssignedRhs<'a> {
    pub exact_vals: &'a [ResolvedVal],
    pub rhs_flow: &'a [FlowItem],
    pub has_dyn: bool,
    pub transformed: bool,
}

pub(crate) fn assign_ps_targets_values(
    policy: &Policy,
    targets: &[PsAssignTarget],
    exact_vals: &[ResolvedVal],
    rhs_flow: &[FlowItem],
    has_dyn: bool,
    state: &mut ExpandState,
    append_only: bool,
) {
    assign_ps_targets_values_ext(
        policy,
        targets,
        &PsAssignedRhs {
            exact_vals,
            rhs_flow,
            has_dyn,
            transformed: false,
        },
        state,
        append_only,
    );
}

pub(crate) fn assign_ps_targets_values_ext(
    policy: &Policy,
    targets: &[PsAssignTarget],
    rhs: &PsAssignedRhs<'_>,
    state: &mut ExpandState,
    append_only: bool,
) {
    let PsAssignedRhs {
        exact_vals,
        rhs_flow,
        has_dyn,
        transformed,
    } = *rhs;
    let max_val = policy.safety.limits.max_value_bytes;
    for t in targets {
        let mut flow_for_t = rhs_flow.to_vec();
        if t.cast_file_info {
            for fi in &mut flow_for_t {
                fi.file_info = true;
                fi.ps_emit = true;
            }
        }
        if t.is_plus {
            apply_ps_plus_eq(
                policy,
                &t.name,
                exact_vals,
                &flow_for_t,
                has_dyn,
                state,
                max_val,
            );
        } else {
            state.set_var_with_flow(
                &t.name,
                true,
                exact_vals.to_vec(),
                flow_for_t,
                (has_dyn, append_only || t.is_member),
                Some(policy),
            );
            if transformed {
                let low = normalize_var_name(&t.name, true).to_ascii_lowercase();
                if let Some(slot) = state.get_ci_var_mut(&low) {
                    slot.values_transformed = true;
                }
            }
        }
    }
}

fn apply_ps_plus_eq(
    policy: &Policy,
    name: &str,
    rhs_exact: &[ResolvedVal],
    rhs_flow: &[FlowItem],
    has_dyn: bool,
    state: &mut ExpandState,
    max_val: usize,
) {
    let prev = state.lookup_var(name, true);
    let prev_steps = prev.as_ref().map_or(0, |s| s.concat_steps);
    let mut combined_flow = rhs_flow.to_vec();
    if prev_steps < 8 {
        if let Some(ref slot) = prev {
            if !slot.flow_items.is_empty() && !rhs_flow.is_empty() {
                let lhs_v: Vec<ResolvedVal> =
                    slot.flow_items.iter().map(|f| f.val.clone()).collect();
                let rhs_v: Vec<ResolvedVal> = rhs_flow.iter().map(|f| f.val.clone()).collect();
                for val in concat_resolved_lists(&lhs_v, &rhs_v, max_val) {
                    if !matches!(val, ResolvedVal::Dynamic) && combined_flow.len() < MAX_VAR_VALUES
                    {
                        let fi = FlowItem {
                            val,
                            ps_emit: true,
                            file_info: false,
                        };
                        if !combined_flow.contains(&fi) {
                            combined_flow.push(fi);
                        }
                    }
                }
            }
        }
    }
    state.set_var_with_flow(
        name,
        true,
        rhs_exact.to_vec(),
        combined_flow,
        (has_dyn, true),
        Some(policy),
    );
    let low = normalize_var_name(name, true).to_ascii_lowercase();
    if let Some(slot) = state.get_ci_var_mut(&low) {
        slot.concat_steps = prev_steps.saturating_add(1);
    }
}
