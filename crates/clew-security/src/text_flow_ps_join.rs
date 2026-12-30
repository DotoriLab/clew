//! PowerShell 식의 `+`, `-f`, `-join`, `[string]::Join`, 쉼표 목록 문자열 결합 연산기.

use clew_contracts::Policy;

use crate::dotnet::{paren_expr_of_arg, split_ps_call_args};
use crate::expand::{ExpandState, DYN_PLACEHOLDER};
use crate::pipe_emit::{eval_node_names, eval_word_flow, flow_item_probe};
use crate::syntax::{Arg, Node, Segment, Word};
use crate::text_flow::{
    combine_script_texts, eval_node_texts, push_script_text, ScriptText, MAX_SCRIPT_TEXTS,
};
use crate::text_flow_ps::{eval_ps_expr_texts, eval_single_word_texts, mark_all_transformed};

pub(crate) fn eval_ps_plus_texts(
    policy: &Policy,
    args: &[Arg],
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let mut acc: Vec<ScriptText> = Vec::new();
    let mut start = 0usize;
    for idx in 0..=args.len() {
        let is_sep = idx == args.len()
            || (args[idx].words.len() == 1 && args[idx].words[0].unquoted_literal() == Some("+"));
        if !is_sep {
            continue;
        }
        let slice = &args[start..idx];
        start = idx + 1;
        if slice.is_empty() {
            continue;
        }
        let mut piece = eval_ps_expr_texts(policy, slice, stdin_texts, state, depth);
        if piece.is_empty() {
            let text = slice_single_unquoted(slice)
                .map_or_else(|| DYN_PLACEHOLDER.to_string(), str::to_string);
            piece.push(ScriptText {
                text,
                transformed: true,
                secret_only: false,
            });
        }
        mark_all_transformed(&mut piece);
        if acc.is_empty() {
            acc = piece;
        } else if acc.len() == 1 && piece.len() == 1 && acc[0].secret_only == piece[0].secret_only {
            if acc[0].text.len() + piece[0].text.len() <= max_cmd {
                acc[0].text.push_str(&piece[0].text);
            } else {
                acc[0].text.clear();
                acc[0].text.push(DYN_PLACEHOLDER);
            }
        } else {
            acc = combine_script_texts(&acc, &piece, "", max_cmd);
        }
    }
    acc.retain(|st| {
        let t = st.text.trim();
        !t.is_empty() && t != "\x01"
    });
    acc
}

pub(crate) fn eval_ps_format_texts(
    policy: &Policy,
    lhs: &[Arg],
    rhs: &[Arg],
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let fmts = eval_ps_expr_texts(policy, lhs, stdin_texts, state, depth);
    if fmts.is_empty() {
        return Vec::new();
    }
    let mut slots: Vec<String> = Vec::new();
    if rhs.len() == 1 {
        if let Some(pnode) = paren_expr_of_arg(&rhs[0]) {
            for cn in split_ps_call_args(pnode) {
                slots.push(extract_slot_str(policy, &cn, stdin_texts, state, depth));
            }
        } else {
            for w in &rhs[0].words {
                let st = eval_single_word_texts(policy, w, stdin_texts, state, depth);
                let val = st
                    .first()
                    .map(|s| s.text.clone())
                    .or_else(|| {
                        eval_word_flow(policy, w, state, depth)
                            .first()
                            .and_then(flow_item_probe)
                    })
                    .unwrap_or_else(|| DYN_PLACEHOLDER.to_string());
                slots.push(val);
            }
        }
    } else {
        let rnode = args_to_simple_node(rhs);
        slots.push(extract_slot_str(policy, &rnode, stdin_texts, state, depth));
    }

    let mut out = Vec::new();
    for fmt_st in fmts {
        let mut rendered = fmt_st.text;
        for (i, v) in slots.iter().enumerate() {
            let tag = format!("{{{i}}}");
            if rendered.contains(&tag) {
                rendered = rendered.replace(&tag, v);
            }
        }
        if rendered.len() <= max_cmd && !rendered.trim().is_empty() {
            push_script_text(
                &mut out,
                ScriptText {
                    text: rendered,
                    transformed: true,
                    secret_only: fmt_st.secret_only,
                },
            );
        }
    }
    out
}

pub(crate) fn join_ps_args_elems(
    policy: &Policy,
    args: &[Arg],
    sep: &str,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if args.len() == 1 {
        if let Some(pnode) = paren_expr_of_arg(&args[0]) {
            return join_ps_node_elems(policy, pnode, sep, stdin_texts, state, depth);
        }
        if args[0].words.len() > 1 {
            return join_ps_words_elems(policy, &args[0].words, sep, stdin_texts, state, depth);
        }
    }
    let mut res = eval_ps_expr_texts(policy, args, stdin_texts, state, depth);
    if sep != "\n" {
        for st in &mut res {
            if st.text.contains('\n') {
                st.text = st.text.replace('\n', sep);
            }
        }
    }
    mark_all_transformed(&mut res);
    res
}

pub(crate) fn join_ps_node_elems(
    policy: &Policy,
    node: &Node,
    sep: &str,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    if let Node::Simple(seg) = node {
        return join_ps_args_elems(policy, &seg.args, sep, stdin_texts, state, depth + 1);
    }
    let max_cmd = policy.safety.limits.max_command_bytes;
    let elems = split_ps_call_args(node);
    let mut acc: Vec<ScriptText> = Vec::new();
    for en in elems {
        let mut cur = eval_node_texts(policy, &en, stdin_texts, state, depth);
        if cur.is_empty() {
            cur.push(ScriptText {
                text: DYN_PLACEHOLDER.to_string(),
                transformed: true,
                secret_only: false,
            });
        }
        mark_all_transformed(&mut cur);
        acc = if acc.is_empty() {
            cur
        } else {
            combine_script_texts(&acc, &cur, sep, max_cmd)
        };
    }
    acc
}

pub(crate) fn join_ps_words_elems(
    policy: &Policy,
    words: &[Word],
    sep: &str,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let mut acc: Vec<ScriptText> = Vec::new();
    for w in words {
        let mut cur = eval_single_word_texts(policy, w, stdin_texts, state, depth);
        if cur.is_empty() {
            let text = w
                .static_text()
                .unwrap_or_else(|| DYN_PLACEHOLDER.to_string());
            cur.push(ScriptText {
                text,
                transformed: true,
                secret_only: false,
            });
        }
        mark_all_transformed(&mut cur);
        acc = if acc.is_empty() {
            cur
        } else {
            combine_script_texts(&acc, &cur, sep, max_cmd)
        };
    }
    acc.retain(|st| st.text.len() <= MAX_SCRIPT_TEXTS * max_cmd && !st.text.trim().is_empty());
    acc
}

pub(crate) fn extract_single_sep(
    policy: &Policy,
    node: &Node,
    state: &ExpandState,
    depth: usize,
) -> Option<String> {
    if let Node::Simple(seg) = node {
        if seg.args.len() == 1 && seg.args[0].words.len() == 1 {
            if let Some(lit) = seg.args[0].words[0].static_text() {
                return Some(lit);
            }
        }
    }
    eval_node_texts(policy, node, &[], state, depth)
        .into_iter()
        .find(|s| !s.secret_only && !s.text.contains(DYN_PLACEHOLDER))
        .map(|s| s.text)
}

fn extract_slot_str(
    policy: &Policy,
    node: &Node,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> String {
    eval_node_texts(policy, node, stdin_texts, state, depth)
        .first()
        .map(|s| s.text.clone())
        .or_else(|| {
            eval_node_names(policy, node, state, depth)
                .first()
                .and_then(flow_item_probe)
        })
        .unwrap_or_else(|| DYN_PLACEHOLDER.to_string())
}

pub(crate) fn args_to_simple_node(args: &[Arg]) -> Node {
    Node::Simple(Segment {
        args: args.iter().cloned().collect(),
        redirs: Vec::new(),
        heredocs: Vec::new(),
    })
}

fn slice_single_unquoted(slice: &[Arg]) -> Option<&str> {
    (slice.len() == 1 && slice[0].words.len() == 1)
        .then(|| slice[0].words[0].unquoted_literal())
        .flatten()
}
