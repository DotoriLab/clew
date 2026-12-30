//! V4-14 모드 배정표 단일 정본(`data/modes.json`) 계약 타입 및 검증기.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ContractError;

pub const MODES_JSON: &str = include_str!("../data/modes.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeEntry {
    pub name: String,
    pub label: String,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModesSpec {
    pub modes: Vec<ModeEntry>,
}

impl ModesSpec {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.modes.is_empty() {
            return Err(ContractError::Validation(
                "modes.json의 modes 목록이 비어 있음".to_string(),
            ));
        }
        let mut seen_modes = BTreeSet::new();
        for entry in &self.modes {
            crate::validate_non_empty("modes.name", &entry.name)?;
            crate::validate_non_empty("modes.label", &entry.label)?;
            if entry.name == "all" {
                return Err(ContractError::Validation(
                    "modes.name에 예약어 'all'을 사용할 수 없음".to_string(),
                ));
            }
            if !seen_modes.insert(entry.name.as_str()) {
                return Err(ContractError::Validation(format!(
                    "중복된 모드 이름: {}",
                    entry.name
                )));
            }
            if entry.skills.is_empty() {
                return Err(ContractError::Validation(format!(
                    "{} 모드의 skills가 비어 있음",
                    entry.name
                )));
            }
            let mut seen_skills = BTreeSet::new();
            for skill in &entry.skills {
                crate::validate_non_empty("modes.skills", skill)?;
                if !seen_skills.insert(skill.as_str()) {
                    return Err(ContractError::Validation(format!(
                        "{} 모드에 중복된 스킬 이름: {skill}",
                        entry.name
                    )));
                }
            }
        }
        if !seen_modes.contains("core") {
            return Err(ContractError::Validation(
                "modes.json에 필수 기본 모드 'core'가 없음".to_string(),
            ));
        }
        Ok(())
    }
}

fn strip_utf8_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

pub fn parse_modes(json: &str) -> Result<ModesSpec, ContractError> {
    let spec: ModesSpec = serde_json::from_str(strip_utf8_bom(json))
        .map_err(|e| ContractError::Json(e.to_string()))?;
    spec.validate()?;
    Ok(spec)
}

pub fn default_modes_spec() -> Result<ModesSpec, ContractError> {
    parse_modes(MODES_JSON)
}
