//! 승인 규칙 경로 검증 · 변경 계획(`_plan_change`) · git 규칙 커밋 · 감사 사전 점검 (`clew/core/approval.py` 내부 계층, V6-02).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_contracts::{has_region_marker, ApprovalMethod, ApprovalTier, AUDIT_LOG_MAX_BYTES};
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::paths::resolve_existing_or_lexical;
use clew_kernel::profile_audit::{
    approvals_file_at, audit_dir_at, read_audit_records_at, AUDIT_LOG_OVERFLOW_RECOVERY_MSG,
};
use clew_kernel::profile_repo::{run_profile_git_at, GitError};
use clew_kernel::rule_file::{extract_target_rule_id, parse_rule};
use clew_queue::{check_body_detailed, python_str_repr};
use serde_json::Value;

pub const APPROVAL_SUBJECT: &str = "clew approve ";
pub const LEGACY_APPROVAL_SUBJECT: &str = "wisp approve ";
pub const MAX_QUEUED_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditCommitInfo {
    pub commit_sha: String,
    pub tier: ApprovalTier,
    pub action: &'static str,
    pub method: ApprovalMethod,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApproveOutcome {
    pub changed: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub audit: AuditCommitInfo,
    pub already_committed: bool,
}

#[derive(Debug)]
pub enum ApproveError {
    InsufficientApproval {
        have: u8,
        need: u8,
    },
    NotFound(PathBuf),
    Validation(String),
    Git(GitError),
    AuditReady(String),
    CommittedNotSynced {
        message: String,
        audit: AuditCommitInfo,
    },
    Lock(String),
}

impl fmt::Display for ApproveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientApproval { have, need } => {
                write!(f, "승인 등급 부족: 요구={need}, 실제={have}")
            }
            Self::NotFound(p) => write!(f, "없는 id이거나 파일이 없다: {}", p.display()),
            Self::Validation(msg) | Self::AuditReady(msg) | Self::Lock(msg) => f.write_str(msg),
            Self::Git(err) => write!(f, "{err}"),
            Self::CommittedNotSynced { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for ApproveError {}

impl From<GitError> for ApproveError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

fn same_dir_ci(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(
                b.to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\'),
            )
    } else {
        a == b
    }
}

fn python_val_repr(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => "None".to_string(),
        Some(Value::String(s)) => python_str_repr(s),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

/// 커밋 전에 `approvals.jsonl` 경로의 심볼릭 링크 여부 및 1MB 크기 상한을 사전 점검한다.
pub fn check_audit_log_ready_at(home: &Path) -> Result<PathBuf, String> {
    let clew_dir = home.join(".clew");
    let adir = audit_dir_at(home);
    let apath = approvals_file_at(home);
    if is_link(home) || is_link(&clew_dir) || is_link(&adir) || is_link(&apath) {
        return Err(format!(
            "심볼릭 링크·정션 경로는 감사 기록을 거부한다: {}",
            apath.display()
        ));
    }
    if apath.exists() {
        let meta = fs::metadata(&apath)
            .map_err(|e| format!("approvals.jsonl 상태를 확인하지 못했다: {e}"))?;
        if meta.len() >= AUDIT_LOG_MAX_BYTES as u64 {
            return Err(AUDIT_LOG_OVERFLOW_RECOVERY_MSG.to_string());
        }
    }
    Ok(apath)
}

/// `approvals.jsonl`에 `commit_sha`에 대한 등급 2 이상 감사 기록이 이미 존재하는지 확인한다.
pub fn has_tier2_commit_audit_at(home: &Path, commit_sha: &str) -> bool {
    let target = commit_sha.trim().to_ascii_lowercase();
    if target.len() != 40 {
        return false;
    }
    let Ok(records) = read_audit_records_at(home) else {
        return false;
    };
    records.into_iter().any(|rec| {
        rec.tier >= ApprovalTier::Tier2
            && rec
                .commit
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&target))
    })
}

fn resolve_target_rule_path(
    home: &Path,
    target_val: Option<&Value>,
) -> Result<PathBuf, ApproveError> {
    let Some(target_str) = target_val.and_then(Value::as_str) else {
        return Err(ApproveError::Validation(format!(
            "payload.target은 `rules/<규칙 ID>.md`여야 한다: {}",
            python_val_repr(target_val)
        )));
    };
    if extract_target_rule_id(target_str).is_none() {
        return Err(ApproveError::Validation(format!(
            "payload.target은 `rules/<규칙 ID>.md`여야 한다: {}",
            python_str_repr(target_str)
        )));
    }
    let profile_root = home.join(".clew").join("profile");
    let rules_dir = profile_root.join("rules");
    let path = profile_root.join(target_str);
    if is_link(&profile_root) || is_link(&rules_dir) || is_link(&path) {
        return Err(ApproveError::Validation(
            "링크 · 정션을 거치는 대상은 쓰지 않는다.".to_string(),
        ));
    }
    let Some(rules_real) = resolve_existing_or_lexical(&rules_dir) else {
        return Err(ApproveError::Validation(
            "대상이 profile/rules/ 밖이다.".to_string(),
        ));
    };
    let Some(path_real) = resolve_existing_or_lexical(&path) else {
        return Err(ApproveError::Validation(
            "대상이 profile/rules/ 밖이다.".to_string(),
        ));
    };
    if !path_real
        .parent()
        .is_some_and(|p| same_dir_ci(p, &rules_real))
    {
        return Err(ApproveError::Validation(
            "대상이 profile/rules/ 밖이다.".to_string(),
        ));
    }
    Ok(path)
}

pub(crate) fn plan_rule_change_at(
    home: &Path,
    proposal_id: &str,
    proposal: &Value,
) -> Result<(&'static str, PathBuf, Option<Vec<u8>>), ApproveError> {
    let Some(obj) = proposal.as_object() else {
        return Err(ApproveError::Validation(
            "제안 파일의 v 또는 id가 틀렸다.".to_string(),
        ));
    };
    if obj.get("v").and_then(Value::as_i64) != Some(1)
        || obj.get("id").and_then(Value::as_str) != Some(proposal_id)
    {
        return Err(ApproveError::Validation(
            "제안 파일의 v 또는 id가 틀렸다.".to_string(),
        ));
    }
    let Some(payload) = obj.get("payload").and_then(Value::as_object) else {
        return Err(ApproveError::Validation("payload가 없다.".to_string()));
    };
    let op_static = match payload.get("op").and_then(Value::as_str) {
        Some("append") => "append",
        Some("replace") => "replace",
        Some("remove") => "remove",
        _ => {
            return Err(ApproveError::Validation(
                "kind와 payload.op는 같고 append · replace · remove 중 하나여야 한다.".to_string(),
            ))
        }
    };
    if obj.get("kind").and_then(Value::as_str) != Some(op_static) {
        return Err(ApproveError::Validation(
            "kind와 payload.op는 같고 append · replace · remove 중 하나여야 한다.".to_string(),
        ));
    }
    let path = resolve_target_rule_path(home, payload.get("target"))?;
    if op_static == "remove" {
        return Ok(("remove", path, None));
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let head = if op_static == "append" {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem != proposal_id {
            return Err(ApproveError::Validation(
                "append의 새 규칙 ID는 제안 id여야 한다.".to_string(),
            ));
        }
        "agents: all".to_string()
    } else {
        let profile_root = home.join(".clew").join("profile");
        let spec = format!("HEAD:rules/{file_name}");
        let out = run_profile_git_at(&profile_root, &["show", &spec], None)
            .map_err(|_| ApproveError::Validation("replace 대상이 없다.".to_string()))?;
        let raw_old =
            String::from_utf8(out.stdout).map_err(|e| ApproveError::Validation(e.to_string()))?;
        let stripped_old = strip_bom(&raw_old);
        parse_rule(stripped_old).map_err(|e| ApproveError::Validation(e.to_string()))?;
        stripped_old
            .split('\n')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_string()
    };

    let body = check_body_detailed(payload.get("text"), true)
        .map_err(|err| ApproveError::Validation(format!("payload.{err}")))?;
    if has_region_marker(&body) {
        return Err(ApproveError::Validation(
            "payload.text에 관리 구간 마커 문자열이 있다.".to_string(),
        ));
    }
    Ok((
        op_static,
        path,
        Some(format!("{head}\n\n{body}\n").into_bytes()),
    ))
}

pub(crate) fn check_target_exists(
    profile_root: &Path,
    op: &str,
    path: &Path,
) -> Result<(), ApproveError> {
    if op == "append" && path.exists() {
        return Err(ApproveError::Validation(
            "append 대상이 이미 있다.".to_string(),
        ));
    }
    if op == "remove" {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let spec = format!("HEAD:rules/{file_name}");
        run_profile_git_at(profile_root, &["cat-file", "-e", &spec], None)
            .map_err(|_| ApproveError::Validation("remove 대상이 없다.".to_string()))?;
    }
    Ok(())
}

fn put_rule_bytes(path: &Path, data: Option<&[u8]>) -> io::Result<()> {
    match data {
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        },
        Some(bytes) => write_atomic_bytes(path, bytes, false),
    }
}

pub(crate) fn commit_rule_change(
    profile_root: &Path,
    proposal_id: &str,
    op: &str,
    path: &Path,
    new_bytes: Option<&[u8]>,
) -> Result<(), ApproveError> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let relative = format!("rules/{file_name}");
    let old_bytes = if path.exists() {
        Some(fs::read(path).map_err(|e| ApproveError::Validation(e.to_string()))?)
    } else {
        None
    };

    let commit_msg = format!("{APPROVAL_SUBJECT}{proposal_id} ({op})");
    let step = (|| -> Result<(), ApproveError> {
        put_rule_bytes(path, new_bytes).map_err(|e| ApproveError::Validation(e.to_string()))?;
        run_profile_git_at(profile_root, &["add", "-A", "--", &relative], None)?;
        run_profile_git_at(
            profile_root,
            &["commit", "-q", "-m", &commit_msg, "--", &relative],
            None,
        )?;
        Ok(())
    })();

    if let Err(err) = step {
        let _ = put_rule_bytes(path, old_bytes.as_deref());
        let _ = run_profile_git_at(profile_root, &["reset", "-q", "--", &relative], None);
        return Err(err);
    }
    Ok(())
}
