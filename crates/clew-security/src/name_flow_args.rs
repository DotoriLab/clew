//! 명세 3.5절 "이름이 흐르는 길"의 인자 · 단어 · 리다이렉션 이름 추출 및 래퍼 벗기기 보조.

use clew_contracts::{Policy, Shell};

use crate::expand::{
    strip_colon_prefix_from_word, ExpandState, ExpandedWord, FlowItem, ResolvedVal, DYN_PLACEHOLDER,
};
use crate::matcher::is_fd_verb;
use crate::name_flow_ps::probe_to_resolved_val;
pub(crate) use crate::name_flow_ps_stage::{parse_and_eval_names, try_peel_wrapper_for_flow};
use crate::pipe_emit::{eval_node_names, push_flow_item, push_flow_item_pol};
use crate::secret_role::strip_delim_prefix_from_word;
use crate::secret_tar::is_git_exclude_pathspec;
use crate::syntax::{Arg, Redir, RedirKind, Word, WordPart};

pub(crate) struct EmitScanSpec<'a> {
    pub policy: &'a Policy,
    pub verb: &'a str,
    pub shell: Shell,
    pub ps_emit: bool,
    pub file_info: bool,
    pub depth: usize,
}

pub(crate) fn collect_unknown_or_emit_args(
    spec: &EmitScanSpec<'_>,
    rest: &[Arg],
    state: &ExpandState,
) -> Vec<FlowItem> {
    let (policy, verb, shell, ps_emit) = (spec.policy, spec.verb, spec.shell, spec.ps_emit);
    let mut out = Vec::new();
    let max_b = policy.safety.limits.max_value_bytes;
    let is_ps = shell == Shell::PowerShell || ps_emit;
    let is_cmd = shell == Shell::Cmd;
    let is_join_path = verb == "join-path";
    let mut join_slots: Vec<Vec<String>> = Vec::new();
    let (mut k, mut neg, mut in_opts) = (0usize, false, true);

    while k < rest.len() {
        let Some(w) = rest[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if in_opts && surf == "--" && !is_ps && !is_cmd {
            in_opts = false;
            k += 1;
            continue;
        }
        if verb == "find" && matches!(surf.as_ref(), "!" | "-not") {
            neg = !neg;
            k += 1;
            continue;
        }
        if verb == "find"
            && matches!(
                surf.as_ref(),
                "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-iwholename"
            )
        {
            let pruned = rest
                .get(k + 2)
                .and_then(|a| a.words.first())
                .is_some_and(|pw| pw.surface_cow() == "-prune")
                && rest
                    .get(k + 3)
                    .and_then(|a| a.words.first())
                    .is_some_and(|ow| matches!(ow.surface_cow().as_ref(), "-o" | "-or"));
            k += if neg || pruned { 2 } else { 1 };
            neg = false;
            continue;
        }
        neg = false;

        if in_opts && ((surf.starts_with('-') && surf != "-") || (is_cmd && surf.starts_with('/')))
        {
            if is_ps && is_ps_outvariable_flag(&surf) {
                k += if surf.contains(':') { 1 } else { 2 };
                continue;
            }
            if let Some((opt_h, _)) = surf
                .split_once('=')
                .or_else(|| is_ps.then(|| surf.split_once(':')).flatten())
            {
                if !is_exclude_opt_name(verb, opt_h, is_ps) {
                    let delim = if surf.contains('=') { '=' } else { ':' };
                    if let Some(vw) = strip_delim_prefix_from_word(w, delim).or_else(|| {
                        (delim == ':')
                            .then(|| strip_colon_prefix_from_word(w))
                            .flatten()
                    }) {
                        collect_word_into_flow(
                            spec,
                            &vw,
                            is_join_path,
                            &mut join_slots,
                            state,
                            &mut out,
                        );
                    }
                }
                k += 1;
                continue;
            }
            if is_fd_verb(verb) && surf.starts_with("-E") && surf.len() > 2 {
                k += 1;
                continue;
            }
            if is_exclude_opt_name(verb, &surf, is_ps) {
                k += 2;
                continue;
            }
            if is_join_path && is_join_path_val_opt(&surf) {
                if let Some(na) = rest.get(k + 1) {
                    for ew in &na.words {
                        collect_word_into_flow(spec, ew, true, &mut join_slots, state, &mut out);
                    }
                    k += 2;
                    continue;
                }
            }
            k += 1;
            continue;
        }

        for elem_w in &rest[k].words {
            collect_word_into_flow(spec, elem_w, is_join_path, &mut join_slots, state, &mut out);
        }
        k += 1;
    }

    if is_join_path && !join_slots.is_empty() {
        let mut joined_out = Vec::new();
        let mut combos: Vec<String> = vec![String::new()];
        for slot in &join_slots {
            let mut next = Vec::new();
            'jc: for base in &combos {
                for seg in slot {
                    if next.len() >= crate::pipe_emit::MAX_FLOW_ITEMS {
                        break 'jc;
                    }
                    let combined = if base.is_empty() {
                        seg.clone()
                    } else {
                        format!("{base}/{seg}")
                    };
                    if combined.len() <= max_b && !next.contains(&combined) {
                        next.push(combined);
                    }
                }
            }
            combos = next;
        }
        for joined in combos {
            push_flow_item_pol(
                &mut joined_out,
                FlowItem {
                    val: probe_to_resolved_val(&joined),
                    ps_emit: true,
                    file_info: false,
                },
                policy,
                state.name_cwd_fallback(),
            );
        }
        return joined_out;
    }
    out
}

fn is_join_path_val_opt(surf: &str) -> bool {
    let Some(body) = surf.strip_prefix('-') else {
        return false;
    };
    let low = body.to_ascii_lowercase();
    !low.is_empty()
        && ("path".starts_with(&low)
            || "childpath".starts_with(&low)
            || "additionalchildpath".starts_with(&low))
}

fn collect_word_into_flow(
    spec: &EmitScanSpec<'_>,
    word: &Word,
    is_join_path: bool,
    join_slots: &mut Vec<Vec<String>>,
    state: &ExpandState,
    out: &mut Vec<FlowItem>,
) {
    if !is_join_path && out.len() >= crate::pipe_emit::MAX_FLOW_ITEMS {
        if let Some(lit) = word.as_single_lit() {
            if !lit.contains(DYN_PLACEHOLDER)
                && !lit.starts_with('~')
                && !crate::secret_name::might_be_secret_token(
                    spec.policy,
                    lit,
                    state.name_cwd_fallback(),
                )
            {
                return;
            }
        }
    }
    let items = eval_word_flow(spec.policy, word, state, spec.depth + 1);
    if is_join_path {
        let mut slot_probes: Vec<String> = items
            .iter()
            .filter_map(flow_item_probe)
            .map(|p| p.trim_end_matches(['/', '\\']).to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !join_slots.is_empty() {
            for s in &mut slot_probes {
                let clean = s.trim_start_matches(['/', '\\']).to_string();
                *s = clean;
            }
        }
        if slot_probes.is_empty() {
            slot_probes.push(DYN_PLACEHOLDER.to_string());
        }
        join_slots.push(slot_probes);
        return;
    }
    for mut it in items {
        if let Some(p) = flow_item_probe(&it) {
            if is_excluded_arg_value(&p) {
                continue;
            }
        }
        it.ps_emit |= spec.ps_emit;
        it.file_info |= spec.file_info;
        push_flow_item_pol(out, it, spec.policy, state.name_cwd_fallback());
    }
}

/// 단일 단어(`Word`)를 비밀 흐름 규칙(`for_secret = true`)으로 풀어 `FlowItem` 목록을 만든다.
pub(crate) fn eval_word_flow(
    policy: &Policy,
    word: &Word,
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    if word.parts.len() == 1 {
        if let WordPart::Var {
            name,
            case_insensitive,
            quoted: false,
        } = &word.parts[0]
        {
            if let Some(slot) = state.lookup_var(name, *case_insensitive) {
                if !slot.flow_items.is_empty() {
                    return slot.flow_items;
                }
            }
        }
        if let WordPart::Dynamic {
            expr: Some(body),
            quoted: false,
        } = &word.parts[0]
        {
            return eval_node_names(policy, body, state, depth);
        }
        if let WordPart::CommandSubst {
            body,
            quoted: false,
            ..
        } = &word.parts[0]
        {
            return eval_node_names(policy, body, state, depth);
        }
    }
    let mut out = Vec::new();
    let (expanded, cast_fi) = state.expand_word_secret_with_meta(policy, word, depth);
    for ew in expanded {
        let Some(probe) = ew.to_secret_probe_string() else {
            continue;
        };
        let with_tilde = if ew.starts_with_unquoted_tilde {
            state.expand_tilde(&probe)
        } else {
            probe
        };
        let val = probe_to_resolved_val(&with_tilde);
        if val != ResolvedVal::Dynamic {
            push_flow_item(
                &mut out,
                FlowItem {
                    val,
                    ps_emit: state.shell == Shell::PowerShell,
                    file_info: cast_fi,
                },
            );
        }
    }
    out
}

pub(crate) fn eval_arg_flow(
    policy: &Policy,
    arg: &Arg,
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    let mut out = Vec::new();
    for w in &arg.words {
        for it in eval_word_flow(policy, w, state, depth) {
            push_flow_item(&mut out, it);
        }
    }
    out
}

/// `read`에 연결된 리다이렉션(`<<<`, `< <(...)`)에서 흘러오는 이름 목록을 구한다.
pub(crate) fn eval_redir_input_names(
    policy: &Policy,
    redirs: &[Redir],
    state: &ExpandState,
    depth: usize,
) -> Vec<FlowItem> {
    let mut out = Vec::new();
    for r in redirs {
        match r.kind {
            RedirKind::HereString => {
                for it in eval_word_flow(policy, &r.target, state, depth + 1) {
                    if let Some(p) = flow_item_probe(&it) {
                        for tok in p.split_whitespace() {
                            push_flow_item(
                                &mut out,
                                FlowItem {
                                    val: probe_to_resolved_val(tok),
                                    ps_emit: false,
                                    file_info: false,
                                },
                            );
                        }
                    }
                    push_flow_item(&mut out, it);
                }
            }
            RedirKind::ProcSubstRead => {
                for p in &r.target.parts {
                    if let WordPart::ProcSubst { body, .. } | WordPart::CommandSubst { body, .. } =
                        p
                    {
                        for it in eval_node_names(policy, body, state, depth + 1) {
                            push_flow_item(&mut out, it);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub(crate) fn flow_item_probe(item: &FlowItem) -> Option<String> {
    match &item.val {
        ResolvedVal::Static(s) => (!s.is_empty()).then(|| s.clone()),
        ResolvedVal::Pieces(pcs) => ExpandedWord {
            pieces: pcs.clone(),
            has_unquoted_glob: false,
            starts_with_unquoted_tilde: false,
        }
        .to_secret_probe_string(),
        ResolvedVal::Dynamic => None,
    }
}

fn is_exclude_opt_name(verb: &str, opt: &str, is_ps: bool) -> bool {
    if is_fd_verb(verb) && opt == "-E" {
        return true;
    }
    if verb == "ls" && opt == "-I" {
        return true;
    }
    let low = opt.to_ascii_lowercase();
    if is_ps && low.starts_with("-exc") && "-exclude".starts_with(&low) {
        return true;
    }
    ["exclude", "ignore", "hide", "skip"]
        .iter()
        .any(|kw| low.contains(kw))
}

pub(crate) fn is_ps_outvariable_flag(surf: &str) -> bool {
    let Some(body) = surf.strip_prefix('-') else {
        return false;
    };
    let head = body.split(':').next().unwrap_or(body).to_ascii_lowercase();
    head == "ov" || (head.len() >= 4 && "outvariable".starts_with(&head))
}

fn is_excluded_arg_value(val: &str) -> bool {
    val.starts_with('!') || is_git_exclude_pathspec(val)
}
