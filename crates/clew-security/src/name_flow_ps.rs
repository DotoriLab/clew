//! 명세 3.5절 "이름이 흐르는 길"의 PowerShell 식(`+`, `-f`, 메서드·속성·첨자, 해시 표) 이름 목록 계산.
//! 파이프 구간(`Where-Object`, `ForEach-Object`)은 `name_flow_ps_stage.rs`가 맡는다.

use clew_contracts::Policy;

use crate::dotnet::{
    paren_expr_of_arg, split_ps_call_args, split_trailing_dot_method, standalone_dot_method,
};
use crate::expand::{
    push_dyn_piece, ExpandState, ExpandedPiece, FlowItem, ResolvedVal, DYN_PLACEHOLDER,
};
use crate::expand_mod::is_ps_leading_type_cast;
use crate::name_flow_ps_stage::{append_probe_to_pieces, PS_NEG_COMPARE_OPS};
pub(crate) use crate::name_flow_ps_stage::{
    apply_ps_foreach_stage, apply_ps_where_stage, probe_to_resolved_val, strip_filter_metachars,
};
use crate::pipe_emit::{
    eval_arg_flow, eval_node_names, eval_word_flow, flow_item_probe, push_flow_item,
};
use crate::syntax::{Arg, Node, Word, WordPart};
use crate::text_flow_ps::{
    is_ps_format_op, is_ps_passthrough_text_method, is_ps_replace_op, is_ps_split_op,
};

/// 인자를 이름 목록에서 빼야 하는 PowerShell 문자열·비교 메서드 목록 (명세 3.5절).
const PS_EXCLUDED_ARG_METHODS: &[&str] = &[
    "endswith",
    "startswith",
    "contains",
    "indexof",
    "lastindexof",
    "split",
    "equals",
    "trim",
    "trimstart",
    "trimend",
];

/// PowerShell 첫 토큰이 식(변수 · 따옴표 · `[형식]` · `(` · `@` · 숫자 · `if` · `switch`)인지 판별한다.
pub(crate) fn is_ps_expression_head(args: &[Arg]) -> bool {
    let Some(first_arg) = args.first() else {
        return false;
    };
    if first_arg.words.len() > 1 {
        return true;
    }
    let Some(w) = first_arg.words.first() else {
        return false;
    };
    if w.has_quotes() {
        return true;
    }
    if let Some(WordPart::Literal {
        text: lit,
        quoted: false,
    }) = w.parts.first()
    {
        if lit.starts_with('[')
            || lit.starts_with('.')
            || lit.as_bytes().first().is_some_and(u8::is_ascii_digit)
            || (w.parts.len() == 1
                && (lit.eq_ignore_ascii_case("if")
                    || lit.eq_ignore_ascii_case("switch")
                    || lit.eq_ignore_ascii_case("foreach")))
        {
            return true;
        }
    }
    if args.len() >= 3
        && args[1].words.len() == 1
        && args[1].words[0]
            .unquoted_literal()
            .is_some_and(|op| matches!(op, "=" | "+="))
    {
        return true;
    }
    w.parts
        .first()
        .is_some_and(|p| matches!(p, WordPart::Var { .. } | WordPart::Dynamic { .. }))
}

/// PowerShell 식 구간에서 이름 목록을 구한다. 각 하위 노드는 한 번만 평가한다.
pub(crate) fn eval_ps_expr_names(
    policy: &Policy,
    args: &[Arg],
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    if args.is_empty() || depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    // 해시 표 항목 `key = val` 또는 식 안의 대입은 `=` 오른쪽 값만 취한다.
    if args.len() >= 3
        && args[1].words.len() == 1
        && args[1].words[0]
            .unquoted_literal()
            .is_some_and(|op| matches!(op, "=" | "+="))
    {
        return eval_ps_expr_names(policy, &args[2..], state, depth);
    }

    if let Some(kw) = args[0].words.first().and_then(Word::unquoted_literal) {
        if kw.eq_ignore_ascii_case("if")
            || kw.eq_ignore_ascii_case("switch")
            || kw.eq_ignore_ascii_case("foreach")
        {
            return eval_ps_branch_blocks(policy, args, state, depth);
        }
    }

    // `-f` 포맷 연산자: `'포맷' -f a, b`
    if let Some(f_pos) = args.iter().position(|a| {
        a.words.len() == 1 && a.words[0].unquoted_literal().is_some_and(is_ps_format_op)
    }) {
        if f_pos > 0 && f_pos + 1 < args.len() {
            return eval_ps_format_op(policy, &args[..f_pos], &args[f_pos + 1..], state, depth);
        }
    }

    let max_b = policy.safety.limits.max_value_bytes;
    let has_plus = args
        .iter()
        .any(|a| a.words.len() == 1 && a.words[0].unquoted_literal() == Some("+"));
    let mut is_array_plus = has_plus && args.iter().any(|a| arg_is_ps_array_operand(a, state));

    let mut out: Vec<FlowItem> = Vec::new();
    let mut plus_pieces: Vec<ExpandedPiece> = Vec::new();
    let mut plus_len = 0usize;
    let mut cast_file_info = false;
    let mut k = 0usize;

    while k < args.len() {
        let cur = &args[k];
        if cur.words.len() == 1 {
            if let Some(fi) = cur.words[0].parts.first().and_then(is_ps_leading_type_cast) {
                if cur.words[0].parts.len() == 1 {
                    cast_file_info |= fi;
                    k += 1;
                    continue;
                }
            }
            if let Some(op_lit) = cur.words[0].unquoted_literal() {
                if op_lit == "+" {
                    k += 1;
                    continue;
                }
                if op_lit == "*" {
                    let skip_mult = args
                        .get(k + 1)
                        .and_then(|a| a.words.first())
                        .and_then(Word::unquoted_literal)
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                    k += if skip_mult { 2 } else { 1 };
                    continue;
                }
                let low = op_lit.to_ascii_lowercase();
                if PS_NEG_COMPARE_OPS.contains(&low.as_str()) || is_ps_split_op(op_lit) {
                    k += 2;
                    continue;
                }
                if is_ps_replace_op(op_lit) {
                    if let Some(rep_arg) = args.get(k + 1) {
                        for rep_w in rep_arg.words.iter().skip(1) {
                            for it in eval_word_flow(policy, rep_w, state, depth + 1) {
                                push_flow_item(&mut out, it);
                            }
                        }
                    }
                    k += 2;
                    continue;
                }
            }
        }

        // `[IO.Path]::Combine($h, '.env')` · `[IO.Path]::Join(...)` 및 정적 메서드 호출
        if cur.words.len() == 1 {
            if let Some(lit) = cur.words[0].unquoted_literal() {
                if lit.contains("::") {
                    let low = lit.to_ascii_lowercase();
                    if let Some(pnode) = args.get(k + 1).and_then(paren_expr_of_arg) {
                        let call_nodes = split_ps_call_args(pnode);
                        let mut join_segs: Vec<String> = Vec::new();
                        let is_path_join =
                            low.contains("path]::combine") || low.contains("path]::join");
                        for cn in &call_nodes {
                            let c_items = eval_node_names(policy, cn, state, depth + 1);
                            if is_path_join {
                                let piece = c_items
                                    .first()
                                    .and_then(flow_item_probe)
                                    .unwrap_or_else(|| DYN_PLACEHOLDER.to_string());
                                join_segs.push(piece.trim_matches(['/', '\\']).to_string());
                            }
                            for it in c_items {
                                push_flow_item(&mut out, it);
                            }
                        }
                        if is_path_join && !join_segs.is_empty() {
                            let joined = join_segs.join("/");
                            if joined.len() <= max_b {
                                push_flow_item(
                                    &mut out,
                                    FlowItem {
                                        val: probe_to_resolved_val(&joined),
                                        ps_emit: true,
                                        file_info: false,
                                    },
                                );
                            }
                        }
                        k += 2;
                        continue;
                    }
                }
            }
        }

        // `X.Method(...)` 또는 `(expr)` 뒤 `.Method(...)` / `.Prop`
        if cur.words.len() == 1 {
            let w = &cur.words[0];
            let next_paren = args.get(k + 1).and_then(paren_expr_of_arg);
            if let Some((recv_w, method)) = split_trailing_dot_method(w) {
                let recv_items = eval_word_flow(policy, &recv_w, state, depth + 1);
                for mut it in recv_items {
                    if next_paren.is_some() {
                        it.file_info = false;
                    }
                    push_flow_item(&mut out, it);
                }
                if let Some(pnode) = next_paren {
                    collect_method_call_args(policy, &method, pnode, state, depth, &mut out);
                    k += 2;
                    continue;
                }
                k += 1;
                continue;
            }
            if let Some(method) = standalone_dot_method(w) {
                if let Some(pnode) = next_paren {
                    for it in &mut out {
                        it.file_info = false;
                    }
                    collect_method_call_args(policy, &method, pnode, state, depth, &mut out);
                    k += 2;
                    continue;
                }
                for it in &mut out {
                    it.file_info = false;
                }
                k += 1;
                continue;
            }
        }

        let mut arg_items = eval_arg_flow(policy, cur, state, depth + 1);
        if cast_file_info {
            for it in &mut arg_items {
                it.file_info = true;
                it.ps_emit = true;
            }
            cast_file_info = false;
        }
        if arg_items.iter().any(|it| it.file_info) {
            is_array_plus = true;
        }
        if has_plus && !is_array_plus && plus_pieces.len() < 32 {
            if let Some(first_probe) = arg_items.first().and_then(flow_item_probe) {
                append_probe_to_pieces(&mut plus_pieces, &mut plus_len, &first_probe, max_b);
            } else {
                push_dyn_piece(&mut plus_pieces);
            }
        }
        for it in arg_items {
            push_flow_item(&mut out, it);
        }
        k += 1;
    }

    if has_plus
        && !is_array_plus
        && plus_pieces
            .iter()
            .any(|p| matches!(p, ExpandedPiece::Lit(s) if !s.is_empty()))
    {
        let val = if plus_pieces.len() == 1 {
            match &plus_pieces[0] {
                ExpandedPiece::Lit(s) => ResolvedVal::Static(s.clone()),
                ExpandedPiece::Dynamic => ResolvedVal::Dynamic,
            }
        } else {
            ResolvedVal::Pieces(plus_pieces)
        };
        if val != ResolvedVal::Dynamic {
            push_flow_item(
                &mut out,
                FlowItem {
                    val,
                    ps_emit: true,
                    file_info: false,
                },
            );
        }
    }
    out
}

fn arg_is_ps_array_operand(arg: &Arg, state: &ExpandState) -> bool {
    if arg.words.len() > 1 || arg.words.iter().any(|w| w.ps_array) {
        return true;
    }
    let Some(w) = arg.words.first() else {
        return false;
    };
    if let Some(lit) = w.unquoted_literal() {
        if lit.starts_with('[') && (lit.contains("[]") || lit.eq_ignore_ascii_case("[array]")) {
            return true;
        }
    }
    if w.parts.len() == 1 {
        if let WordPart::Var {
            name,
            case_insensitive,
            ..
        } = &w.parts[0]
        {
            if let Some(slot) = state.lookup_var(name, *case_insensitive) {
                if slot.values.len() > 1
                    || slot.flow_items.len() > 1
                    || slot.flow_items.iter().any(|f| f.file_info)
                {
                    return true;
                }
            }
        }
    }
    if let Some(Node::Simple(seg)) = paren_expr_of_arg(arg) {
        return seg.args.iter().any(|a| arg_is_ps_array_operand(a, state));
    }
    false
}

fn collect_method_call_args(
    policy: &Policy,
    method: &str,
    pnode: &Node,
    state: &ExpandState,
    depth: usize,
    out: &mut Vec<FlowItem>,
) {
    if method != "replace"
        && (PS_EXCLUDED_ARG_METHODS.contains(&method) || is_ps_passthrough_text_method(method))
    {
        return;
    }
    let call_nodes = split_ps_call_args(pnode);
    if method == "replace" {
        for cn in call_nodes.iter().skip(1) {
            for it in eval_node_names(policy, cn, state, depth + 1) {
                push_flow_item(out, it);
            }
        }
        return;
    }
    for cn in &call_nodes {
        for it in eval_node_names(policy, cn, state, depth + 1) {
            push_flow_item(out, it);
        }
    }
}

fn eval_ps_branch_blocks(
    policy: &Policy,
    args: &[Arg],
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    let mut out = Vec::new();
    let mut k = 0usize;
    while k < args.len() {
        if let Some(kw) = args[k].words.first().and_then(Word::unquoted_literal) {
            if kw.eq_ignore_ascii_case("if")
                || kw.eq_ignore_ascii_case("elseif")
                || kw.eq_ignore_ascii_case("switch")
                || kw.eq_ignore_ascii_case("foreach")
            {
                k += 1;
                if k < args.len() && paren_expr_of_arg(&args[k]).is_some() {
                    k += 1;
                }
                continue;
            }
            if kw.eq_ignore_ascii_case("else") {
                k += 1;
                continue;
            }
        }
        for w in &args[k].words {
            for p in &w.parts {
                if let WordPart::Dynamic {
                    expr: Some(body), ..
                } = p
                {
                    if matches!(body.as_ref(), Node::Group { .. }) {
                        for it in eval_node_names(policy, body, state, depth + 1) {
                            push_flow_item(&mut out, it);
                        }
                    }
                }
            }
        }
        k += 1;
    }
    out
}

fn eval_ps_format_op(
    policy: &Policy,
    lhs: &[Arg],
    rhs: &[Arg],
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    let max_b = policy.safety.limits.max_value_bytes;
    let fmt_items = eval_ps_expr_names(policy, lhs, state, depth + 1);
    let mut rhs_slots: Vec<String> = Vec::new();
    if rhs.len() == 1 {
        if let Some(pnode) = paren_expr_of_arg(&rhs[0]) {
            for cn in split_ps_call_args(pnode) {
                let ci = eval_node_names(policy, &cn, state, depth + 1);
                rhs_slots.push(
                    ci.first()
                        .and_then(flow_item_probe)
                        .unwrap_or_else(|| DYN_PLACEHOLDER.to_string()),
                );
            }
        } else {
            for w in &rhs[0].words {
                let wi = eval_word_flow(policy, w, state, depth + 1);
                rhs_slots.push(
                    wi.first()
                        .and_then(flow_item_probe)
                        .unwrap_or_else(|| DYN_PLACEHOLDER.to_string()),
                );
            }
        }
    } else {
        let ri = eval_ps_expr_names(policy, rhs, state, depth + 1);
        rhs_slots.push(
            ri.first()
                .and_then(flow_item_probe)
                .unwrap_or_else(|| DYN_PLACEHOLDER.to_string()),
        );
    }

    let mut out = Vec::new();
    for fi in &fmt_items {
        let Some(fmt_s) = flow_item_probe(fi) else {
            continue;
        };
        let mut rendered = fmt_s.clone();
        for (idx, val) in rhs_slots.iter().enumerate() {
            let tag = format!("{{{idx}}}");
            if rendered.contains(&tag) {
                rendered = rendered.replace(&tag, val);
            }
        }
        while let Some(open) = rendered.find('{') {
            if let Some(rel_close) = rendered[open + 1..].find('}') {
                let inner = &rendered[open + 1..open + 1 + rel_close];
                let idx_part = inner.split(':').next().unwrap_or("");
                if !idx_part.is_empty() && idx_part.bytes().all(|b| b.is_ascii_digit()) {
                    let rep = idx_part
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| rhs_slots.get(i).map(String::as_str))
                        .unwrap_or("\x01");
                    rendered.replace_range(open..=open + 1 + rel_close, rep);
                    continue;
                }
            }
            break;
        }
        if rendered.len() <= max_b {
            push_flow_item(
                &mut out,
                FlowItem {
                    val: probe_to_resolved_val(&rendered),
                    ps_emit: true,
                    file_info: false,
                },
            );
        }
    }
    out
}
