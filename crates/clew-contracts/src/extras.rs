//! V3-01 선택 기능(`extras`) 이름 표 · 기능군 · 에이전트별 훅 매핑 계약 타입 (`clew/core/adapters.py` 정본화).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AgentId, ContractError};

pub const EXTRAS_JSON: &str = include_str!("../data/extras.json");

/// `profile.json`의 `extras` 배열에 적을 수 있는 정본 선택 기능 이름 목록 (`adapters.EXTRA_NAMES` 순서).
pub const EXTRA_NAMES: &[&str] = &[
    "reply-guard",
    "compact-handoff",
    "token-gate-claude",
    "token-gate-codex",
    "token-gate-antigravity",
    "session-length-claude",
    "session-length-codex",
    "verify-gate",
    "project-rules",
    "agents",
    "codex-rules",
    "clew-sh",
];

/// 파일 배포형 선택 기능 (`adapters.FILE_EXTRAS`).
pub const FILE_EXTRAS: &[&str] = &["agents", "codex-rules"];

/// `profile.json`에 `extras` 키가 없을 때 적용되는 기본 선택 기능 (`adapters.DEFAULT_EXTRAS`).
pub const DEFAULT_EXTRAS: &[&str] = &["codex-rules"];

/// 실제 에이전트에서 아직 검증되지 않은 선택 훅 표시 목록 (`adapters.UNVERIFIED_EXTRAS`).
pub const UNVERIFIED_EXTRAS: &[&str] = &["token-gate-antigravity"];

impl AgentId {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Antigravity];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 선택 훅 기능군 6종 (`token-gate`, `session-length`, `verify-gate`, `project-rules`, `reply-guard`, `compact-handoff`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HookExtraFeature {
    #[serde(rename = "token-gate")]
    TokenGate,
    #[serde(rename = "session-length")]
    SessionLength,
    #[serde(rename = "verify-gate")]
    VerifyGate,
    #[serde(rename = "project-rules")]
    ProjectRules,
    #[serde(rename = "reply-guard")]
    ReplyGuard,
    #[serde(rename = "compact-handoff")]
    CompactHandoff,
}

impl HookExtraFeature {
    pub const ALL: [Self; 6] = [
        Self::TokenGate,
        Self::SessionLength,
        Self::VerifyGate,
        Self::ProjectRules,
        Self::ReplyGuard,
        Self::CompactHandoff,
    ];

    /// 기능군 하이픈 이름 (`token-gate` 등).
    pub const fn feature_name(self) -> &'static str {
        match self {
            Self::TokenGate => "token-gate",
            Self::SessionLength => "session-length",
            Self::VerifyGate => "verify-gate",
            Self::ProjectRules => "project-rules",
            Self::ReplyGuard => "reply-guard",
            Self::CompactHandoff => "compact-handoff",
        }
    }

    /// 훅 핸들러 / CLI `kind` 식별자 (`token_gate` 등).
    pub const fn handler_kind(self) -> &'static str {
        match self {
            Self::TokenGate => "token_gate",
            Self::SessionLength => "session_length",
            Self::VerifyGate => "verify_gate",
            Self::ProjectRules => "project_rules",
            Self::ReplyGuard => "reply_guard",
            Self::CompactHandoff => "compact_handoff",
        }
    }

    pub fn from_feature_name(raw: &str) -> Option<Self> {
        match raw {
            "token-gate" => Some(Self::TokenGate),
            "session-length" => Some(Self::SessionLength),
            "verify-gate" => Some(Self::VerifyGate),
            "project-rules" => Some(Self::ProjectRules),
            "reply-guard" => Some(Self::ReplyGuard),
            "compact-handoff" => Some(Self::CompactHandoff),
            _ => None,
        }
    }

    pub fn from_handler_kind(raw: &str) -> Option<Self> {
        match raw {
            "token_gate" => Some(Self::TokenGate),
            "session_length" => Some(Self::SessionLength),
            "verify_gate" => Some(Self::VerifyGate),
            "project_rules" => Some(Self::ProjectRules),
            "reply_guard" => Some(Self::ReplyGuard),
            "compact_handoff" => Some(Self::CompactHandoff),
            _ => None,
        }
    }

    pub const fn is_per_agent(self) -> bool {
        matches!(self, Self::TokenGate | Self::SessionLength)
    }

    pub const fn supported_agents(self) -> &'static [AgentId] {
        match self {
            Self::TokenGate => &[AgentId::Claude, AgentId::Codex, AgentId::Antigravity],
            Self::SessionLength => &[AgentId::Claude, AgentId::Codex],
            Self::VerifyGate | Self::ProjectRules | Self::ReplyGuard | Self::CompactHandoff => {
                &[AgentId::Claude]
            }
        }
    }

    /// 주어진 에이전트에서 이 선택 훅 기능에 대응하는 `profile.json` `extras` 항목 이름.
    /// 해당 에이전트가 지원하지 않는 기능이면 `None`을 돌려준다 (`hook.py:_extra_name` 대응).
    pub const fn extra_name_for(self, agent: AgentId) -> Option<&'static str> {
        match (self, agent) {
            (Self::TokenGate, AgentId::Claude) => Some("token-gate-claude"),
            (Self::TokenGate, AgentId::Codex) => Some("token-gate-codex"),
            (Self::TokenGate, AgentId::Antigravity) => Some("token-gate-antigravity"),
            (Self::SessionLength, AgentId::Claude) => Some("session-length-claude"),
            (Self::SessionLength, AgentId::Codex) => Some("session-length-codex"),
            (Self::SessionLength, AgentId::Antigravity) => None,
            (Self::VerifyGate, AgentId::Claude) => Some("verify-gate"),
            (Self::ProjectRules, AgentId::Claude) => Some("project-rules"),
            (Self::ReplyGuard, AgentId::Claude) => Some("reply-guard"),
            (Self::CompactHandoff, AgentId::Claude) => Some("compact-handoff"),
            (
                Self::VerifyGate | Self::ProjectRules | Self::ReplyGuard | Self::CompactHandoff,
                AgentId::Codex | AgentId::Antigravity,
            ) => None,
        }
    }
}

pub fn is_known_extra_name(name: &str) -> bool {
    EXTRA_NAMES.contains(&name)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraFeatureMapping {
    pub kind: String,
    pub per_agent: bool,
    pub agents: BTreeMap<AgentId, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraHookSpec {
    pub agent: AgentId,
    pub event: String,
    pub matcher: Option<String>,
    pub kind: String,
    pub timeout: u32,
    pub marker: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtrasSpec {
    pub version: u32,
    pub extra_names: Vec<String>,
    pub file_extras: Vec<String>,
    pub default_extras: Vec<String>,
    pub unverified_extras: Vec<String>,
    pub features: BTreeMap<HookExtraFeature, ExtraFeatureMapping>,
    pub hook_entries: BTreeMap<String, ExtraHookSpec>,
}

impl ExtrasSpec {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.version != 1 {
            return Err(ContractError::Validation(format!(
                "지원하지 않는 extras.json version: {}",
                self.version
            )));
        }
        if self
            .extra_names
            .iter()
            .map(String::as_str)
            .ne(EXTRA_NAMES.iter().copied())
        {
            return Err(ContractError::Validation(
                "extras.json의 extra_names가 정본 상수 EXTRA_NAMES와 다름".to_string(),
            ));
        }
        let known: BTreeSet<&str> = self.extra_names.iter().map(String::as_str).collect();
        if known.len() != self.extra_names.len() {
            return Err(ContractError::Validation(
                "extras.json의 extra_names에 중복이 있음".to_string(),
            ));
        }
        for subset in [
            &self.file_extras,
            &self.default_extras,
            &self.unverified_extras,
        ] {
            for item in subset {
                if !known.contains(item.as_str()) {
                    return Err(ContractError::Validation(format!(
                        "extra_names에 없는 하위 항목: {item}"
                    )));
                }
            }
        }
        if self.features.len() != HookExtraFeature::ALL.len() {
            return Err(ContractError::Validation(
                "extras.json의 features 기능군 개수가 6개가 아님".to_string(),
            ));
        }
        for (&feature, mapping) in &self.features {
            if mapping.kind != feature.handler_kind() || mapping.per_agent != feature.is_per_agent()
            {
                return Err(ContractError::Validation(format!(
                    "기능군 {} 메타데이터 불일치",
                    feature.feature_name()
                )));
            }
            for agent in AgentId::ALL {
                let got = mapping.agents.get(&agent).map(String::as_str);
                if got != feature.extra_name_for(agent) {
                    return Err(ContractError::Validation(format!(
                        "기능군 {} 에이전트 {agent} 매핑 불일치",
                        feature.feature_name()
                    )));
                }
            }
        }
        for (extra_name, entry) in &self.hook_entries {
            if !known.contains(extra_name.as_str()) {
                return Err(ContractError::Validation(format!(
                    "hook_entries의 알 수 없는 선택 기능: {extra_name}"
                )));
            }
            crate::validate_non_empty("hook_entries.event", &entry.event)?;
            crate::validate_non_empty("hook_entries.marker", &entry.marker)?;
            if entry.timeout == 0 {
                return Err(ContractError::Validation(format!(
                    "hook_entries[{extra_name}].timeout은 1 이상이어야 함"
                )));
            }
            let Some(feature) = HookExtraFeature::from_handler_kind(&entry.kind) else {
                return Err(ContractError::Validation(format!(
                    "hook_entries[{extra_name}]의 알 수 없는 kind: {}",
                    entry.kind
                )));
            };
            if feature.extra_name_for(entry.agent) != Some(extra_name.as_str()) {
                return Err(ContractError::Validation(format!(
                    "hook_entries[{extra_name}]와 features 매핑 불일치"
                )));
            }
        }
        Ok(())
    }
}

pub fn parse_extras(json: &str) -> Result<ExtrasSpec, ContractError> {
    let spec: ExtrasSpec =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    spec.validate()?;
    Ok(spec)
}

#[cfg(test)]
mod extras_tests {
    use super::*;

    #[test]
    fn embedded_extras_spec_validates_and_maps_all_features() {
        let spec = parse_extras(EXTRAS_JSON).expect("extras.json 검증 통과");
        assert_eq!(spec.extra_names.len(), 12);
        assert_eq!(spec.hook_entries.len(), 9);
        assert_eq!(
            HookExtraFeature::TokenGate.extra_name_for(AgentId::Antigravity),
            Some("token-gate-antigravity")
        );
        assert_eq!(
            HookExtraFeature::SessionLength.extra_name_for(AgentId::Antigravity),
            None
        );
        assert_eq!(
            HookExtraFeature::CompactHandoff.extra_name_for(AgentId::Claude),
            Some("compact-handoff")
        );
        assert_eq!(AgentId::parse("codex"), Some(AgentId::Codex));
        assert_eq!(AgentId::parse("unknown"), None);
    }
}
