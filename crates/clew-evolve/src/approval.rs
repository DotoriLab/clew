//! 제안 승인(`approve`) · 수정 승인(`edit`) 적용 · 커밋 · 감사 해시 준비 · `sync`
//! (`clew/core/approval.py` · `clew/commands/{approve,edit}.py` 대응, V6-02).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use clew_contracts::{Approval, ApprovalTier};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::profile_repo::{run_profile_git_at, GitError};
use clew_kernel::{acquire_lock, HeldLock};
use clew_queue::{
    check_proposal_privacy_and_markers, delete_queued_at, matches_rule_id_regex, prune_signals_at,
    python_str_repr, verify_approve_unchanged_at, write_verified_edit_locked_at, PreparedApprove,
    PreparedEdit, ProposalContentError,
};
use clew_rules::sync_approved_at;
use serde_json::Value;

pub use crate::approval_plan::{
    check_audit_log_ready_at, has_tier2_commit_audit_at, ApproveError, ApproveOutcome,
    AuditCommitInfo, APPROVAL_SUBJECT, LEGACY_APPROVAL_SUBJECT, MAX_QUEUED_BYTES,
};
use crate::approval_plan::{check_target_exists, commit_rule_change, plan_rule_change_at};

/// 등급 2 `Approval`을 검증하고 `pending/<id>.json` 1건을 적용·커밋·감사 콜백 호출·큐 삭제·`sync`한다 (`approval.py:approve`).
pub fn approve_with_audit_at<F>(
    home: &Path,
    dev_repo_root: Option<&Path>,
    proposal_id: &str,
    shown_payload: Option<&Value>,
    approval: &Approval,
    record_audit: F,
) -> Result<ApproveOutcome, ApproveError>
where
    F: FnOnce(&AuditCommitInfo) -> Result<(), String>,
{
    if approval.tier() < ApprovalTier::Tier2 {
        return Err(ApproveError::InsufficientApproval {
            have: approval.tier().as_u8(),
            need: ApprovalTier::Tier2.as_u8(),
        });
    }
    if !matches_rule_id_regex(proposal_id) {
        return Err(ApproveError::Validation(format!(
            "제안 id 형식이 틀렸다: {}",
            python_str_repr(proposal_id)
        )));
    }
    let clew_root = home.join(".clew");
    let pending_dir = clew_root.join("pending");
    let queued = pending_dir.join(format!("{proposal_id}.json"));
    if is_link(home) || is_link(&clew_root) || is_link(&pending_dir) || is_link(&queued) {
        return Err(ApproveError::Validation(
            "링크 · 정션을 거치는 제안 파일은 읽지 않는다.".to_string(),
        ));
    }

    let file = match File::open(&queued) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(ApproveError::NotFound(queued))
        }
        Err(err) => return Err(ApproveError::Validation(err.to_string())),
    };
    let mut buf = Vec::new();
    file.take((MAX_QUEUED_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| ApproveError::Validation(e.to_string()))?;
    if buf.len() > MAX_QUEUED_BYTES {
        return Err(ApproveError::Validation(format!(
            "제안 파일이 {MAX_QUEUED_BYTES}바이트를 넘는다."
        )));
    }
    let raw_str = std::str::from_utf8(&buf).map_err(|e| ApproveError::Validation(e.to_string()))?;
    let proposal: Value = serde_json::from_str(strip_bom(raw_str))
        .map_err(|e| ApproveError::Validation(e.to_string()))?;

    let (op, path, new_bytes) = plan_rule_change_at(home, proposal_id, &proposal)?;
    let payload_val = proposal.get("payload").unwrap_or(&Value::Null);
    if let Some(shown) = shown_payload {
        if payload_val != shown {
            return Err(ApproveError::Validation(
                "확인하는 동안 제안 파일이 바뀌었다. 다시 `approve`해서 확인한다.".to_string(),
            ));
        }
    }

    let summary_str = proposal
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("");
    let body_opt = payload_val.get("text").and_then(Value::as_str);
    if let Err(ProposalContentError::Privacy(hits)) =
        check_proposal_privacy_and_markers(summary_str, body_opt)
    {
        return Err(ApproveError::Validation(format!(
            "개인정보: {}",
            hits.join(", ")
        )));
    }

    let profile_root = clew_root.join("profile");
    if !profile_root.join(".git").is_dir() {
        return Err(ApproveError::Git(GitError(
            "profile 저장소가 없다. `clew init`을 먼저 실행한다.".to_string(),
        )));
    }
    let log_out = run_profile_git_at(&profile_root, &["log", "-1", "--format=%s"], None)?;
    let last_subject = log_out.stdout_utf8_lossy().trim().to_string();
    let expected_subject = format!("{APPROVAL_SUBJECT}{proposal_id} ({op})");
    let disk_bytes = if path.exists() {
        Some(fs::read(&path).map_err(|e| ApproveError::Validation(e.to_string()))?)
    } else {
        None
    };
    let already_committed = last_subject == expected_subject && new_bytes == disk_bytes;

    let mut audit_error: Option<String> = None;
    let head_sha = if !already_committed {
        check_target_exists(&profile_root, op, &path)?;
        check_audit_log_ready_at(home).map_err(ApproveError::AuditReady)?;
        commit_rule_change(&profile_root, proposal_id, op, &path, new_bytes.as_deref())?;
        run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)?
            .stdout_utf8_lossy()
            .trim()
            .to_ascii_lowercase()
    } else {
        run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)?
            .stdout_utf8_lossy()
            .trim()
            .to_ascii_lowercase()
    };

    let audit_info = AuditCommitInfo {
        commit_sha: head_sha.clone(),
        tier: ApprovalTier::Tier2,
        action: "approve",
        method: approval.method(),
        summary: expected_subject,
    };

    if !already_committed {
        if let Err(err) = record_audit(&audit_info) {
            audit_error = Some(err);
        }
    } else if !has_tier2_commit_audit_at(home, &head_sha) {
        match check_audit_log_ready_at(home) {
            Ok(_) => {
                if let Err(err) = record_audit(&audit_info) {
                    audit_error = Some(err);
                }
            }
            Err(err) => audit_error = Some(err),
        }
    }

    if let Some(ae) = audit_error {
        return match sync_approved_at(home, dev_repo_root, approval) {
            Ok(_) => Err(ApproveError::CommittedNotSynced {
                message: format!(
                    "커밋·반영됨 · 감사 기록 실패: {ae} (고친 뒤 다시 `clew approve {proposal_id}`)"
                ),
                audit: audit_info,
            }),
            Err(se) => Err(ApproveError::CommittedNotSynced {
                message: format!(
                    "커밋됨 · 반영 실패: {se} (고친 뒤 `clew sync`) / 감사 기록 실패: {ae}"
                ),
                audit: audit_info,
            }),
        };
    }

    let unlink_res = delete_queued_at(&pending_dir, proposal_id);
    let (changed, warnings) = sync_approved_at(home, dev_repo_root, approval).map_err(|se| {
        ApproveError::CommittedNotSynced {
            message: format!("커밋됨 · 반영 실패: {se} (고친 뒤 `clew sync`)"),
            audit: audit_info.clone(),
        }
    })?;
    unlink_res.map_err(|e| ApproveError::Validation(e.to_string()))?;

    Ok(ApproveOutcome {
        changed,
        warnings,
        audit: audit_info,
        already_committed,
    })
}

/// `clew approve <id>` 2단계: `clew.lock` 획득 후 `payload` 불변 재검증 · 신호 정리 · 승인 적용.
pub fn approve_locked_with_audit_at<F>(
    home: &Path,
    local_root: &Path,
    dev_repo_root: Option<&Path>,
    prepared: &PreparedApprove,
    approval: &Approval,
    now_secs: i64,
    record_audit: F,
) -> Result<ApproveOutcome, ApproveError>
where
    F: FnOnce(&HeldLock, &AuditCommitInfo) -> Result<(), String>,
{
    let clew_root = home.join(".clew");
    let held = acquire_lock(Some(&clew_root.join("clew.lock")))
        .map_err(|e| ApproveError::Lock(e.to_string()))?;
    verify_approve_unchanged_at(&clew_root.join("pending"), prepared)
        .map_err(|e| ApproveError::Validation(e.to_string()))?;
    let _ = prune_signals_at(local_root, now_secs);
    approve_with_audit_at(
        home,
        dev_repo_root,
        &prepared.proposal_id,
        Some(&prepared.payload),
        approval,
        |info| record_audit(&held, info),
    )
}

/// `clew edit <id>` 2단계: `clew.lock` 획득 후 원본 불변 재검증 · 수정본 선저장 · 승인 적용 (`commands/edit.py:100-107`).
pub fn edit_approve_locked_with_audit_at<F>(
    home: &Path,
    local_root: &Path,
    dev_repo_root: Option<&Path>,
    prepared: &PreparedEdit,
    approval: &Approval,
    now_secs: i64,
    record_audit: F,
) -> Result<ApproveOutcome, ApproveError>
where
    F: FnOnce(&HeldLock, &AuditCommitInfo) -> Result<(), String>,
{
    if approval.tier() < ApprovalTier::Tier2 {
        return Err(ApproveError::InsufficientApproval {
            have: approval.tier().as_u8(),
            need: ApprovalTier::Tier2.as_u8(),
        });
    }
    let clew_root = home.join(".clew");
    let held = acquire_lock(Some(&clew_root.join("clew.lock")))
        .map_err(|e| ApproveError::Lock(e.to_string()))?;
    write_verified_edit_locked_at(&clew_root.join("pending"), local_root, prepared, now_secs)
        .map_err(|e| ApproveError::Validation(e.to_string()))?;
    let revised_payload = prepared.revised_entry.get("payload");
    approve_with_audit_at(
        home,
        dev_repo_root,
        &prepared.proposal_id,
        revised_payload,
        approval,
        |info| record_audit(&held, info),
    )
}
