//! 명세 3.7절 "글이 흐르는 길"과 "안쪽 명령의 글은 두 벌이다"의 단일 스크립트 글 생성기.
//! 본문(`secret_only: false`)과 이름 후보(`secret_only: true`)를 한 곳에서 만든다.

use clew_contracts::{Policy, Shell};

use crate::cmd_line::reconstruct_cmd_node_quoted;
use crate::expand::{ExpandState, ResolvedVal, DYN_PLACEHOLDER};
use crate::expand_cd::resolve_known_subst;
use crate::expand_mod::{apply_posix_param_mod, effective_word_parts};
use crate::pipe_emit::{eval_node_names, flow_item_probe};
use crate::syntax::{Arg, Node, Word, WordPart};
use crate::text_flow::{eval_node_texts, push_script_text, ScriptText, MAX_SCRIPT_TEXTS};
pub(crate) use crate::text_flow_printf::{combine_script_texts, push_clamped, render_resolved_val};

type ScriptCandList = Vec<(String, bool)>;

pub(crate) fn expand_args_for_text(
    policy: &Policy,
    args: &[Arg],
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    expand_args_for_text_target(policy, args, None, stdin_texts, state, depth)
}

pub(crate) fn expand_arg_for_text(
    policy: &Policy,
    arg: &Arg,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    expand_arg_for_text_target(policy, arg, None, stdin_texts, state, depth)
}

/// `Arg` 슬라이스를 공백으로 이어 붙인 두 벌(본문 + 후보) 스크립트 글 목록을 구한다.
pub(crate) fn expand_args_for_text_target(
    policy: &Policy,
    args: &[Arg],
    target_shell: Option<Shell>,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let mut acc: Vec<ScriptText> = Vec::new();
    for arg in args {
        let next = expand_arg_for_text_target(policy, arg, target_shell, stdin_texts, state, depth);
        if next.is_empty() {
            continue;
        }
        if acc.is_empty() {
            acc = next;
        } else if acc.len() == 1
            && next.len() == 1
            && acc[0].transformed == next[0].transformed
            && acc[0].secret_only == next[0].secret_only
        {
            if acc[0].text.len() + 1 + next[0].text.len() <= max_cmd {
                if !acc[0].text.is_empty() && !next[0].text.is_empty() {
                    acc[0].text.push(' ');
                }
                acc[0].text.push_str(&next[0].text);
            } else {
                acc[0].text.clear();
                acc[0].text.push(DYN_PLACEHOLDER);
            }
        } else {
            acc = combine_script_texts(&acc, &next, " ", max_cmd);
        }
    }
    acc
}

/// `Arg` 하나(PowerShell 쉼표 목록 포함)를 두 벌 스크립트 글 목록으로 확장한다.
pub(crate) fn expand_arg_for_text_target(
    policy: &Policy,
    arg: &Arg,
    target_shell: Option<Shell>,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    if arg.words.len() == 1 {
        return expand_word_for_text_target(
            policy,
            &arg.words[0],
            target_shell,
            stdin_texts,
            state,
            depth,
        );
    }
    let max_cmd = policy.safety.limits.max_command_bytes;
    let mut acc: Vec<ScriptText> = Vec::new();
    for w in &arg.words {
        let next = expand_word_for_text_target(policy, w, target_shell, stdin_texts, state, depth);
        if next.is_empty() {
            continue;
        }
        acc = if acc.is_empty() {
            next
        } else {
            combine_script_texts(&acc, &next, " ", max_cmd)
        };
    }
    acc
}

pub(crate) fn expand_word_for_text(
    policy: &Policy,
    word: &Word,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    expand_word_for_text_target(policy, word, None, stdin_texts, state, depth)
}

pub(crate) fn expand_word_for_text_target(
    policy: &Policy,
    word: &Word,
    target_shell: Option<Shell>,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let (eff_parts, _) = effective_word_parts(word, state.shell);
    expand_parts_for_text_target(policy, eff_parts, target_shell, stdin_texts, state, depth)
}

pub(crate) fn expand_parts_for_text(
    policy: &Policy,
    parts: &[WordPart],
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    expand_parts_for_text_target(policy, parts, None, stdin_texts, state, depth)
}

/// 조각(`WordPart`) 열에서 본문(`secret_only: false`)과 이름 후보(`secret_only: true`) 글을 한 번에 만든다.
pub(crate) fn expand_parts_for_text_target(
    policy: &Policy,
    parts: &[WordPart],
    target_shell: Option<Shell>,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let max_cmd = policy.safety.limits.max_command_bytes;
    let max_val = policy.safety.limits.max_value_bytes;
    // 바깥이 POSIX·cmd이고 안쪽이 PowerShell일 때 미정의 `$변수`는 안쪽 PowerShell 대입(`$p=...`)의 변수일 수 있어 원문을 유지한다.
    let keep_unbound_ps_var =
        target_shell == Some(Shell::PowerShell) && state.shell != Shell::PowerShell;
    let mut prim: Vec<(String, bool)> = vec![(String::with_capacity(parts.len()), false)];
    let mut cands: Vec<(String, bool, bool)> = Vec::new();

    for part in parts {
        match part {
            WordPart::Literal { text, .. } => {
                append_str_in_place(&mut prim, &mut cands, text, max_cmd);
            }
            WordPart::Var {
                name,
                case_insensitive,
                ..
            } => {
                if state.shell == Shell::Cmd
                    && name.starts_with('%')
                    && state.lookup_var(name, false).is_none()
                {
                    append_str_in_place(&mut prim, &mut cands, name, max_cmd);
                    continue;
                }
                let Some(slot) = state.lookup_var(name, *case_insensitive) else {
                    if keep_unbound_ps_var && !name.starts_with('%') {
                        append_char_in_place(&mut prim, &mut cands, '$', max_cmd);
                        append_str_in_place(&mut prim, &mut cands, name, max_cmd);
                    } else {
                        append_char_in_place(&mut prim, &mut cands, DYN_PLACEHOLDER, max_cmd);
                    }
                    continue;
                };
                let v_tr = slot.values_transformed;
                let prim_vals: Vec<(String, bool)> = if slot.overflowed || slot.values.is_empty() {
                    vec![(DYN_PLACEHOLDER.to_string(), false)]
                } else {
                    slot.values
                        .iter()
                        .map(|rv| (render_resolved_val(rv), v_tr))
                        .collect()
                };
                let cand_vals: Vec<(String, bool)> = slot
                    .flow_items
                    .iter()
                    .filter_map(flow_item_probe)
                    .filter(|s| !prim_vals.iter().any(|(ps, _)| ps == s))
                    .map(|s| (s, v_tr))
                    .collect();
                step_prim_and_cands(&mut prim, &mut cands, &prim_vals, &cand_vals, max_cmd);
            }
            WordPart::ParamMod {
                name,
                op,
                pattern,
                arg,
                ..
            } => {
                let pat_w = pattern.as_deref().unwrap_or(arg.as_ref());
                let pat_exp = state.expand_word(pat_w, max_val, false);
                let pat_static = (pat_exp.len() == 1)
                    .then(|| pat_exp[0].as_static())
                    .flatten();
                let base_prim = state.lookup_var_for_mod(name, false);
                let arg_prim: Vec<ResolvedVal> = state
                    .expand_word(arg, max_val, false)
                    .into_iter()
                    .map(|ew| ew.into_resolved_val(max_val))
                    .collect();
                let prim_vals: Vec<(String, bool)> = apply_posix_param_mod(
                    *op,
                    &base_prim,
                    pat_static.as_deref(),
                    &arg_prim,
                    max_val,
                )
                .iter()
                .map(|rv| (render_resolved_val(rv), false))
                .collect();

                let base_sec = state.lookup_var_for_mod(name, true);
                let arg_sec = state.word_to_resolved_vals(Some(policy), arg, max_val);
                let cand_vals: Vec<(String, bool)> =
                    apply_posix_param_mod(*op, &base_sec, pat_static.as_deref(), &arg_sec, max_val)
                        .iter()
                        .filter(|rv| !matches!(rv, ResolvedVal::Dynamic))
                        .map(|rv| (render_resolved_val(rv), false))
                        .filter(|(s, _)| !prim_vals.iter().any(|(ps, _)| ps == s))
                        .collect();
                step_prim_and_cands(&mut prim, &mut cands, &prim_vals, &cand_vals, max_cmd);
            }
            WordPart::CommandSubst { body, .. } => {
                let known = resolve_known_subst(body, state);
                if let ResolvedVal::Static(s) = known {
                    append_str_in_place(&mut prim, &mut cands, &s, max_cmd);
                    continue;
                }
                let (prim_vals, cand_vals) =
                    eval_subst_body_for_text(policy, body, stdin_texts, state, depth + 1);
                step_prim_and_cands(&mut prim, &mut cands, &prim_vals, &cand_vals, max_cmd);
            }
            WordPart::Dynamic {
                expr: Some(body), ..
            } => {
                if state.shell == Shell::Cmd && matches!(body.as_ref(), Node::Group { .. }) {
                    let inner_grp = match body.as_ref() {
                        Node::Group { body: b, .. } => b.as_ref(),
                        other => other,
                    };
                    let s = format!("({})", reconstruct_cmd_node_quoted(inner_grp));
                    append_str_in_place(&mut prim, &mut cands, &s, max_cmd);
                    continue;
                }
                let mut sub_st;
                let eval_st = if state.shell != Shell::PowerShell {
                    sub_st = state.clone();
                    sub_st.shell = Shell::PowerShell;
                    &sub_st
                } else {
                    state
                };
                let (prim_vals, cand_vals) =
                    eval_subst_body_for_text(policy, body, stdin_texts, eval_st, depth + 1);
                step_prim_and_cands(&mut prim, &mut cands, &prim_vals, &cand_vals, max_cmd);
            }
            WordPart::ProcSubst { .. } | WordPart::Dynamic { expr: None, .. } => {
                append_char_in_place(&mut prim, &mut cands, DYN_PLACEHOLDER, max_cmd);
            }
        }
    }

    let mut out = Vec::new();
    for (text, tr) in prim {
        push_script_text(
            &mut out,
            ScriptText {
                text,
                transformed: tr,
                secret_only: false,
            },
        );
    }
    for (text, tr, used) in cands {
        if used {
            push_script_text(
                &mut out,
                ScriptText {
                    text,
                    transformed: tr,
                    secret_only: true,
                },
            );
        }
    }
    out
}

fn eval_subst_body_for_text(
    policy: &Policy,
    body: &Node,
    stdin_texts: &[ScriptText],
    state: &ExpandState,
    next_depth: usize,
) -> (ScriptCandList, ScriptCandList) {
    let inner = eval_node_texts(policy, body, stdin_texts, state, next_depth);
    let trim_pair = |st: &ScriptText| {
        (
            st.text.trim_end_matches(['\r', '\n']).to_string(),
            st.transformed,
        )
    };
    let mut prim_vals: ScriptCandList = inner
        .iter()
        .filter(|s| !s.secret_only)
        .map(trim_pair)
        .collect();
    let mut cand_vals: ScriptCandList = inner
        .iter()
        .filter(|s| s.secret_only)
        .map(trim_pair)
        .collect();
    if inner.is_empty() {
        for fi in eval_node_names(policy, body, state, next_depth) {
            if let Some(p) = flow_item_probe(&fi) {
                if !cand_vals.iter().any(|(cs, _)| cs == &p) {
                    cand_vals.push((p, false));
                }
            }
        }
    }
    if prim_vals.is_empty() {
        prim_vals.push((DYN_PLACEHOLDER.to_string(), false));
    }
    (prim_vals, cand_vals)
}

fn append_str_in_place(
    prim: &mut [(String, bool)],
    cands: &mut [(String, bool, bool)],
    s: &str,
    max_cmd: usize,
) {
    if s.is_empty() {
        return;
    }
    for (buf, _) in prim.iter_mut() {
        push_clamped(buf, s, max_cmd);
    }
    for (buf, _, _) in cands.iter_mut() {
        push_clamped(buf, s, max_cmd);
    }
}

fn append_char_in_place(
    prim: &mut [(String, bool)],
    cands: &mut [(String, bool, bool)],
    ch: char,
    max_cmd: usize,
) {
    let mut tmp = [0u8; 4];
    let s = ch.encode_utf8(&mut tmp);
    append_str_in_place(prim, cands, s, max_cmd);
}

fn step_prim_and_cands(
    prim: &mut Vec<(String, bool)>,
    cands: &mut Vec<(String, bool, bool)>,
    prim_vals: &[(String, bool)],
    cand_vals: &[(String, bool)],
    max_cmd: usize,
) {
    if !cand_vals.is_empty() && cands.is_empty() {
        *cands = prim.iter().map(|(s, tr)| (s.clone(), *tr, false)).collect();
    }
    if !cands.is_empty() {
        let mut next_c = Vec::new();
        'c_loop: for (base, b_tr, used) in cands.iter() {
            for (cv, v_tr) in cand_vals {
                if next_c.len() >= MAX_SCRIPT_TEXTS {
                    break 'c_loop;
                }
                let mut b = base.clone();
                push_clamped(&mut b, cv, max_cmd);
                next_c.push((b, *b_tr || *v_tr, true));
            }
            if *used {
                for (pv, v_tr) in prim_vals {
                    if next_c.len() >= MAX_SCRIPT_TEXTS {
                        break 'c_loop;
                    }
                    let mut b = base.clone();
                    push_clamped(&mut b, pv, max_cmd);
                    next_c.push((b, *b_tr || *v_tr, true));
                }
            }
        }
        *cands = next_c;
    }
    if prim.len() == 1 && prim_vals.len() == 1 {
        push_clamped(&mut prim[0].0, &prim_vals[0].0, max_cmd);
        prim[0].1 |= prim_vals[0].1;
        return;
    }
    let mut next_p = Vec::new();
    'p_loop: for (base, b_tr) in prim.iter() {
        for (pv, v_tr) in prim_vals {
            if next_p.len() >= MAX_SCRIPT_TEXTS {
                break 'p_loop;
            }
            let mut b = base.clone();
            push_clamped(&mut b, pv, max_cmd);
            next_p.push((b, *b_tr || *v_tr));
        }
    }
    *prim = next_p;
}

pub(crate) fn strip_keywords_for_text(mut args: &[Arg], shell: Shell) -> &[Arg] {
    loop {
        let Some(kw) = args
            .first()
            .and_then(|a| a.words.first())
            .and_then(Word::unquoted_literal)
        else {
            return args;
        };
        let strip = match shell {
            Shell::Posix | Shell::ClewSh | Shell::Unknown => matches!(
                kw,
                "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!" | "{"
            ),
            Shell::PowerShell => ["else", "do", "try", "finally", "return"]
                .iter()
                .any(|k| kw.eq_ignore_ascii_case(k)),
            Shell::Cmd => kw.eq_ignore_ascii_case("else") || kw.eq_ignore_ascii_case("call"),
        };
        if strip {
            args = &args[1..];
        } else {
            return args;
        }
    }
}
