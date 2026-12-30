//! 명세 3.7절 "POSIX의 낱말 풀기"(틸드 저장 확장, 비따옴표 변수 빈칸 분할·글롭화)와 앞쪽 대입·`command`·`builtin` 벗기기.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, ExpandedPiece, ResolvedVal, DYN_PLACEHOLDER, MAX_VAR_VALUES};
use crate::keywords::{apply_posix_assignment_word, is_posix_assignment_arg, StripEnv};
use crate::pipe_emit::{eval_word_flow, flow_item_probe};
use crate::syntax::{Arg, Word, WordPart};

pub(crate) enum PosixLeadPeel<'a> {
    Done,
    Remaining(&'a [Arg]),
}

/// POSIX 구간의 앞쪽 대입(`IFS=`, `LC_ALL=C` 등)과 `command` · `builtin`을 한 곳에서 벗긴다 (항목 7).
pub(crate) fn peel_posix_assignments_and_builtins<'a>(
    env: &StripEnv<'_, '_>,
    mut args: &'a [Arg],
    state: &mut ExpandState,
    append_only: bool,
) -> PosixLeadPeel<'a> {
    let max_val = env.policy.safety.limits.max_value_bytes;
    if args.is_empty() {
        return PosixLeadPeel::Done;
    }
    if args.iter().all(is_posix_assignment_arg) {
        for a in args {
            apply_posix_assignment_word(env, &a.words[0], state, append_only, max_val);
        }
        return PosixLeadPeel::Done;
    }

    loop {
        while args.len() > 1 && is_posix_assignment_arg(&args[0]) {
            args = &args[1..];
        }
        let Some(kw) = args
            .first()
            .filter(|a| a.words.len() == 1)
            .and_then(|a| a.words[0].unquoted_literal())
        else {
            break;
        };
        if kw == "builtin" {
            args = &args[1..];
            if args
                .first()
                .and_then(|a| a.words.first())
                .and_then(Word::unquoted_literal)
                == Some("--")
            {
                args = &args[1..];
            }
            continue;
        }
        if kw == "command" {
            let mut k = 1usize;
            while let Some(opt) = args
                .get(k)
                .filter(|a| a.words.len() == 1)
                .and_then(|a| a.words[0].unquoted_literal())
            {
                if opt == "--" {
                    k += 1;
                    break;
                }
                if opt.starts_with('-') && opt.len() > 1 && !opt.starts_with("--") {
                    if opt[1..].contains(['v', 'V']) {
                        return PosixLeadPeel::Done;
                    }
                    if opt[1..].bytes().all(|b| b == b'p') {
                        k += 1;
                        continue;
                    }
                }
                break;
            }
            args = &args[k..];
            continue;
        }
        break;
    }

    if args.is_empty() {
        PosixLeadPeel::Done
    } else {
        PosixLeadPeel::Remaining(args)
    }
}

/// 저장 시점(대입 우변, `export`류, `for` 목록, `echo ~`)에 따옴표 없는 `~`(`~`, `~+`, `~-`, `~이름`)를 푼다.
pub(crate) fn expand_posix_tilde_in_word(
    word: &Word,
    state: &ExpandState,
    allow_after_colon: bool,
) -> Word {
    let has_unquoted_tilde = word.parts.iter().enumerate().any(|(idx, p)| match p {
        WordPart::Literal {
            text,
            quoted: false,
        } => (idx == 0 && text.starts_with('~')) || (allow_after_colon && text.contains(":~")),
        _ => false,
    });
    if !has_unquoted_tilde {
        return word.clone();
    }

    let mut out_parts: Vec<WordPart> = Vec::with_capacity(word.parts.len() + 1);
    for (idx, part) in word.parts.iter().enumerate() {
        let WordPart::Literal {
            text,
            quoted: false,
        } = part
        else {
            out_parts.push(part.clone());
            continue;
        };
        let next_part_blocks_bare_tilde = idx + 1 < word.parts.len()
            && !matches!(
                word.parts.get(idx + 1),
                Some(WordPart::Literal { text: nt, quoted: false })
                    if nt.starts_with('/') || (allow_after_colon && nt.starts_with(':'))
            );
        expand_tilde_in_unquoted_slice(
            text,
            idx == 0,
            allow_after_colon,
            next_part_blocks_bare_tilde,
            state,
            &mut out_parts,
        );
    }
    Word::from_parts(out_parts)
}

fn expand_tilde_in_unquoted_slice(
    text: &str,
    at_word_start: bool,
    allow_after_colon: bool,
    next_part_blocks_bare: bool,
    state: &ExpandState,
    out: &mut Vec<WordPart>,
) {
    if !allow_after_colon {
        if at_word_start && text.starts_with('~') {
            push_one_tilde_segment(text, next_part_blocks_bare, state, out);
        } else {
            push_unquoted_lit(out, text);
        }
        return;
    }

    let mut first = true;
    for (seg_idx, seg) in text.split(':').enumerate() {
        if !first {
            push_unquoted_lit(out, ":");
        }
        first = false;
        let is_last_seg = seg_idx + 1 == text.split(':').count();
        let can_expand = seg_idx > 0 || at_word_start;
        if can_expand && seg.starts_with('~') {
            push_one_tilde_segment(seg, is_last_seg && next_part_blocks_bare, state, out);
        } else if !seg.is_empty() {
            push_unquoted_lit(out, seg);
        }
    }
}

fn push_one_tilde_segment(
    seg: &str,
    next_part_blocks_bare: bool,
    state: &ExpandState,
    out: &mut Vec<WordPart>,
) {
    let (tilde_tok, rest) = match seg.find('/') {
        Some(slash_idx) => (&seg[..slash_idx], &seg[slash_idx..]),
        None => {
            if next_part_blocks_bare {
                push_unquoted_lit(out, seg);
                return;
            }
            (seg, "")
        }
    };

    match tilde_tok {
        "~" => {
            if let Some(ref home) = state.home {
                let h = home.trim_end_matches('/');
                push_unquoted_lit(out, &format!("{h}{rest}"));
            } else {
                push_unquoted_lit(out, seg);
            }
        }
        "~+" => {
            if !state.cwd_lost {
                if let Some(ref cwd) = state.cwd {
                    let c = cwd.trim_end_matches('/');
                    push_unquoted_lit(out, &format!("{c}{rest}"));
                    return;
                }
            }
            out.push(WordPart::Dynamic {
                expr: None,
                quoted: false,
            });
            if !rest.is_empty() {
                push_unquoted_lit(out, rest);
            }
        }
        _ => {
            // `~-` 및 `~이름`은 풀 수 없는 값(dynamic)이다.
            out.push(WordPart::Dynamic {
                expr: None,
                quoted: false,
            });
            if !rest.is_empty() {
                push_unquoted_lit(out, rest);
            }
        }
    }
}

fn push_unquoted_lit(out: &mut Vec<WordPart>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(WordPart::Literal {
        text,
        quoted: false,
    }) = out.last_mut()
    {
        let mut merged = text.as_str().to_string();
        merged.push_str(s);
        *text = merged.into();
    } else {
        out.push(WordPart::Literal {
            text: s.into(),
            quoted: false,
        });
    }
}

pub(crate) struct PosixSplitArgs {
    pub primary: Vec<Vec<Arg>>,
    pub secret_only: Vec<Vec<Arg>>,
}

/// POSIX 명령 인자에 비따옴표 변수·치환이 있고 그 값에 빈칸이 들어 있으면 여러 인자로 나눈다.
pub(crate) fn try_split_posix_unquoted_args(
    policy: &Policy,
    args: &[Arg],
    shell: Shell,
    state: &ExpandState,
    depth: usize,
) -> Option<PosixSplitArgs> {
    if !matches!(shell, Shell::Posix | Shell::ClewSh) || args.len() <= 1 {
        return None;
    }
    let any_var_has_ws = state.exact_vars.values().any(|s| slot_has_whitespace(s))
        || (shell == Shell::ClewSh && state.ci_vars.values().any(|s| slot_has_whitespace(s)));
    let has_candidate = args[1..]
        .iter()
        .any(|a| arg_may_split_on_ws(a, any_var_has_ws));
    if !has_candidate {
        return None;
    }

    let max_val = policy.safety.limits.max_value_bytes;
    let mut saw_ws_split = false;
    let mut first_list = Vec::with_capacity(args.len());
    first_list.push(args[0].clone());
    let mut prim_lists: Vec<Vec<Arg>> = vec![first_list];
    let mut sec_lists: Vec<Vec<Arg>> = Vec::new();
    let mut saw_sec_ws = false;

    for arg in &args[1..] {
        if !arg_may_split_on_ws(arg, any_var_has_ws) {
            for pl in &mut prim_lists {
                pl.push(arg.clone());
            }
            for sl in &mut sec_lists {
                sl.push(arg.clone());
            }
            continue;
        }
        let w = &arg.words[0];
        let prim_expanded = state.expand_word(w, max_val, false);
        let mut prim_variants: Vec<Vec<Arg>> = Vec::new();
        for ew in &prim_expanded {
            let rendered = render_ew_for_split(ew);
            if rendered.chars().any(char::is_whitespace) {
                saw_ws_split = true;
                let toks: Vec<Arg> = rendered
                    .split_whitespace()
                    .map(|t| Arg::single(Word::from_script_token(t)))
                    .collect();
                if !prim_variants.iter().any(|v| same_arg_vec(v, &toks)) {
                    prim_variants.push(toks);
                }
            } else {
                let single = if rendered.is_empty() {
                    Vec::new()
                } else {
                    vec![Arg::single(Word::from_script_token(&rendered))]
                };
                if !prim_variants.iter().any(|v| same_arg_vec(v, &single)) {
                    prim_variants.push(single);
                }
            }
        }
        if prim_variants.is_empty() {
            prim_variants.push(vec![arg.clone()]);
        }

        // 비밀 이름 후보에 공백이 든 경우(예: `FILES=$(echo ".env a"); cat $FILES`)
        let mut sec_variants: Vec<Vec<Arg>> = Vec::new();
        for fi in eval_word_flow(policy, w, state, depth + 1) {
            if let Some(p) = flow_item_probe(&fi) {
                if p.chars().any(char::is_whitespace) {
                    let toks: Vec<Arg> = p
                        .split_whitespace()
                        .map(|t| Arg::single(Word::from_script_token(t)))
                        .collect();
                    if !prim_variants.iter().any(|v| same_arg_vec(v, &toks))
                        && !sec_variants.iter().any(|v| same_arg_vec(v, &toks))
                    {
                        saw_sec_ws = true;
                        sec_variants.push(toks);
                    }
                }
            }
        }

        if !sec_variants.is_empty() && sec_lists.is_empty() {
            sec_lists = prim_lists.clone();
        }
        if !sec_lists.is_empty() {
            let all_v: Vec<&Vec<Arg>> = sec_variants.iter().chain(prim_variants.iter()).collect();
            append_or_multiply_lists(&mut sec_lists, &all_v);
        }
        let prim_refs: Vec<&Vec<Arg>> = prim_variants.iter().collect();
        append_or_multiply_lists(&mut prim_lists, &prim_refs);
    }

    if !saw_ws_split && !saw_sec_ws {
        return None;
    }
    Some(PosixSplitArgs {
        primary: if saw_ws_split { prim_lists } else { Vec::new() },
        secret_only: if saw_sec_ws { sec_lists } else { Vec::new() },
    })
}

fn slot_has_whitespace(slot: &crate::expand::VarSlot) -> bool {
    slot.values.iter().any(resolved_val_has_ws)
        || slot.flow_items.iter().any(|f| resolved_val_has_ws(&f.val))
}

fn resolved_val_has_ws(rv: &ResolvedVal) -> bool {
    match rv {
        ResolvedVal::Static(s) => s.chars().any(char::is_whitespace),
        ResolvedVal::Pieces(pcs) => pcs.iter().any(|p| match p {
            ExpandedPiece::Lit(s) => s.chars().any(char::is_whitespace),
            ExpandedPiece::Dynamic => false,
        }),
        ResolvedVal::Dynamic => false,
    }
}

fn arg_may_split_on_ws(arg: &Arg, any_var_has_ws: bool) -> bool {
    arg.words.len() == 1
        && arg.words[0].parts.iter().any(|p| match p {
            WordPart::Var { quoted: false, .. } => any_var_has_ws,
            WordPart::ParamMod { quoted: false, .. }
            | WordPart::CommandSubst { quoted: false, .. } => true,
            _ => false,
        })
}

fn render_ew_for_split(ew: &crate::expand::ExpandedWord) -> String {
    let mut out = String::new();
    for p in &ew.pieces {
        match p {
            ExpandedPiece::Lit(s) => out.push_str(s),
            ExpandedPiece::Dynamic => out.push(DYN_PLACEHOLDER),
        }
    }
    out
}

fn append_or_multiply_lists(bases: &mut Vec<Vec<Arg>>, variants: &[&Vec<Arg>]) {
    if variants.len() == 1 {
        for b in bases.iter_mut() {
            b.extend(variants[0].iter().cloned());
        }
        return;
    }
    let mut next = Vec::new();
    'ml: for b in bases.iter() {
        for v in variants {
            if next.len() >= MAX_VAR_VALUES {
                break 'ml;
            }
            let mut combined = b.clone();
            combined.extend((*v).iter().cloned());
            next.push(combined);
        }
    }
    *bases = next;
}

fn same_arg_vec(a: &[Arg], b: &[Arg]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.words.len() == 1
                && y.words.len() == 1
                && x.words[0].surface_cow() == y.words[0].surface_cow()
        })
}

/// `ResolvedVal` 안에 글롭 메타문자(`*`, `?`, `[`)가 들어 있는지 확인한다.
pub(crate) fn resolved_val_has_glob_meta(rv: &ResolvedVal) -> bool {
    match rv {
        ResolvedVal::Static(s) => s.contains(['*', '?', '[']),
        ResolvedVal::Pieces(pcs) => pcs.iter().any(|p| match p {
            ExpandedPiece::Lit(s) => s.contains(['*', '?', '[']),
            ExpandedPiece::Dynamic => false,
        }),
        ResolvedVal::Dynamic => false,
    }
}
