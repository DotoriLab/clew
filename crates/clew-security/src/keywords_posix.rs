//! POSIX `for` · `read` · `printf -v` 변수 바인딩 및 복합 블록(`if ... fi`, `while ... done`) 경계 계산.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, FlowItem, ResolvedVal, DYN_PLACEHOLDER, MAX_VAR_VALUES};
use crate::keywords::{is_valid_posix_ident, StripEnv};
use crate::name_flow_ps::probe_to_resolved_val;
use crate::pipe_emit::{eval_redir_input_names, eval_word_flow, flow_item_probe};
use crate::posix_word_split::expand_posix_tilde_in_word;
use crate::syntax::{Arg, Node, Word, WordPart};

pub(crate) fn apply_posix_for(
    policy: &Policy,
    args: &[Arg],
    state: &mut ExpandState,
    depth: usize,
) {
    let max_val = policy.safety.limits.max_value_bytes;
    let Some(var_name) = args
        .get(1)
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
    else {
        return;
    };
    let has_in = args
        .get(2)
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
        == Some("in");
    let ci = state.shell == Shell::ClewSh;
    if !has_in {
        if let Some(at_slot) = state.lookup_var("@", ci) {
            state.set_var_with_flow(
                var_name,
                ci,
                at_slot.values,
                at_slot.flow_items,
                (at_slot.flow_has_dynamic, false),
                Some(policy),
            );
        } else {
            state.set_var(var_name, ci, vec![ResolvedVal::Dynamic], true, Some(policy));
        }
        return;
    }
    let mut exact_vals = Vec::new();
    let mut flow_items = Vec::new();
    let mut has_dyn = false;
    let mut any_unquoted_glob = false;
    for a in &args[3..] {
        if a.words.len() == 1 && a.words[0].unquoted_literal() == Some("do") {
            break;
        }
        for raw_w in &a.words {
            let w = expand_posix_tilde_in_word(raw_w, state, false);
            let unquoted_split = w.parts.iter().any(|p| {
                matches!(
                    p,
                    WordPart::Var { quoted: false, .. }
                        | WordPart::ParamMod { quoted: false, .. }
                        | WordPart::CommandSubst { quoted: false, .. }
                )
            });
            any_unquoted_glob |= w.has_unquoted_glob();
            for ew in state.expand_word(&w, max_val, false) {
                any_unquoted_glob |= ew.has_unquoted_glob;
                if unquoted_split {
                    if let Some(s) = ew.as_static() {
                        if s.chars().any(char::is_whitespace) {
                            for tok in s.split_whitespace() {
                                any_unquoted_glob |= tok.contains(['*', '?', '[']);
                                exact_vals.push(ResolvedVal::Static(tok.to_string()));
                            }
                            continue;
                        }
                    }
                }
                let rv = ew.into_resolved_val(max_val);
                if !matches!(rv, ResolvedVal::Static(_)) {
                    has_dyn = true;
                }
                exact_vals.push(rv);
            }
            for fi in eval_word_flow(policy, &w, state, depth) {
                if unquoted_split {
                    if let Some(p) = flow_item_probe(&fi) {
                        if p.chars().any(char::is_whitespace) {
                            for tok in p.split_whitespace() {
                                flow_items.push(FlowItem {
                                    val: probe_to_resolved_val(tok),
                                    ps_emit: false,
                                    file_info: false,
                                });
                            }
                            continue;
                        }
                    }
                }
                flow_items.push(fi);
            }
        }
    }
    state.set_var_with_flow(
        var_name,
        ci,
        exact_vals,
        flow_items,
        (has_dyn, false),
        Some(policy),
    );
    if any_unquoted_glob {
        let slot_opt = if ci {
            state.get_ci_var_mut(&var_name.to_ascii_lowercase())
        } else {
            state.get_exact_var_mut(var_name)
        };
        if let Some(slot) = slot_opt {
            slot.values_from_glob = true;
        }
    }
}

pub(crate) fn apply_posix_read(
    env: &StripEnv<'_, '_>,
    rest: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
) {
    let mut vars: Vec<String> = Vec::new();
    let (mut k, mut in_opts) = (0usize, true);
    while k < rest.len() {
        let s = rest[k]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        if in_opts && s == "--" {
            in_opts = false;
            k += 1;
            continue;
        }
        if in_opts && s.starts_with('-') && s.len() > 1 {
            let takes_val = matches!(
                s.as_ref(),
                "-p" | "-t" | "-n" | "-N" | "-d" | "-u" | "-i" | "-a"
            );
            if s.as_ref() == "-a" {
                if let Some(arr_name) = rest
                    .get(k + 1)
                    .and_then(|a| a.words.first())
                    .and_then(Word::unquoted_literal)
                {
                    if is_valid_posix_ident(arr_name) {
                        vars.push(arr_name.to_string());
                    }
                }
            }
            k += if takes_val { 2 } else { 1 };
            continue;
        }
        if let Some(vn) = rest[k]
            .words
            .first()
            .and_then(Word::unquoted_literal)
            .filter(|n| is_valid_posix_ident(n))
        {
            vars.push(vn.to_string());
        }
        k += 1;
    }
    if vars.is_empty() {
        vars.push("REPLY".to_string());
    }

    let mut extra_flow = eval_redir_input_names(env.policy, env.redirs, state, env.depth);
    for pf in env.pipe_flow {
        if !extra_flow.contains(pf) {
            extra_flow.push(pf.clone());
        }
    }
    if env.stdin_texts.is_empty() && extra_flow.is_empty() {
        let ci = state.shell == Shell::ClewSh;
        for vn in &vars {
            state.set_var(
                vn,
                ci,
                vec![ResolvedVal::Dynamic],
                append_only,
                Some(env.policy),
            );
        }
        return;
    }
    state.bind_read_text_and_flow(&vars, env.stdin_texts, &extra_flow, append_only, env.policy);
}

pub(crate) fn apply_posix_printf_v(
    env: &StripEnv<'_, '_>,
    rest: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
) -> bool {
    let Some(first_s) = rest
        .first()
        .and_then(|a| a.words.first())
        .map(Word::surface_cow)
    else {
        return false;
    };
    let (var_name, mut k) = if first_s == "-v" {
        let Some(vn) = rest
            .get(1)
            .and_then(|a| a.words.first())
            .and_then(Word::unquoted_literal)
        else {
            return false;
        };
        (vn.to_string(), 2usize)
    } else if let Some(vn) = first_s.strip_prefix("-v").filter(|s| !s.is_empty()) {
        (vn.to_string(), 1usize)
    } else {
        return false;
    };
    if !is_valid_posix_ident(&var_name) {
        return false;
    }
    if rest
        .get(k)
        .and_then(|a| a.words.first())
        .is_some_and(|w| w.surface_cow() == "--")
    {
        k += 1;
    }
    let Some(fmt_w) = rest.get(k).and_then(|a| a.words.first()) else {
        return true;
    };
    let fmt_items = eval_word_flow(env.policy, fmt_w, state, env.depth);
    let fmt_probe = fmt_items
        .first()
        .and_then(flow_item_probe)
        .unwrap_or_default();
    let val_args = &rest[k + 1..];
    let mut slot_combos: Vec<Vec<String>> = vec![Vec::new()];
    for va in val_args {
        for w in &va.words {
            let mut probes: Vec<String> = eval_word_flow(env.policy, w, state, env.depth)
                .iter()
                .filter_map(flow_item_probe)
                .collect();
            if probes.is_empty() {
                probes.push(DYN_PLACEHOLDER.to_string());
            }
            let mut next = Vec::new();
            'comb: for prefix in &slot_combos {
                for p in &probes {
                    if next.len() >= MAX_VAR_VALUES {
                        break 'comb;
                    }
                    let mut c = prefix.clone();
                    c.push(p.clone());
                    next.push(c);
                }
            }
            slot_combos = next;
        }
    }
    let max_b = env.policy.safety.limits.max_value_bytes;
    let mut exact_vals = Vec::new();
    let mut flow = Vec::new();
    let mut has_dyn = false;
    for slots in &slot_combos {
        let rendered = render_printf_v(&fmt_probe, slots);
        let rv = if rendered.len() <= max_b {
            probe_to_resolved_val(&rendered)
        } else {
            ResolvedVal::Dynamic
        };
        if !matches!(rv, ResolvedVal::Static(_)) {
            has_dyn = true;
        }
        if !exact_vals.contains(&rv) {
            exact_vals.push(rv.clone());
        }
        if !matches!(rv, ResolvedVal::Dynamic) {
            let fi = FlowItem {
                val: rv,
                ps_emit: false,
                file_info: false,
            };
            if !flow.contains(&fi) {
                flow.push(fi);
            }
        }
    }
    let ci = state.shell == Shell::ClewSh;
    state.set_var_with_flow(
        &var_name,
        ci,
        exact_vals,
        flow,
        (has_dyn, append_only),
        Some(env.policy),
    );
    true
}

fn render_printf_v(fmt: &str, slots: &[String]) -> String {
    if slots.is_empty() {
        return fmt.to_string();
    }
    let mut out = String::new();
    let mut idx = 0usize;
    let mut rem = fmt;
    while let Some(pos) = rem.find('%') {
        out.push_str(&rem[..pos]);
        let next = rem[pos + 1..].chars().next().unwrap_or('%');
        if matches!(next, 's' | 'b' | 'q') {
            let val = slots.get(idx).map_or("\x01", String::as_str);
            out.push_str(val);
            idx += 1;
        } else if next == '%' {
            out.push('%');
        } else {
            out.push('\x01');
            idx += 1;
        }
        rem = &rem[pos + 1 + next.len_utf8()..];
    }
    out.push_str(rem);
    out
}

pub(crate) fn posix_compound_delta(node: &Node) -> (usize, usize) {
    match node {
        Node::Simple(seg) => {
            let (mut opens, mut closes) = (0usize, 0usize);
            let mut at_head = true;
            for a in &seg.args {
                if a.words.len() != 1 {
                    at_head = false;
                    continue;
                }
                let Some(kw) = a.words[0].unquoted_literal() else {
                    at_head = false;
                    continue;
                };
                if at_head && matches!(kw, "then" | "elif" | "else" | "do" | "!" | "{" | "coproc") {
                    continue;
                }
                if at_head && matches!(kw, "if" | "while" | "until" | "for" | "select") {
                    opens += 1;
                    at_head = matches!(kw, "if" | "while" | "until");
                } else if at_head && matches!(kw, "fi" | "done") {
                    closes += 1;
                    at_head = true;
                } else {
                    at_head = false;
                }
            }
            (opens, closes)
        }
        Node::AndOr { first, rest } => {
            let (mut o, mut c) = posix_compound_delta(first);
            for (_, rhs) in rest {
                let (ro, rc) = posix_compound_delta(rhs);
                o += ro;
                c += rc;
            }
            (o, c)
        }
        Node::Pipeline(stages) => stages.iter().fold((0, 0), |(o, c), st| {
            let (so, sc) = posix_compound_delta(st);
            (o + so, c + sc)
        }),
        _ => (0, 0),
    }
}

/// POSIX 복합문(`for`/`if`/`while`/`until`/`select`)의 닫는 키워드(`done`/`fi`)에 파이프가 붙으면
/// 여는 항목부터 닫는 항목까지를 파이프의 첫 구간(`Node::Group`)으로 묶어 이름·글이 뒤 구간으로 흐르게 한다.
pub(crate) fn fold_posix_compound_pipes(items: Vec<Node>) -> Vec<Node> {
    if items.len() < 2 {
        return items;
    }
    let mut out: Vec<Node> = Vec::with_capacity(items.len());
    let mut open_stack: Vec<usize> = Vec::new();

    for item in items {
        let (opens, closes) = posix_compound_delta(&item);
        if closes > opens && !open_stack.is_empty() {
            let needed = closes - opens;
            if open_stack.len() >= needed && is_closing_pipe_node(&item) {
                let mut start_pos = 0usize;
                for _ in 0..needed {
                    if let Some(p) = open_stack.pop() {
                        start_pos = p;
                    }
                }
                let mut comp_items: Vec<Node> = out.drain(start_pos..).collect();
                let folded = build_folded_closing_pipe(&mut comp_items, item);
                let cur_idx = out.len();
                let (fo, _) = posix_compound_delta(&folded);
                out.push(folded);
                for _ in 0..fo {
                    open_stack.push(cur_idx);
                }
                continue;
            }
        }
        if closes >= opens {
            for _ in 0..(closes - opens) {
                open_stack.pop();
            }
        } else {
            let cur_idx = out.len();
            for _ in 0..(opens - closes) {
                open_stack.push(cur_idx);
            }
        }
        out.push(item);
    }
    out
}

fn is_closing_pipe_node(node: &Node) -> bool {
    match node {
        Node::Pipeline(stages) if stages.len() >= 2 => {
            let (o0, c0) = posix_compound_delta(&stages[0]);
            c0 > o0
        }
        Node::AndOr { first, .. } => {
            matches!(first.as_ref(), Node::Pipeline(_)) && is_closing_pipe_node(first)
        }
        _ => false,
    }
}

fn build_folded_closing_pipe(comp_items: &mut Vec<Node>, closing: Node) -> Node {
    match closing {
        Node::Pipeline(mut stages) => {
            let close_head = stages.remove(0);
            comp_items.push(close_head);
            let group = Node::Group {
                body: Box::new(Node::Seq(std::mem::take(comp_items))),
                append_only: true,
            };
            let mut new_stages = Vec::with_capacity(1 + stages.len());
            new_stages.push(group);
            new_stages.extend(stages);
            Node::Pipeline(new_stages)
        }
        Node::AndOr { first, rest } => {
            let folded_first = build_folded_closing_pipe(comp_items, *first);
            Node::AndOr {
                first: Box::new(folded_first),
                rest,
            }
        }
        other => other,
    }
}
