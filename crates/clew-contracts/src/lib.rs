#![forbid(unsafe_code, clippy::disallowed_methods)]
//! clew 계층 · 명령 · 보안 정책 정본 데이터와 serde 계약 타입.

pub mod consent;
pub mod extras;
pub mod file_contracts;
pub mod layers;
pub mod modes;
pub mod portable_regex;
pub mod queue_obs_contracts;
pub mod safety;
pub mod schemas;
pub mod secrets;
pub mod slot_manifest;
pub mod snapshot;
pub mod value_rule;

#[cfg(test)]
mod consent_tests;
#[cfg(test)]
mod file_contracts_tests;
#[cfg(test)]
mod modes_snapshot_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod validate_tests;

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use consent::{
    parse_approval_audit_record, validate_approval_audit_json, Approval, ApprovalAuditRecord,
    ApprovalMethod, ApprovalTier, AuditRecordKind, AUDIT_LOG_MAX_BYTES,
};
pub use extras::{
    is_known_extra_name, parse_extras, ExtraFeatureMapping, ExtraHookSpec, ExtrasSpec,
    HookExtraFeature, DEFAULT_EXTRAS, EXTRAS_JSON, EXTRA_NAMES, FILE_EXTRAS, UNVERIFIED_EXTRAS,
};
pub use file_contracts::{
    ensure_no_duplicate_json_keys, parse_allow_once_token, parse_allow_once_token_at,
    parse_hook_error_record, parse_jsonl_records, parse_notified_file, parse_pending_entry,
    parse_profile_file, parse_proposal_submission, parse_runtime_file, parse_signal_record,
    parse_state_file, parse_warn_log_record, AllowOnceToken, ConsentRecord, HookErrorRecord,
    NotifiedFile, OrcaProfileConfig, PendingEntry, PendingPayload, ProfileFile, ProposalItem,
    ProposalSubmission, RuntimeFile, SignalRecord, StateFile, WarnLogRecord,
    ALLOW_ONCE_DEFAULT_TTL_SECS, ALLOW_ONCE_MAX_TTL_SECS, HOOK_ERROR_MAX_BYTES, NOTIFIED_MAX_BYTES,
    PENDING_EXPIRE_DAYS, PENDING_INBOX_STALE_SECS, PENDING_QUEUE_CAP, PENDING_SNOOZE_MAX_DAYS,
    PENDING_TMP_STALE_SECS, PROPOSAL_INBOX_MAX_BYTES, PROPOSAL_MAX_USED, WARN_LOG_MAX_BYTES,
};
pub use layers::{
    parse_layers, AllowCrates, BinaryRule, CrateLayer, LayerException, LayersSpec, ToolRule,
};
pub use modes::{default_modes_spec, parse_modes, ModeEntry, ModesSpec, MODES_JSON};
pub use portable_regex::{validate_optional_char_class, validate_portable_regex};
pub use safety::{
    parse_safety_policy, DestructiveRule, PrefixSpec, ProgramSpec, SafetyLimits, SafetyPolicy,
    SubProgramSpec, TargetClass, TargetVerdicts, UncertainPolicy, WrapperSpec,
};
pub use schemas::{
    compute_command_hash, has_control_or_bidi, has_region_marker, is_portable_abs_path, is_rule_id,
    is_utc_timestamp, parse_all_file_schemas, parse_file_schema, parse_utc_timestamp_secs,
    sha256_hex, AgentId, ConsentValue, FileContractSchema, InstallMode, ProposalOp, SignalKind,
    ALLOW_ONCE_SCHEMA_JSON, ALL_SCHEMA_JSONS, AUDIT_SCHEMA_JSON, HOOK_ERRORS_SCHEMA_JSON,
    NOTIFIED_SCHEMA_JSON, ORCA_ROLES, PENDING_QUEUE_SCHEMA_JSON, PROFILE_SCHEMA_JSON,
    REGION_AND_IO_SCHEMA_JSON, REGION_BEGIN_MARKER, REGION_END_MARKER, RUNTIME_SCHEMA_JSON,
    SIGNALS_SCHEMA_JSON, SNAPSHOT_SCHEMA_JSON, STATE_SCHEMA_JSON, WARN_LOG_SCHEMA_JSON,
};
pub use secrets::{
    parse_secrets_policy, ArgRole, DirMatch, ForbiddenInRepo, GlobSamples, InDirRule, ReaderKind,
    ReaderSpec, SecretNames, SecretPaths, SecretsPolicy, SubReaderSpec, ValueFilter, ValueKind,
    ValueRule,
};
pub use serde_json;
pub use slot_manifest::{
    is_safe_slot_rel_path, is_valid_slot_version, parse_sha256_sidecar, parse_slot_manifest,
    slot_bin_rel_path, SlotManifest, SLOT_BIN_STEMS, SLOT_COMMITTED_MARKER_NAME,
    SLOT_CURRENT_FILE_NAME, SLOT_MANIFEST_NAME, SLOT_PREVIOUS_FILE_NAME, SLOT_SHA256SUMS_NAME,
};
pub use snapshot::{
    parse_status_snapshot, validate_status_snapshot_json, SnapshotAgentSignals, SnapshotCollection,
    SnapshotTokenCost, StatusSnapshot,
};

pub const LAYERS_JSON: &str = include_str!("../data/layers.json");
pub const SAFETY_POLICY_JSON: &str = include_str!("../data/policy/safety.json");
pub const SECRETS_POLICY_JSON: &str = include_str!("../data/policy/secrets.json");

/// 데이터 밖에서 엔진이 고정으로 쓰는 규칙 id 목록 (명세 3.6절).
pub const BUILTIN_RULE_IDS: &[&str] = &[
    "secret-read",
    "secret-dir",
    "secret-link",
    "secret-code",
    "unbalanced-quote",
    "encoded-command",
    "too-large",
    "too-deep",
    "internal-error",
];

/// 보안 판정 등급 (`Allow < Warn < Ask < Block`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Allow,
    Warn,
    Ask,
    Block,
}

/// 파괴 규칙의 판정 지정 (`by_target`은 삭제 대상 분류표를 따른다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleVerdict {
    Allow,
    Warn,
    Ask,
    Block,
    ByTarget,
}

impl RuleVerdict {
    pub const fn fixed(self) -> Option<Verdict> {
        match self {
            Self::Allow => Some(Verdict::Allow),
            Self::Warn => Some(Verdict::Warn),
            Self::Ask => Some(Verdict::Ask),
            Self::Block => Some(Verdict::Block),
            Self::ByTarget => None,
        }
    }
}

/// 훅 가드 동작 모드 (`Off < Warn < Deny`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SafetyMode {
    Off,
    Warn,
    Deny,
}

/// 명령 해석에 쓰는 셸 문법 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    Posix,
    ClewSh,
    PowerShell,
    Cmd,
    Unknown,
}

/// 계약 JSON 역직렬화 · 불변식 검증 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    Json(String),
    Validation(String),
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(msg) => write!(f, "JSON 해석 실패: {msg}"),
            Self::Validation(msg) => write!(f, "계약 검증 실패: {msg}"),
        }
    }
}

impl std::error::Error for ContractError {}

pub(crate) fn validate_non_empty(field: &str, value: &str) -> Result<(), ContractError> {
    if value.is_empty() {
        return Err(ContractError::Validation(format!(
            "{field}에 빈 문자열이 있음"
        )));
    }
    Ok(())
}

pub(crate) fn validate_non_empty_items(field: &str, items: &[String]) -> Result<(), ContractError> {
    for item in items {
        validate_non_empty(field, item)?;
    }
    Ok(())
}

/// 프로그램 이름 목록을 검사한다. 엔진은 소문자로 바꾼 이름과 비교하므로 대문자가 든 이름은 걸리지 않는다.
pub(crate) fn validate_program_names(field: &str, names: &[String]) -> Result<(), ContractError> {
    if names.is_empty() {
        return Err(ContractError::Validation(format!("{field}가 비어 있음")));
    }
    validate_non_empty_items(field, names)?;
    if let Some(name) = names.iter().find(|n| n.chars().any(char::is_uppercase)) {
        return Err(ContractError::Validation(format!(
            "{field}는 소문자로 적어야 함: {name}"
        )));
    }
    Ok(())
}

/// "붙인 값만" 표기(`/c:`, `--env-file=`)의 끝 글자를 뗀 이름. 그 표기가 아니면 `None` (명세 3.4절).
pub(crate) fn attached_only_name(opt: &str) -> Option<&str> {
    if opt.starts_with('/') {
        opt.strip_suffix(':')
    } else if opt.starts_with('-') {
        opt.strip_suffix('=')
    } else {
        None
    }
}

/// 옵션 이름과 끝자리의 줄임 대괄호 표기(`--h[ard]`), "붙인 값만" 표기(`/c:`)를 검사한다 (명세 3.4절).
pub(crate) fn validate_option_name(field: &str, opt: &str) -> Result<(), ContractError> {
    validate_non_empty(field, opt)?;
    let attached = attached_only_name(opt);
    let name = attached.unwrap_or(opt);
    if attached.is_some() && (matches!(name, "/" | "-" | "--") || name.contains(['[', ']'])) {
        return Err(ContractError::Validation(format!(
            "{field}의 잘못된 '붙인 값만' 표기: {opt}"
        )));
    }
    if name.contains([':', '=']) {
        return Err(ContractError::Validation(format!(
            "{field}의 옵션 이름에 값 구분 글자가 있음: {opt}"
        )));
    }
    match (opt.find('['), opt.find(']')) {
        (None, None) => Ok(()),
        (Some(open), Some(close)) => {
            let prefix = &opt[..open];
            if prefix.is_empty() || prefix == "-" || prefix == "--" || prefix == "/" {
                return Err(ContractError::Validation(format!(
                    "{field}의 대괄호 앞에 필수 글자가 없음: {opt}"
                )));
            }
            if close != opt.len() - 1 || close <= open + 1 {
                return Err(ContractError::Validation(format!(
                    "{field}의 잘못된 대괄호 표기: {opt}"
                )));
            }
            let inner = &opt[open + 1..close];
            if inner.contains('[') || inner.contains(']') {
                return Err(ContractError::Validation(format!(
                    "{field}에 중첩되거나 중복된 대괄호가 있음: {opt}"
                )));
            }
            Ok(())
        }
        _ => Err(ContractError::Validation(format!(
            "{field}의 대괄호 짝이 맞지 않음: {opt}"
        ))),
    }
}

pub(crate) fn validate_option_list(field: &str, opts: &[String]) -> Result<(), ContractError> {
    for opt in opts {
        validate_option_name(field, opt)?;
    }
    Ok(())
}

/// `safety.json`과 `secrets.json`을 묶은 정본 보안 정책.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub safety: SafetyPolicy,
    pub secrets: SecretsPolicy,
}

impl Policy {
    pub fn from_embedded() -> Result<Self, ContractError> {
        Self::from_json_strs(SAFETY_POLICY_JSON, SECRETS_POLICY_JSON)
    }

    pub fn from_json_strs(safety_json: &str, secrets_json: &str) -> Result<Self, ContractError> {
        let safety = parse_safety_policy(safety_json)?;
        let secrets = parse_secrets_policy(secrets_json)?;
        let policy = Self { safety, secrets };
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        self.safety.validate()?;
        self.secrets.validate()?;
        let mut seen: BTreeSet<&str> = BUILTIN_RULE_IDS.iter().copied().collect();
        for rule in &self.safety.destructive {
            if !seen.insert(rule.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "중복되거나 예약된 규칙 id: {}",
                    rule.id
                )));
            }
        }
        for rule in &self.secrets.values {
            if !seen.insert(rule.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "중복되거나 예약된 규칙 id: {}",
                    rule.id
                )));
            }
        }
        Ok(())
    }
}
