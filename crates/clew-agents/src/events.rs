//! 에이전트별 훅 이벤트 표, 기본·선택 훅 매핑, 매처 정의 (`clew/core/adapters.py` 대응).

use std::sync::OnceLock;

use clew_contracts::{
    parse_extras, AgentId, ExtraHookSpec, ExtrasSpec, HookExtraFeature, EXTRAS_JSON,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreHookBinding {
    pub host_event: &'static str,
    pub cli_kind: &'static str,
}

const CLAUDE_CODEX_CORE_HOOKS: &[CoreHookBinding] = &[
    CoreHookBinding {
        host_event: "UserPromptSubmit",
        cli_kind: "turn_start",
    },
    CoreHookBinding {
        host_event: "Stop",
        cli_kind: "turn_end",
    },
];

const ANTIGRAVITY_CORE_HOOKS: &[CoreHookBinding] = &[
    CoreHookBinding {
        host_event: "PreInvocation",
        cli_kind: "turn_start",
    },
    CoreHookBinding {
        host_event: "Stop",
        cli_kind: "turn_end",
    },
];

/// 에이전트별 기본 신호·알림 훅 등록 쌍 (`adapters.HOOKS`).
pub const fn core_hook_bindings(agent: AgentId) -> &'static [CoreHookBinding] {
    match agent {
        AgentId::Claude | AgentId::Codex => CLAUDE_CODEX_CORE_HOOKS,
        AgentId::Antigravity => ANTIGRAVITY_CORE_HOOKS,
    }
}

/// 턴 시작 시 대기 제안 1줄 알림을 stdout에 내보내는 에이전트인지 여부 (`paths.NOTICE_AGENTS`).
pub const fn supports_turn_start_notice(agent: AgentId) -> bool {
    matches!(agent, AgentId::Claude)
}

/// 에이전트별 `PreToolUse` 도구 매처 문자열 (`adapters.EXTRA_HOOKS` · `PLAN_v2.md` 4.6절).
pub const fn pre_tool_matcher(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude => "Agent|Task|Bash|PowerShell",
        AgentId::Codex => "Agent|spawn_agent|Bash",
        AgentId::Antigravity => "run_command",
    }
}

static EMBEDDED_EXTRAS: OnceLock<ExtrasSpec> = OnceLock::new();

pub fn extras_spec() -> &'static ExtrasSpec {
    EMBEDDED_EXTRAS
        .get_or_init(|| parse_extras(EXTRAS_JSON).expect("내장 extras.json 계약 검증 실패"))
}

pub fn extra_hook_spec(extra_name: &str) -> Option<&'static ExtraHookSpec> {
    extras_spec().hook_entries.get(extra_name)
}

pub fn extra_hooks_for_agent(agent: AgentId) -> Vec<(&'static str, &'static ExtraHookSpec)> {
    let spec = extras_spec();
    let mut out = Vec::new();
    for name in &spec.extra_names {
        if let Some(entry) = spec.hook_entries.get(name.as_str()) {
            if entry.agent == agent {
                out.push((name.as_str(), entry));
            }
        }
    }
    out
}

/// `clew-hook <agent> <event_or_kind>` 인자로 들어오는 통합 이벤트 및 개별 핸들러 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookEventKind {
    /// 통합 `SessionStart` (`compact_handoff` + `project_rules`, Claude 전용).
    SessionStart,
    /// 통합 턴 시작 (`UserPromptSubmit` / `PreInvocation`: `signal` + `notice` + `session_length`).
    TurnStart,
    /// 통합 `PreToolUse` (`safety` + `token_gate`).
    PreTool,
    /// `PostToolUse` (무음 통과).
    PostTool,
    /// 통합 `Stop` (`signal` + `reply_guard` + `verify_gate`).
    TurnEnd,
    /// 흑상자 사례 및 레거시 등록 호환용 단독 선택 훅 호출 (`token_gate`, `verify_gate` 등).
    ExtraOnly(HookExtraFeature),
}

impl HookEventKind {
    /// 에이전트 지원 범위까지 고려하여 CLI 두 번째 인자(`<event_or_kind>`)를 해석한다.
    pub fn parse(agent: AgentId, raw: &str) -> Option<Self> {
        match raw {
            "session_start" | "SessionStart" => {
                (agent == AgentId::Claude).then_some(Self::SessionStart)
            }
            "turn_start" => Some(Self::TurnStart),
            "user_prompt_submit" | "UserPromptSubmit" => {
                matches!(agent, AgentId::Claude | AgentId::Codex).then_some(Self::TurnStart)
            }
            "pre_invocation" | "PreInvocation" => {
                (agent == AgentId::Antigravity).then_some(Self::TurnStart)
            }
            "pre_tool" | "PreToolUse" => Some(Self::PreTool),
            "post_tool" | "PostToolUse" => Some(Self::PostTool),
            "turn_end" | "stop" | "Stop" => Some(Self::TurnEnd),
            other => {
                let feature = HookExtraFeature::from_handler_kind(other)?;
                feature
                    .extra_name_for(agent)
                    .is_some()
                    .then_some(Self::ExtraOnly(feature))
            }
        }
    }

    pub const fn as_log_kind(self) -> &'static str {
        match self {
            Self::SessionStart => "session_start",
            Self::TurnStart => "turn_start",
            Self::PreTool => "pre_tool",
            Self::PostTool => "post_tool",
            Self::TurnEnd => "turn_end",
            Self::ExtraOnly(feat) => feat.handler_kind(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_table_and_extra_hooks_match_agent_capabilities() {
        assert_eq!(
            core_hook_bindings(AgentId::Claude)[0].host_event,
            "UserPromptSubmit"
        );
        assert_eq!(
            core_hook_bindings(AgentId::Antigravity)[0].host_event,
            "PreInvocation"
        );
        assert!(supports_turn_start_notice(AgentId::Claude));
        assert!(!supports_turn_start_notice(AgentId::Codex));

        assert_eq!(extra_hooks_for_agent(AgentId::Claude).len(), 6);
        assert_eq!(extra_hooks_for_agent(AgentId::Codex).len(), 2);
        assert_eq!(extra_hooks_for_agent(AgentId::Antigravity).len(), 1);

        assert_eq!(
            HookEventKind::parse(AgentId::Claude, "compact_handoff"),
            Some(HookEventKind::ExtraOnly(HookExtraFeature::CompactHandoff))
        );
        assert_eq!(
            HookEventKind::parse(AgentId::Codex, "compact_handoff"),
            None
        );
        assert_eq!(
            HookEventKind::parse(AgentId::Antigravity, "pre_tool"),
            Some(HookEventKind::PreTool)
        );
        assert_eq!(
            HookEventKind::parse(AgentId::Codex, "PostToolUse"),
            Some(HookEventKind::PostTool)
        );
    }
}
