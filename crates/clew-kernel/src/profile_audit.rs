//! `~/.clew/audit/approvals.jsonl` 읽기 전용 해석기 및 미승인 `profile/` 커밋 판정기 (`V5-09`).
//!
//! 감사 로그의 **쓰기**는 `clew-consent` 단일 크레이트만 수행하며,
//! L2 도메인(`clew-rules::sync_write` 등)이 `clew-consent`에 의존하지 않고(`layers.json` 준수)
//! 미승인 `rules/` 커밋 존재 여부를 판정할 수 있도록 읽기·대조 로직만 L1 커널에 둔다.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_contracts::{
    parse_approval_audit_record, parse_jsonl_records, ApprovalAuditRecord, ApprovalTier,
    AuditRecordKind, ContractError, AUDIT_LOG_MAX_BYTES,
};

use crate::atomic::{is_link, strip_bom};
use crate::profile_git::{git_at_raw, run_profile_git_at, GitError, PROFILE_GIT_TIMEOUT};

pub const AUDIT_LOG_OVERFLOW_RECOVERY_MSG: &str =
    "approvals.jsonl 크기가 1MB 상한을 초과했다. 기존 ~/.clew/audit/approvals.jsonl을 소유자 전용 보관 파일(예: approvals.archive.jsonl)로 옮긴 뒤 등급 2 승인으로 현재 profile/ HEAD 초기 기준선(baseline)을 다시 기록하십시오.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnapprovedCommitsReport {
    pub baseline_commit: Option<String>,
    pub unapproved_commits: Vec<String>,
    pub touches_rules: bool,
}

impl UnapprovedCommitsReport {
    pub fn has_unapproved(&self) -> bool {
        !self.unapproved_commits.is_empty()
    }
}

#[derive(Debug)]
pub enum ProfileAuditError {
    LinkedPath(PathBuf),
    Contract(ContractError),
    Git(GitError),
    Io(String),
}

impl fmt::Display for ProfileAuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LinkedPath(p) => write!(
                f,
                "심볼릭 링크·정션·하드링크 경로는 거부한다: {}",
                p.display()
            ),
            Self::Contract(err) => write!(f, "{err}"),
            Self::Git(err) => write!(f, "{err}"),
            Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ProfileAuditError {}

impl From<ContractError> for ProfileAuditError {
    fn from(err: ContractError) -> Self {
        Self::Contract(err)
    }
}

impl From<GitError> for ProfileAuditError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

pub fn audit_dir_at(home: &Path) -> PathBuf {
    home.join(".clew").join("audit")
}

pub fn approvals_file_at(home: &Path) -> PathBuf {
    audit_dir_at(home).join("approvals.jsonl")
}

fn is_unborn_profile_head(git_dir: &Path) -> bool {
    let head_path = git_dir.join("HEAD");
    if is_link(&head_path) {
        return false;
    }
    let Ok(raw) = fs::read_to_string(&head_path) else {
        return false;
    };
    let Some(symref) = raw.trim().strip_prefix("ref:") else {
        return false;
    };
    let rel = symref.trim();
    if rel.is_empty() || rel.contains("..") {
        return false;
    }
    !git_dir.join(rel).is_file()
        && !git_dir.join("packed-refs").is_file()
        && !git_dir.join("commondir").is_file()
}

pub fn read_audit_records_at(home: &Path) -> Result<Vec<ApprovalAuditRecord>, ProfileAuditError> {
    let audit_dir = audit_dir_at(home);
    let approvals_path = approvals_file_at(home);
    if is_link(home)
        || is_link(&home.join(".clew"))
        || is_link(&audit_dir)
        || is_link(&approvals_path)
    {
        return Err(ProfileAuditError::LinkedPath(approvals_path));
    }
    if !approvals_path.exists() {
        return Ok(Vec::new());
    }
    let file = File::open(&approvals_path)
        .map_err(|e| ProfileAuditError::Io(format!("{}: {e}", approvals_path.display())))?;
    let mut buf = Vec::new();
    file.take((AUDIT_LOG_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| ProfileAuditError::Io(format!("{}: {e}", approvals_path.display())))?;
    if buf.len() > AUDIT_LOG_MAX_BYTES {
        return Err(ProfileAuditError::Io(
            AUDIT_LOG_OVERFLOW_RECOVERY_MSG.to_string(),
        ));
    }
    let text = std::str::from_utf8(&buf)
        .map_err(|_| ProfileAuditError::Io("approvals.jsonl UTF-8 인코딩 오류".to_string()))?;
    Ok(parse_jsonl_records(
        strip_bom(text),
        parse_approval_audit_record,
    )?)
}

/// `profile/` git 이력과 `approvals.jsonl`을 대조해 미승인 커밋 목록과 `rules/` 변경 여부를 판정한다.
pub fn inspect_unapproved_profile_commits_at(
    home: &Path,
) -> Result<UnapprovedCommitsReport, ProfileAuditError> {
    let records = read_audit_records_at(home)?;
    let profile_root = home.join(".clew").join("profile");
    let git_dir = profile_root.join(".git");
    if !git_dir.is_dir() {
        return Ok(UnapprovedCommitsReport {
            baseline_commit: None,
            unapproved_commits: Vec::new(),
            touches_rules: false,
        });
    }

    let mut approved_any_tier = BTreeSet::new();
    let mut approved_tier2 = BTreeSet::new();
    let mut baseline_commit: Option<String> = None;
    for rec in &records {
        if let Some(sha) = &rec.commit {
            if rec.kind == AuditRecordKind::Baseline && rec.tier == ApprovalTier::Tier2 {
                baseline_commit = Some(sha.clone());
            }
            approved_any_tier.insert(sha.clone());
            if rec.tier == ApprovalTier::Tier2 {
                approved_tier2.insert(sha.clone());
            }
        }
    }

    // 아직 첫 커밋이 없는 unborn HEAD일 때만 0건으로 처리하되, `git symbolic-ref`를 실제로 실행해
    // `.git/config` 손상이나 `git` 미발견 같은 오류는 은폐하지 않고 `Err`로 반환한다 (1B-3).
    if is_unborn_profile_head(&git_dir) {
        run_profile_git_at(&profile_root, &["symbolic-ref", "-q", "HEAD"], None)?;
        return Ok(UnapprovedCommitsReport {
            baseline_commit,
            unapproved_commits: Vec::new(),
            touches_rules: false,
        });
    }
    run_profile_git_at(
        &profile_root,
        &["rev-parse", "--verify", "HEAD^{commit}"],
        None,
    )?;

    let rev_list_out = if let Some(base) = &baseline_commit {
        let is_anc = git_at_raw(
            &profile_root,
            &["merge-base", "--is-ancestor", base, "HEAD"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .is_ok();
        if is_anc {
            let range = format!("{base}..HEAD");
            run_profile_git_at(&profile_root, &["rev-list", &range], None)?
        } else {
            let base_obj = format!("{base}^{{commit}}");
            let has_base = git_at_raw(
                &profile_root,
                &["cat-file", "-e", &base_obj],
                None,
                PROFILE_GIT_TIMEOUT,
            )
            .is_ok();
            if has_base {
                run_profile_git_at(&profile_root, &["rev-list", "HEAD", "--not", base], None)?
            } else {
                run_profile_git_at(&profile_root, &["rev-list", "HEAD"], None)?
            }
        }
    } else {
        run_profile_git_at(&profile_root, &["rev-list", "HEAD"], None)?
    };

    let rev_commits: Vec<String> = String::from_utf8_lossy(&rev_list_out.stdout)
        .lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|sha| !sha.is_empty())
        .collect();

    let mut unapproved_commits = Vec::new();
    let mut touches_rules = false;
    for sha in rev_commits {
        // `rules/`를 변경한 커밋은 반드시 등급 2 감사 기록이 있어야만 승인된 것으로 인정한다 (경미 A-5).
        if approved_tier2.contains(&sha) {
            continue;
        }
        // `-m`을 포함해 병합 커밋이 `rules/` 파일을 건드린 경우에도 빠짐없이 탐지한다 (1B-4).
        let diff_out = run_profile_git_at(
            &profile_root,
            &[
                "diff-tree",
                "-m",
                "--no-commit-id",
                "--name-only",
                "-r",
                "--root",
                &sha,
                "--",
                "rules/",
            ],
            None,
        )?;
        let commit_touches_rules = diff_out.stdout.iter().any(|b| !b.is_ascii_whitespace());
        if commit_touches_rules {
            touches_rules = true;
            unapproved_commits.push(sha);
        } else if !approved_any_tier.contains(&sha) {
            unapproved_commits.push(sha);
        }
    }

    Ok(UnapprovedCommitsReport {
        baseline_commit,
        unapproved_commits,
        touches_rules,
    })
}
