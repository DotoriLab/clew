//! V2-03 런타임 상태 · 프로필 · 설치 · 신호 · 알림 파일 계약 타입 및 검증 함수.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::queue_obs_contracts::{
    ensure_no_duplicate_json_keys, parse_allow_once_token, parse_allow_once_token_at,
    parse_hook_error_record, parse_pending_entry, parse_proposal_submission, parse_warn_log_record,
    AllowOnceToken, HookErrorRecord, PendingEntry, PendingPayload, ProposalItem,
    ProposalSubmission, WarnLogRecord, ALLOW_ONCE_DEFAULT_TTL_SECS, ALLOW_ONCE_MAX_TTL_SECS,
    HOOK_ERROR_MAX_BYTES, PENDING_EXPIRE_DAYS, PENDING_INBOX_STALE_SECS, PENDING_QUEUE_CAP,
    PENDING_SNOOZE_MAX_DAYS, PENDING_TMP_STALE_SECS, PROPOSAL_INBOX_MAX_BYTES, PROPOSAL_MAX_USED,
    WARN_LOG_MAX_BYTES,
};
use crate::schemas::{
    has_control_or_bidi, has_region_marker, is_hex_any, is_hex_lower, is_portable_abs_path,
    is_rule_id, is_utc_timestamp, AgentId, ConsentValue, InstallMode, SignalKind, ORCA_ROLES,
};
use crate::{ContractError, SafetyMode};

pub const NOTIFIED_MAX_BYTES: usize = 4096;

const PERMISSION_MODES: &[&str] = &[
    "default",
    "plan",
    "acceptEdits",
    "auto",
    "dontAsk",
    "bypassPermissions",
];
const SIGNAL_ERROR_CLASSES: &[&str] = &[
    "timeout",
    "rate_limit",
    "permission",
    "network",
    "cancelled",
    "file_lock",
    "shell_syntax",
    "missing_path",
    "encoding",
    "git_conflict",
    "other",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentRecord {
    pub value: ConsentValue,
    pub at: String,
}

/// `<local_dir>/state.json` 계약 (모르는 최상위 필드 보존).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<ConsentRecord>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl StateFile {
    pub fn validate(&self) -> Result<(), ContractError> {
        if let Some(salt) = &self.salt {
            if !is_hex_any(salt, 32) {
                return Err(ContractError::Validation(format!(
                    "state.salt는 32자 16진수여야 함: {salt}"
                )));
            }
        }
        if let Some(consent) = &self.consent {
            if !is_utc_timestamp(&consent.at) {
                return Err(ContractError::Validation(format!(
                    "state.consent.at 시각 형식 오류: {}",
                    consent.at
                )));
            }
        }
        Ok(())
    }
}

/// `profile.json`의 `orca` 하위 객체 (`vault`·`roles` 외 키 금지).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrcaProfileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<String, String>,
}

/// `~/.clew/profile/profile.json` 계약 (모르는 최상위 필드 보존).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileFile {
    pub agents: Vec<AgentId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_agents: Vec<AgentId>,
    #[serde(default = "default_ko")]
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_gate_mode: Option<SafetyMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extras: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orca: Option<OrcaProfileConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<BTreeMap<String, Vec<String>>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_ko() -> String {
    "ko".to_string()
}

fn validate_printable_bounded(
    field: &str,
    val: &str,
    max_chars: usize,
) -> Result<(), ContractError> {
    let count = val.chars().count();
    if count == 0 || count > max_chars || has_control_or_bidi(val, false) {
        return Err(ContractError::Validation(format!(
            "{field}는 출력 가능한 1~{max_chars}자 문자열이어야 함"
        )));
    }
    if has_region_marker(val) {
        return Err(ContractError::Validation(format!(
            "{field}에 관리 구간 마커 문자열이 있음"
        )));
    }
    Ok(())
}

impl ProfileFile {
    pub fn validate(&self) -> Result<(), ContractError> {
        crate::validate_non_empty("profile.language", &self.language)?;
        if let Some(extras) = &self.extras {
            crate::validate_non_empty_items("profile.extras", extras)?;
        }
        if let Some(orca) = &self.orca {
            if let Some(vault) = &orca.vault {
                validate_printable_bounded("profile.orca.vault", vault, 500)?;
                if !is_portable_abs_path(vault) {
                    return Err(ContractError::Validation(format!(
                        "profile.orca.vault는 절대 경로여야 함: {vault}"
                    )));
                }
            }
            for (role, target) in &orca.roles {
                if !ORCA_ROLES.contains(&role.as_str()) {
                    return Err(ContractError::Validation(format!(
                        "알 수 없는 orca.roles 역할: {role}"
                    )));
                }
                validate_printable_bounded("profile.orca.roles", target, 80)?;
            }
        }
        if let Some(modes) = &self.modes {
            for (mode_name, skills) in modes {
                crate::validate_non_empty("profile.modes.key", mode_name)?;
                crate::validate_non_empty_items("profile.modes.skills", skills)?;
            }
        }
        Ok(())
    }
}

/// `~/.clew/runtime.json` 계약 (정본 6키 + 모르는 키 보존, V7-02에서 `python` 키 제거).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_added: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_dirs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin_hashes: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_repo_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_mode: Option<InstallMode>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl RuntimeFile {
    pub fn validate(&self) -> Result<(), ContractError> {
        if let Some(vf) = &self.vault_files {
            crate::validate_non_empty_items("runtime.vault_files", vf)?;
        }
        if let Some(md) = &self.made_dirs {
            crate::validate_non_empty_items("runtime.made_dirs", md)?;
        }
        if let Some(hashes) = &self.bin_hashes {
            for (name, hex) in hashes {
                crate::validate_non_empty("runtime.bin_hashes.key", name)?;
                if !is_hex_lower(hex, 64) {
                    return Err(ContractError::Validation(format!(
                        "runtime.bin_hashes[{name}]은 64자 소문자 SHA-256이어야 함: {hex}"
                    )));
                }
            }
        }
        if let Some(root) = &self.dev_repo_root {
            if !is_portable_abs_path(root) {
                return Err(ContractError::Validation(format!(
                    "runtime.dev_repo_root는 절대 경로여야 함: {root}"
                )));
            }
        }
        Ok(())
    }
}

/// `<local_dir>/signals/signals.<agent>.jsonl` 한 줄 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalRecord {
    pub v: u32,
    pub ts: String,
    pub agent: AgentId,
    pub kind: SignalKind,
    pub proj: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    #[serde(
        rename = "terminationReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub termination_reason: Option<String>,
    #[serde(
        rename = "executionNum",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub execution_num: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_class: Option<String>,
}

impl SignalRecord {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 {
            return Err(ContractError::Validation(format!(
                "signal.v는 1이어야 함: {}",
                self.v
            )));
        }
        if !is_utc_timestamp(&self.ts) {
            return Err(ContractError::Validation(format!(
                "signal.ts 형식 오류: {}",
                self.ts
            )));
        }
        if !is_hex_lower(&self.proj, 8) {
            return Err(ContractError::Validation(format!(
                "signal.proj는 8자 소문자 16진수여야 함: {}",
                self.proj
            )));
        }
        if let Some(pm) = &self.permission_mode {
            if !PERMISSION_MODES.contains(&pm.as_str()) {
                return Err(ContractError::Validation(format!(
                    "알 수 없는 permission_mode: {pm}"
                )));
            }
        }
        if let Some(reason) = &self.termination_reason {
            if reason.is_empty()
                || reason.len() > 32
                || !reason.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
            {
                return Err(ContractError::Validation(format!(
                    "유효하지 않은 terminationReason: {reason}"
                )));
            }
        }
        if let Some(num) = self.execution_num {
            if num > 1_000_000 {
                return Err(ContractError::Validation(format!(
                    "executionNum 범위 초과: {num}"
                )));
            }
        }
        if let Some(ec) = &self.error_class {
            if !SIGNAL_ERROR_CLASSES.contains(&ec.as_str()) {
                return Err(ContractError::Validation(format!(
                    "알 수 없는 error_class: {ec}"
                )));
            }
        }
        Ok(())
    }
}

/// `<local_dir>/notified.<agent>.json` 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifiedFile {
    pub v: u32,
    pub last: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl NotifiedFile {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 {
            return Err(ContractError::Validation(format!(
                "notified.v는 1이어야 함: {}",
                self.v
            )));
        }
        if !is_utc_timestamp(&self.last) {
            return Err(ContractError::Validation(format!(
                "notified.last 시각 형식 오류: {}",
                self.last
            )));
        }
        if let Some(ids) = &self.ids {
            for id in ids {
                if !is_rule_id(id) {
                    return Err(ContractError::Validation(format!(
                        "notified.ids의 잘못된 제안 id: {id}"
                    )));
                }
            }
        }
        Ok(())
    }
}

pub fn parse_state_file(json: &str) -> Result<StateFile, ContractError> {
    let parsed: StateFile =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_profile_file(json: &str) -> Result<ProfileFile, ContractError> {
    let parsed: ProfileFile =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_runtime_file(json: &str) -> Result<RuntimeFile, ContractError> {
    let parsed: RuntimeFile =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_signal_record(json: &str) -> Result<SignalRecord, ContractError> {
    let parsed: SignalRecord =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_notified_file(json: &str) -> Result<NotifiedFile, ContractError> {
    let parsed: NotifiedFile =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_jsonl_records<T, F>(jsonl: &str, mut parser: F) -> Result<Vec<T>, ContractError>
where
    F: FnMut(&str) -> Result<T, ContractError>,
{
    let mut out = Vec::new();
    for line in jsonl.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(parser(trimmed)?);
        }
    }
    Ok(out)
}
