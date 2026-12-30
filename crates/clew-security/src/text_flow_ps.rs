//! 명세 3.7절 "PowerShell 식의 글"과 `name_flow_ps.rs`가 공유하는 PowerShell 연산자 · 메서드 판별기.

use clew_contracts::Policy;

use crate::dotnet::{
    paren_expr_of_arg, split_ps_call_args, split_trailing_dot_method, standalone_dot_method,
};
use crate::expand::ExpandState;
use crate::expand_mod::is_ps_leading_type_cast;
use crate::name_flow_ps::is_ps_expression_head;
use crate::name_flow_ps_stage::{PS_NEG_COMPARE_OPS, PS_POS_COMPARE_OPS};
use crate::syntax::{Arg, Word, WordPart};
use crate::text_flow::{eval_node_texts, expand_word_for_text, push_script_text, ScriptText};
use crate::text_flow_ps_join::{
    args_to_simple_node, eval_ps_format_texts, eval_ps_plus_texts, extract_single_sep,
    join_ps_args_elems, join_ps_node_elems, join_ps_words_elems,
};

pub(crate) fn is_ps_passthrough_text_method(method: &str) -> bool {
    matches!(
        method,
        "replace" | "trim" | "trimstart" | "trimend" | "split"
    )
}

pub(crate) fn is_ps_replace_op(op: &str) -> bool {
    ["-replace", "-ireplace", "-creplace"]
        .iter()
        .any(|k| op.eq_ignore_ascii_case(k))
}

pub(crate) fn is_ps_split_op(op: &str) -> bool {
    ["-split", "-isplit", "-csplit"]
        .iter()
        .any(|k| op.eq_ignore_ascii_case(k))
}

pub(crate) fn is_ps_join_op(op: &str) -> bool {
    ["-join", "-ijoin", "-cjoin"]
        .iter()
        .any(|k| op.eq_ignore_ascii_case(k))
}

pub(crate) fn is_ps_format_op(op: &str) -> bool {
    op.eq_ignore_ascii_case("-f")
}

/// 이름 · 글 · 문장 판별이 한 곳에서 공유하는 PowerShell 이항 연산자 판별.
pub(crate) fn is_ps_binary_expr_op(op: &str) -> bool {
    if matches!(op, "+" | "*")
        || is_ps_replace_op(op)
        || is_ps_split_op(op)
        || is_ps_join_op(op)
        || is_ps_format_op(op)
    {
        return true;
    }
    let low = op.to_ascii_lowercase();
    PS_NEG_COMPARE_OPS.contains(&low.as_str())
        || PS_POS_COMPARE_OPS.contains(&low.as_str())
        || matches!(
            low.as_str(),
            "-gt"
                | "-igt"
                | "-cgt"
                | "-lt"
                | "-ilt"
                | "-clt"
                | "-ge"
                | "-ige"
                | "-cge"
                | "-le"
                | "-ile"
                | "-cle"
                | "-and"
                | "-or"
                | "-xor"
                | "-band"
                | "-bor"
                | "-bxor"
                | "-is"
                | "-isnot"
                | "-as"
        )
}

/// PowerShell 식 구간에서 흘러나오는 스크립트 글(`ScriptText`) 목록을 구한다.
pub(crate) fn eval_ps_expr_texts(
    policy: &Policy,
    mut args: &[Arg],
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if args.is_empty() || depth > policy.safety.limits.max_depth {
        return Vec::new();
    }
    if args.len() >= 3
        && args[1].words.len() == 1
        && args[1].words[0]
            .unquoted_literal()
            .is_some_and(|op| matches!(op, "=" | "+="))
    {
        return eval_ps_expr_texts(policy, &args[2..], stdin_texts, state, depth);
    }

    let mut had_cast = false;
    while args.len() > 1
        && args[0].words.len() == 1
        && args[0].words[0].parts.len() == 1
        && is_ps_leading_type_cast(&args[0].words[0].parts[0]).is_some()
    {
        had_cast = true;
        args = &args[1..];
    }
    if args.is_empty() {
        return Vec::new();
    }

    if args[0].words.len() == 1 {
        if let Some(lit) = args[0].words[0].unquoted_literal() {
            if lit.contains("::") {
                if lit.to_ascii_lowercase().ends_with("string]::join") {
                    if let Some(pnode) = args.get(1).and_then(paren_expr_of_arg) {
                        let call_args = split_ps_call_args(pnode);
                        if call_args.len() >= 2 {
                            let sep = extract_single_sep(policy, &call_args[0], state, depth + 1)
                                .unwrap_or_else(|| "\n".to_string());
                            return join_ps_node_elems(
                                policy,
                                &call_args[1],
                                &sep,
                                stdin_texts,
                                state,
                                depth + 1,
                            );
                        }
                    }
                }
                return Vec::new();
            }
        }
    }

    if let Some(j_pos) = find_op_pos(args, is_ps_join_op) {
        if j_pos == 0 && args.len() >= 2 {
            return join_ps_args_elems(policy, &args[1..], "", stdin_texts, state, depth + 1);
        }
        if j_pos > 0 {
            let sep = if j_pos + 1 < args.len() {
                let rhs_node = args_to_simple_node(&args[j_pos + 1..]);
                extract_single_sep(policy, &rhs_node, state, depth + 1)
                    .unwrap_or_else(|| "\n".to_string())
            } else {
                "\n".to_string()
            };
            return join_ps_args_elems(policy, &args[..j_pos], &sep, stdin_texts, state, depth + 1);
        }
    }

    if let Some(f_pos) = find_op_pos(args, is_ps_format_op) {
        if f_pos > 0 && f_pos + 1 < args.len() {
            return eval_ps_format_texts(
                policy,
                &args[..f_pos],
                &args[f_pos + 1..],
                stdin_texts,
                state,
                depth + 1,
            );
        }
    }

    if find_op_pos(args, |op| op == "+").is_some() {
        return eval_ps_plus_texts(policy, args, stdin_texts, state, depth + 1);
    }

    if let Some(op_pos) = find_op_pos(args, |op| is_ps_replace_op(op) || is_ps_split_op(op)) {
        if op_pos > 0 {
            let mut lhs = eval_ps_expr_texts(policy, &args[..op_pos], stdin_texts, state, depth);
            mark_all_transformed(&mut lhs);
            return lhs;
        }
    }

    if args[0].words.len() == 1 {
        let w0 = &args[0].words[0];
        if let Some((recv_w, method)) = split_trailing_dot_method(w0) {
            if !is_ps_passthrough_text_method(&method) {
                return Vec::new();
            }
            if args.get(1).and_then(paren_expr_of_arg).is_some() {
                let mut base =
                    eval_single_word_texts(policy, &recv_w, stdin_texts, state, depth + 1);
                mark_all_transformed(&mut base);
                return apply_trailing_methods(base, &args[2..]);
            }
        }
        if args.len() >= 2 {
            if let Some(method) = standalone_dot_method(&args[1].words[0]) {
                if !is_ps_passthrough_text_method(&method) {
                    return Vec::new();
                }
                let base = eval_ps_expr_texts(policy, &args[..1], stdin_texts, state, depth + 1);
                return apply_trailing_methods(base, &args[1..]);
            }
        }
    }

    if args.len() == 1 {
        let mut res = if args[0].words.len() > 1 {
            join_ps_words_elems(policy, &args[0].words, "\n", stdin_texts, state, depth + 1)
        } else {
            eval_single_word_texts(policy, &args[0].words[0], stdin_texts, state, depth + 1)
        };
        if had_cast {
            mark_all_transformed(&mut res);
        }
        return res;
    }

    Vec::new()
}

pub(crate) fn eval_single_word_texts(
    policy: &Policy,
    word: &Word,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if word.parts.len() == 1 {
        if let WordPart::Dynamic {
            expr: Some(body),
            quoted: false,
        } = &word.parts[0]
        {
            return eval_node_texts(policy, body, stdin_texts, state, depth);
        }
    }
    let is_lit_or_var = word.has_quotes()
        || word.parts.iter().any(|p| {
            matches!(
                p,
                WordPart::Var { .. }
                    | WordPart::CommandSubst { .. }
                    | WordPart::Dynamic { expr: Some(_), .. }
            )
        });
    if !is_lit_or_var {
        return Vec::new();
    }
    let mut out = Vec::new();
    for mut st in expand_word_for_text(policy, word, stdin_texts, state, depth) {
        let t = st.text.trim();
        if !t.is_empty() && t != "\x01" {
            st.transformed = true;
            push_script_text(&mut out, st);
        }
    }
    out
}

fn apply_trailing_methods(mut base: Vec<ScriptText>, mut tail: &[Arg]) -> Vec<ScriptText> {
    mark_all_transformed(&mut base);
    while !tail.is_empty() {
        let Some(m) = tail[0].words.first().and_then(standalone_dot_method) else {
            break;
        };
        if !is_ps_passthrough_text_method(&m) {
            return Vec::new();
        }
        let step = if tail.get(1).and_then(paren_expr_of_arg).is_some() {
            2
        } else {
            1
        };
        tail = &tail[step..];
    }
    base
}

fn find_op_pos(args: &[Arg], pred: impl Fn(&str) -> bool) -> Option<usize> {
    args.iter()
        .position(|a| a.words.len() == 1 && a.words[0].unquoted_literal().is_some_and(&pred))
}

pub(crate) fn mark_all_transformed(list: &mut [ScriptText]) {
    for st in list {
        st.transformed = true;
    }
}

pub(crate) fn is_ps_pure_value_expr(args: &[Arg]) -> bool {
    if args.is_empty() || !is_ps_expression_head(args) {
        return false;
    }
    let first = &args[0];
    if first.words.len() > 1 {
        return true;
    }
    let w = &first.words[0];
    if w.has_quotes() {
        return true;
    }
    if let Some(lit) = w.unquoted_literal() {
        if lit.starts_with('[')
            || (lit.len() > 1 && lit.starts_with('.'))
            || lit.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
    }
    if matches!(w.parts.first(), Some(WordPart::Dynamic { .. })) {
        return true;
    }
    if matches!(w.parts.first(), Some(WordPart::Var { .. })) {
        return args.len() == 1
            || split_trailing_dot_method(w).is_some()
            || args[1]
                .words
                .first()
                .and_then(Word::unquoted_literal)
                .is_some_and(|op| is_ps_binary_expr_op(op) || op.starts_with('.'));
    }
    false
}
