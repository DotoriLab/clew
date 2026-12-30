//! Windows `cmd.exe` 예약어(`if`, `else`, `for`, `for /f`, `set`) 벗기기와 대입 적용.

use clew_contracts::{ArgRole, Policy, Shell};

use crate::cmd_line::{
    cmd_quoted_word_surface, find_unquoted_cmd_eq_eq, reconstruct_cmd_node_quoted,
    strip_cmd_outer_quotes,
};
use crate::expand::{ExpandState, FlowItem, ResolvedVal};
use crate::keywords::{StripEnv, StripOutcome};
use crate::pipe_emit::{eval_word_flow, parse_and_eval_names};
use crate::secret_read::{check_word_with_role, RoleCheckOpts};
use crate::syntax::{Arg, Node, Word, WordPart};
use crate::wrap::{eval_node, eval_shell_text_with_stdin, EvalOut, NodeEnv};

pub(crate) fn strip_cmd<'a, 'p>(
    env: &StripEnv<'_, 'p>,
    mut args: &'a [Arg],
    state: &mut ExpandState,
    append_only: &mut bool,
    out: &mut EvalOut<'p>,
) -> StripOutcome<'a> {
    let policy = env.policy;
    let max_val = policy.safety.limits.max_value_bytes;
    loop {
        let Some(first) = args.first() else {
            return StripOutcome::Done;
        };
        if first.words.len() == 1 && first.words[0].parts.len() == 1 {
            if let WordPart::Dynamic {
                expr: Some(ref grp),
                ..
            } = first.words[0].parts[0]
            {
                let sub_env = NodeEnv {
                    shell: Shell::Cmd,
                    depth: env.depth + 1,
                    append_only: *append_only,
                    has_pipe_input: env.has_pipe_input,
                    stdin_texts: env.stdin_texts,
                    pipe_flow: env.pipe_flow,
                };
                eval_node(policy, grp, &sub_env, state, out);
                args = &args[1..];
                continue;
            }
        }
        let Some(kw) = first.words.first().and_then(Word::unquoted_literal) else {
            break;
        };
        let low = kw.to_ascii_lowercase();
        if low == "else" {
            *append_only = true;
            args = &args[1..];
            continue;
        }
        if low == "if" {
            *append_only = true;
            args = skip_cmd_if_header(&args[1..]);
            continue;
        }
        if low == "for" {
            *append_only = true;
            if let Some(after_do) = apply_cmd_for(env, &args[1..], state, out) {
                args = after_do;
                continue;
            }
            return StripOutcome::Done;
        }
        if low == "set" {
            apply_cmd_set(policy, &args[1..], state, *append_only, max_val, env.depth);
            return StripOutcome::Done;
        }
        break;
    }
    if args.is_empty() {
        StripOutcome::Done
    } else {
        StripOutcome::Continue(args)
    }
}

fn skip_cmd_if_header(mut args: &[Arg]) -> &[Arg] {
    if args
        .first()
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
        .is_some_and(|s| s.eq_ignore_ascii_case("/i"))
    {
        args = &args[1..];
    }
    while args
        .first()
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
        .is_some_and(|s| s.eq_ignore_ascii_case("not"))
    {
        args = &args[1..];
    }
    let Some(head_raw) = args
        .first()
        .and_then(|a| a.words.first())
        .map(cmd_quoted_word_surface)
    else {
        return &[];
    };
    let low = head_raw.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "exist" | "defined" | "errorlevel" | "cmdextversion"
    ) {
        return args.get(2..).unwrap_or(&[]);
    }
    if let Some((eq_s, eq_e)) = find_unquoted_cmd_eq_eq(&head_raw) {
        return if eq_s > 0 && eq_e < head_raw.len() {
            &args[1..]
        } else {
            args.get(2..).unwrap_or(&[])
        };
    }
    if let Some(sec_raw) = args
        .get(1)
        .and_then(|a| a.words.first())
        .map(cmd_quoted_word_surface)
    {
        if sec_raw == "=="
            || matches!(
                sec_raw.to_ascii_lowercase().as_str(),
                "equ" | "neq" | "lss" | "leq" | "gtr" | "geq"
            )
        {
            return args.get(3..).unwrap_or(&[]);
        }
        if let Some((0, eq_e)) = find_unquoted_cmd_eq_eq(&sec_raw) {
            return if eq_e < sec_raw.len() {
                args.get(2..).unwrap_or(&[])
            } else {
                args.get(3..).unwrap_or(&[])
            };
        }
    }
    &args[1..]
}

fn apply_cmd_for<'a, 'p>(
    env: &StripEnv<'_, 'p>,
    args: &'a [Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> Option<&'a [Arg]> {
    let mut is_for_f = false;
    let mut usebackq = false;
    let mut var_name: Option<String> = None;
    let mut k = 0;
    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let s = w.surface_text();
        let low = s.to_ascii_lowercase();
        if low == "/f" {
            is_for_f = true;
            k += 1;
            continue;
        }
        if low.starts_with('/') {
            k += 1;
            continue;
        }
        if let Some(WordPart::Var { name, .. }) = w.parts.first() {
            if name.starts_with('%') {
                var_name = Some(name.to_string());
                k += 1;
                break;
            }
        }
        if is_for_f && low.contains("usebackq") {
            usebackq = true;
        }
        k += 1;
    }
    let in_pos = args[k..].iter().position(|a| {
        a.words
            .first()
            .and_then(Word::unquoted_literal)
            .is_some_and(|s| s.eq_ignore_ascii_case("in"))
    })? + k;
    if let Some(WordPart::Dynamic {
        expr: Some(grp_node),
        ..
    }) = args
        .get(in_pos + 1)?
        .words
        .first()
        .and_then(|w| w.parts.first())
    {
        let spec = CmdForSetSpec {
            is_for_f,
            usebackq,
            var_name: var_name.as_deref(),
        };
        extract_cmd_for_set(env, grp_node, &spec, state, out);
    }
    let do_pos = args[in_pos + 1..].iter().position(|a| {
        a.words
            .first()
            .and_then(Word::unquoted_literal)
            .is_some_and(|s| s.eq_ignore_ascii_case("do"))
    })? + in_pos
        + 1;
    Some(&args[do_pos + 1..])
}

struct CmdForSetSpec<'a> {
    is_for_f: bool,
    usebackq: bool,
    var_name: Option<&'a str>,
}

fn extract_cmd_for_set<'p>(
    env: &StripEnv<'_, 'p>,
    grp_node: &Node,
    spec: &CmdForSetSpec<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let policy = env.policy;
    let max_val = policy.safety.limits.max_value_bytes;
    let inner = match grp_node {
        Node::Group { body, .. } => body.as_ref(),
        other => other,
    };

    if spec.is_for_f {
        let joined = reconstruct_cmd_node_quoted(inner);
        let trimmed = joined.trim();
        let cmd_inner = if spec.usebackq {
            trimmed.strip_prefix('`').and_then(|s| s.strip_suffix('`'))
        } else {
            trimmed
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
        };
        if let Some(raw_cmd) = cmd_inner {
            let max_rem = policy.safety.limits.max_depth.saturating_sub(env.depth + 1);
            let inner_cmd = strip_cmd_outer_quotes(raw_cmd, max_rem);
            let mut sub = state.clone();
            sub.shell = Shell::Cmd;
            eval_shell_text_with_stdin(
                policy,
                &inner_cmd,
                Shell::Cmd,
                &[],
                &mut sub,
                env.depth + 1,
                out,
            );
            let flow = parse_and_eval_names(policy, &inner_cmd, Shell::Cmd, state, env.depth + 1);
            if let Some(vn) = spec.var_name {
                state.set_var_with_flow(
                    vn,
                    false,
                    vec![ResolvedVal::Dynamic],
                    flow,
                    (true, false),
                    Some(policy),
                );
            }
            return;
        }

        // 문자열 리터럴 (`usebackq` 없을 때 `"글"`, 있을 때 `'글'`)
        if let Node::Simple(seg) = inner {
            let is_str_lit = if spec.usebackq {
                trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2
            } else {
                seg.args.len() == 1
                    && seg.args[0].words.len() == 1
                    && seg.args[0].words[0].has_quotes()
            };
            if is_str_lit {
                if let Some(vn) = spec.var_name {
                    let flow = if spec.usebackq {
                        let lit_s = &trimmed[1..trimmed.len() - 1];
                        vec![FlowItem {
                            val: ResolvedVal::Static(lit_s.to_string()),
                            ps_emit: false,
                            file_info: false,
                        }]
                    } else {
                        eval_word_flow(policy, &seg.args[0].words[0], state, env.depth + 1)
                    };
                    state.set_var_with_flow(
                        vn,
                        false,
                        vec![ResolvedVal::Dynamic],
                        flow,
                        (true, false),
                        Some(policy),
                    );
                }
                return;
            }
            // 그 밖은 `for /f`가 파일을 직접 읽어 줄을 자른다 (역할 `Read`).
            for a in &seg.args {
                for w in &a.words {
                    check_word_with_role(
                        policy,
                        w,
                        RoleCheckOpts::plain(ArgRole::Read, Some("for")),
                        state,
                        out,
                    );
                }
            }
        }
        if let Some(vn) = spec.var_name {
            state.set_var(vn, false, vec![ResolvedVal::Dynamic], false, Some(policy));
        }
        return;
    }

    let Node::Simple(seg) = inner else {
        if let Some(vn) = spec.var_name {
            state.set_var(vn, false, vec![ResolvedVal::Dynamic], false, Some(policy));
        }
        return;
    };
    if let Some(vn) = spec.var_name {
        let mut exact_vals = Vec::new();
        let mut flow = Vec::new();
        let mut has_dyn = false;
        for w in seg.args.iter().flat_map(|a| a.words.iter()) {
            for ew in state.expand_word(w, max_val, false) {
                let rv = ew.into_resolved_val(max_val);
                if !matches!(rv, ResolvedVal::Static(_)) {
                    has_dyn = true;
                }
                exact_vals.push(rv);
            }
            flow.extend(eval_word_flow(policy, w, state, env.depth + 1));
        }
        state.set_var_with_flow(vn, false, exact_vals, flow, (has_dyn, false), Some(policy));
    }
}

fn apply_cmd_set(
    policy: &Policy,
    args: &[Arg],
    state: &mut ExpandState,
    append_only: bool,
    max_val: usize,
    depth: usize,
) {
    let (mut is_prompt, mut is_arith, mut k) = (false, false, 0usize);
    while k < args.len() {
        let s = args[k]
            .words
            .first()
            .map(Word::surface_text)
            .unwrap_or_default();
        if s.eq_ignore_ascii_case("/p") {
            is_prompt = true;
            k += 1;
        } else if s.eq_ignore_ascii_case("/a") {
            is_arith = true;
            k += 1;
        } else if s.starts_with('/') {
            k += 1;
        } else {
            break;
        }
    }
    if args.get(k).is_none() {
        return;
    }
    let mut combined_parts: Vec<WordPart> = Vec::new();
    for (ai, a) in args[k..].iter().enumerate() {
        if ai > 0 {
            combined_parts.push(WordPart::Literal {
                text: " ".into(),
                quoted: false,
            });
        }
        if let Some(w) = a.words.first() {
            combined_parts.extend(w.parts.iter().cloned());
        }
    }
    let Some(WordPart::Literal { text, quoted }) = combined_parts.first() else {
        return;
    };
    let Some((raw_k, after_eq)) = text.split_once('=') else {
        return;
    };
    let clean_k = raw_k.trim().trim_start_matches('"');
    if clean_k.is_empty() {
        return;
    }
    if is_prompt || is_arith {
        state.set_var(
            clean_k,
            true,
            vec![ResolvedVal::Dynamic],
            append_only,
            Some(policy),
        );
        return;
    }
    let mut rhs_parts = Vec::new();
    if !after_eq.is_empty() {
        rhs_parts.push(WordPart::Literal {
            text: after_eq.into(),
            quoted: *quoted,
        });
    }
    rhs_parts.extend(combined_parts[1..].iter().cloned());
    let rhs_word = if rhs_parts.is_empty() {
        Word::literal("", false)
    } else {
        Word::from_parts(rhs_parts)
    };
    let exact_vals: Vec<ResolvedVal> = state
        .expand_word(&rhs_word, max_val, false)
        .into_iter()
        .map(|ew| ew.into_resolved_val(max_val))
        .collect();
    let flow = eval_word_flow(policy, &rhs_word, state, depth);
    let has_dyn = exact_vals
        .iter()
        .any(|v| !matches!(v, ResolvedVal::Static(_)));
    state.set_var_with_flow(
        clean_k,
        true,
        exact_vals,
        flow,
        (has_dyn, append_only),
        Some(policy),
    );
}
