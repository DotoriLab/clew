//! 명세 3.5절 "이름이 흐르는 길"의 단일 이름 목록 함수 (`eval_node_names`).
//! 파이프, 치환, PowerShell 괄호, 대입 우변, 반복 목록, `read` 입력이 모두 이 함수를 부른다.

use clew_contracts::{Policy, ReaderKind, Shell};

use crate::destructive::is_destructive_program;
use crate::expand::{ExpandState, FlowItem, ResolvedVal};
use crate::keywords::{apply_segment_state_for_flow, is_posix_assignment_arg};
use crate::matcher::{
    is_powershell_only, is_ps_foreach_object, is_ps_item_emitter, is_ps_where_object,
    normalize_program_name_cow,
};
use crate::name_flow_args::{
    collect_unknown_or_emit_args, try_peel_wrapper_for_flow, EmitScanSpec,
};
pub(crate) use crate::name_flow_args::{
    eval_arg_flow, eval_redir_input_names, eval_word_flow, flow_item_probe, is_ps_outvariable_flag,
    parse_and_eval_names,
};
use crate::name_flow_filter::{
    apply_text_invert_filter, apply_xargs_emit_stage, strip_leading_keywords_for_flow,
};
use crate::name_flow_ps::{
    apply_ps_foreach_stage, apply_ps_where_stage, eval_ps_expr_names, is_ps_expression_head,
};
use crate::path_norm::{is_absolute_path, join_and_normalize};
use crate::secret_name::might_be_secret_token;
use crate::secret_read::find_reader;
use crate::secret_read_opt::resolve_effective_reader;
use crate::syntax::{LogicOp, Node, Segment, Word, WordPart};
use crate::walks::skip_ps_assign_args;
use crate::wrap_peel::{peel_one_prefix, PrefixPeel, PrefixPeelEnv};
use crate::wrap_wrapper::{find_prefix, resolve_program_token};

pub(crate) const MAX_FLOW_ITEMS: usize = 16;

/// 구문 나무 노드 하나가 내보내는 낱말 이름 목록을 구한다.
pub(crate) fn eval_node_names(
    policy: &Policy,
    node: &Node,
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    if depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    match node {
        Node::Empty => Vec::new(),
        Node::Simple(seg) => eval_segment_names(policy, seg, state, depth),
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            eval_node_names(policy, body, state, depth)
        }
        Node::Seq(items) => {
            let mut local = state.clone();
            let outer_cwd = state.name_cwd_fallback();
            let mut out = Vec::new();
            for item in items {
                for mut fi in eval_node_names(policy, item, &local, depth) {
                    relativize_flow_item(&mut fi, &local, outer_cwd);
                    push_flow_item_pol(&mut out, fi, policy, outer_cwd);
                }
                apply_node_state_for_flow(policy, item, &mut local, false, depth);
            }
            out
        }
        Node::AndOr { first, rest } => {
            let mut local = state.clone();
            let outer_cwd = state.name_cwd_fallback();
            let mut out = Vec::new();
            for mut fi in eval_node_names(policy, first, &local, depth) {
                relativize_flow_item(&mut fi, &local, outer_cwd);
                push_flow_item_pol(&mut out, fi, policy, outer_cwd);
            }
            apply_node_state_for_flow(policy, first, &mut local, false, depth);
            for (op, rhs) in rest {
                for mut fi in eval_node_names(policy, rhs, &local, depth) {
                    relativize_flow_item(&mut fi, &local, outer_cwd);
                    push_flow_item_pol(&mut out, fi, policy, outer_cwd);
                }
                apply_node_state_for_flow(policy, rhs, &mut local, *op == LogicOp::Or, depth);
            }
            out
        }
        Node::Pipeline(stages) => eval_pipeline_stage_names(policy, stages, state, depth),
    }
}

/// 파이프라인의 앞 구간부터 끝까지 차례로 변환된 이름 목록을 돌려준다.
pub(crate) fn eval_pipeline_stage_names(
    policy: &Policy,
    stages: &[Node],
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    let Some(first) = stages.first() else {
        return Vec::new();
    };
    let mut current = eval_node_names(policy, first, state, depth);
    for stage in &stages[1..] {
        apply_one_pipe_stage(policy, stage, &mut current, state, depth);
    }
    current
}

/// 파이프라인 뒤 구간 하나의 변환 규칙을 `current` 목록에 제자리 적용한다.
pub(crate) fn apply_one_pipe_stage(
    policy: &Policy,
    stage: &Node,
    current: &mut Vec<FlowItem>,
    state: &ExpandState,
    depth: usize,
) {
    let Some(seg) = unwrap_simple_segment(stage) else {
        return;
    };
    let Some(first_w) = seg.args.first().and_then(|a| a.words.first()) else {
        return;
    };
    let sc = first_w.surface_cow();
    let verb = normalize_program_name_cow(&sc);

    if state.shell == Shell::PowerShell && is_ps_where_object(&verb) {
        apply_ps_where_stage(policy, seg, current, state, depth);
        return;
    }
    if state.shell == Shell::PowerShell && is_ps_foreach_object(&verb) {
        apply_ps_foreach_stage(policy, seg, current, state, depth);
        return;
    }
    if apply_text_invert_filter(policy, &verb, &seg.args[1..], current, state, depth) {
        return;
    }
    if verb == "xargs" {
        apply_xargs_emit_stage(policy, &seg.args[1..], current, state, depth);
        return;
    }
    let added = eval_segment_names(policy, seg, state, depth);
    for it in added {
        push_flow_item_pol(current, it, policy, state.name_cwd_fallback());
    }
}

pub(crate) fn eval_segment_names(
    policy: &Policy,
    seg: &Segment,
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    if depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    let shell = state.shell;
    let mut args = skip_ps_assign_args(&seg.args, shell);
    args = strip_leading_keywords_for_flow(args, shell);
    if args.is_empty() {
        return Vec::new();
    }
    if shell == Shell::PowerShell && is_ps_expression_head(args) {
        return eval_ps_expr_names(policy, args, state, depth);
    }

    // 접두 명령 벗기기 (`sudo`, `env`, `command`, `&`, `call` 등)
    let mut prefix_steps = 0usize;
    let mut owned_state: Option<ExpandState> = None;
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
        if shell == Shell::PowerShell && fw.parts.len() == 1 {
            if let WordPart::Dynamic {
                expr: Some(ref grp),
                quoted: false,
            } = fw.parts[0]
            {
                if matches!(grp.as_ref(), Node::Group { .. }) {
                    return eval_node_names(policy, grp, cur_st, depth + 1);
                }
            }
        }
        let Some(raw) = resolve_program_token(fw, cur_st, policy) else {
            return collect_unknown_or_emit_args(
                &EmitScanSpec {
                    policy,
                    verb: "",
                    shell,
                    ps_emit: false,
                    file_info: false,
                    depth,
                },
                &args[1..],
                cur_st,
            );
        };
        let verb = normalize_program_name_cow(&raw);
        let Some(pref) = find_prefix(policy, &verb, shell) else {
            break;
        };
        prefix_steps += 1;
        if depth + prefix_steps > policy.safety.limits.max_depth {
            return Vec::new();
        }
        let mut dummy_out = crate::wrap::EvalOut::default();
        let mut_st = owned_state.get_or_insert_with(|| state.clone());
        let mut penv = PrefixPeelEnv {
            policy,
            stdin_texts: &[],
            shell,
            depth: depth + prefix_steps,
            skip_rest_reparse: true,
        };
        match peel_one_prefix(&mut penv, pref, &verb, &args[1..], mut_st, &mut dummy_out) {
            PrefixPeel::StopAllow => return Vec::new(),
            PrefixPeel::Remaining(rem) => args = rem,
        }
    }

    let sub_state = owned_state.as_ref().unwrap_or(state);
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return Vec::new();
    };
    if shell == Shell::PowerShell && is_ps_expression_head(args) {
        return eval_ps_expr_names(policy, args, sub_state, depth);
    }
    let Some(raw_prog) = resolve_program_token(first_w, sub_state, policy) else {
        return collect_unknown_or_emit_args(
            &EmitScanSpec {
                policy,
                verb: "",
                shell,
                ps_emit: false,
                file_info: false,
                depth,
            },
            &args[1..],
            sub_state,
        );
    };
    let verb = normalize_program_name_cow(&raw_prog);
    let rest = &args[1..];

    if matches!(
        verb.as_ref(),
        "cd" | "chdir"
            | "pushd"
            | "popd"
            | "set-location"
            | "sl"
            | "push-location"
            | "pop-location"
            | "true"
            | "false"
            | ":"
            | "tar"
            | "export"
            | "local"
            | "declare"
            | "typeset"
            | "readonly"
            | "set"
            | "set-variable"
            | "sv"
            | "new-variable"
            | "nv"
            | "for"
            | "select"
            | "case"
            | "fi"
            | "done"
            | "esac"
            | "}"
    ) {
        return Vec::new();
    }

    // 래퍼가 안쪽 명령을 감싸고 있으면 안쪽 명령의 이름 목록을 구한다.
    if let Some((inner_text, inner_sh)) =
        try_peel_wrapper_for_flow(policy, &verb, rest, shell, sub_state)
    {
        return parse_and_eval_names(policy, &inner_text, inner_sh, sub_state, depth + 1);
    }

    if let Some(reader_spec) = find_reader(policy, &verb, shell) {
        if reader_spec.sub.is_empty() {
            if reader_spec.kind == Some(ReaderKind::Emit) {
                let ps_emit = is_powershell_only(&reader_spec.shell);
                let file_info = is_ps_item_emitter(&verb, shell == Shell::PowerShell);
                return collect_unknown_or_emit_args(
                    &EmitScanSpec {
                        policy,
                        verb: &verb,
                        shell,
                        ps_emit,
                        file_info,
                        depth,
                    },
                    rest,
                    sub_state,
                );
            }
            return Vec::new();
        }
        if let Some((eff, rem_args)) =
            resolve_effective_reader(policy, reader_spec, &verb, rest, None)
        {
            if eff.kind == Some(ReaderKind::Emit) {
                return collect_unknown_or_emit_args(
                    &EmitScanSpec {
                        policy,
                        verb: &verb,
                        shell,
                        ps_emit: false,
                        file_info: false,
                        depth,
                    },
                    rem_args,
                    sub_state,
                );
            }
            return Vec::new();
        }
        if verb == "git" {
            if let Some(ls_idx) = rest.iter().position(|a| {
                a.words
                    .first()
                    .is_some_and(|w| Word::surface_cow(w) == "ls-files")
            }) {
                return collect_unknown_or_emit_args(
                    &EmitScanSpec {
                        policy,
                        verb: "git",
                        shell,
                        ps_emit: false,
                        file_info: false,
                        depth,
                    },
                    &rest[ls_idx + 1..],
                    sub_state,
                );
            }
        }
        if is_destructive_program(policy, &verb, shell) {
            return Vec::new();
        }
    } else if is_destructive_program(policy, &verb, shell) {
        return Vec::new();
    }

    // 정책이 모르는 프로그램
    collect_unknown_or_emit_args(
        &EmitScanSpec {
            policy,
            verb: &verb,
            shell,
            ps_emit: false,
            file_info: false,
            depth,
        },
        rest,
        sub_state,
    )
}

pub(crate) fn push_flow_item(out: &mut Vec<FlowItem>, item: FlowItem) {
    if out.len() < MAX_FLOW_ITEMS && !out.contains(&item) {
        out.push(item);
    }
}

pub(crate) fn push_flow_item_pol(
    out: &mut Vec<FlowItem>,
    item: FlowItem,
    policy: &Policy,
    fb_cwd: Option<&str>,
) {
    if out.contains(&item) {
        return;
    }
    if out.len() < MAX_FLOW_ITEMS {
        out.push(item);
        return;
    }
    if let Some(probe) = flow_item_probe(&item) {
        if might_be_secret_token(policy, &probe, fb_cwd) {
            if let Some(pos) = out.iter().position(|cur| {
                flow_item_probe(cur).is_none_or(|cp| !might_be_secret_token(policy, &cp, fb_cwd))
            }) {
                out[pos] = item;
            }
        }
    }
}

fn relativize_flow_item(item: &mut FlowItem, local: &ExpandState, outer_cwd: Option<&str>) {
    let Some(cur_cwd) = local.name_cwd_fallback() else {
        return;
    };
    if Some(cur_cwd) == outer_cwd {
        return;
    }
    if let ResolvedVal::Static(ref s) = item.val {
        if !s.is_empty() && !is_absolute_path(s) && !s.starts_with('~') {
            item.val =
                ResolvedVal::Static(join_and_normalize(cur_cwd, s, local.workspace_has_drive));
        }
    }
}

fn apply_node_state_for_flow(
    policy: &Policy,
    node: &Node,
    state: &mut ExpandState,
    append_only: bool,
    depth: usize,
) {
    if let Node::Simple(seg) = node {
        apply_segment_state_for_flow(policy, seg, state, append_only, depth);
    }
}

pub(crate) fn unwrap_simple_segment(node: &Node) -> Option<&Segment> {
    match node {
        Node::Simple(seg) => Some(seg),
        Node::Group { body, .. } | Node::Subshell(body) => unwrap_simple_segment(body),
        _ => None,
    }
}
