//! 에이전트별 훅 stdout JSON 응답 타입 및 직렬화 렌더러
//! (`PreToolUse`, `Stop`, `SessionStart` · `VER2-14` Antigravity `warn` 0B 규칙 반영).

use clew_contracts::AgentId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreToolDecision {
    Allow,
    Warn(String),
    Ask(String),
    Deny(String),
}

/// `PreToolUse` 판정을 에이전트별 stdout JSON 문자열로 직렬화한다.
/// `VER2-14`에 따라 Antigravity의 `Warn`은 자동 승인(`"decision":"allow"`)을 막기 위해 `None`(0B)을 반환한다.
pub fn render_pre_tool_output(agent: AgentId, decision: &PreToolDecision) -> Option<String> {
    match decision {
        PreToolDecision::Allow => None,
        PreToolDecision::Warn(warning) => match agent {
            AgentId::Antigravity => None,
            AgentId::Claude | AgentId::Codex => {
                let encoded = encode_json_str(warning);
                Some(format!(
                    r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","additionalContext":{encoded}}}}}"#
                ))
            }
        },
        PreToolDecision::Ask(reason) => {
            let encoded = encode_json_str(reason);
            match agent {
                AgentId::Antigravity => Some(format!(r#"{{"decision":"ask","reason":{encoded}}}"#)),
                AgentId::Claude | AgentId::Codex => Some(format!(
                    r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":{encoded}}}}}"#
                )),
            }
        }
        PreToolDecision::Deny(reason) => {
            let encoded = encode_json_str(reason);
            match agent {
                AgentId::Antigravity => {
                    Some(format!(r#"{{"decision":"deny","reason":{encoded}}}"#))
                }
                AgentId::Claude | AgentId::Codex => Some(format!(
                    r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":{encoded}}}}}"#
                )),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopDecision {
    Allow,
    SystemMessage(String),
    Block {
        reason: String,
        system_message: Option<String>,
    },
}

pub fn render_stop_output(decision: &StopDecision) -> Option<String> {
    match decision {
        StopDecision::Allow => None,
        StopDecision::SystemMessage(msg) => {
            let encoded = encode_json_str(msg);
            Some(format!(r#"{{"systemMessage":{encoded}}}"#))
        }
        StopDecision::Block {
            reason,
            system_message: None,
        } => {
            let encoded = encode_json_str(reason);
            Some(format!(r#"{{"decision":"block","reason":{encoded}}}"#))
        }
        StopDecision::Block {
            reason,
            system_message: Some(sys_msg),
        } => {
            let enc_reason = encode_json_str(reason);
            let enc_msg = encode_json_str(sys_msg);
            Some(format!(
                r#"{{"decision":"block","reason":{enc_reason},"systemMessage":{enc_msg}}}"#
            ))
        }
    }
}

pub fn render_session_start_context(additional_context: &str) -> Option<String> {
    if additional_context.is_empty() {
        return None;
    }
    let encoded = encode_json_str(additional_context);
    Some(format!(
        r#"{{"hookSpecificOutput":{{"hookEventName":"SessionStart","additionalContext":{encoded}}}}}"#
    ))
}

fn encode_json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}
