//! 명세 3.7절 "글이 흐르는 길"의 `printf` 형식 문자열 해석(`%s` 확장, 그 밖의 지정자는 dynamic 자리 글자).

use std::borrow::Cow;

use clew_contracts::Policy;

use crate::expand::{ExpandState, ExpandedPiece, ResolvedVal, DYN_PLACEHOLDER};
use crate::syntax::Arg;
use crate::text_flow::{push_script_text, ScriptText, MAX_SCRIPT_TEXTS};
use crate::text_flow_expand::expand_word_for_text;

/// 명세 3.7절: `printf`의 `%s`는 인자를 풀고 `%s` · `%%` 외의 형식 지정자는 dynamic 하나로 남긴다.
pub(crate) fn eval_printf_texts(
    policy: &Policy,
    rest: &[Arg],
    seg_stdin: &[ScriptText],
    state: &ExpandState,
    depth: usize,
) -> Vec<ScriptText> {
    let k = usize::from(
        rest.first()
            .and_then(|a| a.words.first())
            .is_some_and(|w| w.surface_cow() == "--"),
    );
    let Some(fmt_w) = rest.get(k).and_then(|a| a.words.first()) else {
        return Vec::new();
    };
    if fmt_w.surface_cow().starts_with('-') {
        return Vec::new();
    }
    let fmt_cands = expand_word_for_text(policy, fmt_w, seg_stdin, state, depth + 1);
    if fmt_cands.is_empty() {
        return Vec::new();
    }
    let max_cmd = policy.safety.limits.max_command_bytes;
    let tail = rest.get(k + 1..).unwrap_or_default();
    let mut slot_combos: Vec<(Vec<Cow<'_, str>>, bool)> =
        vec![(Vec::with_capacity(tail.len()), false)];
    for a in tail {
        for w in &a.words {
            if let Some(lit) = w.as_single_lit() {
                if !lit.contains(DYN_PLACEHOLDER) {
                    for (slots, _) in &mut slot_combos {
                        slots.push(Cow::Borrowed(lit));
                    }
                    continue;
                }
            }
            let mut w_sts = expand_word_for_text(policy, w, seg_stdin, state, depth + 1);
            if w_sts.is_empty() {
                continue;
            }
            if w_sts.len() == 1 {
                let single = w_sts.pop().unwrap();
                if slot_combos.len() == 1 {
                    slot_combos[0].0.push(Cow::Owned(single.text));
                    slot_combos[0].1 |= single.secret_only;
                } else {
                    for (slots, prev_sec) in &mut slot_combos {
                        slots.push(Cow::Owned(single.text.clone()));
                        *prev_sec |= single.secret_only;
                    }
                }
                continue;
            }
            let mut next = Vec::new();
            for want_sec in [false, true] {
                for (slots, prev_sec) in &slot_combos {
                    for wst in &w_sts {
                        let is_sec = *prev_sec || wst.secret_only;
                        if is_sec != want_sec || next.len() >= MAX_SCRIPT_TEXTS {
                            continue;
                        }
                        let mut ns = slots.clone();
                        ns.push(Cow::Owned(wst.text.clone()));
                        next.push((ns, is_sec));
                    }
                }
            }
            slot_combos = next;
        }
    }

    let mut out = Vec::new();
    for fst in &fmt_cands {
        let fmt = unescape_printf_format(&fst.text);
        for (slots, combo_sec) in &slot_combos {
            let rendered = format_printf_once_or_repeat(&fmt, slots, max_cmd);
            if !rendered.trim().is_empty() {
                push_script_text(
                    &mut out,
                    ScriptText {
                        text: rendered,
                        transformed: true,
                        secret_only: fst.secret_only || *combo_sec,
                    },
                );
            }
        }
    }
    out
}

fn unescape_printf_format(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_printf_once_or_repeat(fmt: &str, slots: &[Cow<'_, str>], max_cmd: usize) -> String {
    let mut out = String::with_capacity((slots.len().saturating_mul(5)).min(max_cmd));
    let mut val_idx = 0usize;
    loop {
        let start_idx = val_idx;
        let mut rem = fmt;
        while let Some(pos) = rem.find('%') {
            push_clamped(&mut out, &rem[..pos], max_cmd);
            let after = &rem[pos + 1..];
            if let Some(stripped) = after.strip_prefix('%') {
                push_clamped(&mut out, "%", max_cmd);
                rem = stripped;
                continue;
            }
            let spec_len = scan_printf_spec_len(after);
            let conv = after[..spec_len].chars().last().unwrap_or('s');
            if spec_len == 1 && matches!(conv, 's' | 'b') {
                if let Some(v) = slots.get(val_idx) {
                    push_clamped(&mut out, v, max_cmd);
                }
            } else {
                push_clamped(&mut out, "\x01", max_cmd);
            }
            val_idx += 1;
            rem = &after[spec_len..];
        }
        push_clamped(&mut out, rem, max_cmd);
        if val_idx >= slots.len() || val_idx == start_idx || out.len() >= max_cmd {
            break;
        }
    }
    out
}

fn scan_printf_spec_len(after: &str) -> usize {
    let bytes = after.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && matches!(bytes[i], b'-' | b'+' | b' ' | b'#' | b'0') {
        i += 1;
    }
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'*') {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'*') {
            i += 1;
        }
    }
    if i < bytes.len() {
        i += after[i..].chars().next().map_or(1, char::len_utf8);
    }
    i
}

/// 두 스크립트 글 목록을 구분자 `sep`로 곱하되 본문(`!secret_only`)을 앞에 두고 상한(8개)을 지킨다.
pub(crate) fn combine_script_texts(
    lhs: &[ScriptText],
    rhs: &[ScriptText],
    sep: &str,
    max_cmd: usize,
) -> Vec<ScriptText> {
    if lhs.is_empty() {
        return rhs.to_vec();
    }
    if rhs.is_empty() {
        return lhs.to_vec();
    }
    let mut out = Vec::new();
    for want_secret in [false, true] {
        for l in lhs {
            for r in rhs {
                let is_sec = l.secret_only || r.secret_only;
                if is_sec != want_secret {
                    continue;
                }
                let need_sep = !sep.is_empty() && !l.text.is_empty() && !r.text.is_empty();
                let total = l.text.len() + r.text.len() + if need_sep { sep.len() } else { 0 };
                let text = if total <= max_cmd {
                    let mut s = String::with_capacity(total);
                    s.push_str(&l.text);
                    if need_sep {
                        s.push_str(sep);
                    }
                    s.push_str(&r.text);
                    s
                } else {
                    DYN_PLACEHOLDER.to_string()
                };
                push_script_text(
                    &mut out,
                    ScriptText {
                        text,
                        transformed: l.transformed || r.transformed,
                        secret_only: is_sec,
                    },
                );
                if out.len() >= MAX_SCRIPT_TEXTS {
                    return out;
                }
            }
        }
    }
    out
}

pub(crate) fn render_resolved_val(rv: &ResolvedVal) -> String {
    match rv {
        ResolvedVal::Static(s) => s.clone(),
        ResolvedVal::Pieces(pcs) => {
            let mut out = String::new();
            for p in pcs {
                match p {
                    ExpandedPiece::Lit(s) => out.push_str(s),
                    ExpandedPiece::Dynamic => out.push(DYN_PLACEHOLDER),
                }
            }
            if out.is_empty() {
                out.push(DYN_PLACEHOLDER);
            }
            out
        }
        ResolvedVal::Dynamic => DYN_PLACEHOLDER.to_string(),
    }
}

pub(crate) fn push_clamped(buf: &mut String, s: &str, max_cmd: usize) {
    if buf.len() + s.len() <= max_cmd {
        buf.push_str(s);
    } else {
        buf.clear();
        buf.push(DYN_PLACEHOLDER);
    }
}
