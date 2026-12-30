//! `secrets.json`의 읽기 도구(`readers`) 탐색, 유효 명세 해석, 위치 인자 및 이름 바꾸기 추적.

use std::borrow::Cow;
use std::collections::BTreeMap;

use clew_contracts::{ArgRole, Policy, ReaderKind, Shell};

use crate::expand::ExpandState;
use crate::matcher::{is_powershell_only, opt_list_matches, opts_case_insensitive};
use crate::secret_code::{check_code_quotes_in_word, check_code_word};
pub(crate) use crate::secret_read_opt::{find_reader, find_reader_secondary};
use crate::secret_read_opt::{
    reader_is_enabled, resolve_effective_reader, scan_one_reader_opt, ReaderOptAcc, ReaderOptCursor,
};
use crate::secret_role::{
    check_reader_include_opt, collect_renamed_secrets, is_non_path_search_token,
    is_ps_source_path_opt, is_recursive_dir_copy, split_posix_copy_brace_backup,
    strip_delim_prefix_from_word, word_hits_any_secret,
};
pub(crate) use crate::secret_role::{check_redir_secrets, check_word_with_role, RoleCheckOpts};
use crate::secret_tar::{
    check_secret_dir_word, check_tar_segment, extract_git_line_range_path,
    extract_git_rev_colon_path, has_fsutil_hardlink, has_ps_link_item_type,
};
use crate::syntax::{Arg, Word};
use crate::walks::{emit_find_exec_walks, emit_reader_walks, is_reader_walk_active, ReaderWalkCtx};
use crate::wrap::EvalOut;
use crate::wrap_peel::is_wrapper_opt_token;

pub(crate) struct EffectiveReader<'p> {
    pub kind: Option<ReaderKind>,
    pub shell: &'p [Shell],
    pub bundle: bool,
    pub slash: bool,
    pub fold: bool,
    pub first: Option<ArgRole>,
    pub rest: Option<ArgRole>,
    pub last: Option<ArgRole>,
    pub default_opt: Option<ArgRole>,
    pub opts: &'p BTreeMap<String, ArgRole>,
    pub key_value: &'p BTreeMap<String, ArgRole>,
    pub drop_first_if: &'p [String],
    pub drop_last_if: &'p [String],
    pub recursive_if: &'p [String],
    pub needs_any: &'p [String],
    pub pass_if: &'p [String],
    pub force_if: &'p [String],
    pub code_opts: &'p [String],
    pub sub_name: Option<String>,
}

pub(crate) fn check_reader_segment<'p>(
    policy: &'p Policy,
    verb: &str,
    args: &[Arg],
    shell: Shell,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    if verb == "tar" {
        check_tar_segment(policy, args, shell, state, out);
        return;
    }
    let Some(reader_spec) = find_reader(policy, verb, shell) else {
        return;
    };
    if reader_spec.kind == Some(ReaderKind::Emit) && verb != "find" {
        return;
    }
    let mut eff_override = None;
    let (eff, rem_args) = if reader_spec.sub.is_empty() {
        let Some(pair) = resolve_effective_reader(policy, reader_spec, verb, args, None) else {
            return;
        };
        pair
    } else {
        let mut st = state.clone();
        let Some(pair) = resolve_effective_reader(policy, reader_spec, verb, args, Some(&mut st))
        else {
            return;
        };
        eff_override = Some(st);
        pair
    };
    if (matches!(verb, "new-item" | "ni") && !has_ps_link_item_type(rem_args))
        || (verb == "fsutil" && !has_fsutil_hardlink(rem_args))
    {
        return;
    }
    eval_effective_reader(
        policy,
        ReaderCall {
            verb,
            eff: &eff,
            args: rem_args,
            shell,
        },
        state,
        eff_override.as_ref(),
        out,
    );
}

struct ReaderCall<'a, 'p> {
    verb: &'a str,
    eff: &'a EffectiveReader<'p>,
    args: &'a [Arg],
    shell: Shell,
}

fn eval_effective_reader<'p>(
    policy: &'p Policy,
    call: ReaderCall<'_, 'p>,
    orig_state: &mut ExpandState,
    eff_override: Option<&ExpandState>,
    out: &mut EvalOut<'p>,
) {
    let ReaderCall {
        verb,
        eff,
        args,
        shell,
    } = call;
    let eff_state: &ExpandState = eff_override.unwrap_or(&*orig_state);
    if verb == "find" {
        emit_find_exec_walks(policy, args, eff_state, out);
        return;
    }
    if eff.kind == Some(ReaderKind::Emit) {
        return;
    }
    let ci = opts_case_insensitive(eff.slash, eff.fold, eff.shell);
    let no_dd = eff.slash || is_powershell_only(eff.shell);
    let allow_ps_colon = shell == Shell::PowerShell || eff.fold || is_powershell_only(eff.shell);
    let has_slash_opts = eff.slash
        || eff.opts.keys().any(|k| k.starts_with('/'))
        || eff.code_opts.iter().any(|k| k.starts_with('/'));

    let mut acc = ReaderOptAcc::default();
    let mut positionals: Vec<&Arg> = Vec::with_capacity(args.len());
    let (mut in_opts, mut k) = (true, 0usize);

    while k < args.len() {
        let cur_arg = &args[k];
        let Some(first_w) = cur_arg.words.first() else {
            k += 1;
            continue;
        };
        let surf: Cow<'_, str> = match first_w.as_single_lit() {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(first_w.surface_text()),
        };
        if in_opts && !no_dd && surf == "--" {
            in_opts = false;
            k += 1;
            continue;
        }
        if !eff.key_value.is_empty() {
            if let Some((kv_k, _)) = surf.split_once('=') {
                if let Some((_, &role)) = eff.key_value.iter().find(|(pat, _)| {
                    if ci {
                        pat.eq_ignore_ascii_case(kv_k)
                    } else {
                        pat.as_str() == kv_k
                    }
                }) {
                    if let Some(vw) = strip_delim_prefix_from_word(first_w, '=') {
                        acc.opt_role_words.push((vw, role, kv_k.to_string()));
                    }
                    k += 1;
                    continue;
                }
            }
        }
        if in_opts && is_wrapper_opt_token(&surf, eff.slash, has_slash_opts) {
            k += scan_one_reader_opt(
                verb,
                eff,
                &ReaderOptCursor {
                    args,
                    k,
                    surf: &surf,
                    first_w,
                    allow_ps_colon,
                    ci,
                    pos_len: positionals.len(),
                },
                &mut acc,
            );
            continue;
        }
        positionals.push(cur_arg);
        k += 1;
    }

    let ReaderOptAcc {
        seen_flags,
        opt_role_words,
        code_words,
        unknown_opt_next,
    } = acc;

    let brace_pair: Option<[Arg; 2]> = if !word_from_argv(&positionals)
        && matches!(shell, Shell::Posix | Shell::ClewSh)
        && eff.kind == Some(ReaderKind::Copy)
        && eff.last == Some(ArgRole::WriteDest)
        && positionals.len() == 1
        && positionals[0].words.len() == 1
        && !seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.drop_last_if, f, ci))
    {
        split_posix_copy_brace_backup(&positionals[0].words[0])
            .map(|(src_w, dst_w)| [Arg::single(src_w), Arg::single(dst_w)])
    } else {
        None
    };
    if let Some(ref pair) = brace_pair {
        positionals.clear();
        positionals.push(&pair[0]);
        positionals.push(&pair[1]);
    }

    if verb == "git" && eff.sub_name.as_deref() == Some("show") {
        for pos_arg in &positionals {
            for w in &pos_arg.words {
                if extract_git_rev_colon_path(&w.surface_text()).is_some() {
                    check_word_with_role(
                        policy,
                        w,
                        RoleCheckOpts {
                            role: ArgRole::Read,
                            is_git: true,
                            suppress_ambiguous_walk: false,
                            verb_opt: Some(verb),
                        },
                        eff_state,
                        out,
                    );
                }
            }
        }
    }

    if !reader_is_enabled(verb, eff, &seen_flags, &positionals, ci) {
        return;
    }

    for cw in &code_words {
        check_code_word(policy, cw, eff_state, out);
    }
    if eff.kind == Some(ReaderKind::Interpreter) {
        for arg in args {
            for w in &arg.words {
                check_code_quotes_in_word(policy, w, eff_state, out);
            }
        }
    }

    let is_git = verb == "git";
    let walk_active = is_reader_walk_active(verb, eff, &seen_flags, &opt_role_words, ci);
    let rec_dir_copy = is_recursive_dir_copy(verb, eff, &seen_flags, ci);

    for (ow, role, opt_name) in &opt_role_words {
        if rec_dir_copy && matches!(role, ArgRole::Read | ArgRole::DirRead) {
            check_secret_dir_word(policy, ow, eff_state, "secret-dir", out);
        }
        check_reader_include_opt(policy, verb, opt_name, ow, eff_state, out);
        if is_git && opt_name == "-L" {
            if let Some(p) = extract_git_line_range_path(&ow.surface_text()) {
                check_word_with_role(
                    policy,
                    &Word::literal(p, false),
                    RoleCheckOpts {
                        role: ArgRole::Read,
                        is_git: true,
                        suppress_ambiguous_walk: walk_active,
                        verb_opt: Some(verb),
                    },
                    eff_state,
                    out,
                );
            }
            continue;
        }
        check_word_with_role(
            policy,
            ow,
            RoleCheckOpts {
                role: *role,
                is_git,
                suppress_ambiguous_walk: walk_active,
                verb_opt: Some(verb),
            },
            eff_state,
            out,
        );
    }

    let is_cmd_copy = verb == "copy" && matches!(shell, Shell::Cmd | Shell::Posix | Shell::ClewSh);
    let copy_plus_no_dest = is_cmd_copy && positionals.len() >= 2 && {
        let prev_s = positionals[positionals.len() - 2]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        let last_s = positionals[positionals.len() - 1]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        prev_s == "+" || prev_s.ends_with('+') || last_s.starts_with('+')
    };
    let has_ps_source_opt = matches!(eff.kind, Some(ReaderKind::Copy | ReaderKind::Rename))
        && opt_role_words
            .iter()
            .any(|(_, _, opt_name)| is_ps_source_path_opt(opt_name));
    let use_first = eff.first.is_some()
        && !has_ps_source_opt
        && !seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.drop_first_if, f, ci));
    let min_pos_for_last = if has_ps_source_opt { 1 } else { 2 };
    let use_last = !copy_plus_no_dest
        && positionals.len() >= min_pos_for_last
        && eff.last.is_some()
        && !seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.drop_last_if, f, ci));

    let mut had_secret_source = false;
    let mut write_dest_words: Vec<&Word> = Vec::new();
    let can_dedup = unknown_opt_next.is_empty();
    let mut recent: [(Option<&str>, ArgRole); 16] = [(None, ArgRole::Read); 16];
    let mut r_idx = 0usize;

    for (idx, pos_arg) in positionals.iter().enumerate() {
        let role = if idx == 0 && use_first {
            eff.first.unwrap_or(ArgRole::Read)
        } else if idx + 1 == positionals.len() && use_last {
            eff.last.unwrap_or(ArgRole::Read)
        } else {
            eff.rest.unwrap_or(ArgRole::Read)
        };
        for w in &pos_arg.words {
            if can_dedup && role != ArgRole::WriteDest {
                if let Some(lit) = w.as_single_lit() {
                    if recent.iter().any(|&(p, pr)| p == Some(lit) && pr == role) {
                        continue;
                    }
                    recent[r_idx] = (Some(lit), role);
                    r_idx = (r_idx + 1) & 15;
                }
            }
            if role == ArgRole::WriteDest {
                write_dest_words.push(w);
            }
            let is_copy_or_rename_src = match eff.kind {
                Some(ReaderKind::Copy) => role == ArgRole::Read,
                Some(ReaderKind::Rename) => role != ArgRole::WriteDest,
                _ => false,
            };
            if is_copy_or_rename_src && word_hits_any_secret(policy, w, eff_state) {
                had_secret_source = true;
            }
            if rec_dir_copy && matches!(role, ArgRole::Read | ArgRole::DirRead) {
                check_secret_dir_word(policy, w, eff_state, "secret-dir", out);
            }
            if eff.kind == Some(ReaderKind::Search) {
                let ws: Cow<'_, str> = match w.as_single_lit() {
                    Some(s) => Cow::Borrowed(s),
                    None => Cow::Owned(w.surface_text()),
                };
                if is_non_path_search_token(verb, &ws) {
                    continue;
                }
            }
            check_word_with_role(
                policy,
                w,
                RoleCheckOpts {
                    role,
                    is_git,
                    suppress_ambiguous_walk: walk_active,
                    verb_opt: Some(verb),
                },
                eff_state,
                out,
            );
            if is_cmd_copy && role == ArgRole::Read && w.surface_cow().contains('+') {
                for ew in eff_state.expand_word_secret(policy, w) {
                    if let Some(probe) = ew.to_secret_probe_string() {
                        for piece in probe.split('+').filter(|p| !p.is_empty()) {
                            check_word_with_role(
                                policy,
                                &Word::from_script_token(piece),
                                RoleCheckOpts {
                                    role: ArgRole::Read,
                                    is_git: false,
                                    suppress_ambiguous_walk: walk_active,
                                    verb_opt: Some(verb),
                                },
                                eff_state,
                                out,
                            );
                        }
                    }
                }
            }
            if let Some(def_role) = eff.default_opt {
                if unknown_opt_next.contains(&idx) {
                    check_word_with_role(
                        policy,
                        w,
                        RoleCheckOpts {
                            role: def_role,
                            is_git,
                            suppress_ambiguous_walk: walk_active,
                            verb_opt: Some(verb),
                        },
                        eff_state,
                        out,
                    );
                }
            }
        }
    }

    let renamed = if let Some(kind @ (ReaderKind::Rename | ReaderKind::Copy)) = eff.kind {
        collect_renamed_secrets(
            policy,
            kind,
            &opt_role_words,
            had_secret_source,
            write_dest_words,
            eff_state,
        )
    } else {
        Vec::new()
    };

    emit_reader_walks(
        policy,
        &ReaderWalkCtx {
            verb,
            eff,
            seen_flags: &seen_flags,
            opt_role_words: &opt_role_words,
            positionals: &positionals,
            use_first,
            ci,
        },
        eff_state,
        out,
    );

    for dest_str in renamed {
        orig_state.remember_renamed_secret(&dest_str);
    }
}

fn word_from_argv(positionals: &[&Arg]) -> bool {
    positionals
        .first()
        .and_then(|a| a.words.first())
        .is_some_and(|w| w.from_argv)
}
