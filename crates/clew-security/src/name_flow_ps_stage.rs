//! PowerShell `Where-Object` · `ForEach-Object` 파이프 구간의 이름 목록 거르기 · 변환 보조.

use clew_contracts::{Policy, Shell};

use crate::cmd_line::extract_cmd_payload_lines;
use crate::dotnet::split_trailing_dot_method;
use crate::expand::{
    append_lit_piece, push_dyn_piece, ExpandState, ExpandedPiece, FlowItem, ResolvedVal,
    DYN_PLACEHOLDER,
};
use crate::lex_cmd::lex_cmd;
use crate::lex_posix::lex_posix;
use crate::lex_powershell::lex_powershell;
use crate::pipe_emit::{
    eval_node_names, eval_word_flow, flow_item_probe, push_flow_item, unwrap_simple_segment,
};
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::text_flow::{
    combine_script_texts, expand_arg_for_text_target, expand_args_for_text_target,
};
use crate::wrap_peel::{
    extract_payload_opt_texts, scan_payload_operand_args, OptScanFlags, PayloadOperandScan,
    TextExpandCtx,
};
use crate::wrap_wrapper::find_wrappers;

pub(crate) const PS_NEG_COMPARE_OPS: &[&str] = &[
    "-ne",
    "-ine",
    "-cne",
    "-notlike",
    "-inotlike",
    "-cnotlike",
    "-notmatch",
    "-inotmatch",
    "-cnotmatch",
    "-notin",
    "-notcontains",
];

pub(crate) const PS_POS_COMPARE_OPS: &[&str] = &[
    "-eq",
    "-ieq",
    "-ceq",
    "-like",
    "-ilike",
    "-clike",
    "-match",
    "-imatch",
    "-cmatch",
    "-in",
    "-contains",
];

/// PowerShell `Where-Object` · `where` · `?` 구간으로 파이프 이름 목록을 거른다.
pub(crate) fn apply_ps_where_stage(
    policy: &Policy,
    seg: &Segment,
    current: &mut Vec<FlowItem>,
    state: &ExpandState,
    depth: usize,
) {
    let inherit_fi = current.iter().any(|it| it.file_info);
    let mut flat: Vec<(&Word, bool)> = Vec::new();
    collect_where_tokens(&seg.args[1..], false, &mut flat);

    let mut i = 0usize;
    while i < flat.len() {
        let (w, neg_ctx) = flat[i];
        if let Some(lit) = w.unquoted_literal() {
            let low = lit.to_ascii_lowercase();
            let is_neg = PS_NEG_COMPARE_OPS.contains(&low.as_str());
            let is_pos = PS_POS_COMPARE_OPS.contains(&low.as_str());
            if (is_neg || is_pos) && i + 1 < flat.len() {
                let rhs_w = flat[i + 1].0;
                let rhs_items = eval_word_flow(policy, rhs_w, state, depth + 1);
                if is_neg ^ neg_ctx {
                    for ri in &rhs_items {
                        if let Some(p) = flow_item_probe(ri) {
                            let needle = strip_filter_metachars(&p).to_ascii_lowercase();
                            if !needle.is_empty() {
                                current.retain(|ci| {
                                    flow_item_probe(ci)
                                        .is_none_or(|cp| !cp.to_ascii_lowercase().contains(&needle))
                                });
                            }
                        }
                    }
                } else {
                    for mut ri in rhs_items {
                        ri.ps_emit = true;
                        ri.file_info |= inherit_fi;
                        push_flow_item(current, ri);
                    }
                }
                i += 2;
                continue;
            }
        }
        i += 1;
    }
}

fn collect_where_tokens<'a>(args: &'a [Arg], negated: bool, out: &mut Vec<(&'a Word, bool)>) {
    let mut next_neg = negated;
    for a in args {
        for w in &a.words {
            if let Some(lit) = w.unquoted_literal() {
                if lit.eq_ignore_ascii_case("-not") || lit == "!" {
                    next_neg = !next_neg;
                    continue;
                }
            }
            let mut descended = false;
            for p in &w.parts {
                if let WordPart::Dynamic {
                    expr: Some(body), ..
                } = p
                {
                    collect_where_node_tokens(body, next_neg, out);
                    descended = true;
                }
            }
            if !descended {
                out.push((w, next_neg));
            }
            next_neg = negated;
        }
    }
}

fn collect_where_node_tokens<'a>(node: &'a Node, negated: bool, out: &mut Vec<(&'a Word, bool)>) {
    match node {
        Node::Simple(seg) => collect_where_tokens(&seg.args, negated, out),
        Node::Seq(list) | Node::Pipeline(list) => {
            for n in list {
                collect_where_node_tokens(n, negated, out);
            }
        }
        Node::AndOr { first, rest } => {
            collect_where_node_tokens(first, negated, out);
            for (_, r) in rest {
                collect_where_node_tokens(r, negated, out);
            }
        }
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            collect_where_node_tokens(body, negated, out);
        }
        Node::Empty => {}
    }
}

/// PowerShell `%` · `ForEach-Object` 구간으로 파이프 이름 목록을 변환한다.
pub(crate) fn apply_ps_foreach_stage(
    policy: &Policy,
    seg: &Segment,
    current: &mut Vec<FlowItem>,
    state: &ExpandState,
    depth: usize,
) {
    let mut block_body: Option<&Node> = None;
    for a in &seg.args[1..] {
        for w in &a.words {
            for p in &w.parts {
                if let WordPart::Dynamic {
                    expr: Some(body), ..
                } = p
                {
                    if matches!(body.as_ref(), Node::Group { .. }) {
                        block_body = Some(body.as_ref());
                        break;
                    }
                }
            }
        }
    }
    let Some(body) = block_body else {
        for it in current.iter_mut() {
            it.file_info = false;
        }
        return;
    };
    if let Some(inner_seg) = unwrap_simple_segment(body) {
        if inner_seg.args.len() == 1 && inner_seg.args[0].words.len() == 1 {
            let iw = &inner_seg.args[0].words[0];
            if split_trailing_dot_method(iw).is_some() {
                for it in current.iter_mut() {
                    it.file_info = false;
                }
                return;
            }
        }
    }
    let mut sub = state.clone();
    sub.bind_pipe_underscore(current, policy);
    *current = eval_node_names(policy, body, &sub, depth + 1);
}

pub(crate) fn strip_filter_metachars(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\\' | '^' | '$' | '*'))
        .collect()
}

pub(crate) fn probe_to_resolved_val(probe: &str) -> ResolvedVal {
    if !probe.contains(DYN_PLACEHOLDER) {
        return ResolvedVal::Static(probe.to_string());
    }
    let mut pieces = Vec::new();
    let mut len = 0usize;
    for (idx, seg) in probe.split(DYN_PLACEHOLDER).enumerate() {
        if idx > 0 {
            push_dyn_piece(&mut pieces);
        }
        if !seg.is_empty() {
            append_lit_piece(&mut pieces, &mut len, seg, usize::MAX / 2);
        }
    }
    if pieces
        .iter()
        .any(|p| matches!(p, ExpandedPiece::Lit(s) if !s.is_empty()))
    {
        ResolvedVal::Pieces(pieces)
    } else {
        ResolvedVal::Dynamic
    }
}

pub(crate) fn append_probe_to_pieces(
    pieces: &mut Vec<ExpandedPiece>,
    total_len: &mut usize,
    probe: &str,
    max_b: usize,
) {
    for (idx, seg) in probe.split(DYN_PLACEHOLDER).enumerate() {
        if idx > 0 {
            push_dyn_piece(pieces);
        }
        if !seg.is_empty() {
            append_lit_piece(pieces, total_len, seg, max_b);
        }
    }
}

pub(crate) fn try_peel_wrapper_for_flow(
    policy: &Policy,
    verb: &str,
    rest: &[Arg],
    outer_shell: Shell,
    state: &ExpandState,
) -> Option<(String, Shell)> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    for ws in find_wrappers(policy, verb) {
        let inner_sh = ws.shell.unwrap_or(outer_shell);
        let ci = ws.slash || matches!(inner_sh, Shell::PowerShell | Shell::Cmd);
        let allow_colon = outer_shell == Shell::PowerShell || inner_sh == Shell::PowerShell;
        if ws.subcommands.is_empty() && ws.payload_operand {
            if let PayloadOperandScan::Payload { cmd_idx, .. } =
                scan_payload_operand_args(ws, rest, 0, ci)
            {
                let cands = expand_arg_for_text_target(
                    policy,
                    &rest[cmd_idx],
                    Some(inner_sh),
                    &[],
                    state,
                    1,
                );
                if let Some(best) = cands
                    .iter()
                    .find(|st| st.secret_only)
                    .or_else(|| cands.first())
                {
                    return Some((best.text.clone(), inner_sh));
                }
            }
        } else if ws.subcommands.is_empty() && !ws.payload_opt.is_empty() {
            let tctx = TextExpandCtx {
                policy,
                stdin_texts: &[],
                state,
                depth: 1,
            };
            let flags = OptScanFlags {
                bundle: ws.bundle,
                slash: ws.slash,
                allow_ps_colon: allow_colon,
                ci,
            };
            for k in 0..rest.len() {
                if verb == "cmd" {
                    if let Some(full) =
                        extract_cmd_payload_lines(&ws.payload_opt, rest, k, outer_shell, &tctx)
                    {
                        if let Some(best) = full
                            .iter()
                            .find(|st| st.secret_only)
                            .or_else(|| full.first())
                        {
                            return Some((best.text.clone(), inner_sh));
                        }
                    }
                    continue;
                }
                if let Some((heads, step)) = extract_payload_opt_texts(
                    &ws.payload_opt,
                    rest,
                    k,
                    flags,
                    Some(inner_sh),
                    &tctx,
                ) {
                    let full = if ws.rest && k + step < rest.len() {
                        let tail = expand_args_for_text_target(
                            policy,
                            &rest[k + step..],
                            Some(inner_sh),
                            &[],
                            state,
                            1,
                        );
                        combine_script_texts(&heads, &tail, " ", max_cmd)
                    } else {
                        heads
                    };
                    if let Some(best) = full
                        .iter()
                        .find(|st| st.secret_only)
                        .or_else(|| full.first())
                    {
                        return Some((best.text.clone(), inner_sh));
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn parse_and_eval_names(
    policy: &Policy,
    text: &str,
    shell: Shell,
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    if depth > policy.safety.limits.max_depth || text.len() > policy.safety.limits.max_command_bytes
    {
        return Vec::new();
    }
    let rem = policy.safety.limits.max_depth - depth;
    let parsed = match shell {
        Shell::Posix | Shell::Unknown => lex_posix(text, false, rem),
        Shell::ClewSh => lex_posix(text, true, rem),
        Shell::PowerShell => lex_powershell(text, rem),
        Shell::Cmd => lex_cmd(text, rem),
    };
    let Ok(tree) = parsed else {
        return Vec::new();
    };
    let mut sub = state.clone();
    sub.shell = shell;
    eval_node_names(policy, &tree, &sub, depth)
}
