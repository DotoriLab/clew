//! 선택 핸들러 2 (`session_length`): 대화 기록 크기 구간 돌파 시 1줄 알림 및
//! 상태 파일 `%LOCALAPPDATA%\clew\run\clew-len-<sha256[:12]>` 기록 (V3-04 · SEC-18).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::HookInput;
use clew_contracts::sha256_hex;
use clew_kernel::atomic::is_link;
use clew_kernel::clock::timestamp_f64;
use clew_kernel::paths::{local_dir, run_dir};
use clew_platform::path_link_count;

pub const WARN_BYTES: u64 = 1_500_000;
pub const STEP_BYTES: u64 = 1_000_000;
pub const COOLDOWN_SECONDS: f64 = 1800.0;

pub const fn zone(size: u64) -> u64 {
    if size < WARN_BYTES {
        0
    } else {
        1 + (size - WARN_BYTES) / STEP_BYTES
    }
}

pub fn message(size: u64) -> String {
    format!(
        "세션 기록이 {:.1}MB다. 매 턴 전체를 다시 읽어 토큰이 크게 든다. 사용자에게 /compact를 부탁하지 말고, 지금 일 단위를 끝낸 뒤 HANDOFF.compact.md(또는 HANDOFF.md)를 쓰고 직접 /compact(Orca 채팅은 orca agent send orca_session_id:<자기 ID> \"/compact\")를 실행한다. 직전에 이미 압축했으면 건너뛴다.",
        (size as f64) / 1_000_000.0
    )
}

pub fn state_file_at(run_root: &Path, session_key: &str) -> PathBuf {
    let digest = &sha256_hex(session_key.as_bytes())[..12];
    run_root.join(format!("clew-len-{digest}"))
}

fn last_notice(path: &Path) -> (u64, i64) {
    if is_link(path) {
        return (0, 0);
    }
    let Ok(text) = fs::read_to_string(path) else {
        return (0, 0);
    };
    let mut parts = text.split_whitespace();
    let Some(z) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
        return (0, 0);
    };
    let ts = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    (z, ts)
}

fn remember_at(local_root: &Path, run_root: &Path, target: &Path, current: u64, now_secs: i64) {
    if is_link(local_root) || is_link(run_root) || is_link(target) {
        return;
    }
    if fs::create_dir_all(run_root).is_err() {
        return;
    }
    if is_link(target) || path_link_count(target).unwrap_or(2) > 1 {
        return;
    }
    let _ = fs::write(target, format!("{current} {now_secs}"));
}

fn extract_transcript_and_key(input: &HookInput) -> Option<(&str, String)> {
    if !input.is_object {
        return None;
    }
    let transcript = input.transcript_path.as_deref()?;
    let key = match input.session_id.as_deref() {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => Path::new(transcript)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    Some((transcript, key))
}

/// 대화 기록 크기를 확인해 새 구간 돌파 및 쿨다운 경과 시 개행 포함 1줄 알림을 돌려준다.
pub fn check(input: &HookInput) -> io::Result<Option<String>> {
    check_at(&local_dir(), &run_dir(), input, timestamp_f64())
}

pub fn check_at(
    local_root: &Path,
    run_root: &Path,
    input: &HookInput,
    now_f64: f64,
) -> io::Result<Option<String>> {
    let Some((transcript, session_key)) = extract_transcript_and_key(input) else {
        return Ok(None);
    };
    let size = fs::metadata(transcript)?.len();
    let current = zone(size);
    let state_path = state_file_at(run_root, &session_key);
    let (last_zone, last_time) = last_notice(&state_path);
    if current <= last_zone || now_f64 - (last_time as f64) < COOLDOWN_SECONDS {
        return Ok(None);
    }
    remember_at(local_root, run_root, &state_path, current, now_f64 as i64);
    Ok(Some(format!("{}\n", message(size))))
}

#[cfg(test)]
mod tests {
    use clew_agents::parse_hook_value;
    use clew_contracts::AgentId;

    use super::*;

    #[test]
    fn writes_zone_state_under_local_run_dir_and_enforces_cooldown() {
        let base = std::env::temp_dir().join(format!("clew-hook-slen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let local = base.join("local_clew");
        let run = local.join("run");
        fs::create_dir_all(&base).unwrap();

        let transcript = base.join("t.jsonl");
        fs::File::create(&transcript)
            .unwrap()
            .set_len(1_800_000)
            .unwrap();

        let input = parse_hook_value(
            AgentId::Claude,
            serde_json::json!({
                "transcript_path": transcript.to_string_lossy(),
                "session_id": "s-warn"
            }),
        );

        let first = check_at(&local, &run, &input, 1_767_571_200.0)
            .unwrap()
            .expect("first crossing");
        assert!(first.contains("세션 기록이 1.8MB다."));

        let expected_state = state_file_at(&run, "s-warn");
        assert!(expected_state.is_file());
        assert_eq!(fs::read_to_string(&expected_state).unwrap(), "1 1767571200");

        // 같은 구간에서는 쿨다운이 지나도 재알림하지 않는다.
        assert_eq!(
            check_at(&local, &run, &input, 1_767_575_000.0).unwrap(),
            None
        );

        // 다음 구간(2.6MB) 돌파라도 1800초 미경과 시 억제된다.
        fs::File::create(&transcript)
            .unwrap()
            .set_len(2_600_000)
            .unwrap();
        assert_eq!(
            check_at(&local, &run, &input, 1_767_571_200.0 + 1799.0).unwrap(),
            None
        );
        let second = check_at(&local, &run, &input, 1_767_571_200.0 + 1800.0)
            .unwrap()
            .expect("second crossing after cooldown");
        assert!(second.contains("세션 기록이 2.6MB다."));
        assert_eq!(fs::read_to_string(&expected_state).unwrap(), "2 1767573000");

        let _ = fs::remove_dir_all(&base);
    }
}
