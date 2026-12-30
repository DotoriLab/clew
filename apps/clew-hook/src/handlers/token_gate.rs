//! 선택 핸들러 1 (`token_gate`): 금지 하위 에이전트·워커 모델 및 전면 장시간 `sleep` 차단.

use clew_agents::HookInput;
use clew_contracts::AgentId;

use crate::token_gate::{denied_model, format_py_g, scan_command, SLEEP_DENY_SECONDS};

/// 거부 사유(모델에게 보여 줄 한국어 1~2문장)를 돌려준다. 통과면 `None`.
pub fn decide(input: &HookInput) -> Option<String> {
    if !input.is_object {
        return None;
    }
    let other_model = match input.agent {
        AgentId::Claude => "sonnet이나 haiku",
        AgentId::Codex | AgentId::Antigravity => "거부 목록에 없는 모델",
    };
    if let Some(model) = input.model.as_deref() {
        if let Some(name) = denied_model(model) {
            return Some(format!(
                "토큰 절약 관문: 모델 {name}은 쓰지 않는다. {other_model}로 지정해 다시 부른다."
            ));
        }
    }
    if let Some(command) = input.command.as_deref() {
        let (seconds, models) = scan_command(input.shell, command, 0);
        if let Some(name) = models.iter().find_map(|m| denied_model(m)) {
            return Some(format!(
                "토큰 절약 관문: 워커 모델 {name}은 쓰지 않는다. --model을 {other_model}로 바꿔 다시 시작한다."
            ));
        }
        if !input.background && seconds >= SLEEP_DENY_SECONDS {
            let other_wait = match input.agent {
                AgentId::Claude => {
                    "배경 실행(run_in_background)이나 완료 알림(Monitor)을 쓰고, 그래도 필요하면 30초 미만으로 나눈다."
                }
                AgentId::Codex | AgentId::Antigravity => "30초 미만으로 나눈다.",
            };
            let secs_fmt = format_py_g(seconds);
            return Some(format!(
                "토큰 절약 관문: {secs_fmt}초 sleep은 막는다. 기다림마다 대화 전체를 다시 읽는다. {other_wait}"
            ));
        }
    }
    None
}
