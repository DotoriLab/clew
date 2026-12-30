//! 최근 승인 1건 되돌리기(`git revert`) · 감사 해시 기록 준비 · `sync`
//! (`clew/core/rollback.py` · `clew/commands/rollback.py` 대응, V6-02).

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use clew_contracts::{Approval, ApprovalTier};
use clew_kernel::profile_repo::{run_profile_git_at, GitError};
use clew_kernel::{acquire_lock, HeldLock};
use clew_rules::sync_approved_at;

use crate::approval::{
    check_audit_log_ready_at, AuditCommitInfo, APPROVAL_SUBJECT, LEGACY_APPROVAL_SUBJECT,
};

const IN_PROGRESS_GIT_MARKERS: &[&str] = &[
    "REVERT_HEAD",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "rebase-merge",
    "rebase-apply",
];
const REVERT_PREFIX: &str = "This reverts commit ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackOutcome {
    pub subject: String,
    pub changed: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub audit: AuditCommitInfo,
}

#[derive(Debug)]
pub enum RollbackError {
    InsufficientApproval {
        have: u8,
        need: u8,
    },
    NothingToRollback,
    HistoryChanged,
    Git(GitError),
    AuditReady(String),
    CommittedNotSynced {
        message: String,
        audit: AuditCommitInfo,
    },
    Lock(String),
}

impl fmt::Display for RollbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientApproval { have, need } => {
                write!(f, "승인 등급 부족: 요구={need}, 실제={have}")
            }
            Self::NothingToRollback => f.write_str("되돌릴 승인이 없다."),
            Self::HistoryChanged => {
                f.write_str("확인하는 동안 승인 이력이 바뀌었다. 다시 `rollback`해서 확인한다.")
            }
            Self::Git(err) => write!(f, "{err}"),
            Self::AuditReady(msg) | Self::Lock(msg) => f.write_str(msg),
            Self::CommittedNotSynced { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for RollbackError {}

impl From<GitError> for RollbackError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

fn ensure_profile_git_repo(home: &Path) -> Result<PathBuf, RollbackError> {
    let profile_root = home.join(".clew").join("profile");
    if !profile_root.join(".git").is_dir() {
        return Err(RollbackError::Git(GitError(
            "profile 저장소가 없다. `clew init`을 먼저 실행한다.".to_string(),
        )));
    }
    Ok(profile_root)
}

fn resolve_git_dir(profile_root: &Path) -> Result<PathBuf, RollbackError> {
    let out = run_profile_git_at(profile_root, &["rev-parse", "--git-dir"], None)?;
    let raw = PathBuf::from(out.stdout_utf8_lossy().trim());
    if raw.is_absolute() {
        Ok(raw)
    } else {
        Ok(profile_root.join(raw))
    }
}

fn collect_reverted_hashes(message: &str, reverted: &mut HashSet<String>) {
    let mut rest = message;
    while let Some(pos) = rest.find(REVERT_PREFIX) {
        let after = &rest[pos + REVERT_PREFIX.len()..];
        let hex_len = after
            .bytes()
            .take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            .count();
        if hex_len >= 40 {
            reverted.insert(after[..hex_len.min(64)].to_string());
        }
        rest = &after[hex_len..];
    }
}

/// 아직 되돌리지 않은 가장 최근 승인 커밋의 `(40자 해시, 제목)`을 조회한다 (`rollback.py:last_approval`).
pub fn last_approval_at(home: &Path) -> Result<(String, String), RollbackError> {
    let profile_root = ensure_profile_git_repo(home)?;
    let out = run_profile_git_at(&profile_root, &["log", "--format=%H%n%B%x00"], None)?;
    let log_text = out.stdout_utf8_lossy();
    let mut reverted: HashSet<String> = HashSet::new();

    for entry in log_text.split('\0') {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((commit_raw, message)) = trimmed.split_once('\n') else {
            continue;
        };
        let commit = commit_raw.trim();
        collect_reverted_hashes(message, &mut reverted);
        let subject = message
            .split('\n')
            .next()
            .unwrap_or("")
            .trim_end_matches('\r');
        let is_approval =
            subject.starts_with(APPROVAL_SUBJECT) || subject.starts_with(LEGACY_APPROVAL_SUBJECT);
        if is_approval && !reverted.contains(commit) {
            return Ok((commit.to_string(), subject.to_string()));
        }
    }
    Err(RollbackError::NothingToRollback)
}

/// 등급 2 `Approval`을 검증하고 최근 승인 1건을 `git revert --no-edit`로 되돌린 뒤 감사 해시를 전달하고 `sync`한다 (`rollback.py:rollback`).
pub fn rollback_with_audit_at<F>(
    home: &Path,
    dev_repo_root: Option<&Path>,
    shown_target: Option<&(String, String)>,
    approval: &Approval,
    record_audit: F,
) -> Result<RollbackOutcome, RollbackError>
where
    F: FnOnce(&AuditCommitInfo) -> Result<(), String>,
{
    if approval.tier() < ApprovalTier::Tier2 {
        return Err(RollbackError::InsufficientApproval {
            have: approval.tier().as_u8(),
            need: ApprovalTier::Tier2.as_u8(),
        });
    }
    let profile_root = ensure_profile_git_repo(home)?;
    let git_dir = resolve_git_dir(&profile_root)?;
    if IN_PROGRESS_GIT_MARKERS
        .iter()
        .any(|name| git_dir.join(name).exists())
    {
        return Err(RollbackError::Git(GitError(
            "profile 저장소에 진행 중인 git 작업이 있다. 먼저 정리한 뒤 다시 실행한다.".to_string(),
        )));
    }

    let (commit, subject) = match shown_target {
        Some(shown) => {
            let current = last_approval_at(home)?;
            if &current != shown {
                return Err(RollbackError::HistoryChanged);
            }
            current
        }
        None => last_approval_at(home)?,
    };

    check_audit_log_ready_at(home).map_err(RollbackError::AuditReady)?;

    if let Err(git_err) = run_profile_git_at(&profile_root, &["revert", "--no-edit", &commit], None)
    {
        if git_dir.join("REVERT_HEAD").exists() {
            let _ = run_profile_git_at(&profile_root, &["revert", "--abort"], None);
        }
        return Err(RollbackError::Git(git_err));
    }

    let head_sha = run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)?
        .stdout_utf8_lossy()
        .trim()
        .to_ascii_lowercase();
    let audit_info = AuditCommitInfo {
        commit_sha: head_sha,
        tier: ApprovalTier::Tier2,
        action: "rollback",
        method: approval.method(),
        summary: format!("revert {subject}"),
    };

    let audit_error = record_audit(&audit_info).err();
    match sync_approved_at(home, dev_repo_root, approval) {
        Ok((changed, warnings)) => {
            if let Some(ae) = audit_error {
                return Err(RollbackError::CommittedNotSynced {
                    message: format!("되돌림·반영됨 · 감사 기록 실패: {ae}"),
                    audit: audit_info,
                });
            }
            Ok(RollbackOutcome {
                subject,
                changed,
                warnings,
                audit: audit_info,
            })
        }
        Err(se) => {
            let base_msg = format!("커밋됨 · 반영 실패: {se} (고친 뒤 `clew sync`)");
            let full_msg = match audit_error {
                Some(ae) => format!("{base_msg} / 감사 기록 실패: {ae}"),
                None => base_msg,
            };
            Err(RollbackError::CommittedNotSynced {
                message: full_msg,
                audit: audit_info,
            })
        }
    }
}

/// `clew rollback` 2단계: `clew.lock` 획득 후 최신 승인 이력 불변을 재검증하고 되돌린다 (`commands/rollback.py`).
pub fn rollback_locked_with_audit_at<F>(
    home: &Path,
    dev_repo_root: Option<&Path>,
    shown_target: &(String, String),
    approval: &Approval,
    record_audit: F,
) -> Result<RollbackOutcome, RollbackError>
where
    F: FnOnce(&HeldLock, &AuditCommitInfo) -> Result<(), String>,
{
    let clew_root = home.join(".clew");
    let held = acquire_lock(Some(&clew_root.join("clew.lock")))
        .map_err(|e| RollbackError::Lock(e.to_string()))?;
    rollback_with_audit_at(home, dev_repo_root, Some(shown_target), approval, |info| {
        record_audit(&held, info)
    })
}
