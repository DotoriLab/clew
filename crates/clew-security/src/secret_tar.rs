//! `tar` 전용 해석(예외 4번), `git` 리비전 · 줄 범위 경로(예외 5번), 링크 생성 조건(예외 7번), `@파일` · `file:` 추출.

use clew_contracts::{ArgRole, Policy, Shell};

use crate::expand::ExpandState;
use crate::matcher::{opt_name_matches, opts_case_insensitive};
use crate::path_norm::{is_absolute_path, join_and_normalize, normalize_lexical_path};
use crate::secret_name::{check_secret_dir_with_cwd, include_hits_walk_samples};
use crate::secret_read::{check_word_with_role, find_reader, RoleCheckOpts};
use crate::secret_read_opt::{
    lookup_opt_entry, resolve_effective_reader, scan_one_reader_opt, ReaderOptAcc, ReaderOptCursor,
};
use crate::syntax::{Arg, Word};
use crate::wrap::{is_option_token, EvalOut};
use crate::WalkRequest;

const TAR_CREATE_LONG: &[&str] = &[
    "--cr[eate]",
    "--ap[pend]",
    "--up[date]",
    "--conc[atenate]",
    "--ca[tenate]",
];

/// 명세 3.4절 예외 4번: `tar`는 만드는 모드(`c`·`r`·`u`·`A` 및 긴 줄임)에서만 `-f`가 `write_dest`이고 `walks`·`paths.dirs`를 본다.
pub(crate) fn check_tar_segment<'p>(
    policy: &'p Policy,
    args: &[Arg],
    shell: Shell,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let Some(reader_spec) = find_reader(policy, "tar", shell) else {
        return;
    };
    let Some((eff, _)) = resolve_effective_reader(policy, reader_spec, "tar", args, None) else {
        return;
    };
    let ci = opts_case_insensitive(eff.slash, eff.fold, eff.shell);

    let mut is_create = false;
    let mut tacc = TarOptAcc::default();
    let mut targets: Vec<(Option<String>, &Arg)> = Vec::new();
    let (mut in_opts, mut k) = (true, 0usize);

    if let Some(first_w) = args.first().and_then(|a| a.words.first()) {
        let s = first_w.surface_text();
        if !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphabetic()) {
            is_create |= s.contains(['c', 'r', 'u', 'A']);
            k = 1;
            for ch in s.chars() {
                if k >= args.len() {
                    break;
                }
                let mut buf = [0u8; 8];
                buf[0] = b'-';
                let clen = ch.encode_utf8(&mut buf[1..]).len();
                let single = std::str::from_utf8(&buf[..1 + clen]).unwrap_or("");
                if let Some((pat_key, role)) = lookup_opt_entry(eff.opts, single, ci) {
                    if let Some(val_arg) = args.get(k) {
                        k += 1;
                        for vw in &val_arg.words {
                            tacc.record(pat_key, role, vw.clone());
                        }
                    }
                }
            }
        }
    }

    let mut seen_flags = Vec::new();
    let mut unknown_next = Vec::new();
    while k < args.len() {
        let cur_arg = &args[k];
        let Some(w) = cur_arg.words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_text();
        if !in_opts {
            targets.push((tacc.cur_c.clone(), cur_arg));
            k += 1;
            continue;
        }
        if surf == "--" {
            in_opts = false;
            k += 1;
            continue;
        }
        if is_option_token(&surf, eff.slash) {
            if surf.starts_with("--") {
                if TAR_CREATE_LONG
                    .iter()
                    .any(|p| opt_name_matches(p, &surf, ci))
                {
                    is_create = true;
                }
            } else {
                for ch in surf[1..].chars() {
                    if !ch.is_ascii_alphanumeric() {
                        break;
                    }
                    if matches!(ch, 'c' | 'r' | 'u' | 'A') {
                        is_create = true;
                    }
                    let mut buf = [0u8; 8];
                    buf[0] = b'-';
                    let clen = ch.encode_utf8(&mut buf[1..]).len();
                    let single = std::str::from_utf8(&buf[..1 + clen]).unwrap_or("");
                    if lookup_opt_entry(eff.opts, single, ci).is_some() {
                        break;
                    }
                }
            }
            let mut scan_acc = ReaderOptAcc {
                seen_flags: std::mem::take(&mut seen_flags),
                opt_role_words: Vec::new(),
                code_words: Vec::new(),
                unknown_opt_next: std::mem::take(&mut unknown_next),
            };
            let step = scan_one_reader_opt(
                "tar",
                &eff,
                &ReaderOptCursor {
                    args,
                    k,
                    surf: &surf,
                    first_w: w,
                    allow_ps_colon: false,
                    ci,
                    pos_len: targets.len(),
                },
                &mut scan_acc,
            );
            seen_flags = scan_acc.seen_flags;
            unknown_next = scan_acc.unknown_opt_next;
            for (vw, role, opt_name) in scan_acc.opt_role_words {
                tacc.record(&opt_name, role, vw);
            }
            k += step;
            continue;
        }
        targets.push((tacc.cur_c.clone(), cur_arg));
        k += 1;
    }

    let archive_is_stdout = is_create && (!tacc.has_f || tacc.f_is_stdout);
    for (c_dir, ow, mut role, is_f) in tacc.tar_opts {
        if is_create && is_f {
            role = ArgRole::WriteDest;
        }
        let mut t_state = state.clone();
        if let Some(ref cd) = c_dir {
            apply_relative_c_dir(&mut t_state, cd);
        }
        check_word_with_role(
            policy,
            &ow,
            RoleCheckOpts {
                role,
                is_git: false,
                suppress_ambiguous_walk: archive_is_stdout,
                verb_opt: Some("tar"),
            },
            &t_state,
            out,
        );
    }

    let rest_role = eff.rest.unwrap_or(ArgRole::Read);
    for (c_dir, pos_arg) in targets {
        let mut t_state = state.clone();
        if let Some(ref cd) = c_dir {
            apply_relative_c_dir(&mut t_state, cd);
        }
        for target_w in &pos_arg.words {
            if is_create {
                check_secret_dir_word(policy, target_w, &t_state, "secret-dir", out);
            }
            check_word_with_role(
                policy,
                target_w,
                RoleCheckOpts {
                    role: rest_role,
                    is_git: false,
                    suppress_ambiguous_walk: archive_is_stdout,
                    verb_opt: Some("tar"),
                },
                &t_state,
                out,
            );
            if archive_is_stdout && include_hits_walk_samples(policy, &[]) {
                for ew in t_state.expand_word(target_w, policy.safety.limits.max_value_bytes, false)
                {
                    if let Some(p) = ew.as_static() {
                        if let Some(resolved) = resolve_walk_dir(&t_state, &p) {
                            out.push_walk(WalkRequest {
                                dir: resolved,
                                recursive: true,
                                include: Vec::new(),
                                exclude: tacc.excludes.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct TarOptAcc {
    cur_c: Option<String>,
    has_f: bool,
    f_is_stdout: bool,
    excludes: Vec<String>,
    tar_opts: Vec<(Option<String>, Word, ArgRole, bool)>,
}

impl TarOptAcc {
    fn record(&mut self, opt_name: &str, role: ArgRole, vw: Word) {
        let is_f = opt_name == "-f" || opt_name_matches("--f[ile]", opt_name, false);
        if is_f {
            self.has_f = true;
            self.f_is_stdout = vw.surface_text() == "-";
        } else if opt_name == "-C" || (role == ArgRole::Name && opt_name.starts_with("--d")) {
            self.cur_c = Some(vw.surface_text());
        } else if role == ArgRole::Name
            && opt_name.starts_with("--exc")
            && !opt_name.contains("from")
        {
            self.excludes.push(vw.surface_text());
        }
        self.tar_opts.push((self.cur_c.clone(), vw, role, is_f));
    }
}

pub(crate) fn apply_relative_c_dir(state: &mut ExpandState, cd: &str) {
    let with_tilde = state.expand_tilde(cd);
    let norm = normalize_lexical_path(&with_tilde, state.workspace_has_drive);
    if is_absolute_path(&norm) {
        state.cwd = Some(norm.clone());
        state.last_known_cwd = Some(norm);
        state.cwd_lost = false;
    } else if !state.cwd_lost {
        if let Some(ref base) = state.cwd {
            let joined = join_and_normalize(base, &norm, state.workspace_has_drive);
            state.cwd = Some(joined.clone());
            state.last_known_cwd = Some(joined);
        }
    } else if let Some(ref lk) = state.last_known_cwd {
        state.last_known_cwd = Some(join_and_normalize(lk, &norm, state.workspace_has_drive));
    }
}

/// `cwd`를 잃은 뒤의 상대 경로에는 `walks` 요청을 내지 않고, 절대 경로에만 낸다 (명세 3.6절).
pub(crate) fn resolve_walk_dir(state: &ExpandState, raw_dir: &str) -> Option<String> {
    let with_tilde = state.expand_tilde(raw_dir);
    if (raw_dir == "~" || raw_dir.starts_with("~/") || raw_dir.starts_with("~\\"))
        && state.home.is_none()
    {
        return None;
    }
    let norm = normalize_lexical_path(&with_tilde, state.workspace_has_drive);
    if is_absolute_path(&norm) {
        Some(norm)
    } else if !state.cwd_lost {
        state
            .cwd
            .as_ref()
            .map(|base| join_and_normalize(base, &norm, state.workspace_has_drive))
    } else {
        None
    }
}

pub(crate) fn check_secret_dir_word<'p>(
    policy: &'p Policy,
    word: &Word,
    state: &ExpandState,
    rule_id: &'static str,
    out: &mut EvalOut<'p>,
) {
    let name_cwd = state.name_cwd_fallback();
    for ew in state.expand_word(word, policy.safety.limits.max_value_bytes, true) {
        if let Some(s) = ew.to_secret_probe_string() {
            if let Some(hit) =
                check_secret_dir_with_cwd(policy, &s, name_cwd, state.workspace_has_drive)
            {
                out.push_finding(
                    policy.secrets.verdict,
                    rule_id,
                    "비밀 폴더 전체의 복사 · 묶기가 차단되었습니다.",
                    &hit,
                );
            }
        }
    }
}

pub(crate) fn extract_at_read_path(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if let Some(at_pos) = s.find('@') {
        if s[..at_pos].contains("://") {
            return None;
        }
        let after = &s[at_pos + 1..];
        let path = after.split(';').next().unwrap_or(after);
        return (!path.is_empty()).then_some(path);
    }
    if let Some((_, tail)) = s.split_once("=<") {
        let path = tail.split(';').next().unwrap_or(tail);
        return (!path.is_empty()).then_some(path);
    }
    None
}

pub(crate) fn extract_file_url_path(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if s.len() >= 5 && s.as_bytes()[..5].eq_ignore_ascii_case(b"file:") {
        let after = &s[5..];
        let path = after
            .strip_prefix("///")
            .or_else(|| after.strip_prefix("//localhost/"))
            .or_else(|| after.strip_prefix("//"))
            .unwrap_or(after);
        return (!path.is_empty()).then_some(path);
    }
    extract_at_read_path(s)
}

pub(crate) fn is_git_exclude_pathspec(raw: &str) -> bool {
    let s = raw.trim().trim_matches(['\'', '"']);
    s.starts_with(":(exclude)")
        || s.starts_with(":(exclude,")
        || s.starts_with(":!")
        || s.starts_with(":^")
}

pub(crate) fn extract_git_rev_colon_path(raw: &str) -> Option<&str> {
    let s = raw.trim().trim_matches(['\'', '"']);
    if is_git_exclude_pathspec(s) {
        return None;
    }
    if let Some(rest) = s.strip_prefix(':') {
        let p = if matches!(rest.as_bytes(), [b'0'..=b'3', b':', ..]) {
            &rest[2..]
        } else {
            rest
        };
        return (!p.is_empty()).then_some(p);
    }
    if matches!(s.as_bytes(), [b, b':', b'/' | b'\\', ..] if b.is_ascii_alphabetic()) {
        return None;
    }
    s.split_once(':').map(|(_, p)| p).filter(|p| !p.is_empty())
}

pub(crate) fn extract_git_line_range_path(raw: &str) -> Option<&str> {
    let s = raw.trim().trim_matches(['\'', '"']);
    let (left, right) = s.rsplit_once(':')?;
    let file = if left.len() >= 2
        && left.as_bytes()[left.len() - 2] == b':'
        && left.as_bytes()[left.len() - 1].is_ascii_alphabetic()
        && right.starts_with(['/', '\\'])
    {
        s.get(left.len() - 1..).unwrap_or(right)
    } else {
        right
    };
    (!file.is_empty()).then_some(file)
}

/// 명세 3.4절 예외 7번: `New-Item` · `ni` 링크 타입 검사.
pub(crate) fn has_ps_link_item_type(args: &[Arg]) -> bool {
    let is_link_val = |v: &str| {
        matches!(
            v.trim_matches(['\'', '"']).to_ascii_lowercase().as_str(),
            "hardlink" | "symboliclink" | "junction"
        )
    };
    let mut k = 0usize;
    while k < args.len() {
        let s = args[k]
            .words
            .first()
            .map(Word::surface_cow)
            .unwrap_or_default();
        if let Some(opt_body) = s.strip_prefix('-') {
            if let Some((name, val)) = opt_body.split_once([':', '=']) {
                let low = name.to_ascii_lowercase();
                if (!low.is_empty() && "itemtype".starts_with(&low)) || low == "type" {
                    return is_link_val(val);
                }
            } else {
                let low = opt_body.to_ascii_lowercase();
                if (!low.is_empty() && "itemtype".starts_with(&low)) || low == "type" {
                    return args
                        .get(k + 1)
                        .and_then(|a| a.words.first())
                        .is_some_and(|w| is_link_val(&w.surface_cow()));
                }
            }
        }
        k += 1;
    }
    false
}

pub(crate) fn has_fsutil_hardlink(args: &[Arg]) -> bool {
    args.iter().any(|a| {
        a.words
            .first()
            .is_some_and(|w| w.surface_cow().eq_ignore_ascii_case("hardlink"))
    })
}
