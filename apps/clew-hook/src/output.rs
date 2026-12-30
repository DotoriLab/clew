//! 이벤트별 핸들러 판정 병합 및 에이전트별 stdout 직렬화
//! (`PreToolUse`, `Stop`, `SessionStart` · VER2-14 Antigravity `warn` 0B 규칙 반영).

use std::io::{self, Write};

use clew_agents::{
    render_pre_tool_output, render_session_start_context, render_stop_output, PreToolDecision,
    StopDecision,
};
use clew_contracts::AgentId;

use crate::handlers::safety::SafetyOutcome;

/// `PreToolUse` 판정 합치기 순서: `safety` 차단 > `token_gate` 차단 > `safety` 경고 > 통과.
pub fn merge_pre_tool(safety: SafetyOutcome, token_gate_deny: Option<String>) -> PreToolDecision {
    match (safety, token_gate_deny) {
        (SafetyOutcome::Block(reason), _) => PreToolDecision::Deny(reason),
        (_, Some(reason)) => PreToolDecision::Deny(reason),
        (SafetyOutcome::Warn(warning), None) => PreToolDecision::Warn(warning),
        (SafetyOutcome::Allow, None) => PreToolDecision::Allow,
    }
}

fn merge_sys_messages(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// `Stop` 이벤트의 두 품질 관문(`reply_guard` · `verify_gate`) 판정을 하나로 합친다.
pub fn merge_stop(first: StopDecision, second: StopDecision) -> StopDecision {
    match (first, second) {
        (StopDecision::Allow, other) => other,
        (other, StopDecision::Allow) => other,
        (
            StopDecision::Block {
                reason,
                system_message,
            },
            StopDecision::SystemMessage(msg),
        ) => StopDecision::Block {
            reason,
            system_message: merge_sys_messages(system_message, Some(msg)),
        },
        (
            StopDecision::SystemMessage(msg),
            StopDecision::Block {
                reason,
                system_message,
            },
        ) => StopDecision::Block {
            reason,
            system_message: merge_sys_messages(Some(msg), system_message),
        },
        (StopDecision::SystemMessage(a), StopDecision::SystemMessage(b)) => {
            StopDecision::SystemMessage(format!("{a}\n{b}"))
        }
        (
            StopDecision::Block {
                reason: r1,
                system_message: s1,
            },
            StopDecision::Block {
                reason: r2,
                system_message: s2,
            },
        ) => StopDecision::Block {
            reason: format!("{r1}\n{r2}"),
            system_message: merge_sys_messages(s1, s2),
        },
    }
}

pub fn render_pre_tool(agent: AgentId, decision: &PreToolDecision) -> Option<String> {
    render_pre_tool_output(agent, decision)
}

pub fn render_stop(decision: &StopDecision) -> Option<String> {
    render_stop_output(decision)
}

pub fn render_session_start(contexts: &[String]) -> Option<String> {
    let non_empty: Vec<&str> = contexts
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    if non_empty.is_empty() {
        return None;
    }
    let joined = non_empty.join("\n\n");
    render_session_start_context(&joined)
}

pub fn write_stdout(rendered: &str) {
    if rendered.is_empty() {
        return;
    }
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(rendered.as_bytes());
    let _ = stdout.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_pre_tool_merge_precedence_and_ver2_14_antigravity_zero_byte_warn() {
        assert_eq!(
            merge_pre_tool(
                SafetyOutcome::Block("safety-block".into()),
                Some("token-deny".into())
            ),
            PreToolDecision::Deny("safety-block".into())
        );
        assert_eq!(
            merge_pre_tool(
                SafetyOutcome::Warn("safety-warn".into()),
                Some("token-deny".into())
            ),
            PreToolDecision::Deny("token-deny".into())
        );
        let warn = merge_pre_tool(SafetyOutcome::Warn("주의".into()), None);
        assert_eq!(warn, PreToolDecision::Warn("주의".into()));

        // VER2-14: Antigravity는 warn에서 `"decision":"allow"`를 내지 않고 None(0B)을 반환해야 한다.
        assert_eq!(render_pre_tool(AgentId::Antigravity, &warn), None);

        let claude_warn = render_pre_tool(AgentId::Claude, &warn).expect("claude warn json");
        let v: serde_json::Value = serde_json::from_str(&claude_warn).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(v["hookSpecificOutput"]["additionalContext"], "주의");

        let agy_deny = render_pre_tool(AgentId::Antigravity, &PreToolDecision::Deny("거부".into()))
            .expect("agy deny json");
        let v: serde_json::Value = serde_json::from_str(&agy_deny).unwrap();
        assert_eq!(v["decision"], "deny");
        assert_eq!(v["reason"], "거부");
    }
}
