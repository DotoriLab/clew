//! `secrets.json`의 비밀 파일 이름 · 안전 접미사 · 경로 조각 · 비밀 폴더 · 글롭 견본(`secret` · `plain` · `walk`).

use clew_contracts::{DirMatch, Policy, SecretsPolicy};

use crate::expand::DYN_PLACEHOLDER;
use crate::matcher::{compile_glob, contains_ci, ends_with_ci, glob_matches, starts_with_ci};
use crate::path_norm::join_and_normalize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GlobSecretCheck {
    NotGlob,
    /// 비밀 견본에 맞고 보통 견본에 하나도 안 맞아 즉시 차단(`secret-read`).
    SecretOnly(String),
    /// `glob_samples.walk` 견본에 맞아 폴더 1단계 `walks` 확인이 필요한 넓은 글롭.
    Ambiguous {
        dir_part: String,
        leaf_glob: String,
    },
    Safe,
}

pub(crate) fn match_secret_path_rule(policy: &Policy, raw_path: &str) -> Option<&'static str> {
    secret_name_hit(&policy.secrets, raw_path, true).map(|_| "secret-read")
}

/// 검색 도구의 포함 필터(`--include`, `-g`, `-Filter`, `-Include`) 값이 그 자체로 비밀 이름(`names` 또는 비밀 전용 글롭)인지 판정한다 (`in_dir` · `paths` 제외).
pub(crate) fn check_include_filter_secret(policy: &Policy, raw_val: &str) -> Option<String> {
    let trimmed = strip_surrounding_punct(raw_val);
    if trimmed.is_empty() || is_safe_prefix_template_glob(&policy.secrets, trimmed) {
        return None;
    }
    if let Some(hit) = secret_names_only_hit(&policy.secrets, trimmed) {
        return Some(hit);
    }
    match check_secret_glob(policy, trimmed) {
        GlobSecretCheck::SecretOnly(ghit) => Some(ghit),
        _ => None,
    }
}

pub(crate) fn check_secret_file_with_cwd(
    policy: &Policy,
    raw_path: &str,
    cwd: Option<&str>,
    allow_msys: bool,
) -> Option<String> {
    check_secret_file_with_cwd_mode(policy, raw_path, cwd, allow_msys, true)
}

pub(crate) fn check_secret_file_with_cwd_mode(
    policy: &Policy,
    raw_path: &str,
    cwd: Option<&str>,
    allow_msys: bool,
    include_backup: bool,
) -> Option<String> {
    if let Some(hit) = secret_name_hit(&policy.secrets, raw_path, include_backup) {
        if !is_safe_prefix_template_glob(&policy.secrets, raw_path) {
            return Some(hit);
        }
    }
    if let Some(base) = cwd {
        let trimmed = strip_surrounding_punct(raw_path);
        if !trimmed.is_empty()
            && !trimmed.starts_with('-')
            && !trimmed.contains("://")
            && !trimmed.contains(['\n', ';'])
            && may_depend_on_cwd(&policy.secrets, base, trimmed)
        {
            let joined = join_and_normalize(base, strip_non_drive_ads(trimmed), allow_msys);
            if let Some(hit) = secret_name_hit(&policy.secrets, &joined, include_backup) {
                if !is_safe_prefix_template_glob(&policy.secrets, &joined) {
                    return Some(hit);
                }
            }
        }
    }
    None
}

fn may_depend_on_cwd(secrets: &SecretsPolicy, base: &str, trimmed: &str) -> bool {
    if trimmed.contains(['/', '\\', ':']) || matches!(trimmed, "." | "..") {
        return true;
    }
    let leaf = clean_leaf_name(trimmed);
    secrets
        .in_dir
        .iter()
        .any(|r| leaf.eq_ignore_ascii_case(&r.name))
        || secrets.paths.tail.iter().any(|t| ends_with_ci(t, leaf))
        || secrets.paths.inside.iter().any(|ins| {
            let last_seg = ins.rsplit(['/', '\\']).next().unwrap_or(ins);
            contains_ci(base, last_seg)
        })
}

pub(crate) fn might_be_secret_token(policy: &Policy, raw: &str, cwd: Option<&str>) -> bool {
    if crate::policy_index::fast_reject_alpha_digits_secret(policy, raw, cwd) {
        return false;
    }
    check_secret_file_with_cwd(policy, raw, cwd, true).is_some()
        || matches!(
            check_secret_glob(policy, raw),
            GlobSecretCheck::SecretOnly(_) | GlobSecretCheck::Ambiguous { .. }
        )
}

pub(crate) fn check_secret_dir_with_cwd(
    policy: &Policy,
    raw_path: &str,
    cwd: Option<&str>,
    allow_msys: bool,
) -> Option<String> {
    if let Some(hit) = match_secret_dir_segments(&policy.secrets, raw_path) {
        return Some(hit);
    }
    if let Some(base) = cwd {
        let trimmed = strip_surrounding_punct(raw_path);
        if !trimmed.is_empty() && !trimmed.starts_with('-') && !trimmed.contains("://") {
            let joined = join_and_normalize(base, trimmed, allow_msys);
            if let Some(hit) = match_secret_dir_segments(&policy.secrets, &joined) {
                return Some(hit);
            }
        }
    }
    None
}

/// 글롭 견본(`secret` · `plain` · `walk`)으로 즉시 차단과 1단계 `walks` 요청 여부를 가른다.
pub(crate) fn check_secret_glob(policy: &Policy, raw_arg: &str) -> GlobSecretCheck {
    if raw_arg.len() > policy.safety.limits.max_value_bytes {
        return GlobSecretCheck::NotGlob;
    }
    let trimmed = strip_surrounding_punct(raw_arg);
    if !trimmed.contains(['*', '?', '[']) {
        return GlobSecretCheck::NotGlob;
    }
    if is_safe_prefix_template_glob(&policy.secrets, trimmed) {
        return GlobSecretCheck::Safe;
    }
    let (dir_p, leaf_raw) = match trimmed.rfind(['/', '\\']) {
        Some(idx) => (&trimmed[..idx], &trimmed[idx + 1..]),
        None => ("", trimmed),
    };
    let folder_parts = clean_folder_segments(dir_p);
    if matches_inside_rules(&policy.secrets.paths.inside, &folder_parts) {
        return GlobSecretCheck::SecretOnly(leaf_raw.to_string());
    }
    if leaf_raw.is_empty() || !leaf_raw.contains(['*', '?', '[']) {
        return GlobSecretCheck::NotGlob;
    }

    let compiled = compile_glob(leaf_raw);
    let hits_secret = policy
        .secrets
        .glob_samples
        .secret
        .iter()
        .any(|s| glob_matches(&compiled, s));
    if hits_secret {
        let hits_plain = policy
            .secrets
            .glob_samples
            .plain
            .iter()
            .any(|p| glob_matches(&compiled, p));
        if !hits_plain {
            return GlobSecretCheck::SecretOnly(leaf_raw.to_string());
        }
    }

    let hits_walk = policy
        .secrets
        .glob_samples
        .walk
        .iter()
        .any(|w| glob_matches(&compiled, w));
    if hits_walk {
        GlobSecretCheck::Ambiguous {
            dir_part: dir_p.to_string(),
            leaf_glob: leaf_raw.to_string(),
        }
    } else {
        GlobSecretCheck::Safe
    }
}

/// `include` 글롭들이 `glob_samples.walk` 중 하나 이상에 맞는지 확인한다 (`include`가 비어 있으면 참).
pub(crate) fn include_hits_walk_samples(policy: &Policy, includes: &[String]) -> bool {
    if includes.is_empty() {
        return true;
    }
    let compiled = compile_leaf_globs(includes);
    policy
        .secrets
        .glob_samples
        .walk
        .iter()
        .any(|sample| compiled.iter().any(|g| glob_matches(g, sample)))
}

/// PowerShell `-Filter`와 `-Include`가 함께 있을 때 `glob_samples.walk`의 같은 견본 하나가 둘 다에 맞는지 확인한다.
pub(crate) fn filter_and_include_hit_walk_samples(
    policy: &Policy,
    filters: &[String],
    includes: &[String],
) -> bool {
    match (filters.is_empty(), includes.is_empty()) {
        (true, true) => true,
        (false, true) => include_hits_walk_samples(policy, filters),
        (true, false) => include_hits_walk_samples(policy, includes),
        (false, false) => {
            let cf = compile_leaf_globs(filters);
            let ci = compile_leaf_globs(includes);
            policy.secrets.glob_samples.walk.iter().any(|sample| {
                cf.iter().any(|g| glob_matches(g, sample))
                    && ci.iter().any(|g| glob_matches(g, sample))
            })
        }
    }
}

fn compile_leaf_globs(pats: &[String]) -> Vec<Vec<crate::matcher::GlobElem>> {
    pats.iter()
        .map(|p| {
            let s = strip_surrounding_punct(p);
            let leaf = s.rsplit(['/', '\\']).next().unwrap_or(s);
            compile_glob(leaf)
        })
        .collect()
}

fn is_only_placeholder(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c == DYN_PLACEHOLDER)
}

fn secret_names_only_hit(secrets: &SecretsPolicy, raw_path: &str) -> Option<String> {
    let trimmed = strip_surrounding_punct(raw_path).trim_end_matches(['/', '\\']);
    let leaf_raw = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
    let leaf = clean_leaf_name(leaf_raw);
    secret_leaf_names_hit(secrets, leaf, true)
}

fn secret_leaf_names_hit(
    secrets: &SecretsPolicy,
    leaf: &str,
    include_backup: bool,
) -> Option<String> {
    if leaf.is_empty() || is_only_placeholder(leaf) {
        return None;
    }
    if secrets.safe_suffix.iter().any(|s| ends_with_ci(leaf, s)) {
        return None;
    }
    if secrets
        .names
        .exact
        .iter()
        .any(|e| leaf.eq_ignore_ascii_case(e))
        || secrets.names.prefix.iter().any(|p| starts_with_ci(leaf, p))
    {
        return Some(leaf.to_string());
    }
    if !secrets
        .names
        .suffix_not
        .iter()
        .any(|sn| leaf.eq_ignore_ascii_case(sn))
    {
        for suf in &secrets.names.suffix {
            if leaf.len() > suf.len()
                && ends_with_ci(leaf, suf)
                && !(suf.eq_ignore_ascii_case(".env") && leaf.starts_with('.'))
            {
                return Some(leaf.to_string());
            }
        }
    }
    if include_backup
        && secrets
            .names
            .backup_contains
            .iter()
            .any(|b| contains_ci(leaf, b))
    {
        return Some(leaf.to_string());
    }
    None
}

fn secret_name_hit(
    secrets: &SecretsPolicy,
    raw_path: &str,
    include_backup: bool,
) -> Option<String> {
    let trimmed = strip_surrounding_punct(raw_path).trim_end_matches(['/', '\\']);
    let leaf_raw = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
    let leaf = clean_leaf_name(leaf_raw);
    if leaf.is_empty() {
        return None;
    }
    let folder_slice = &trimmed[..trimmed.len() - leaf_raw.len()];
    let folder_parts = if folder_slice.is_empty() {
        Vec::new()
    } else {
        clean_folder_segments(folder_slice)
    };
    if is_only_placeholder(leaf) {
        if matches_inside_rules(&secrets.paths.inside, &folder_parts) {
            return Some(trimmed.to_string());
        }
        return None;
    }
    if secrets.safe_suffix.iter().any(|s| ends_with_ci(leaf, s)) {
        return None;
    }
    if let Some(hit) = secret_leaf_names_hit(secrets, leaf, include_backup) {
        return Some(hit);
    }

    for rule in &secrets.in_dir {
        if !leaf.eq_ignore_ascii_case(&rule.name) {
            continue;
        }
        let is_bare = folder_parts.is_empty()
            || matches!(folder_slice, "./" | ".\\" | "~/" | "~\\" | "." | "~");
        if (rule.bare && is_bare)
            || folder_parts.iter().any(|part| {
                rule.dirs.iter().any(|dm| match dm {
                    DirMatch::Exact(ex) => part.eq_ignore_ascii_case(ex),
                    DirMatch::Contains(sub) => contains_ci(part, sub),
                })
            })
        {
            return Some(leaf.to_string());
        }
    }

    if !folder_parts.is_empty() {
        let mut all_parts = folder_parts.clone();
        all_parts.push(leaf.to_ascii_lowercase());
        for tail in &secrets.paths.tail {
            let tail_segs = split_rule_segments(tail);
            if !tail_segs.is_empty()
                && all_parts.len() >= tail_segs.len()
                && all_parts[all_parts.len() - tail_segs.len()..] == tail_segs[..]
            {
                return Some(leaf.to_string());
            }
        }
        if matches_inside_rules(&secrets.paths.inside, &folder_parts) {
            return Some(leaf.to_string());
        }
    }
    None
}

fn match_secret_dir_segments(secrets: &SecretsPolicy, raw_path: &str) -> Option<String> {
    let trimmed = strip_surrounding_punct(raw_path).trim_end_matches(['/', '\\']);
    if trimmed.contains(['*', '?', '[']) {
        return None;
    }
    let parts = clean_folder_segments(trimmed);
    if parts.is_empty() {
        return None;
    }
    for dir_rule in &secrets.paths.dirs {
        let rule_segs = split_rule_segments(dir_rule);
        if !rule_segs.is_empty()
            && parts.len() >= rule_segs.len()
            && parts[parts.len() - rule_segs.len()..] == rule_segs[..]
        {
            return Some(dir_rule.clone());
        }
    }
    None
}

fn matches_inside_rules(inside_rules: &[String], folder_parts: &[String]) -> bool {
    inside_rules.iter().any(|rule| {
        let rule_segs = split_rule_segments(rule);
        !rule_segs.is_empty()
            && folder_parts.len() >= rule_segs.len()
            && folder_parts
                .windows(rule_segs.len())
                .any(|w| w == rule_segs.as_slice())
    })
}

pub(crate) fn clean_leaf_name(leaf_raw: &str) -> &str {
    let without_drive = match leaf_raw.as_bytes() {
        [b, b':', ..] if b.is_ascii_alphabetic() => &leaf_raw[2..],
        _ => leaf_raw,
    };
    without_drive
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' ', '*', '?'])
}

pub(crate) fn clean_folder_segments(folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    for seg in folder.split(['/', '\\']) {
        let no_drive = match seg.as_bytes() {
            [b, b':', ..] if b.is_ascii_alphabetic() => &seg[2..],
            _ => seg,
        };
        if no_drive.trim_end_matches(' ') == ".." {
            out.pop();
            continue;
        }
        let clean = no_drive.trim_end_matches(['.', ' ']);
        if !clean.is_empty() {
            out.push(clean.to_ascii_lowercase());
        }
    }
    out
}

fn split_rule_segments(rule: &str) -> Vec<String> {
    rule.split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn strip_surrounding_punct(raw: &str) -> &str {
    let mut s = raw.trim();
    while s.len() >= 2 {
        let b = s.as_bytes();
        let first = b[0];
        if first == b[b.len() - 1]
            && matches!(first, b'\'' | b'"' | b'`')
            && !b[1..b.len() - 1].contains(&first)
        {
            s = s[1..s.len() - 1].trim();
        } else {
            break;
        }
    }
    s
}

fn strip_non_drive_ads(s: &str) -> &str {
    if matches!(s.as_bytes(), [b, b':', ..] if b.is_ascii_alphabetic()) {
        s[2..].find(':').map_or(s, |pos| &s[..2 + pos])
    } else {
        s.split(':').next().unwrap_or(s)
    }
}

fn is_safe_prefix_template_glob(secrets: &SecretsPolicy, raw_path: &str) -> bool {
    let s = strip_surrounding_punct(raw_path);
    if s.to_ascii_lowercase().contains(".clew") {
        return false;
    }
    let leaf = s.rsplit(['/', '\\']).next().unwrap_or("");
    let Some(stem) = leaf.strip_suffix('*') else {
        return false;
    };
    if stem.contains(['*', '?', '[']) {
        return false;
    }
    let low_stem = stem.to_ascii_lowercase();
    for pref in &secrets.names.prefix {
        let base_pref = pref.to_ascii_lowercase();
        let base_pref = base_pref.trim_end_matches('.');
        if let Some(tail) = low_stem.strip_prefix(base_pref) {
            if tail.len() >= 3
                && tail.starts_with('.')
                && secrets
                    .safe_suffix
                    .iter()
                    .any(|safe| safe.to_ascii_lowercase().starts_with(tail))
            {
                return true;
            }
        }
    }
    false
}
