//! 기본 핸들러 2 (`notice`): 턴 시작 시 대기 중인 규칙 제안 1줄 알림 (`NOTICE_AGENTS` 전용).

use clew_contracts::AgentId;
use clew_kernel::clock::now_utc;
use clew_queue::notice::{notice_line, supports_hook_notice};

/// 알림 지원 에이전트(`claude`)에서 새 대기 제안 또는 24시간 재알림이 필요하면 개행 포함 1줄을 돌려준다.
pub fn check(agent: AgentId) -> Option<String> {
    if !supports_hook_notice(agent) {
        return None;
    }
    let now = now_utc();
    notice_line(agent, &now).map(|line| format!("{line}\n"))
}
