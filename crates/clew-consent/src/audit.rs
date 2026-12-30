//! `~/.clew/audit/approvals.jsonl` 원자 감사 기록기 · 초기 기준선 기록 · 미승인 `profile/` 커밋 판정.

use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_contracts::schemas::is_hex_lower;
use clew_contracts::{
    validate_approval_audit_json, Approval, ApprovalAuditRecord, ApprovalMethod, ApprovalTier,
    AuditRecordKind, ContractError, AUDIT_LOG_MAX_BYTES,
};
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::clock::{resolve_now_for, TEST_NOW_ENV};
pub use clew_kernel::profile_audit::{
    approvals_file_at, audit_dir_at, UnapprovedCommitsReport, AUDIT_LOG_OVERFLOW_RECOVERY_MSG,
};
use clew_kernel::profile_audit::{
    inspect_unapproved_profile_commits_at, read_audit_records_at as kernel_read_audit_records_at,
    ProfileAuditError,
};
use clew_kernel::profile_git::run_profile_git_at;
use clew_kernel::{acquire_lock, try_acquire_existing, HeldLock, KernelLockError};
use clew_platform::{path_link_count, restrict_to_owner};

use crate::engine::sanitize_audit_summary;
use crate::error::ConsentError;

fn map_profile_audit_err(err: ProfileAuditError) -> ConsentError {
    match err {
        ProfileAuditError::LinkedPath(p) => ConsentError::LinkedPath(p),
        ProfileAuditError::Contract(c) => ConsentError::Contract(c),
        ProfileAuditError::Git(g) => ConsentError::Git(g),
        ProfileAuditError::Io(m) => ConsentError::Io(m),
    }
}

pub(crate) fn ensure_clew_dir_ready(home: &Path) -> Result<PathBuf, ConsentError> {
    if is_link(home) {
        return Err(ConsentError::LinkedPath(home.to_path_buf()));
    }
    let clew_dir = home.join(".clew");
    if is_link(&clew_dir) {
        return Err(ConsentError::LinkedPath(clew_dir));
    }
    if !clew_dir.exists() {
        fs::create_dir_all(&clew_dir)
            .map_err(|e| ConsentError::Io(format!("{}: {e}", clew_dir.display())))?;
    }
    Ok(clew_dir)
}

fn normalize_commit_sha(raw: &str) -> Result<String, ConsentError> {
    let lower = raw.trim().to_ascii_lowercase();
    if !is_hex_lower(&lower, 40) {
        return Err(ConsentError::Contract(ContractError::Validation(format!(
            "유효한 40자 git 커밋 해시가 아님: {raw}"
        ))));
    }
    Ok(lower)
}

fn ensure_baseline_action(approval: &Approval) -> Result<(), ConsentError> {
    if matches!(
        approval.action(),
        "baseline" | "baseline_init" | "baseline_reset"
    ) {
        Ok(())
    } else {
        Err(ConsentError::Contract(ContractError::Validation(format!(
            "감사 기준선 기록은 baseline 계열 action 승인만 허용됨: 실제={}",
            approval.action()
        ))))
    }
}

fn append_audit_record_inner(
    home: &Path,
    record: &ApprovalAuditRecord,
) -> Result<(), ConsentError> {
    record.validate()?;
    let _clew_dir = ensure_clew_dir_ready(home)?;
    let audit_dir = audit_dir_at(home);
    if is_link(&audit_dir) {
        return Err(ConsentError::LinkedPath(audit_dir));
    }
    if !audit_dir.exists() {
        fs::create_dir_all(&audit_dir)
            .map_err(|e| ConsentError::Io(format!("{}: {e}", audit_dir.display())))?;
    }
    restrict_to_owner(&audit_dir)
        .map_err(|e| ConsentError::Io(format!("감사 폴더 ACL 설정 실패: {e}")))?;

    let approvals_path = approvals_file_at(home);
    if is_link(&approvals_path) {
        return Err(ConsentError::LinkedPath(approvals_path));
    }
    if path_link_count(&approvals_path)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", approvals_path.display())))?
        > 1
    {
        return Err(ConsentError::LinkedPath(approvals_path));
    }

    let encoded_line = serde_json::to_string(record)
        .map_err(|e| ConsentError::Contract(ContractError::Json(e.to_string())))?;
    validate_approval_audit_json(&encoded_line)?;

    let mut content = if approvals_path.exists() {
        let file = File::open(&approvals_path)
            .map_err(|e| ConsentError::Io(format!("{}: {e}", approvals_path.display())))?;
        let mut buf = Vec::new();
        file.take((AUDIT_LOG_MAX_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| ConsentError::Io(format!("{}: {e}", approvals_path.display())))?;
        if buf.len() > AUDIT_LOG_MAX_BYTES {
            return Err(ConsentError::Io(
                AUDIT_LOG_OVERFLOW_RECOVERY_MSG.to_string(),
            ));
        }
        let raw_txt = std::str::from_utf8(&buf)
            .map_err(|_| ConsentError::Io("approvals.jsonl이 유효한 UTF-8이 아님".to_string()))?;
        strip_bom(raw_txt).to_string()
    } else {
        String::new()
    };

    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    if content.len() + encoded_line.len() + 1 > AUDIT_LOG_MAX_BYTES {
        return Err(ConsentError::Io(
            AUDIT_LOG_OVERFLOW_RECOVERY_MSG.to_string(),
        ));
    }
    content.push_str(&encoded_line);
    content.push('\n');

    write_atomic_bytes(&approvals_path, content.as_bytes(), false)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", approvals_path.display())))?;
    restrict_to_owner(&approvals_path)
        .map_err(|e| ConsentError::Io(format!("approvals.jsonl ACL 설정 실패: {e}")))?;
    Ok(())
}

pub fn append_audit_record_locked(
    home: &Path,
    _lock: &HeldLock,
    record: &ApprovalAuditRecord,
) -> Result<(), ConsentError> {
    append_audit_record_inner(home, record)
}

pub fn append_audit_record_at(
    home: &Path,
    record: &ApprovalAuditRecord,
) -> Result<(), ConsentError> {
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    append_audit_record_locked(home, &lock, record)
}

pub fn record_approval_locked(
    home: &Path,
    lock: &HeldLock,
    approval: &Approval,
    summary: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let commit = match commit_sha {
        Some(raw) => Some(normalize_commit_sha(raw)?),
        None => None,
    };
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: approval.issued_at().to_string(),
        kind: AuditRecordKind::Approval,
        tier: approval.tier(),
        action: approval.action().to_string(),
        method: Some(approval.method()),
        commit,
        summary: summary.and_then(sanitize_audit_summary),
    };
    append_audit_record_locked(home, lock, &rec)?;
    Ok(rec)
}

pub fn record_approval_at(
    home: &Path,
    approval: &Approval,
    summary: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    record_approval_locked(home, &lock, approval, summary, commit_sha)
}

#[allow(clippy::too_many_arguments)]
pub fn record_profile_commit_locked(
    home: &Path,
    lock: &HeldLock,
    tier: ApprovalTier,
    action: &str,
    commit_sha: &str,
    method: Option<ApprovalMethod>,
    summary: Option<&str>,
    test_now: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let sha = normalize_commit_sha(commit_sha)?;
    let ts = resolve_now_for(home, test_now).format_iso_utc();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts,
        kind: AuditRecordKind::Commit,
        tier,
        action: action.to_string(),
        method,
        commit: Some(sha),
        summary: summary.and_then(sanitize_audit_summary),
    };
    append_audit_record_locked(home, lock, &rec)?;
    Ok(rec)
}

pub fn record_profile_commit_at(
    home: &Path,
    tier: ApprovalTier,
    action: &str,
    commit_sha: &str,
    method: Option<ApprovalMethod>,
    summary: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    let test_now = env::var(TEST_NOW_ENV).ok();
    record_profile_commit_locked(
        home,
        &lock,
        tier,
        action,
        commit_sha,
        method,
        summary,
        test_now.as_deref(),
    )
}

/// 커밋 직후 내부 하위 명령(`clew _audit-commit`)이 호출하는 단일 감사 기록 함수 (`V5-09` ②).
///
/// `commit_sha`가 실제 `<home>/.clew/profile` git 저장소에 존재하는 커밋 객체인지 검증한 뒤 기록한다.
/// 부모 Python 명령(`approve`, `rollback`, `profile import` 등)이 이미 `clew.lock`을 잡고 있는
/// 자식 호출(`allow_parent_lock == true`)에 한해 `KernelLockError::Busy`에서도 원자 추가 쓰기를 허용한다.
pub fn record_profile_commit_cli_at(
    home: &Path,
    tier: ApprovalTier,
    action: &str,
    commit_sha: &str,
    method: Option<ApprovalMethod>,
    summary: Option<&str>,
    allow_parent_lock: bool,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let sha = normalize_commit_sha(commit_sha)?;
    let profile_root = home.join(".clew").join("profile");
    let verify_obj = format!("{sha}^{{commit}}");
    run_profile_git_at(
        &profile_root,
        &["rev-parse", "--verify", "-q", &verify_obj],
        None,
    )?;

    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock_path = clew_dir.join("clew.lock");
    let test_now = env::var(TEST_NOW_ENV).ok();
    if allow_parent_lock {
        match try_acquire_existing(&lock_path) {
            Ok(Some(lock)) => record_profile_commit_locked(
                home,
                &lock,
                tier,
                action,
                &sha,
                method,
                summary,
                test_now.as_deref(),
            ),
            Ok(None) | Err(KernelLockError::Busy) => {
                let ts = resolve_now_for(home, test_now.as_deref()).format_iso_utc();
                let rec = ApprovalAuditRecord {
                    v: 1,
                    ts,
                    kind: AuditRecordKind::Commit,
                    tier,
                    action: action.to_string(),
                    method,
                    commit: Some(sha),
                    summary: summary.and_then(sanitize_audit_summary),
                };
                append_audit_record_inner(home, &rec)?;
                Ok(rec)
            }
            Err(err) => Err(ConsentError::Lock(err)),
        }
    } else {
        let lock = acquire_lock(Some(&lock_path))?;
        record_profile_commit_locked(
            home,
            &lock,
            tier,
            action,
            &sha,
            method,
            summary,
            test_now.as_deref(),
        )
    }
}

pub fn record_baseline_locked(
    home: &Path,
    lock: &HeldLock,
    approval: &Approval,
    commit_sha: &str,
    summary: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    approval.require_tier(ApprovalTier::Tier2)?;
    ensure_baseline_action(approval)?;
    let sha = normalize_commit_sha(commit_sha)?;
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: approval.issued_at().to_string(),
        kind: AuditRecordKind::Baseline,
        tier: ApprovalTier::Tier2,
        action: approval.action().to_string(),
        method: Some(approval.method()),
        commit: Some(sha),
        summary: summary.and_then(sanitize_audit_summary),
    };
    append_audit_record_locked(home, lock, &rec)?;
    Ok(rec)
}

pub fn record_baseline_at(
    home: &Path,
    approval: &Approval,
    commit_sha: &str,
    summary: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    record_baseline_locked(home, &lock, approval, commit_sha, summary)
}

/// `profile/` 저장소의 현재 `HEAD` 해시를 읽어 등급 2 승인 기준선으로 기록한다 (`PLAN_v2.md` 4.8절 C4 F-02).
pub fn record_current_head_baseline_at(
    home: &Path,
    approval: &Approval,
    summary: Option<&str>,
) -> Result<ApprovalAuditRecord, ConsentError> {
    approval.require_tier(ApprovalTier::Tier2)?;
    ensure_baseline_action(approval)?;
    let profile_root = home.join(".clew").join("profile");
    let out = run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)?;
    let head_sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    record_baseline_at(home, approval, &head_sha, summary)
}

/// 초기 기준선이 아직 없을 때만 현재 `profile/` `HEAD`를 등급 2 기준선으로 1회 기록한다 (`V5-09` ③).
/// 이미 `kind == "baseline"` 기록이 있으면 새로 쓰지 않고 `(기존 기준선 기록, false)`를 반환한다.
pub fn ensure_initial_baseline_once_at(
    home: &Path,
    approval: &Approval,
    summary: Option<&str>,
) -> Result<(ApprovalAuditRecord, bool), ConsentError> {
    approval.require_tier(ApprovalTier::Tier2)?;
    ensure_baseline_action(approval)?;
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    let existing = read_audit_records_at(home)?;
    if let Some(found) = existing
        .into_iter()
        .rev()
        .find(|r| r.kind == AuditRecordKind::Baseline)
    {
        return Ok((found, false));
    }
    let profile_root = home.join(".clew").join("profile");
    let out = run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)?;
    let head_sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let rec = record_baseline_locked(home, &lock, approval, &head_sha, summary)?;
    Ok((rec, true))
}

pub fn read_audit_records_at(home: &Path) -> Result<Vec<ApprovalAuditRecord>, ConsentError> {
    kernel_read_audit_records_at(home).map_err(map_profile_audit_err)
}

/// `profile/` git 이력과 `approvals.jsonl`을 대조해 미승인 커밋 목록과 `rules/` 변경 여부를 판정한다.
pub fn inspect_unapproved_commits_at(home: &Path) -> Result<UnapprovedCommitsReport, ConsentError> {
    inspect_unapproved_profile_commits_at(home).map_err(map_profile_audit_err)
}

/// `<home>/.clew/profile`의 현재 `HEAD` 40자 커밋 해시를 조회한다(저장소 미초기화 시 `None`).
pub fn profile_head_sha_at(home: &Path) -> Option<String> {
    let profile_root = home.join(".clew").join("profile");
    if !profile_root.join(".git").is_dir() {
        return None;
    }
    let out = run_profile_git_at(
        &profile_root,
        &["rev-parse", "--verify", "-q", "HEAD"],
        None,
    )
    .ok()?;
    let sha = String::from_utf8_lossy(&out.stdout)
        .trim()
        .to_ascii_lowercase();
    is_hex_lower(&sha, 40).then_some(sha)
}

/// `head_before..HEAD` 구간에 새로 생성된 모든 `profile/` 커밋을 `approvals.jsonl`에 감사 기록한다 (`V5-09` ②).
pub fn record_new_profile_commits_at(
    home: &Path,
    head_before: Option<&str>,
    tier: ApprovalTier,
    action: &str,
    method: Option<ApprovalMethod>,
    test_now: Option<&str>,
) -> Result<Vec<ApprovalAuditRecord>, ConsentError> {
    let profile_root = home.join(".clew").join("profile");
    if !profile_root.join(".git").is_dir() {
        return Ok(Vec::new());
    }
    let Some(head_after) = profile_head_sha_at(home) else {
        return Ok(Vec::new());
    };
    if head_before.is_some_and(|b| b.eq_ignore_ascii_case(&head_after)) {
        return Ok(Vec::new());
    }
    let rev_spec = match head_before {
        Some(prev) => format!("{}..HEAD", normalize_commit_sha(prev)?),
        None => "HEAD".to_string(),
    };
    let out = run_profile_git_at(
        &profile_root,
        &["log", "--reverse", "--format=%H%x09%s", &rev_spec],
        None,
    )?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let existing: std::collections::BTreeSet<String> = read_audit_records_at(home)?
        .into_iter()
        .filter(|r| matches!(r.kind, AuditRecordKind::Commit | AuditRecordKind::Baseline))
        .filter_map(|r| r.commit)
        .collect();

    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    let mut written = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (sha_part, subj_part) = match trimmed.split_once('\t') {
            Some((h, s)) => (h.trim(), Some(s.trim())),
            None => (trimmed, None),
        };
        let norm_sha = normalize_commit_sha(sha_part)?;
        if existing.contains(&norm_sha) {
            continue;
        }
        let rec = record_profile_commit_locked(
            home, &lock, tier, action, &norm_sha, method, subj_part, test_now,
        )?;
        written.push(rec);
    }
    Ok(written)
}
