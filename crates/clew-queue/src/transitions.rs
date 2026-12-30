//! `approve` · `reject` · `later` 대기열 상태 전이 · 잠금 · TOCTOU · 손상 방어
//! (`clew/commands/{approve,reject,later}.py` · `clew/core/pending.py` 대응, V6-02).

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use clew_contracts::{sha256_hex, Approval, ApprovalTier};
use clew_kernel::atomic::is_link;
use clew_kernel::clock::{from_unix_timestamp, UtcDateTime};
use clew_kernel::{acquire_lock, KernelLockError};
use serde_json::{Map, Value};

use crate::cleanup::{
    load_raw_at, matches_rule_id_regex, python_str_repr, RawLoadError, RawPendingEntry,
};
use crate::pending::SNOOZE_MAX_DAYS;
use crate::preview::render_preview_at;
use crate::queue_write::{delete_queued_at, write_raw_entry_at, QueueWriteError};

pub const EDITOR_TOO_FAST_SECS: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFingerprint {
    pub len: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedApprove {
    pub proposal_id: String,
    pub payload: Value,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedReject {
    pub proposal_id: String,
    pub summary: String,
    pub fingerprint: FileFingerprint,
    pub corrupt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedEdit {
    pub proposal_id: String,
    pub original_entry: Map<String, Value>,
    pub original_text: String,
    pub fingerprint: FileFingerprint,
    pub revised_entry: Map<String, Value>,
    pub preview: String,
}

#[derive(Debug)]
pub enum QueueTransitionError {
    NoProfile,
    Busy(String),
    NotFound(String),
    Editor(String),
    ChangedDuringConfirm(String),
    InsufficientApproval { have: u8, need: u8 },
    Value(String),
    Io(io::Error),
}

impl fmt::Display for QueueTransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProfile => f.write_str("profile 저장소가 없다. `clew init`을 먼저 실행한다."),
            Self::Busy(msg)
            | Self::NotFound(msg)
            | Self::Editor(msg)
            | Self::ChangedDuringConfirm(msg)
            | Self::Value(msg) => f.write_str(msg),
            Self::InsufficientApproval { have, need } => {
                write!(f, "승인 등급 부족: 요구={need}, 실제={have}")
            }
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for QueueTransitionError {}

impl From<io::Error> for QueueTransitionError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<QueueWriteError> for QueueTransitionError {
    fn from(err: QueueWriteError) -> Self {
        match err {
            QueueWriteError::Io(e) => Self::Io(e),
            other => Self::Value(other.to_string()),
        }
    }
}

pub(crate) fn ensure_profile_initialized(home: &Path) -> Result<(), QueueTransitionError> {
    if home.join(".clew").join("profile").join(".git").is_dir() {
        Ok(())
    } else {
        Err(QueueTransitionError::NoProfile)
    }
}

pub(crate) fn map_lock_err(err: KernelLockError) -> QueueTransitionError {
    match err {
        KernelLockError::Busy => QueueTransitionError::Busy(err.to_string()),
        KernelLockError::Linked(p) => {
            QueueTransitionError::Value(format!("잠금 파일이 링크다: {}", p.display()))
        }
        KernelLockError::Io(e) => QueueTransitionError::Io(e),
    }
}

pub(crate) fn map_raw_load_err(proposal_id: &str, err: RawLoadError) -> QueueTransitionError {
    match err {
        RawLoadError::NotFound => QueueTransitionError::NotFound(proposal_id.to_string()),
        RawLoadError::Value(msg) => QueueTransitionError::Value(msg),
        RawLoadError::Io(e) => QueueTransitionError::Io(e),
    }
}

pub(crate) fn compute_fingerprint(path: &Path) -> Result<FileFingerprint, QueueTransitionError> {
    if is_link(path) {
        return Err(QueueTransitionError::Value(format!(
            "제안 파일이 링크다: {}",
            path.display()
        )));
    }
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err(QueueTransitionError::NotFound(path.display().to_string()))
        }
        Err(err) => return Err(QueueTransitionError::Io(err)),
    };
    Ok(FileFingerprint {
        len: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
    })
}

/// 60일 이전 신호를 잠금 아래 정리한다 (`commands/pending.py:prune_signals`).
pub fn prune_signals_at(local_root: &Path, now_secs: i64) -> usize {
    clew_signals::prune_at(local_root, now_secs, clew_signals::SIGNAL_RETENTION_DAYS)
}

/// 제안 요약 문자열의 근접 중복(단어쌍 Jaccard 0.6 이상) 여부 (`transcript_scan.is_near_duplicate`).
pub fn is_near_duplicate_summary(a: &str, b: &str) -> bool {
    clew_signals::is_near_duplicate(a, b, 0.6)
}

/// 잠금을 이미 잡은 상태에서 제안 1건의 `snoozed_until`을 `now + days`일로 갱신한다 (`pending.py:snooze`).
pub fn snooze_unlocked_at(
    pending_dir: &Path,
    proposal_id: &str,
    days: u32,
    now: &UtcDateTime,
) -> Result<String, QueueTransitionError> {
    if !(1..=SNOOZE_MAX_DAYS).contains(&days) {
        return Err(QueueTransitionError::Value(format!(
            "days는 1 ~ {SNOOZE_MAX_DAYS}이어야 한다: {days}"
        )));
    }
    let mut entry =
        load_raw_at(pending_dir, proposal_id).map_err(|e| map_raw_load_err(proposal_id, e))?;
    let v_ok = entry.map.get("v").and_then(Value::as_i64) == Some(1);
    let id_ok = entry.map.get("id").and_then(Value::as_str) == Some(proposal_id);
    if !v_ok || !id_ok {
        return Err(QueueTransitionError::Value(
            "제안 파일의 v 또는 id가 틀렸다.".to_string(),
        ));
    }
    let until = from_unix_timestamp(now.unix_secs + i64::from(days) * 86_400, 0).format_iso_utc();
    entry
        .map
        .insert("snoozed_until".to_string(), Value::String(until.clone()));
    write_raw_entry_at(pending_dir, &entry.map)?;
    Ok(until)
}

/// `clew later <id> [--days N]`: `clew.lock` 잠금 아래 신호 정리 후 알림을 미룬다 (`commands/later.py`).
pub fn later_at(
    home: &Path,
    local_root: &Path,
    proposal_id: &str,
    days: u32,
    now: &UtcDateTime,
) -> Result<String, QueueTransitionError> {
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let _ = prune_signals_at(local_root, now.unix_secs);
    snooze_unlocked_at(&clew_root.join("pending"), proposal_id, days, now)
}

/// 깨진 파일(비-UTF8 · 깨진 JSON · 64KB 초과)도 지울 수 있도록 지문과 함께 읽는다 (`pending.py:load_for_reject`).
pub fn load_for_reject_at(
    pending_dir: &Path,
    proposal_id: &str,
) -> Result<(Option<RawPendingEntry>, FileFingerprint), QueueTransitionError> {
    if !matches_rule_id_regex(proposal_id) {
        return Err(QueueTransitionError::Value(format!(
            "제안 id 형식이 틀렸다: {}",
            python_str_repr(proposal_id)
        )));
    }
    if is_link(pending_dir) {
        return Err(QueueTransitionError::Value(format!(
            "pending 폴더가 링크·정션이다: {}",
            pending_dir.display()
        )));
    }
    let path = pending_dir.join(format!("{proposal_id}.json"));
    let fp = compute_fingerprint(&path)?;
    match load_raw_at(pending_dir, proposal_id) {
        Ok(entry) => Ok((Some(entry), fp)),
        Err(RawLoadError::NotFound) => Err(QueueTransitionError::NotFound(proposal_id.to_string())),
        Err(RawLoadError::Value(_)) => Ok((None, fp)),
        Err(RawLoadError::Io(e)) => Err(QueueTransitionError::Io(e)),
    }
}

/// `clew reject <id>` 1단계: `clew.lock` 안에서 대상 지문과 출력 요약을 준비한다 (`commands/reject.py`).
pub fn prepare_reject_at(
    home: &Path,
    proposal_id: &str,
) -> Result<PreparedReject, QueueTransitionError> {
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let (entry_opt, fingerprint) = load_for_reject_at(&clew_root.join("pending"), proposal_id)?;
    let (summary, corrupt) = match entry_opt {
        Some(entry) => (entry.shown_field("summary"), false),
        None => ("읽을 수 없는 제안 파일이다. 지운다.".to_string(), true),
    };
    Ok(PreparedReject {
        proposal_id: proposal_id.to_string(),
        summary,
        fingerprint,
        corrupt,
    })
}

/// `clew reject <id>` 2단계: 등급 1+ `Approval` 확인 뒤 재잠금하여 바이트 불변(TOCTOU)을 확인하고 삭제한다.
pub fn apply_reject_at(
    home: &Path,
    local_root: &Path,
    prepared: &PreparedReject,
    approval: &Approval,
    now: &UtcDateTime,
) -> Result<(), QueueTransitionError> {
    if approval.tier() < ApprovalTier::Tier1 {
        return Err(QueueTransitionError::InsufficientApproval {
            have: approval.tier().as_u8(),
            need: ApprovalTier::Tier1.as_u8(),
        });
    }
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let pending_dir = clew_root.join("pending");
    let (_, current_fp) = load_for_reject_at(&pending_dir, &prepared.proposal_id)?;
    if current_fp != prepared.fingerprint {
        return Err(QueueTransitionError::ChangedDuringConfirm(
            "확인하는 동안 제안 파일이 바뀌었다. 다시 `reject`해서 확인한다.".to_string(),
        ));
    }
    let _ = prune_signals_at(local_root, now.unix_secs);
    delete_queued_at(&pending_dir, &prepared.proposal_id)?;
    Ok(())
}

/// `clew approve <id>` 1단계: `clew.lock` 안에서 `payload`를 읽고 동적 미리보기를 렌더링한다 (`commands/approve.py`).
pub fn prepare_approve_at(
    home: &Path,
    proposal_id: &str,
) -> Result<PreparedApprove, QueueTransitionError> {
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let entry = load_raw_at(&clew_root.join("pending"), proposal_id)
        .map_err(|e| map_raw_load_err(proposal_id, e))?;
    let payload = entry.payload().cloned().unwrap_or(Value::Null);
    let preview = render_preview_at(&clew_root.join("profile"), Some(&payload))
        .map_err(|e| QueueTransitionError::Value(e.to_string()))?;
    Ok(PreparedApprove {
        proposal_id: proposal_id.to_string(),
        payload,
        preview,
    })
}

/// 승인 대기 중 `payload`가 바뀌지 않았는지 재검증한다.
pub fn verify_approve_unchanged_at(
    pending_dir: &Path,
    prepared: &PreparedApprove,
) -> Result<(), QueueTransitionError> {
    let current = load_raw_at(pending_dir, &prepared.proposal_id)
        .map_err(|e| map_raw_load_err(&prepared.proposal_id, e))?;
    let current_payload = current.payload().unwrap_or(&Value::Null);
    if current_payload != &prepared.payload {
        return Err(QueueTransitionError::ChangedDuringConfirm(
            "확인하는 동안 제안 파일이 바뀌었다. 다시 `approve`해서 확인한다.".to_string(),
        ));
    }
    Ok(())
}
