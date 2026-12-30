//! V4-14 `clew status --json` 출력 계약(`data/schemas/snapshot.json`) 타입 및 스키마 대조 검증기.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schemas::{
    is_utc_timestamp, parse_file_schema, AgentId, ConsentValue, SNAPSHOT_SCHEMA_JSON,
};
use crate::ContractError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotCollection {
    pub enabled: bool,
    pub consent: Option<ConsentValue>,
    pub paused: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotAgentSignals {
    pub agent: AgentId,
    pub count: usize,
    pub first_ts: Option<String>,
    pub last_ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotTokenCost {
    pub agent: AgentId,
    pub region_bytes: usize,
    pub region_tokens: usize,
    pub file_bytes: usize,
    pub file_tokens: usize,
    pub skill_tokens: usize,
    pub agent_tokens: usize,
    pub total_tokens: usize,
    pub synced: bool,
}

/// `clew status --json` 정본 스냅샷 구조체 (`schemas/snapshot.json` 10개 필수 필드와 1:1 대응).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusSnapshot {
    pub v: u32,
    pub pending_count: usize,
    pub rule_count: Option<usize>,
    pub last_signal: Option<String>,
    pub collection: SnapshotCollection,
    pub signals: Vec<SnapshotAgentSignals>,
    pub active_modes: Vec<String>,
    pub available_modes: Vec<String>,
    pub pool_skill_count: usize,
    pub token_costs: Vec<SnapshotTokenCost>,
}

impl StatusSnapshot {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 {
            return Err(ContractError::Validation(format!(
                "snapshot.v는 1이어야 함: {}",
                self.v
            )));
        }
        if let Some(ts) = &self.last_signal {
            if !is_utc_timestamp(ts) {
                return Err(ContractError::Validation(format!(
                    "snapshot.last_signal UTC 형식 오류: {ts}"
                )));
            }
        }
        crate::validate_non_empty("snapshot.collection.text", &self.collection.text)?;
        let expected_enabled =
            self.collection.consent == Some(ConsentValue::Yes) && !self.collection.paused;
        if self.collection.enabled != expected_enabled {
            return Err(ContractError::Validation(
                "snapshot.collection.enabled가 consent·paused 조합과 불일치함".to_string(),
            ));
        }

        let mut seen_sig_agents = BTreeSet::new();
        for sig in &self.signals {
            if !seen_sig_agents.insert(sig.agent) {
                return Err(ContractError::Validation(format!(
                    "snapshot.signals에 중복된 에이전트: {}",
                    sig.agent.as_str()
                )));
            }
            if let Some(fts) = &sig.first_ts {
                if !is_utc_timestamp(fts) {
                    return Err(ContractError::Validation(format!(
                        "snapshot.signals.first_ts 형식 오류: {fts}"
                    )));
                }
            }
            if let Some(lts) = &sig.last_ts {
                if !is_utc_timestamp(lts) {
                    return Err(ContractError::Validation(format!(
                        "snapshot.signals.last_ts 형식 오류: {lts}"
                    )));
                }
            }
            if sig.count == 0 && (sig.first_ts.is_some() || sig.last_ts.is_some()) {
                return Err(ContractError::Validation(
                    "snapshot.signals.count가 0이면 first_ts·last_ts는 null이어야 함".to_string(),
                ));
            }
            if sig.count > 0 && (sig.first_ts.is_none() || sig.last_ts.is_none()) {
                return Err(ContractError::Validation(
                    "snapshot.signals.count가 양수면 first_ts·last_ts가 있어야 함".to_string(),
                ));
            }
        }

        if self.active_modes.is_empty() {
            return Err(ContractError::Validation(
                "snapshot.active_modes가 비어 있음".to_string(),
            ));
        }
        crate::validate_non_empty_items("snapshot.active_modes", &self.active_modes)?;
        if self.available_modes.is_empty() {
            return Err(ContractError::Validation(
                "snapshot.available_modes가 비어 있음".to_string(),
            ));
        }
        crate::validate_non_empty_items("snapshot.available_modes", &self.available_modes)?;

        let mut seen_cost_agents = BTreeSet::new();
        for row in &self.token_costs {
            if !seen_cost_agents.insert(row.agent) {
                return Err(ContractError::Validation(format!(
                    "snapshot.token_costs에 중복된 에이전트: {}",
                    row.agent.as_str()
                )));
            }
            let expected_total = row
                .file_tokens
                .saturating_add(row.skill_tokens)
                .saturating_add(row.agent_tokens);
            if row.total_tokens != expected_total {
                return Err(ContractError::Validation(format!(
                    "snapshot.token_costs[{}].total_tokens 불일치: 기대={expected_total}, 실제={}",
                    row.agent.as_str(),
                    row.total_tokens
                )));
            }
        }
        Ok(())
    }
}

fn matches_schema_type(val: &Value, spec_type: &str) -> bool {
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

/// JSON 문자열을 `schemas/snapshot.json` 메타 스키마(필드 집합 · 필수 여부 · 런타임 타입) 및
/// `StatusSnapshot` 불변식과 100% 대조 검증한다.
pub fn validate_status_snapshot_json(json: &str) -> Result<StatusSnapshot, ContractError> {
    let schema = parse_file_schema(SNAPSHOT_SCHEMA_JSON)?;
    let raw_val: Value =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    let Some(obj) = raw_val.as_object() else {
        return Err(ContractError::Validation(
            "snapshot JSON 최상위는 객체여야 함".to_string(),
        ));
    };

    if !schema.preserve_unknown_fields {
        for key in obj.keys() {
            if !schema.fields.contains_key(key) {
                return Err(ContractError::Validation(format!(
                    "snapshot.json 스키마에 정의되지 않은 필드: {key}"
                )));
            }
        }
    }
    for (field_name, field_spec) in &schema.fields {
        match obj.get(field_name) {
            None if field_spec.required => {
                return Err(ContractError::Validation(format!(
                    "snapshot.json 필수 필드 누락: {field_name}"
                )));
            }
            Some(val) if !matches_schema_type(val, &field_spec.field_type) => {
                return Err(ContractError::Validation(format!(
                    "snapshot.{field_name} 타입 불일치: 기대={}, 실제={val}",
                    field_spec.field_type
                )));
            }
            None | Some(_) => {}
        }
    }

    let parsed: StatusSnapshot =
        serde_json::from_value(raw_val).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

pub fn parse_status_snapshot(json: &str) -> Result<StatusSnapshot, ContractError> {
    validate_status_snapshot_json(json)
}
