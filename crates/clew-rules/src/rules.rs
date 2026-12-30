//! `HEAD`에 커밋된 승인 규칙(`rules/<id>.md`) 목록 · 수 · 본문 조회 (`clew/core/rules.py` 읽기 대응).
//! 규칙 본문 조회는 `git cat-file --batch` 단 1회 호출로 수행한다.

use std::fmt;
use std::path::Path;

use clew_kernel::paths::profile_dir;
use clew_kernel::profile_repo::{
    list_head_tree_names_at, read_head_blobs_batch_at, GitError, HeadBlobError,
};
use clew_kernel::rule_file::is_valid_rule_rel_path;

#[derive(Debug)]
pub enum RulesReadError {
    Git(GitError),
    Value(String),
}

impl fmt::Display for RulesReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(e) => write!(f, "{e}"),
            Self::Value(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for RulesReadError {}

impl From<GitError> for RulesReadError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

impl From<HeadBlobError> for RulesReadError {
    fn from(err: HeadBlobError) -> Self {
        match err {
            HeadBlobError::Git(g) => Self::Git(g),
            HeadBlobError::Value(v) => Self::Value(v),
        }
    }
}

/// `HEAD`에 커밋된 `rules/<규칙 ID>.md` 상대 경로 목록(오름차순). `profile/` 폴더가 없으면 빈 목록.
pub fn committed_names_at(profile_root: &Path) -> Result<Vec<String>, GitError> {
    if !profile_root.exists() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = list_head_tree_names_at(profile_root, "rules/")?
        .into_iter()
        .filter(|name| is_valid_rule_rel_path(name))
        .collect();
    names.sort();
    Ok(names)
}

pub fn committed_names() -> Result<Vec<String>, GitError> {
    committed_names_at(&profile_dir())
}

/// `HEAD`의 승인 규칙 `(상대 경로, 내용)` 목록을 ID 오름차순으로 읽는다 (`git cat-file --batch` 1회).
pub fn committed_rules_at(profile_root: &Path) -> Result<Vec<(String, String)>, RulesReadError> {
    let names = committed_names_at(profile_root)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    Ok(read_head_blobs_batch_at(profile_root, &names)?)
}

pub fn committed_rules() -> Result<Vec<(String, String)>, RulesReadError> {
    committed_rules_at(&profile_dir())
}

/// `HEAD`의 승인 규칙 개수 (`rules.py:count_rules`).
pub fn count_rules_at(profile_root: &Path) -> Result<usize, GitError> {
    Ok(committed_names_at(profile_root)?.len())
}

pub fn count_rules() -> Result<usize, GitError> {
    count_rules_at(&profile_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};
    use std::fs;

    #[test]
    fn lists_counts_and_reads_only_committed_valid_rule_ids_in_order() {
        let dir = std::env::temp_dir().join(format!("clew-rules-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("profile");

        // profile 폴더가 없으면 에러 없이 0개다.
        assert_eq!(count_rules_at(&repo).unwrap(), 0);
        assert!(committed_rules_at(&repo).unwrap().is_empty());

        fs::create_dir_all(repo.join("rules")).unwrap();
        git_at_raw(&repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.name", "clew"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.email", "clew@localhost"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let id2 = "rules/20261204T020000Z-bbbbbb.md";
        let id1 = "rules/20261204T010000Z-aaaaaa.md";
        let ignored = "rules/draft.md";
        fs::write(repo.join(id2), "agents: all\n\n둘째\n").unwrap();
        fs::write(repo.join(id1), "agents: claude\n\n첫째\n").unwrap();
        fs::write(repo.join(ignored), "agents: all\n\n무시\n").unwrap();
        // 미커밋 파일은 세지 않아야 한다.
        fs::write(
            repo.join("rules/20261204T030000Z-cccccc.md"),
            "agents: all\n\n미커밋\n",
        )
        .unwrap();

        git_at_raw(
            &repo,
            &["add", "--", id2, id1, ignored],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &repo,
            &["commit", "-q", "-m", "init"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        assert_eq!(count_rules_at(&repo).unwrap(), 2);
        let rules = committed_rules_at(&repo).unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].0, id1);
        assert_eq!(rules[1].0, id2);

        let _ = fs::remove_dir_all(&dir);
    }
}
