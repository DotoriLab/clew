//! 명세 3.5절 "이름이 흐르는 길"의 텍스트 부정 거르개(`grep -v`, `findstr /v`, `sls -NotMatch`) 및 `xargs` 치환.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, FlowItem};
use crate::matcher::{
    is_grep_or_rg, is_ps_foreach_object, is_ps_select_string, is_ps_where_object,
    normalize_program_name_cow,
};
use crate::name_flow_args::{eval_arg_flow, flow_item_probe};
use crate::name_flow_ps::strip_filter_metachars;
use crate::pipe_emit::{eval_segment_names, push_flow_item_pol, unwrap_simple_segment};
use crate::syntax::{Arg, Segment, Word, WordPart};
use crate::wrap_find::replace_literal_token_in_arg;
use crate::wrap_xargs::parse_xargs_options;

pub(crate) fn apply_text_invert_filter(
    policy: &Policy,
    verb: &str,
    rest: &[Arg],
    current: &mut Vec<FlowItem>,
    state: &ExpandState,
    depth: usize,
) -> bool {
    if is_grep_or_rg(verb) {
        let mut has_v = false;
        let mut ci = false;
        let mut pats: Vec<String> = Vec::new();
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
            if in_opts && s.starts_with('-') && s != "-" {
                if s == "--invert-match" {
                    has_v = true;
                } else if s == "--ignore-case" {
                    ci = true;
                } else if matches!(s.as_ref(), "-e" | "--regexp") {
                    if let Some(na) = rest.get(k + 1) {
                        for it in eval_arg_flow(policy, na, state, depth + 1) {
                            if let Some(p) = flow_item_probe(&it) {
                                pats.push(p);
                            }
                        }
                    }
                    k += 2;
                    continue;
                } else if let Some(after) = s.strip_prefix("--regexp=") {
                    pats.push(after.to_string());
                } else if !s.starts_with("--") {
                    if s[1..].contains('v') {
                        has_v = true;
                    }
                    if s[1..].contains('i') {
                        ci = true;
                    }
                }
                k += 1;
                continue;
            }
            if pats.is_empty() {
                for it in eval_arg_flow(policy, &rest[k], state, depth + 1) {
                    if let Some(p) = flow_item_probe(&it) {
                        pats.push(p);
                    }
                }
            }
            k += 1;
        }
        if !has_v {
            return false;
        }
        remove_filtered_items(current, &pats, ci);
        return true;
    }
    if verb == "findstr" {
        let mut has_v = false;
        let mut pats: Vec<String> = Vec::new();
        for a in rest {
            let Some(w) = a.words.first() else { continue };
            let s = w.surface_cow();
            if s.starts_with('/') {
                let low = s.to_ascii_lowercase();
                if let Some(cpat) = low.strip_prefix("/c:") {
                    pats.push(cpat.to_string());
                } else if low[1..].contains('v') {
                    has_v = true;
                }
                continue;
            }
            for tok in s.split_whitespace() {
                pats.push(tok.to_string());
            }
        }
        if !has_v {
            return false;
        }
        remove_filtered_items(current, &pats, true);
        return true;
    }
    if is_ps_select_string(verb) {
        let mut has_not = false;
        let mut pats: Vec<String> = Vec::new();
        let mut k = 0usize;
        while k < rest.len() {
            let s = rest[k]
                .words
                .first()
                .map(Word::surface_cow)
                .unwrap_or_default();
            if let Some(opt) = s.strip_prefix('-') {
                let low = opt.split(':').next().unwrap_or(opt).to_ascii_lowercase();
                if low.len() >= 4 && "notmatch".starts_with(&low) {
                    has_not = true;
                    k += 1;
                    continue;
                }
                if low.len() >= 2 && "pattern".starts_with(&low) {
                    if let Some(na) = rest.get(k + 1) {
                        for it in eval_arg_flow(policy, na, state, depth + 1) {
                            if let Some(p) = flow_item_probe(&it) {
                                pats.push(p);
                            }
                        }
                    }
                    k += 2;
                    continue;
                }
                k += 1;
                continue;
            }
            if pats.is_empty() {
                for it in eval_arg_flow(policy, &rest[k], state, depth + 1) {
                    if let Some(p) = flow_item_probe(&it) {
                        pats.push(p);
                    }
                }
            }
            k += 1;
        }
        if !has_not {
            return false;
        }
        remove_filtered_items(current, &pats, true);
        return true;
    }
    false
}

fn remove_filtered_items(current: &mut Vec<FlowItem>, pats: &[String], ci: bool) {
    for pat in pats {
        let needle = strip_filter_metachars(pat);
        if needle.is_empty() {
            continue;
        }
        let needle_low = needle.to_ascii_lowercase();
        current.retain(|it| {
            flow_item_probe(it).is_none_or(|cp| {
                if ci {
                    !cp.to_ascii_lowercase().contains(&needle_low)
                } else {
                    !cp.contains(&needle)
                }
            })
        });
    }
}

pub(crate) fn apply_xargs_emit_stage(
    policy: &Policy,
    rest: &[Arg],
    current: &mut Vec<FlowItem>,
    state: &ExpandState,
    depth: usize,
) {
    let parsed = parse_xargs_options(rest);
    let template = parsed.template;
    if template.is_empty() {
        return;
    }
    if let Some(ref ph) = parsed.rep_tok {
        for probe in current
            .iter()
            .filter_map(flow_item_probe)
            .collect::<Vec<_>>()
        {
            let inner_args: Vec<Arg> = template
                .iter()
                .map(|a| replace_literal_token_in_arg(a, ph, &probe))
                .collect();
            let inner_seg = Segment {
                args: inner_args.into_iter().collect(),
                redirs: Vec::new(),
                heredocs: Vec::new(),
            };
            for it in eval_segment_names(policy, &inner_seg, state, depth + 1) {
                push_flow_item_pol(current, it, policy, state.name_cwd_fallback());
            }
        }
        return;
    }
    let inner_seg = Segment {
        args: template.iter().cloned().collect(),
        redirs: Vec::new(),
        heredocs: Vec::new(),
    };
    for it in eval_segment_names(policy, &inner_seg, state, depth + 1) {
        push_flow_item_pol(current, it, policy, state.name_cwd_fallback());
    }
}

pub(crate) fn strip_leading_keywords_for_flow(mut args: &[Arg], shell: Shell) -> &[Arg] {
    loop {
        let Some(fw) = args.first().and_then(|a| a.words.first()) else {
            return args;
        };
        let Some(kw) = fw.unquoted_literal() else {
            return args;
        };
        let strip = match shell {
            Shell::Posix | Shell::ClewSh | Shell::Unknown => matches!(
                kw,
                "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!" | "coproc" | "{"
            ),
            Shell::PowerShell => [
                "else", "do", "try", "finally", "return", "throw", "begin", "process", "end",
            ]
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

pub(crate) fn stage_clears_pipe_walks(args: &[Arg], shell: Shell) -> bool {
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return false;
    };
    let sc = first_w.surface_cow();
    let verb = normalize_program_name_cow(&sc);
    if shell == Shell::PowerShell && is_ps_where_object(&verb) {
        return true;
    }
    if is_grep_or_rg(&verb) {
        return args[1..].iter().any(|a| {
            a.words.first().is_some_and(|w| {
                let s = w.surface_cow();
                s == "--invert-match"
                    || (s.starts_with('-') && !s.starts_with("--") && s[1..].contains('v'))
            })
        });
    }
    false
}

pub(crate) fn stage_strips_pipe_fileinfo(args: &[Arg]) -> bool {
    let is_prop_id =
        |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return false;
    };
    let sc = first_w.surface_cow();
    let verb = normalize_program_name_cow(&sc);
    if verb == "out-string" {
        return true;
    }
    if matches!(verb.as_ref(), "select" | "select-object") {
        let mut k = 1usize;
        while k < args.len() {
            let s = args[k]
                .words
                .first()
                .map(Word::surface_text)
                .unwrap_or_default();
            if let Some(opt) = s.strip_prefix('-') {
                let (name, colon_v) = match opt.split_once(':') {
                    Some((n, v)) => (n.to_ascii_lowercase(), Some(v)),
                    None => (opt.to_ascii_lowercase(), None),
                };
                if "property".starts_with(&name) || "expandproperty".starts_with(&name) {
                    if let Some(cv) = colon_v {
                        return cv.trim_matches(['\'', '"']) != "*";
                    }
                    return args
                        .get(k + 1)
                        .and_then(|a| a.words.first())
                        .is_some_and(|w| w.surface_text().trim_matches(['\'', '"']) != "*");
                }
                let takes_val = [
                    "first",
                    "last",
                    "skip",
                    "skiplast",
                    "index",
                    "skipindex",
                    "excludeproperty",
                ]
                .iter()
                .any(|f| f.starts_with(&name));
                k += if colon_v.is_none() && takes_val { 2 } else { 1 };
            } else {
                return s.trim_matches(['\'', '"']) != "*";
            }
        }
        return false;
    }
    if is_ps_foreach_object(&verb) {
        let Some(second) = args.get(1).and_then(|a| a.words.first()) else {
            return false;
        };
        if let Some(WordPart::Dynamic {
            expr: Some(body), ..
        }) = second.parts.first()
        {
            if let Some(inner_seg) = unwrap_simple_segment(body) {
                return inner_seg.args.len() == 1
                    && inner_seg.args[0].words.len() == 1
                    && crate::dotnet::split_trailing_dot_method(&inner_seg.args[0].words[0])
                        .is_some();
            }
            return false;
        }
        let s = second.surface_text();
        if let Some(opt) = s.strip_prefix('-') {
            if "membername".starts_with(&opt.to_ascii_lowercase()) {
                return args
                    .get(2)
                    .and_then(|a| a.words.first())
                    .is_some_and(|w| is_prop_id(w.surface_text().trim_matches(['\'', '"'])));
            }
            return false;
        }
        return is_prop_id(s.trim_matches(['\'', '"']));
    }
    false
}
