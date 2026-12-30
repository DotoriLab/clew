//! 읽기 도구(`readers`)의 옵션 · 묶음 · 슬래시 · `=` · `:` 값 추출 보조.

use std::collections::BTreeMap;

use clew_contracts::{ArgRole, Policy, ReaderSpec, Shell, SubReaderSpec};

use crate::expand::{strip_colon_prefix_from_word, ExpandState};
use crate::matcher::{opt_list_matches, opt_name_matches, opts_case_insensitive};
use crate::policy_index::{find_reader_indexed, find_reader_secondary_indexed};
use crate::secret_read::EffectiveReader;
use crate::secret_role::{strip_delim_prefix_from_word, strip_short_opt_head};
use crate::secret_tar::apply_relative_c_dir;
use crate::syntax::{Arg, Word};
use crate::wrap_peel::{is_option_token, split_slash_switches};

pub(crate) fn find_reader<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p ReaderSpec> {
    find_reader_indexed(policy, verb, shell)
}

pub(crate) fn find_reader_secondary<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p ReaderSpec> {
    find_reader_secondary_indexed(policy, verb, shell)
}

pub(crate) fn resolve_effective_reader<'p, 'a>(
    policy: &'p Policy,
    reader: &'p ReaderSpec,
    verb: &str,
    args: &'a [Arg],
    mut eff_state: Option<&mut ExpandState>,
) -> Option<(EffectiveReader<'p>, &'a [Arg])> {
    if reader.sub.is_empty() {
        return Some((
            EffectiveReader {
                kind: reader.kind,
                shell: &reader.shell,
                bundle: reader.bundle,
                slash: reader.slash,
                fold: reader.fold,
                first: reader.first,
                rest: reader.rest,
                last: reader.last,
                default_opt: reader.default_opt,
                opts: &reader.opts,
                key_value: &reader.key_value,
                drop_first_if: &reader.drop_first_if,
                drop_last_if: &reader.drop_last_if,
                recursive_if: &reader.recursive_if,
                needs_any: &reader.needs_any,
                pass_if: &reader.pass_if,
                force_if: &reader.force_if,
                code_opts: &reader.code_opts,
                sub_name: None,
            },
            args,
        ));
    }

    let ci = opts_case_insensitive(reader.slash, reader.fold, &reader.shell);
    let top_val_opts: &[String] = policy
        .safety
        .programs
        .get(verb)
        .map_or(&[], |p| p.value_opts.as_slice());
    let mut k = 0usize;
    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_text();
        if surf == "--" {
            return None;
        }
        if is_option_token(&surf, reader.slash) {
            if verb == "git"
                && (surf == "-C" || (surf.starts_with("-C") && !surf.starts_with("--")))
            {
                let (dir_opt, step) = if surf == "-C" {
                    (
                        args.get(k + 1)
                            .and_then(|a| a.words.first())
                            .and_then(Word::static_text),
                        if args.get(k + 1).is_some() { 2 } else { 1 },
                    )
                } else {
                    (Some(surf[2..].to_string()), 1)
                };
                if let (Some(d), Some(st)) = (dir_opt, eff_state.as_deref_mut()) {
                    apply_relative_c_dir(st, &d);
                }
                k += step;
                continue;
            }
            if !surf.contains('=')
                && (opt_list_matches(top_val_opts, &surf, ci)
                    || reader.opts.keys().any(|p| opt_name_matches(p, &surf, ci)))
            {
                k += if args.get(k + 1).is_some() { 2 } else { 1 };
                continue;
            }
            k += 1;
            continue;
        }
        break;
    }

    let sub_tok = args.get(k)?.words.first()?.surface_text();
    let mut sub_spec: &'p SubReaderSpec = reader.sub.get(&sub_tok)?;
    let mut sub_full_name = sub_tok;
    let mut next_idx = k + 1;
    while !sub_spec.sub.is_empty() {
        if let Some(next_tok) = args
            .get(next_idx)
            .and_then(|a| a.words.first())
            .map(Word::surface_text)
        {
            if let Some(deeper) = sub_spec.sub.get(&next_tok) {
                sub_full_name = format!("{sub_full_name} {next_tok}");
                sub_spec = deeper;
                next_idx += 1;
                continue;
            }
        }
        break;
    }

    Some((
        EffectiveReader {
            kind: sub_spec.kind.or(reader.kind),
            shell: &reader.shell,
            bundle: reader.bundle,
            slash: reader.slash,
            fold: reader.fold,
            first: sub_spec.first,
            rest: sub_spec.rest,
            last: sub_spec.last,
            default_opt: sub_spec.default_opt.or(reader.default_opt),
            opts: &sub_spec.opts,
            key_value: &sub_spec.key_value,
            drop_first_if: &sub_spec.drop_first_if,
            drop_last_if: &sub_spec.drop_last_if,
            recursive_if: &sub_spec.recursive_if,
            needs_any: &sub_spec.needs_any,
            pass_if: &sub_spec.pass_if,
            force_if: &sub_spec.force_if,
            code_opts: &[],
            sub_name: Some(sub_full_name),
        },
        &args[next_idx..],
    ))
}

#[derive(Default)]
pub(crate) struct ReaderOptAcc {
    pub seen_flags: Vec<String>,
    pub opt_role_words: Vec<(Word, ArgRole, String)>,
    pub code_words: Vec<Word>,
    pub unknown_opt_next: Vec<usize>,
}

pub(crate) struct ReaderOptCursor<'a> {
    pub args: &'a [Arg],
    pub k: usize,
    pub surf: &'a str,
    pub first_w: &'a Word,
    pub allow_ps_colon: bool,
    pub ci: bool,
    pub pos_len: usize,
}

pub(crate) fn scan_one_reader_opt(
    verb: &str,
    eff: &EffectiveReader<'_>,
    cur: &ReaderOptCursor<'_>,
    acc: &mut ReaderOptAcc,
) -> usize {
    let ReaderOptCursor {
        args,
        k,
        surf,
        first_w,
        allow_ps_colon,
        ci,
        pos_len,
    } = *cur;
    let ReaderOptAcc {
        seen_flags,
        opt_role_words,
        code_words,
        unknown_opt_next,
    } = acc;
    let cur_arg = &args[k];
    if eff.slash && surf.starts_with('/') {
        let switches = split_slash_switches(surf);
        let mut step = 1usize;
        for (si, sw) in switches.iter().enumerate() {
            if let Some((sw_head, cv)) = sw.split_once(':') {
                let flag_key = format!("{sw_head}:");
                seen_flags.push(flag_key.clone());
                let vw = if switches.len() == 1 {
                    strip_delim_prefix_from_word(first_w, ':')
                        .unwrap_or_else(|| Word::literal(cv, false))
                } else {
                    Word::literal(cv, false)
                };
                if opt_list_matches(eff.code_opts, &flag_key, ci) {
                    code_words.push(vw);
                } else {
                    let role = lookup_opt_role(eff.opts, &flag_key, ci)
                        .unwrap_or_else(|| eff.default_opt.unwrap_or(ArgRole::Read));
                    opt_role_words.push((vw, role, sw_head.to_string()));
                }
            } else {
                seen_flags.push(sw.clone());
                let is_last_sw = si + 1 == switches.len();
                if is_last_sw && opt_list_matches(eff.code_opts, sw, ci) {
                    if let Some(na) = args.get(k + 1) {
                        code_words.extend(na.words.iter().cloned());
                        step = 2;
                    }
                } else if is_last_sw {
                    if let Some(role) = lookup_opt_role(eff.opts, sw, ci) {
                        if let Some(na) = args.get(k + 1) {
                            for w in &na.words {
                                opt_role_words.push((w.clone(), role, sw.clone()));
                            }
                            step = 2;
                        }
                    }
                }
            }
        }
        return step;
    }
    if allow_ps_colon && (surf.starts_with('-') || (!eff.slash && surf.starts_with('/'))) {
        if let Some((opt_head, colon_val)) = surf.split_once(':') {
            let flag_key = if surf.starts_with('/') {
                format!("{opt_head}:")
            } else {
                format!("{opt_head}=")
            };
            if opt_list_matches(eff.code_opts, &flag_key, ci) {
                if let Some(vw) = strip_colon_prefix_from_word(first_w) {
                    code_words.push(vw);
                }
                seen_flags.push(flag_key);
                return 1;
            }
            if let Some(role) = lookup_opt_role(eff.opts, &flag_key, ci) {
                if let Some(vw) = strip_colon_prefix_from_word(first_w) {
                    opt_role_words.push((vw, role, opt_head.to_string()));
                }
                for extra in &cur_arg.words[1..] {
                    opt_role_words.push((extra.clone(), role, opt_head.to_string()));
                }
                seen_flags.push(flag_key);
                return 1;
            }
            if !colon_val.eq_ignore_ascii_case("$false") {
                seen_flags.push(flag_key);
            }
            let def_role = eff.default_opt.unwrap_or(ArgRole::Read);
            if let Some(vw) = strip_colon_prefix_from_word(first_w) {
                opt_role_words.push((vw, def_role, opt_head.to_string()));
            }
            for extra in &cur_arg.words[1..] {
                opt_role_words.push((extra.clone(), def_role, opt_head.to_string()));
            }
            return 1;
        }
    }
    if let Some((opt_head, _)) = surf.split_once('=') {
        let flag_key = format!("{opt_head}=");
        seen_flags.push(flag_key.clone());
        if opt_list_matches(eff.code_opts, &flag_key, ci) {
            if let Some(vw) = strip_delim_prefix_from_word(first_w, '=') {
                code_words.push(vw);
            }
        } else if let Some(vw) = strip_delim_prefix_from_word(first_w, '=') {
            let role = lookup_opt_role(eff.opts, &flag_key, ci)
                .unwrap_or_else(|| eff.default_opt.unwrap_or(ArgRole::Read));
            opt_role_words.push((vw, role, opt_head.to_string()));
        }
        return 1;
    }
    if opt_list_matches(eff.code_opts, surf, ci) {
        seen_flags.push(surf.to_string());
        if let Some(next_arg) = args.get(k + 1) {
            code_words.extend(next_arg.words.iter().cloned());
            return 2;
        }
        return 1;
    }
    if let Some((pat_key, role)) = lookup_opt_entry(eff.opts, surf, ci) {
        seen_flags.push(surf.to_string());
        // 명세 3.4절 예외 8번: `jq`의 2-인자 옵션은 앞 값(변수명)을 `skip`, 뒤 값을 `opts`의 역할로 본다.
        if verb == "jq" && is_jq_two_value_opt(pat_key, ci) {
            let Some(arg1) = args.get(k + 1) else {
                return 1;
            };
            for w in &arg1.words {
                opt_role_words.push((w.clone(), ArgRole::Skip, surf.to_string()));
            }
            let Some(arg2) = args.get(k + 2) else {
                return 2;
            };
            for w in &arg2.words {
                opt_role_words.push((w.clone(), role, surf.to_string()));
            }
            return 3;
        }
        if let Some(next_arg) = args.get(k + 1) {
            for w in &next_arg.words {
                opt_role_words.push((w.clone(), role, surf.to_string()));
            }
            return 2;
        }
        return 1;
    }
    if matches_exact_reader_flag(eff, surf, ci) {
        seen_flags.push(surf.to_string());
        return 1;
    }
    if eff.bundle && surf.starts_with('-') && !surf.starts_with("--") && surf.len() > 2 {
        let body = &surf[1..];
        let (mut step, mut matched_val) = (1usize, false);
        for (ci_pos, ch) in body.char_indices() {
            if !ch.is_ascii_alphanumeric() {
                break;
            }
            let single = format!("-{ch}");
            let rest = &body[ci_pos + ch.len_utf8()..];
            if opt_list_matches(eff.code_opts, &single, ci) {
                seen_flags.push(single);
                if !rest.is_empty() {
                    code_words.push(Word::literal(rest, false));
                } else if let Some(na) = args.get(k + 1) {
                    code_words.extend(na.words.iter().cloned());
                    step = 2;
                }
                matched_val = true;
                break;
            }
            if let Some(role) = lookup_opt_role(eff.opts, &single, ci) {
                seen_flags.push(single.clone());
                if !rest.is_empty() {
                    opt_role_words.push((Word::literal(rest, false), role, single));
                } else if let Some(na) = args.get(k + 1) {
                    for w in &na.words {
                        opt_role_words.push((w.clone(), role, single.clone()));
                    }
                    step = 2;
                }
                matched_val = true;
                break;
            }
            seen_flags.push(single);
        }
        if !matched_val {
            push_unresolved_short_attached(first_w, surf, opt_role_words);
            if eff.default_opt.is_some() {
                unknown_opt_next.push(pos_len);
            }
        }
        return step;
    }
    push_unresolved_short_attached(first_w, surf, opt_role_words);
    seen_flags.push(surf.to_string());
    if eff.default_opt.is_some() {
        unknown_opt_next.push(pos_len);
    }
    1
}

/// 명세 3.5절: 표의 값 옵션으로 풀리지 않은 짧은 옵션 토큰은 `-`와 첫 글자를 뗀 나머지를 `skip`으로 본다.
fn push_unresolved_short_attached(
    first_w: &Word,
    surf: &str,
    opt_role_words: &mut Vec<(Word, ArgRole, String)>,
) {
    if !surf.starts_with('-') || surf.starts_with("--") {
        return;
    }
    let mut chars = surf[1..].chars();
    let Some(first_ch) = chars.next() else {
        return;
    };
    if chars.next().is_none() {
        return;
    }
    let head = format!("-{first_ch}");
    if let Some(rem_w) = strip_short_opt_head(first_w) {
        opt_role_words.push((rem_w, ArgRole::Skip, head));
    }
}

pub(crate) fn lookup_opt_entry<'a>(
    opts: &'a BTreeMap<String, ArgRole>,
    cand: &str,
    ci: bool,
) -> Option<(&'a str, ArgRole)> {
    opts.iter()
        .find(|(pat, _)| opt_name_matches(pat, cand, ci))
        .map(|(pat, &role)| (pat.as_str(), role))
}

fn lookup_opt_role(opts: &BTreeMap<String, ArgRole>, cand: &str, ci: bool) -> Option<ArgRole> {
    lookup_opt_entry(opts, cand, ci).map(|(_, role)| role)
}

fn is_jq_two_value_opt(pat_key: &str, ci: bool) -> bool {
    [
        "--arg",
        "--argjson",
        "--slurpfile",
        "--rawfile",
        "--argfile",
    ]
    .iter()
    .any(|full| opt_name_matches(pat_key, full, ci))
}

fn matches_exact_reader_flag(eff: &EffectiveReader<'_>, surf: &str, ci: bool) -> bool {
    [
        eff.drop_first_if,
        eff.drop_last_if,
        eff.recursive_if,
        eff.needs_any,
        eff.pass_if,
        eff.force_if,
    ]
    .iter()
    .any(|list| opt_list_matches(list, surf, ci))
}

pub(crate) fn reader_is_enabled(
    verb: &str,
    eff: &EffectiveReader<'_>,
    seen_flags: &[String],
    positionals: &[&Arg],
    ci: bool,
) -> bool {
    let forced = !eff.force_if.is_empty()
        && seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.force_if, f, ci));
    if forced {
        return true;
    }
    if !eff.pass_if.is_empty()
        && seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.pass_if, f, ci))
    {
        return false;
    }
    if !eff.needs_any.is_empty()
        && !seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.needs_any, f, ci))
    {
        return verb == "git"
            && eff.sub_name.as_deref() == Some("cat-file")
            && positionals
                .first()
                .and_then(|a| a.words.first())
                .is_some_and(|w| w.surface_text().eq_ignore_ascii_case("blob"));
    }
    true
}
