//! 기본 핸들러 1 (`signal`): 동의 · 일시 중지 · salt 확인 후 익명 턴 신호 기록.

use std::io;

use clew_agents::HookInput;
use clew_contracts::{AgentId, SignalKind};
use clew_kernel::clock::now_utc_iso;
use clew_kernel::paths::local_dir;
use clew_signals::store::collect_and_append_at;

/// 이미 조회한 `salt`와 해석된 `HookInput`으로 `signals.<agent>.jsonl`에 익명 신호를 기록한다.
pub fn record_with_salt(
    agent: AgentId,
    kind: SignalKind,
    input: &HookInput,
    salt: &str,
) -> io::Result<usize> {
    let now_iso = now_utc_iso();
    collect_and_append_at(&local_dir(), agent, kind, &input.raw_json, salt, &now_iso)
}
