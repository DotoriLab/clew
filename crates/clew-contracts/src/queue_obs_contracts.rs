//! V2-03 대기열 · 제출 · 관측 기록(`hook_errors`, `warn_log`) · 1회 허용 표식 계약 타입.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schemas::{
    compute_command_hash, has_control_or_bidi, has_region_marker, is_hex_lower, is_rule_id,
    is_utc_timestamp, parse_utc_timestamp_secs, AgentId, ProposalOp,
};
use crate::{ContractError, SafetyMode, Verdict};

pub const PENDING_QUEUE_CAP: usize = 20;
pub const PENDING_EXPIRE_DAYS: u32 = 30;
pub const PENDING_SNOOZE_MAX_DAYS: u32 = 30;
pub const PENDING_TMP_STALE_SECS: u64 = 300;
pub const PENDING_INBOX_STALE_SECS: u64 = 86_400;
pub const PROPOSAL_INBOX_MAX_BYTES: usize = 65_536;
pub const PROPOSAL_MAX_USED: usize = 200;
pub const HOOK_ERROR_MAX_BYTES: usize = 65_536;
pub const WARN_LOG_MAX_BYTES: usize = 262_144;
pub const ALLOW_ONCE_DEFAULT_TTL_SECS: u64 = 300;
pub const ALLOW_ONCE_MAX_TTL_SECS: u64 = 900;

/// 중첩 JSON 객체를 재귀 순회하여 동일 객체 내 중복 키가 있으면 즉시 거부한다.
pub fn ensure_no_duplicate_json_keys(json: &str) -> Result<(), ContractError> {
    use std::collections::BTreeSet;
    use std::fmt;

    struct NoDupJson;

    impl<'de> Deserialize<'de> for NoDupJson {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            struct NoDupVisitor;

            impl<'de> serde::de::Visitor<'de> for NoDupVisitor {
                type Value = NoDupJson;

                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("중복 키가 없는 유효한 JSON 값")
                }

                fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                    Ok(NoDupJson)
                }
                fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
                where
                    A: serde::de::SeqAccess<'de>,
                {
                    while seq.next_element::<NoDupJson>()?.is_some() {}
                    Ok(NoDupJson)
                }
                fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
                where
                    A: serde::de::MapAccess<'de>,
                {
                    let mut seen = BTreeSet::new();
                    while let Some(key) = map.next_key::<String>()? {
                        if !seen.insert(key.clone()) {
                            return Err(serde::de::Error::custom(format!("중복 JSON 키 `{key}`")));
                        }
                        let _ = map.next_value::<NoDupJson>()?;
                    }
                    Ok(NoDupJson)
                }
            }

            deserializer.deserialize_any(NoDupVisitor)
        }
    }

    let _: NoDupJson =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingPayload {
    pub target: String,
    pub op: ProposalOp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `~/.clew/pending/<id>.json` 대기열 항목 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingEntry {
    pub v: u32,
    pub id: String,
    pub created: String,
    pub agent: String,
    pub kind: ProposalOp,
    pub summary: String,
    pub preview: String,
    pub payload: PendingPayload,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn validate_proposal_body(text: &str) -> Result<(), ContractError> {
    let normalized = text.replace("\r\n", "\n");
    let char_count = normalized.chars().count();
    if normalized.trim().is_empty()
        || char_count > 4000
        || has_control_or_bidi(&normalized, true)
        || has_region_marker(&normalized)
    {
        return Err(ContractError::Validation(
            "제안 본문(text) 형식 오류 (빈 본문·4000자 초과·제어문자·마커)".to_string(),
        ));
    }
    Ok(())
}

fn validate_proposal_summary(summary: &str) -> Result<(), ContractError> {
    let count = summary.chars().count();
    if summary.trim().is_empty()
        || count > 120
        || summary.contains(['\n', '\r'])
        || has_control_or_bidi(summary, false)
        || has_region_marker(summary)
    {
        return Err(ContractError::Validation(
            "제안 요약(summary) 형식 오류 (1~120자 단일 줄이어야 함)".to_string(),
        ));
    }
    Ok(())
}

impl PendingEntry {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 || !is_rule_id(&self.id) || !is_utc_timestamp(&self.created) {
            return Err(ContractError::Validation(
                "pending 항목의 v · id · created 형식이 올바르지 않음".to_string(),
            ));
        }
        crate::validate_non_empty("pending.agent", &self.agent)?;
        validate_proposal_summary(&self.summary)?;
        if self.preview.len() > 32_768 {
            return Err(ContractError::Validation(
                "pending.preview가 32KB를 초과함".to_string(),
            ));
        }
        if self.payload.op != self.kind {
            return Err(ContractError::Validation(
                "pending.kind와 payload.op가 일치하지 않음".to_string(),
            ));
        }
        let Some(rule_part) = self
            .payload
            .target
            .strip_prefix("rules/")
            .and_then(|s| s.strip_suffix(".md"))
        else {
            return Err(ContractError::Validation(format!(
                "유효하지 않은 payload.target: {}",
                self.payload.target
            )));
        };
        if !is_rule_id(rule_part) {
            return Err(ContractError::Validation(format!(
                "payload.target의 규칙 id 형식 오류: {rule_part}"
            )));
        }
        match (self.kind, &self.payload.text) {
            (ProposalOp::Remove, Some(_)) => {
                return Err(ContractError::Validation(
                    "remove 제안에는 text가 없어야 함".to_string(),
                ));
            }
            (ProposalOp::Append | ProposalOp::Replace, Some(text)) => {
                validate_proposal_body(text)?;
            }
            (ProposalOp::Append | ProposalOp::Replace, None) => {
                return Err(ContractError::Validation(
                    "append·replace 제안에는 text가 필요함".to_string(),
                ));
            }
            (ProposalOp::Remove, None) => {}
        }
        if let Some(until) = &self.snoozed_until {
            if !is_utc_timestamp(until) {
                return Err(ContractError::Validation(format!(
                    "snoozed_until 시각 형식 오류: {until}"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalItem {
    pub op: ProposalOp,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
}

/// `~/.clew/pending/inbox/*.json` 제출 파일 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalSubmission {
    pub v: u32,
    pub proposals: Vec<ProposalItem>,
    #[serde(default)]
    pub used: Vec<String>,
}

impl ProposalSubmission {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 || self.proposals.len() > PENDING_QUEUE_CAP {
            return Err(ContractError::Validation(
                "제출 파일은 v=1 및 proposals 0~20개여야 함".to_string(),
            ));
        }
        if self.used.len() > PROPOSAL_MAX_USED {
            return Err(ContractError::Validation(format!(
                "제출 파일의 used는 최대 {PROPOSAL_MAX_USED}개여야 함: {}",
                self.used.len()
            )));
        }
        for rule_id in &self.used {
            if !is_rule_id(rule_id) {
                return Err(ContractError::Validation(format!(
                    "제출 파일 used의 잘못된 규칙 ID 형식: {rule_id}"
                )));
            }
        }
        for item in &self.proposals {
            validate_proposal_summary(&item.summary)?;
            match item.op {
                ProposalOp::Remove => {
                    if item.text.is_some() || !item.rule.as_deref().is_some_and(is_rule_id) {
                        return Err(ContractError::Validation(
                            "remove 제출은 rule ID가 필요하고 text는 없어야 함".to_string(),
                        ));
                    }
                }
                ProposalOp::Replace => {
                    let Some(t) = &item.text else {
                        return Err(ContractError::Validation(
                            "replace 제출에 text가 없음".to_string(),
                        ));
                    };
                    validate_proposal_body(t)?;
                    if !item.rule.as_deref().is_some_and(is_rule_id) {
                        return Err(ContractError::Validation(
                            "replace 제출에 유효한 rule ID가 없음".to_string(),
                        ));
                    }
                }
                ProposalOp::Append => {
                    let Some(t) = &item.text else {
                        return Err(ContractError::Validation(
                            "append 제출에 text가 없음".to_string(),
                        ));
                    };
                    validate_proposal_body(t)?;
                }
            }
        }
        Ok(())
    }
}

/// `<local_dir>/hook_errors.<agent>.jsonl` 한 줄 계약 (64KB 로테이션).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookErrorRecord {
    pub ts: String,
    pub kind: String,
    pub handler: String,
    pub error: String,
}

impl HookErrorRecord {
    pub fn validate(&self) -> Result<(), ContractError> {
        if !is_utc_timestamp(&self.ts) {
            return Err(ContractError::Validation(format!(
                "hook_errors.ts 시각 형식 오류: {}",
                self.ts
            )));
        }
        for (field, val) in [
            ("hook_errors.kind", &self.kind),
            ("hook_errors.handler", &self.handler),
            ("hook_errors.error", &self.error),
        ] {
            crate::validate_non_empty(field, val)?;
            if val.contains(['\n', '\r']) {
                return Err(ContractError::Validation(format!(
                    "{field}에 개행이 포함될 수 없음"
                )));
            }
        }
        Ok(())
    }
}

/// `<local_dir>/safety_warns.<agent>.jsonl` 한 줄 계약 (256KB 로테이션).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarnLogRecord {
    pub v: u32,
    pub ts: String,
    pub agent: AgentId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub verdict: Verdict,
    pub rule_id: String,
    pub mode: SafetyMode,
    pub masked_command: String,
}

impl WarnLogRecord {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 || !is_utc_timestamp(&self.ts) {
            return Err(ContractError::Validation(
                "warn_log의 v 또는 ts 형식이 올바르지 않음".to_string(),
            ));
        }
        if self.verdict == Verdict::Allow {
            return Err(ContractError::Validation(
                "warn_log에는 allow 판정을 기록하지 않음".to_string(),
            ));
        }
        if self.mode == SafetyMode::Off {
            return Err(ContractError::Validation(
                "warn_log에는 off 모드를 기록하지 않음".to_string(),
            ));
        }
        crate::validate_non_empty("warn_log.rule_id", &self.rule_id)?;
        crate::validate_non_empty("warn_log.masked_command", &self.masked_command)?;
        if let Some(sess) = &self.session {
            if sess.is_empty() || sess.contains(['\n', '\r']) {
                return Err(ContractError::Validation(
                    "warn_log.session은 비어 있거나 개행을 포함할 수 없음".to_string(),
                ));
            }
        }
        Ok(())
    }
}

/// `~/.clew/allow_once.json` 1회 허용 표식 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllowOnceToken {
    pub command_hash: String,
    pub expires_at: String,
}

impl AllowOnceToken {
    pub fn validate(&self) -> Result<(), ContractError> {
        if !is_hex_lower(&self.command_hash, 64) {
            return Err(ContractError::Validation(format!(
                "allow_once.command_hash는 64자 소문자 SHA-256이어야 함: {}",
                self.command_hash
            )));
        }
        if !is_utc_timestamp(&self.expires_at) {
            return Err(ContractError::Validation(format!(
                "allow_once.expires_at 시각 형식 오류: {}",
                self.expires_at
            )));
        }
        Ok(())
    }

    /// 기준 시각(`issued_at` 또는 현재 시각 `now_utc`) 대비 만료 여부와 최대 유효 기간(900초 상한)을 검증한다.
    pub fn validate_ttl(&self, reference_utc: &str) -> Result<(), ContractError> {
        self.validate()?;
        let Some(ref_secs) = parse_utc_timestamp_secs(reference_utc) else {
            return Err(ContractError::Validation(format!(
                "allow_once 기준 시각 형식 오류: {reference_utc}"
            )));
        };
        let Some(exp_secs) = parse_utc_timestamp_secs(&self.expires_at) else {
            return Err(ContractError::Validation(format!(
                "allow_once.expires_at 시각 형식 오류: {}",
                self.expires_at
            )));
        };
        if exp_secs < ref_secs {
            return Err(ContractError::Validation(format!(
                "allow_once 표식이 만료됨: expires_at({}) < 기준 시각({reference_utc})",
                self.expires_at
            )));
        }
        let ttl = (exp_secs - ref_secs) as u64;
        if ttl > ALLOW_ONCE_MAX_TTL_SECS {
            return Err(ContractError::Validation(format!(
                "allow_once 유효 기간({ttl}초)이 최대 상한({ALLOW_ONCE_MAX_TTL_SECS}초)을 초과함"
            )));
        }
        Ok(())
    }

    pub fn matches_and_valid(&self, command: &str, now_utc: &str) -> bool {
        self.validate_ttl(now_utc).is_ok() && self.command_hash == compute_command_hash(command)
    }
}

pub fn parse_pending_entry(json: &str) -> Result<PendingEntry, ContractError> {
    let parsed: PendingEntry =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_proposal_submission(json: &str) -> Result<ProposalSubmission, ContractError> {
    let parsed: ProposalSubmission =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_hook_error_record(json: &str) -> Result<HookErrorRecord, ContractError> {
    let parsed: HookErrorRecord =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_warn_log_record(json: &str) -> Result<WarnLogRecord, ContractError> {
    let parsed: WarnLogRecord =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_allow_once_token(json: &str) -> Result<AllowOnceToken, ContractError> {
    let parsed: AllowOnceToken =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_allow_once_token_at(
    json: &str,
    reference_utc: &str,
) -> Result<AllowOnceToken, ContractError> {
    let parsed = parse_allow_once_token(json)?;
    parsed.validate_ttl(reference_utc)?;
    Ok(parsed)
}
