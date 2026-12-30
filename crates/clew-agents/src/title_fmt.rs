//! Orca 3대 에이전트 공통 세션 제목 포매터: `[<프로젝트>] <역할> <YY-MM-DD>` (<= 44자)
//! (`clew/core/title_fmt.py` 대응, V4-04).

use std::env;
use std::path::{Path, PathBuf};

use clew_kernel::clock::today_yy_mm_dd;
use clew_kernel::paths::resolve_existing_or_lexical;

pub const MAX_TITLE_LEN: usize = 44;
const MAX_TAG_CHARS: usize = 14;
const MIN_ROLE_BUDGET: usize = 4;

fn is_allowed_tag_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ('\u{AC00}'..='\u{D7A3}').contains(&ch) || ch == '_' || ch == '-'
}

/// 프로젝트 태그를 `[A-Za-z0-9가-힣_-]` 범위로 정규화하고 최대 14자로 자른다 (`title_fmt.py:normalize_tag`).
pub fn normalize_tag(raw: &str) -> String {
    let mut cleaned = String::new();
    let mut in_invalid_run = false;
    for ch in raw.trim().chars() {
        if is_allowed_tag_char(ch) {
            if in_invalid_run {
                cleaned.push('-');
                in_invalid_run = false;
            }
            cleaned.push(ch);
        } else {
            in_invalid_run = true;
        }
    }
    let trimmed = cleaned.trim_matches('-');
    let base = if trimmed.is_empty() { "work" } else { trimmed };
    base.chars().take(MAX_TAG_CHARS).collect()
}

/// `cwd`(없으면 현재 작업 폴더)로부터 상위로 올라가며 `.git`이 있는 첫 폴더 이름을 태그로 뽑는다 (`title_fmt.py:detect_project_tag`).
pub fn detect_project_tag(cwd: Option<&Path>) -> String {
    let base: PathBuf = match cwd {
        Some(p) => p.to_path_buf(),
        None => env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let resolved = resolve_existing_or_lexical(&base).unwrap_or(base);
    for ancestor in resolved.ancestors() {
        if ancestor.join(".git").exists() {
            let name = ancestor
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return normalize_tag(&name);
        }
    }
    let fallback_name = resolved
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    normalize_tag(&fallback_name)
}

/// `[<태그>] <역할> <YY-MM-DD>` 형식으로 44자 이내 통일 제목을 만든다 (`title_fmt.py:build_title`).
pub fn build_title_with(
    role: &str,
    project: Option<&str>,
    date_str: Option<&str>,
    cwd: Option<&Path>,
) -> Result<String, String> {
    let tag = match project.filter(|s| !s.is_empty()) {
        Some(raw) => normalize_tag(raw),
        None => detect_project_tag(cwd),
    };
    let day = match date_str.filter(|s| !s.is_empty()) {
        Some(d) => d.to_string(),
        None => today_yy_mm_dd(),
    };
    let role_clean: String = role.split_whitespace().collect::<Vec<_>>().join(" ");
    if role_clean.is_empty() {
        return Err("역할 문구가 비어 있다".to_string());
    }

    let prefix = format!("[{tag}] ");
    let suffix = format!(" {day}");
    let prefix_chars = prefix.chars().count();
    let suffix_chars = suffix.chars().count();
    let budget = MIN_ROLE_BUDGET.max(MAX_TITLE_LEN.saturating_sub(prefix_chars + suffix_chars));

    let final_role = if role_clean.chars().count() > budget {
        let truncated: String = role_clean.chars().take(budget - 1).collect();
        format!("{}…", truncated.trim_end())
    } else {
        role_clean
    };
    Ok(format!("{prefix}{final_role}{suffix}"))
}

pub fn build_title(
    role: &str,
    project: Option<&str>,
    date_str: Option<&str>,
) -> Result<String, String> {
    build_title_with(role, project, date_str, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn normalizes_korean_and_ascii_tags_truncates_at_44_chars_and_detects_git_root() {
        assert_eq!(normalize_tag("  clew!!v2..test  "), "clew-v2-test");
        assert_eq!(normalize_tag("..."), "work");
        assert_eq!(
            normalize_tag("가나다라마바사아자차카타파하거너"),
            "가나다라마바사아자차카타파하"
        );

        let ok = build_title_with(
            "  토큰   최적화  및  점검 ",
            Some("clew"),
            Some("26-12-27"),
            None,
        )
        .unwrap();
        assert_eq!(ok, "[clew] 토큰 최적화 및 점검 26-12-27");

        let long = build_title_with(
            "아주 긴 역할 이름을 넣어서 마흔네 글자 예산 상한을 넘기는 세션 제목 테스트",
            Some("clew-project"),
            Some("26-12-27"),
            None,
        )
        .unwrap();
        assert!(long.chars().count() <= MAX_TITLE_LEN, "{long}");
        assert!(long.contains('…'), "{long}");

        assert_eq!(
            build_title_with("   ", Some("clew"), Some("26-12-27"), None),
            Err("역할 문구가 비어 있다".to_string())
        );

        let tmp = env::temp_dir().join(format!("clew-title-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let repo = tmp.join("my-awesome-repo");
        let sub = repo.join("crates").join("inner");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&sub).unwrap();

        assert_eq!(detect_project_tag(Some(&sub)), "my-awesome-rep");
        let _ = fs::remove_dir_all(&tmp);
    }
}
