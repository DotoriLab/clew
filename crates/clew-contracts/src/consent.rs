//! V5-02 승인 증표(`Approval`) · 등급(`ApprovalTier`) · 수단(`ApprovalMethod`) 및
//! `~/.clew/audit/approvals.jsonl`(`data/schemas/audit.json`) 계약 타입·검증기.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::schemas::{
    has_control_or_bidi, is_hex_lower, is_utc_timestamp, parse_file_schema, AUDIT_SCHEMA_JSON,
};
use crate::ContractError;

pub const AUDIT_LOG_MAX_BYTES: usize = 1_048_576;

/// 승인 등급 (`Tier0 < Tier1 < Tier2`, JSON 직렬화는 정수 `0 | 1 | 2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ApprovalTier {
    Tier0 = 0,
    Tier1 = 1,
    Tier2 = 2,
}

impl ApprovalTier {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Tier0),
            1 => Some(Self::Tier1),
            2 => Some(Self::Tier2),
            _ => None,
        }
    }
}

impl Serialize for ApprovalTier {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.as_u8())
    }
}

impl<'de> Deserialize<'de> for ApprovalTier {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = u8::deserialize(deserializer)?;
        Self::from_u8(raw).ok_or_else(|| {
            serde::de::Error::custom(format!("유효하지 않은 승인 등급(0..=2): {raw}"))
        })
    }
}

/// 승인 획득 수단.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMethod {
    Immediate,
    AssumeYes,
    TestAuto,
    Dialog,
    OsAuth,
    RandomCode,
}

impl ApprovalMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Immediate => "immediate",
            Self::AssumeYes => "assume_yes",
            Self::TestAuto => "test_auto",
            Self::Dialog => "dialog",
            Self::OsAuth => "os_auth",
            Self::RandomCode => "random_code",
        }
    }

    /// 사람이 직접 대화 상자 · OS 인증 · 대화형 난수 코드를 거쳤는지 여부 (등급 2 필수 조건).
    pub const fn is_human_verified(self) -> bool {
        matches!(self, Self::Dialog | Self::OsAuth | Self::RandomCode)
    }
}

fn validate_single_line_text(
    field: &str,
    value: &str,
    max_chars: usize,
) -> Result<(), ContractError> {
    let trimmed = value.trim();
    let count = value.chars().count();
    if trimmed.is_empty()
        || count > max_chars
        || value.contains(['\n', '\r'])
        || has_control_or_bidi(value, false)
    {
        return Err(ContractError::Validation(format!(
            "{field}는 1~{max_chars}자 단일 줄 출력 가능 문자열이어야 함"
        )));
    }
    Ok(())
}

fn validate_tier_method_pair(
    tier: ApprovalTier,
    method: ApprovalMethod,
) -> Result<(), ContractError> {
    match tier {
        ApprovalTier::Tier0 => Ok(()),
        ApprovalTier::Tier1 => {
            if method == ApprovalMethod::Immediate {
                Err(ContractError::Validation(
                    "등급 1 승인은 확인 없이 즉시(immediate) 발급할 수 없음".to_string(),
                ))
            } else {
                Ok(())
            }
        }
        ApprovalTier::Tier2 => {
            if !method.is_human_verified() {
                Err(ContractError::Validation(format!(
                    "등급 2 승인은 사람 확인(dialog · os_auth · random_code)이 필수임: {}",
                    method.as_str()
                )))
            } else {
                Ok(())
            }
        }
    }
}

/// 보호 약화 · 설정 변경 함수가 인자로 요구하는 위조 방지 승인 증표 (`PLAN_v2.md` 4.1절 규칙 7, 4.8절).
/// - 모든 필드가 비공개이고 `Default` · `Deserialize`를 구현하지 않아 리터럴/역직렬화 위조가 불가능하다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    tier: ApprovalTier,
    action: String,
    method: ApprovalMethod,
    issued_at: String,
}

impl Approval {
    pub const fn tier(&self) -> ApprovalTier {
        self.tier
    }

    pub fn action(&self) -> &str {
        &self.action
    }

    pub const fn method(&self) -> ApprovalMethod {
        self.method
    }

    pub fn issued_at(&self) -> &str {
        &self.issued_at
    }

    pub fn satisfies(&self, required: ApprovalTier) -> bool {
        self.tier >= required
    }

    pub fn require_tier(&self, required: ApprovalTier) -> Result<(), ContractError> {
        if self.satisfies(required) {
            Ok(())
        } else {
            Err(ContractError::Validation(format!(
                "승인 등급 부족: 요구={}, 실제={}",
                required.as_u8(),
                self.tier.as_u8()
            )))
        }
    }

    /// `clew-consent` 승인 판정 엔진 전용 발급 진입점.
    #[doc(hidden)]
    pub fn __mint_from_consent(
        tier: ApprovalTier,
        action: impl Into<String>,
        method: ApprovalMethod,
        issued_at: impl Into<String>,
    ) -> Result<Self, ContractError> {
        let action = action.into();
        let issued_at = issued_at.into();
        validate_single_line_text("approval.action", &action, 120)?;
        if !is_utc_timestamp(&issued_at) {
            return Err(ContractError::Validation(format!(
                "approval.issued_at UTC 시각 형식 오류: {issued_at}"
            )));
        }
        validate_tier_method_pair(tier, method)?;
        Ok(Self {
            tier,
            action,
            method,
            issued_at,
        })
    }
}

/// `approvals.jsonl` 기록 종류 (`clew-observe` 미승인 커밋 스캐너와 호환).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditRecordKind {
    Approval,
    Commit,
    Baseline,
}

/// `~/.clew/audit/approvals.jsonl` 한 줄 계약 (`data/schemas/audit.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalAuditRecord {
    pub v: u32,
    pub ts: String,
    pub kind: AuditRecordKind,
    pub tier: ApprovalTier,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<ApprovalMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl ApprovalAuditRecord {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 {
            return Err(ContractError::Validation(format!(
                "audit.v는 1이어야 함: {}",
                self.v
            )));
        }
        if !is_utc_timestamp(&self.ts) {
            return Err(ContractError::Validation(format!(
                "audit.ts UTC 시각 형식 오류: {}",
                self.ts
            )));
        }
        validate_single_line_text("audit.action", &self.action, 120)?;
        if let Some(summary) = &self.summary {
            validate_single_line_text("audit.summary", summary, 240)?;
        }
        if let Some(commit) = &self.commit {
            if !is_hex_lower(commit, 40) {
                return Err(ContractError::Validation(format!(
                    "audit.commit은 40자 소문자 SHA-1이어야 함: {commit}"
                )));
            }
        }
        match self.kind {
            AuditRecordKind::Approval => {
                let Some(method) = self.method else {
                    return Err(ContractError::Validation(
                        "audit(kind=approval)에는 method 필드가 필수임".to_string(),
                    ));
                };
                validate_tier_method_pair(self.tier, method)?;
            }
            AuditRecordKind::Commit => {
                if self.commit.is_none() {
                    return Err(ContractError::Validation(
                        "audit(kind=commit)에는 40자 commit 필드가 필수임".to_string(),
                    ));
                }
                if let Some(method) = self.method {
                    validate_tier_method_pair(self.tier, method)?;
                }
            }
            AuditRecordKind::Baseline => {
                if self.tier != ApprovalTier::Tier2 {
                    return Err(ContractError::Validation(
                        "audit(kind=baseline)은 등급 2(tier=2) 승인이 필수임".to_string(),
                    ));
                }
                let Some(method) = self.method else {
                    return Err(ContractError::Validation(
                        "audit(kind=baseline)에는 사람 확인 method 필드가 필수임".to_string(),
                    ));
                };
                validate_tier_method_pair(ApprovalTier::Tier2, method)?;
                if self.commit.is_none() {
                    return Err(ContractError::Validation(
                        "audit(kind=baseline)에는 40자 commit 필드가 필수임".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn matches_audit_schema_type(val: &Value, spec_type: &str) -> bool {
    spec_type.split('|').any(|part| match part.trim() {
        "integer" => val.as_i64().is_some() || val.as_u64().is_some(),
        "string" => val.is_string(),
        "boolean" => val.is_boolean(),
        "object" => val.is_object(),
        "array" => val.is_array(),
        "null" => val.is_null(),
        _ => false,
    })
}

/// JSON 한 줄을 `data/schemas/audit.json` 메타 스키마 및 `ApprovalAuditRecord` 불변식과 대조 검증한다.
pub fn validate_approval_audit_json(json: &str) -> Result<ApprovalAuditRecord, ContractError> {
    let schema = parse_file_schema(AUDIT_SCHEMA_JSON)?;
    let raw_val: Value =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    let Some(obj) = raw_val.as_object() else {
        return Err(ContractError::Validation(
            "audit JSON 레코드 최상위는 객체여야 함".to_string(),
        ));
    };

    if !schema.preserve_unknown_fields {
        for key in obj.keys() {
            if !schema.fields.contains_key(key) {
                return Err(ContractError::Validation(format!(
                    "audit.json 스키마에 정의되지 않은 필드: {key}"
                )));
            }
        }
    }
    for (field_name, field_spec) in &schema.fields {
        match obj.get(field_name) {
            None if field_spec.required => {
                return Err(ContractError::Validation(format!(
                    "audit.json 필수 필드 누락: {field_name}"
                )));
            }
            Some(val) if !matches_audit_schema_type(val, &field_spec.field_type) => {
                return Err(ContractError::Validation(format!(
                    "audit.{field_name} 타입 불일치: 기대={}, 실제={val}",
                    field_spec.field_type
                )));
            }
            None | Some(_) => {}
        }
    }

    let parsed: ApprovalAuditRecord =
        serde_json::from_value(raw_val).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_approval_audit_record(json: &str) -> Result<ApprovalAuditRecord, ContractError> {
    validate_approval_audit_json(json)
}
