//! POSIX 예약어 벗기기, 변수 대입(`F=`, `F+=`), `for`, `read`, `printf -v` 상태 갱신.
//! PowerShell은 `keywords_ps.rs`, `cmd.exe`는 `keywords_cmd.rs`가 맡는다.

use clew_contracts::{Policy, Shell};

use crate::expand::{
    append_lit_piece, push_dyn_piece, ExpandState, ExpandedPiece, ExpandedWord, FlowItem,
    ResolvedVal, MAX_VAR_VALUES,
};
use crate::keywords_cmd::strip_cmd;
use crate::keywords_posix::{apply_posix_for, apply_posix_read};
pub(crate) use crate::keywords_posix::{apply_posix_printf_v, posix_compound_delta};
use crate::keywords_ps::strip_powershell;
use crate::matcher::normalize_program_name_cow;
use crate::name_flow_ps::probe_to_resolved_val;
use crate::pipe_emit::eval_word_flow;
use crate::posix_word_split::{
    expand_posix_tilde_in_word, peel_posix_assignments_and_builtins, PosixLeadPeel,
};
use crate::syntax::{Arg, Redir, Segment, Word, WordPart};
use crate::text_flow::{expand_word_for_text, ScriptText};
use crate::wrap::EvalOut;

pub(crate) enum StripOutcome<'a> {
    Done,
    Continue(&'a [Arg]),
}

pub(crate) struct StripEnv<'a, 'p> {
    pub policy: &'p Policy,
    pub shell: Shell,
    pub depth: usize,
    pub has_pipe_input: bool,
    pub redirs: &'a [Redir],
    pub stdin_texts: &'a [ScriptText],
    pub pipe_flow: &'a [FlowItem],
}

pub(crate) fn strip_keywords_and_assignments<'a, 'p>(
    env: &StripEnv<'_, 'p>,
    args: &'a [Arg],
    state: &mut ExpandState,
    append_only: &mut bool,
    out: &mut EvalOut<'p>,
) -> StripOutcome<'a> {
    match env.shell {
        Shell::Posix | Shell::ClewSh => strip_posix(env, args, state, append_only),
        Shell::PowerShell => strip_powershell(env, args, state, append_only, out),
        Shell::Cmd => strip_cmd(env, args, state, append_only, out),
        Shell::Unknown => StripOutcome::Continue(args),
    }
}

/// `eval_node_names` 안에서 순차 구간(`cd conf && ls .env`)의 폴더·변수 변화를 가볍게 반영한다.
pub(crate) fn apply_segment_state_for_flow(
    policy: &Policy,
    seg: &Segment,
    state: &mut ExpandState,
    mut append_only: bool,
    depth: usize,
) {
    let max_val = policy.safety.limits.max_value_bytes;
    let shell = state.shell;
    let env = StripEnv {
        policy,
        shell,
        depth,
        has_pipe_input: false,
        redirs: &seg.redirs,
        stdin_texts: &[],
        pipe_flow: &[],
    };
    let mut dummy = EvalOut::default();
    if let StripOutcome::Continue(rem) =
        strip_keywords_and_assignments(&env, &seg.args, state, &mut append_only, &mut dummy)
    {
        if let Some(fw) = rem.first().and_then(|a| a.words.first()) {
            let sc = fw.surface_cow();
            let verb = normalize_program_name_cow(&sc);
            let _ = state.apply_cd_command(&verb, &rem[1..], shell, max_val);
        }
    }
}

fn strip_posix<'a>(
    env: &StripEnv<'_, '_>,
    mut args: &'a [Arg],
    state: &mut ExpandState,
    append_only: &mut bool,
) -> StripOutcome<'a> {
    let policy = env.policy;
    let max_val = policy.safety.limits.max_value_bytes;
    while let Some(last) = args.last() {
        if last.words.len() == 1
            && last.words[0]
                .unquoted_literal()
                .is_some_and(|w| matches!(w, "fi" | "done" | "esac" | "}"))
        {
            args = &args[..args.len() - 1];
        } else {
            break;
        }
    }
    loop {
        let Some(first) = args.first() else {
            return StripOutcome::Done;
        };
        if first.words.len() == 1 {
            if let Some(kw) = first.words[0].unquoted_literal() {
                if kw == "__clew_compound_redir__" {
                    return StripOutcome::Done;
                }
                if matches!(
                    kw,
                    "if" | "then"
                        | "elif"
                        | "else"
                        | "while"
                        | "until"
                        | "do"
                        | "!"
                        | "coproc"
                        | "{"
                ) {
                    if !matches!(kw, "!" | "coproc") {
                        *append_only = true;
                    }
                    args = &args[1..];
                    continue;
                }
                if kw == "function" && args.len() >= 2 {
                    *append_only = true;
                    args = &args[2..];
                    continue;
                }
                if matches!(kw, "for" | "select") {
                    apply_posix_for(policy, args, state, env.depth);
                    if let Some(do_pos) = args.iter().position(|a| {
                        a.words.len() == 1 && a.words[0].unquoted_literal() == Some("do")
                    }) {
                        *append_only = true;
                        args = &args[do_pos + 1..];
                        continue;
                    }
                    return StripOutcome::Done;
                }
            }
        }
        break;
    }
    let args = match peel_posix_assignments_and_builtins(env, args, state, *append_only) {
        PosixLeadPeel::Done => return StripOutcome::Done,
        PosixLeadPeel::Remaining(rem) => rem,
    };
    if let Some(kw) = args[0].words.first().and_then(Word::unquoted_literal) {
        if matches!(kw, "export" | "local" | "declare" | "typeset" | "readonly") {
            for a in &args[1..] {
                if is_posix_assignment_arg(a) {
                    apply_posix_assignment_word(env, &a.words[0], state, *append_only, max_val);
                }
            }
            return StripOutcome::Done;
        }
        if kw == "read" {
            apply_posix_read(env, &args[1..], state, *append_only);
            return StripOutcome::Done;
        }
        if kw == "printf" && apply_posix_printf_v(env, &args[1..], state, *append_only) {
            return StripOutcome::Done;
        }
    }
    StripOutcome::Continue(args)
}

pub(crate) fn is_posix_assignment_arg(arg: &Arg) -> bool {
    if arg.words.len() != 1 {
        return false;
    }
    let Some(WordPart::Literal {
        text,
        quoted: false,
    }) = arg.words[0].parts.first()
    else {
        return false;
    };
    let Some((raw_name, _)) = text.split_once('=') else {
        return false;
    };
    let name = raw_name.strip_suffix('+').unwrap_or(raw_name);
    is_valid_posix_ident(name)
}

pub(crate) fn is_valid_posix_ident(name: &str) -> bool {
    !name.is_empty()
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(crate) fn apply_posix_assignment_word(
    env: &StripEnv<'_, '_>,
    word: &Word,
    state: &mut ExpandState,
    append_only: bool,
    max_val: usize,
) {
    let policy = env.policy;
    let Some(WordPart::Literal {
        text,
        quoted: false,
    }) = word.parts.first()
    else {
        return;
    };
    let Some((raw_name, after_eq)) = text.split_once('=') else {
        return;
    };
    let is_plus_eq = raw_name.ends_with('+');
    let name = raw_name.strip_suffix('+').unwrap_or(raw_name);
    let ci = state.shell == Shell::ClewSh;

    if !is_plus_eq && word.parts.len() == 1 && !after_eq.contains('~') {
        if after_eq.len() <= max_val {
            state.set_var_single_static(name, ci, after_eq, append_only, Some(policy));
        } else {
            state.set_var(
                name,
                ci,
                vec![ResolvedVal::Dynamic],
                append_only,
                Some(policy),
            );
        }
        return;
    }

    if !ci && !is_plus_eq && after_eq.is_empty() && !word.parts[1..].is_empty() {
        let all_pure_dyn_vars = word.parts[1..].iter().all(|p| match p {
            WordPart::Var {
                name: vn,
                case_insensitive: false,
                ..
            } => {
                !matches!(
                    vn.as_str(),
                    "HOME" | "USERPROFILE" | "TEMP" | "TMP" | "TMPDIR" | "PWD"
                ) && state.exact_vars.get(vn.as_str()).is_none_or(|s| {
                    s.flow_items.is_empty()
                        && (s.overflowed || s.values.as_slice() == [ResolvedVal::Dynamic])
                })
            }
            _ => false,
        });
        if all_pure_dyn_vars {
            if !append_only
                && state.exact_vars.get(name).is_some_and(|s| {
                    !s.overflowed
                        && s.values.as_slice() == [ResolvedVal::Dynamic]
                        && s.flow_items.is_empty()
                        && s.flow_has_dynamic
                })
            {
                return;
            }
            state.set_var(name, false, vec![ResolvedVal::Dynamic], append_only, None);
            return;
        }
    }

    let mut rhs_parts = Vec::with_capacity(word.parts.len());
    if !after_eq.is_empty() {
        rhs_parts.push(WordPart::Literal {
            text: after_eq.into(),
            quoted: false,
        });
    }
    rhs_parts.extend(word.parts[1..].iter().cloned());
    let raw_rhs_word = if rhs_parts.is_empty() {
        Word::literal("", false)
    } else {
        Word::from_parts(rhs_parts)
    };
    let rhs_word = expand_posix_tilde_in_word(&raw_rhs_word, state, true);

    if is_plus_eq {
        apply_posix_plus_eq(policy, name, &rhs_word, state, append_only, env.depth);
        return;
    }

    let mut exact_vals: Vec<ResolvedVal> = state
        .expand_word(&rhs_word, max_val, false)
        .into_iter()
        .map(|ew| ew.into_resolved_val(max_val))
        .collect();
    let mut flow_items = eval_word_flow(policy, &rhs_word, state, env.depth);
    let has_dyn = exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)));

    // `C=$(cat <<E ... E)`처럼 스크립트 글을 담은 치환이면 본문은 `exact_vals`, 후보는 `flow_items`에 반영한다.
    if has_dyn
        && rhs_word
            .parts
            .iter()
            .any(|p| matches!(p, WordPart::CommandSubst { .. }))
    {
        let texts = expand_word_for_text(policy, &rhs_word, env.stdin_texts, state, env.depth);
        let prim_rvs: Vec<ResolvedVal> = texts
            .iter()
            .filter(|st| !st.secret_only)
            .map(|st| probe_to_resolved_val(&st.text))
            .collect();
        if prim_rvs
            .iter()
            .any(|rv| !matches!(rv, ResolvedVal::Dynamic))
        {
            exact_vals = prim_rvs;
        }
        for st in &texts {
            let rv = probe_to_resolved_val(if st.secret_only {
                st.text.as_str()
            } else {
                st.text.trim()
            });
            if !matches!(rv, ResolvedVal::Dynamic)
                && (st.secret_only || (!st.text.trim().contains('\n') && st.text.len() <= max_val))
            {
                let fi = FlowItem {
                    val: rv,
                    ps_emit: false,
                    file_info: false,
                };
                if flow_items.len() < MAX_VAR_VALUES && !flow_items.contains(&fi) {
                    flow_items.push(fi);
                }
            }
        }
    }
    let has_dyn_final = exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)));

    state.set_var_with_flow(
        name,
        ci,
        exact_vals,
        flow_items,
        (has_dyn_final, append_only),
        Some(policy),
    );
}

fn apply_posix_plus_eq(
    policy: &Policy,
    name: &str,
    rhs_word: &Word,
    state: &mut ExpandState,
    append_only: bool,
    depth: usize,
) {
    let max_val = policy.safety.limits.max_value_bytes;
    let ci = state.shell == Shell::ClewSh;
    let prev_slot = state.lookup_var(name, ci);
    if prev_slot.as_ref().is_some_and(|s| s.concat_steps >= 8) {
        return;
    }
    let prev_steps = prev_slot.as_ref().map_or(0, |s| s.concat_steps);
    let base_exact = prev_slot
        .as_ref()
        .filter(|s| !s.values.is_empty())
        .map_or_else(
            || vec![ResolvedVal::Static(String::new())],
            |s| s.values.clone(),
        );
    let rhs_exact: Vec<ResolvedVal> = state
        .expand_word(rhs_word, max_val, false)
        .into_iter()
        .map(|ew| ew.into_resolved_val(max_val))
        .collect();
    let new_exact = concat_resolved_lists(&base_exact, &rhs_exact, max_val);

    let base_flow: Vec<ResolvedVal> = prev_slot
        .as_ref()
        .filter(|s| !s.flow_items.is_empty())
        .map_or_else(
            || vec![ResolvedVal::Static(String::new())],
            |s| s.flow_items.iter().map(|f| f.val.clone()).collect(),
        );
    let rhs_flow: Vec<ResolvedVal> = eval_word_flow(policy, rhs_word, state, depth)
        .into_iter()
        .map(|f| f.val)
        .collect();
    let rhs_flow_eff = if rhs_flow.is_empty() {
        vec![ResolvedVal::Dynamic]
    } else {
        rhs_flow
    };
    let new_flow: Vec<FlowItem> = concat_resolved_lists(&base_flow, &rhs_flow_eff, max_val)
        .into_iter()
        .filter(|v| !matches!(v, ResolvedVal::Dynamic))
        .map(|val| FlowItem {
            val,
            ps_emit: false,
            file_info: false,
        })
        .collect();
    let has_dyn = prev_slot.as_ref().is_some_and(|s| s.flow_has_dynamic)
        || new_exact
            .iter()
            .any(|v| !matches!(v, ResolvedVal::Static(_)));
    state.set_var_with_flow(
        name,
        ci,
        new_exact,
        new_flow,
        (has_dyn, append_only),
        Some(policy),
    );
    let slot_opt = if ci {
        state.get_ci_var_mut(&name.to_ascii_lowercase())
    } else {
        state.get_exact_var_mut(name)
    };
    if let Some(slot) = slot_opt {
        slot.concat_steps = prev_steps.saturating_add(1);
    }
}

pub(crate) fn concat_resolved_lists(
    lhs: &[ResolvedVal],
    rhs: &[ResolvedVal],
    max_val: usize,
) -> Vec<ResolvedVal> {
    let mut out = Vec::new();
    'outer: for l in lhs {
        for r in rhs {
            if out.len() >= MAX_VAR_VALUES {
                break 'outer;
            }
            let mut pcs = Vec::new();
            let mut len = 0usize;
            for side in [l, r] {
                match side {
                    ResolvedVal::Static(s) => append_lit_piece(&mut pcs, &mut len, s, max_val),
                    ResolvedVal::Pieces(sp) => {
                        for p in sp {
                            match p {
                                ExpandedPiece::Lit(s) => {
                                    append_lit_piece(&mut pcs, &mut len, s, max_val);
                                }
                                ExpandedPiece::Dynamic => push_dyn_piece(&mut pcs),
                            }
                        }
                    }
                    ResolvedVal::Dynamic => push_dyn_piece(&mut pcs),
                }
            }
            let rv = ExpandedWord {
                pieces: pcs,
                has_unquoted_glob: false,
                starts_with_unquoted_tilde: false,
            }
            .into_resolved_val(max_val);
            if !out.contains(&rv) {
                out.push(rv);
            }
        }
    }
    if out.is_empty() {
        out.push(ResolvedVal::Dynamic);
    }
    out
}
