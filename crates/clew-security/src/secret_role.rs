//! 역할(`ArgRole`) 9종에 따른 단어 비밀 판정, 리다이렉션 읽기, 넓은 글롭 `walks`, 이름 바꾸기 원본 판별.

use clew_contracts::{ArgRole, Policy, ReaderKind};

use crate::expand::{ExpandState, DYN_PLACEHOLDER};
use crate::matcher::{
    is_grep_family, is_grep_or_rg, is_ps_get_content, is_ps_select_string, is_rg_glob_opt,
    opt_list_matches,
};
use crate::secret_name::{
    check_include_filter_secret, check_secret_dir_with_cwd, check_secret_file_with_cwd,
    check_secret_file_with_cwd_mode, check_secret_glob, GlobSecretCheck,
};
use crate::secret_read::EffectiveReader;
use crate::secret_tar::{
    extract_at_read_path, extract_file_url_path, extract_git_rev_colon_path,
    is_git_exclude_pathspec, resolve_walk_dir,
};
use crate::syntax::{Redir, RedirKind, Word, WordPart};
use crate::wrap::EvalOut;
use crate::WalkRequest;

pub(crate) fn check_redir_secrets<'p>(
    policy: &'p Policy,
    redirs: &[Redir],
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    for r in redirs {
        if r.kind == RedirKind::Read {
            check_word_with_role(
                policy,
                &r.target,
                RoleCheckOpts::plain(ArgRole::Read, None),
                state,
                out,
            );
        }
    }
}

pub(crate) fn collect_renamed_secrets<'a>(
    policy: &Policy,
    kind: ReaderKind,
    opt_role_words: &'a [(Word, ArgRole, String)],
    mut had_secret_source: bool,
    mut write_dest_words: Vec<&'a Word>,
    eff_state: &ExpandState,
) -> Vec<String> {
    for (ow, role, opt_name) in opt_role_words {
        if *role == ArgRole::WriteDest {
            write_dest_words.push(ow);
            continue;
        }
        // 명세 3.5절: 복사는 `read` 자리만, 이름 바꾸기는 원본 경로 옵션(`-Path`·`-LiteralPath`)만 원본으로 본다.
        let is_opt_source = match kind {
            ReaderKind::Copy => *role == ArgRole::Read,
            ReaderKind::Rename => *role == ArgRole::Read || is_ps_source_path_opt(opt_name),
            _ => false,
        };
        if is_opt_source && word_hits_any_secret(policy, ow, eff_state) {
            had_secret_source = true;
        }
    }
    let mut out = Vec::new();
    if had_secret_source {
        for dw in write_dest_words {
            for ew in eff_state.expand_word_secret(policy, dw) {
                if let Some(dest_str) = ew.as_static() {
                    out.push(dest_str);
                }
            }
        }
    }
    out
}

pub(crate) fn is_ps_source_path_opt(opt_name: &str) -> bool {
    let Some(body) = opt_name.strip_prefix('-') else {
        return false;
    };
    let low = body.to_ascii_lowercase();
    !low.is_empty()
        && (matches!(low.as_str(), "lp" | "pspath")
            || "path".starts_with(&low)
            || "literalpath".starts_with(&low))
}

#[derive(Clone, Copy)]
pub(crate) struct RoleCheckOpts<'a> {
    pub role: ArgRole,
    pub is_git: bool,
    pub suppress_ambiguous_walk: bool,
    pub verb_opt: Option<&'a str>,
}

impl<'a> RoleCheckOpts<'a> {
    pub(crate) const fn plain(role: ArgRole, verb_opt: Option<&'a str>) -> Self {
        Self {
            role,
            is_git: false,
            suppress_ambiguous_walk: false,
            verb_opt,
        }
    }
}

pub(crate) fn check_word_with_role<'p>(
    policy: &'p Policy,
    word: &Word,
    opts: RoleCheckOpts<'_>,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    if matches!(
        opts.role,
        ArgRole::WriteDest | ArgRole::Pattern | ArgRole::Name
    ) {
        return;
    }
    let rule_id = if opts.role == ArgRole::LinkSrc {
        "secret-link"
    } else {
        "secret-read"
    };
    let allow_bracket_glob = !word.from_argv;
    if let Some(lit) = word.as_single_lit() {
        check_single_candidate_str(policy, lit, rule_id, opts, allow_bracket_glob, state, out);
        return;
    }
    for ew in state.expand_word_secret(policy, word) {
        if let Some(raw) = ew.to_secret_probe_string() {
            check_single_candidate_str(policy, &raw, rule_id, opts, allow_bracket_glob, state, out);
        }
    }
}

fn check_single_candidate_str<'p>(
    policy: &'p Policy,
    raw: &str,
    rule_id: &'static str,
    opts: RoleCheckOpts<'_>,
    allow_bracket_glob: bool,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let RoleCheckOpts {
        role,
        is_git,
        suppress_ambiguous_walk,
        verb_opt,
    } = opts;
    if is_git && is_git_exclude_pathspec(raw) {
        return;
    }
    let candidate = match role {
        ArgRole::AtRead => match extract_at_read_path(raw) {
            Some(p) => p,
            None => return,
        },
        ArgRole::Url => match extract_file_url_path(raw) {
            Some(p) => p,
            None => return,
        },
        _ => raw,
    };
    let name_cwd = state.name_cwd_fallback();

    if role == ArgRole::LinkSrc {
        if let Some(dir_hit) =
            check_secret_dir_with_cwd(policy, candidate, name_cwd, state.workspace_has_drive)
        {
            out.push_finding(
                policy.secrets.verdict,
                "secret-link",
                "비밀 폴더의 링크 생성이 차단되었습니다.",
                &dir_hit,
            );
            return;
        }
    }
    if state.is_renamed_secret(candidate) {
        out.push_finding(
            policy.secrets.verdict,
            rule_id,
            "이름을 바꾼 비밀 파일 읽기가 차단되었습니다.",
            candidate,
        );
        return;
    }
    let include_backup = role != ArgRole::Skip;
    if let Some(hit) = check_secret_file_with_cwd_mode(
        policy,
        candidate,
        name_cwd,
        state.workspace_has_drive,
        include_backup,
    ) {
        out.push_finding(
            policy.secrets.verdict,
            rule_id,
            "비밀 파일 읽기가 차단되었습니다.",
            &hit,
        );
        return;
    }
    if is_git {
        if let Some(rev_path) = extract_git_rev_colon_path(candidate) {
            if let Some(hit) = check_secret_file_with_cwd_mode(
                policy,
                rev_path,
                name_cwd,
                state.workspace_has_drive,
                include_backup,
            ) {
                out.push_finding(
                    policy.secrets.verdict,
                    rule_id,
                    "git 리비전 안의 비밀 파일 읽기가 차단되었습니다.",
                    &hit,
                );
                return;
            }
            if let GlobSecretCheck::SecretOnly(ghit) = check_secret_glob(policy, rev_path) {
                out.push_finding(
                    policy.secrets.verdict,
                    rule_id,
                    "비밀 파일 글롭 읽기가 차단되었습니다.",
                    &ghit,
                );
                return;
            }
        }
    }
    if verb_opt == Some("tr") || (!allow_bracket_glob && !candidate.contains(['*', '?'])) {
        return;
    }
    match check_secret_glob(policy, candidate) {
        GlobSecretCheck::SecretOnly(ghit) => out.push_finding(
            policy.secrets.verdict,
            rule_id,
            "비밀 파일 글롭 읽기가 차단되었습니다.",
            &ghit,
        ),
        GlobSecretCheck::Ambiguous {
            dir_part,
            leaf_glob,
        } if !suppress_ambiguous_walk
            && role != ArgRole::Skip
            && !dir_part.contains(['*', '?', DYN_PLACEHOLDER])
            && (!allow_bracket_glob || !dir_part.contains('[')) =>
        {
            let raw_d = if dir_part.is_empty() { "." } else { &dir_part };
            if let Some(resolved_dir) = resolve_walk_dir(state, raw_d) {
                out.push_walk(WalkRequest {
                    dir: resolved_dir,
                    recursive: false,
                    include: vec![leaf_glob],
                    exclude: Vec::new(),
                });
            }
        }
        _ => {}
    }
}

pub(crate) fn word_hits_any_secret(policy: &Policy, word: &Word, state: &ExpandState) -> bool {
    let name_cwd = state.name_cwd_fallback();
    state
        .expand_word_secret(policy, word)
        .into_iter()
        .any(|ew| {
            ew.to_secret_probe_string().is_some_and(|s| {
                state.is_renamed_secret(&s)
                    || check_secret_file_with_cwd(policy, &s, name_cwd, state.workspace_has_drive)
                        .is_some()
            })
        })
}

pub(crate) fn strip_delim_prefix_from_word(word: &Word, delim: char) -> Option<Word> {
    let mut parts = Vec::new();
    let mut stripped = false;
    for part in &word.parts {
        if !stripped {
            if let WordPart::Literal {
                text,
                quoted: false,
            } = part
            {
                if let Some((_, after)) = text.split_once(delim) {
                    stripped = true;
                    if !after.is_empty() {
                        parts.push(WordPart::Literal {
                            text: after.into(),
                            quoted: false,
                        });
                    }
                    continue;
                }
            }
            return None;
        }
        parts.push(part.clone());
    }
    stripped.then(|| {
        let mut w = Word::from_parts(parts);
        w.from_argv = word.from_argv;
        w
    })
}

/// POSIX `cp X{,.bak}` 단일 중괄호 백업 관용구를 원본(`X`)과 받는 자리(`X.bak`) 두 단어로 나눈다.
pub(crate) fn split_posix_copy_brace_backup(word: &Word) -> Option<(Word, Word)> {
    let last_idx = word.parts.len().checked_sub(1)?;
    let WordPart::Literal {
        text: last_lit,
        quoted: false,
    } = &word.parts[last_idx]
    else {
        return None;
    };
    if !last_lit.ends_with('}') {
        return None;
    }
    let open_idx = last_lit.rfind('{')?;
    let head_lit = &last_lit[..open_idx];
    if head_lit.ends_with('$') {
        return None;
    }
    let suf = last_lit[open_idx + 1..last_lit.len() - 1].strip_prefix(',')?;
    if !suf.get(..4).is_some_and(|s| s.eq_ignore_ascii_case(".bak"))
        || suf.contains([',', '{', '}', '/', '\\', '*', '?', '['])
    {
        return None;
    }
    let mut src_parts: Vec<WordPart> = word.parts[..last_idx].to_vec();
    if !head_lit.is_empty() {
        src_parts.push(WordPart::Literal {
            text: head_lit.into(),
            quoted: false,
        });
    }
    if src_parts.is_empty()
        || src_parts.iter().any(|p| {
            matches!(
                p,
                WordPart::Literal {
                    text,
                    quoted: false
                } if text.contains(['{', '}', '*', '?', '['])
            )
        })
    {
        return None;
    }
    let mut dst_parts = word.parts[..last_idx].to_vec();
    dst_parts.push(WordPart::Literal {
        text: format!("{head_lit}{suf}").into(),
        quoted: false,
    });
    Some((Word::from_parts(src_parts), Word::from_parts(dst_parts)))
}

pub(crate) fn strip_short_opt_head(word: &Word) -> Option<Word> {
    let WordPart::Literal {
        text,
        quoted: false,
    } = word.parts.first()?
    else {
        return None;
    };
    let after_dash = text.strip_prefix('-')?;
    let first_ch = after_dash.chars().next()?;
    let rem = &after_dash[first_ch.len_utf8()..];
    let mut parts = Vec::new();
    if !rem.is_empty() {
        parts.push(WordPart::Literal {
            text: rem.into(),
            quoted: false,
        });
    }
    parts.extend(word.parts[1..].iter().cloned());
    (!parts.is_empty()).then(|| Word::from_parts(parts))
}

pub(crate) fn is_recursive_dir_copy(
    verb: &str,
    eff: &EffectiveReader<'_>,
    seen_flags: &[String],
    ci: bool,
) -> bool {
    if eff.kind == Some(ReaderKind::Archive) {
        return true;
    }
    if eff.kind != Some(ReaderKind::Copy) {
        return false;
    }
    if verb == "robocopy" {
        return true;
    }
    !eff.recursive_if.is_empty()
        && seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.recursive_if, f, ci))
}

pub(crate) fn check_reader_include_opt<'p>(
    policy: &'p Policy,
    verb: &str,
    opt_name: &str,
    word: &Word,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let low_opt = opt_name.to_ascii_lowercase();
    let is_rg_glob = is_rg_glob_opt(verb, opt_name);
    let is_grep_inc = is_grep_family(verb) && opt_name == "--include";
    let is_ps_inc = (is_ps_get_content(verb) || is_ps_select_string(verb))
        && ((low_opt.starts_with("-fi") && "-filter".starts_with(&low_opt))
            || (low_opt.starts_with("-inc") && "-include".starts_with(&low_opt)));
    if !is_rg_glob && !is_grep_inc && !is_ps_inc {
        return;
    }
    for ew in state.expand_word_secret(policy, word) {
        let Some(val) = ew.to_secret_probe_string() else {
            continue;
        };
        let clean = val.trim().trim_matches(['\'', '"']);
        if is_rg_glob && clean.starts_with('!') {
            continue;
        }
        if let Some(hit) = check_include_filter_secret(policy, clean) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-read",
                "포함 필터의 비밀 파일 읽기가 차단되었습니다.",
                &hit,
            );
            return;
        }
    }
}

pub(crate) fn is_non_path_search_token(verb: &str, surf: &str) -> bool {
    surf.starts_with('!')
        || (is_grep_or_rg(verb) && surf.starts_with('\\') && !surf.starts_with("\\\\"))
        || (verb == "findstr" && surf.to_ascii_lowercase().starts_with("/c:"))
}
