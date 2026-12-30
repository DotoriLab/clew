//! 훅 `stdin` 1회 시간 제한 읽기, `io::Error` Python 예외 분류, 임시 HOME 전용 테스트 환경 해석.

use std::env;
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clew_agents::{parse_hook_value, HookInput, MAX_STDIN_BYTES};
use clew_contracts::AgentId;
use clew_kernel::paths::{home_dir, is_temp_home_for};
use serde_json::{Map, Value};

pub const TEST_PANIC_ENV: &str = "CLEW_TEST_HOOK_PANIC";
pub const TEST_STDIN_TIMEOUT_ENV: &str = "CLEW_TEST_STDIN_TIMEOUT_MS";
pub const DEFAULT_STDIN_TIMEOUT: Duration = Duration::from_millis(1_500);

/// 임의의 `Read` 스트림을 최대 `max_bytes + 1`바이트까지 `timeout` 제한 시간 안에 읽는다.
/// 스트림이 닫히지 않아 `timeout`을 넘기면 `ErrorKind::TimedOut`을 돌려준다.
pub fn read_reader_with_timeout<R>(
    reader: R,
    max_bytes: usize,
    timeout: Duration,
) -> io::Result<Vec<u8>>
where
    R: Read + Send + 'static,
{
    if timeout.is_zero() {
        return Err(io::Error::new(
            ErrorKind::TimedOut,
            "표준 입력 읽기 예산이 남아 있지 않음",
        ));
    }
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buf = Vec::new();
        let res = reader
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut buf)
            .map(|_| buf);
        let _ = tx.send(res);
    });
    match rx.recv_timeout(timeout) {
        Ok(res) => res,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(io::Error::new(
            ErrorKind::TimedOut,
            "표준 입력 읽기 시간 초과",
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err(io::Error::other("표준 입력 읽기 스레드가 중단됨"))
        }
    }
}

pub fn resolve_stdin_timeout_for(candidate_home: &Path, raw_env: Option<&str>) -> Duration {
    if let Some(raw) = raw_env {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && is_temp_home_for(candidate_home, &[candidate_home]) {
            if let Ok(ms) = trimmed.parse::<u64>() {
                return Duration::from_millis(ms.clamp(1, 10_000));
            }
        }
    }
    DEFAULT_STDIN_TIMEOUT
}

pub fn resolve_stdin_timeout() -> Duration {
    let home = home_dir();
    let val = env::var(TEST_STDIN_TIMEOUT_ENV).ok();
    resolve_stdin_timeout_for(&home, val.as_deref())
}

/// 남은 이벤트 예산(`budget`)과 기본 stdin 제한 시간 중 작은 값으로 표준 입력을 단 1번만 읽는다.
pub fn read_stdin_with_budget(budget: Duration) -> io::Result<Vec<u8>> {
    let timeout = resolve_stdin_timeout().min(budget);
    read_reader_with_timeout(io::stdin(), MAX_STDIN_BYTES, timeout)
}

pub fn empty_object_input(agent: AgentId) -> HookInput {
    parse_hook_value(agent, Value::Object(Map::new()))
}

/// `hook_errors.<agent>.jsonl`에 기록할 Python 호환 `OSError` 하위 예외 이름.
pub fn io_error_python_name(err: &io::Error) -> &'static str {
    match err.kind() {
        ErrorKind::NotFound => "FileNotFoundError",
        ErrorKind::AlreadyExists => "FileExistsError",
        ErrorKind::PermissionDenied => "PermissionError",
        ErrorKind::InvalidData => "ValueError",
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "TimeoutError",
        _ => "OSError",
    }
}

/// `CLEW_TEST_HOOK_PANIC`은 `CLEW_TEST_NOW`와 동일하게 OS 임시 폴더 아래의 임시 HOME에서만 동작한다.
/// 실환경 계정 홈에서는 항상 `None`을 반환해 외부 환경 변수로 핸들러를 강제 실패시킬 수 없게 막는다.
pub fn resolve_forced_panic_for(candidate_home: &Path, raw_env: Option<&str>) -> Option<String> {
    let trimmed = raw_env?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !is_temp_home_for(candidate_home, &[candidate_home]) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

pub fn resolve_forced_panic() -> Option<String> {
    let home = home_dir();
    let val = env::var(TEST_PANIC_ENV).ok();
    resolve_forced_panic_for(&home, val.as_deref())
}

#[cfg(test)]
mod tests {
    use clew_platform::{os_temp_candidates, real_account_home};
    use std::fs;

    use super::*;

    #[test]
    fn forced_panic_env_is_ignored_in_real_home_and_accepted_in_temp_home() {
        let real = real_account_home().expect("실제 계정 홈");
        assert_eq!(resolve_forced_panic_for(&real, Some("token_gate")), None);
        assert_eq!(resolve_forced_panic_for(&real, Some("safety")), None);

        let base_temp = os_temp_candidates(&real)
            .into_iter()
            .find(|p| p.is_dir())
            .expect("OS 임시 폴더");
        let temp_home = base_temp.join(format!("clew-hook-panictest-{}", std::process::id()));
        fs::create_dir_all(&temp_home).unwrap();
        assert_eq!(
            resolve_forced_panic_for(&temp_home, Some(" Token_Gate ")).as_deref(),
            Some("token_gate")
        );
        let _ = fs::remove_dir_all(&temp_home);
    }

    #[test]
    fn maps_io_error_kinds_to_python_exception_names() {
        assert_eq!(
            io_error_python_name(&io::Error::from(ErrorKind::NotFound)),
            "FileNotFoundError"
        );
        assert_eq!(
            io_error_python_name(&io::Error::from(ErrorKind::AlreadyExists)),
            "FileExistsError"
        );
        assert_eq!(
            io_error_python_name(&io::Error::from(ErrorKind::PermissionDenied)),
            "PermissionError"
        );
        assert_eq!(
            io_error_python_name(&io::Error::from(ErrorKind::TimedOut)),
            "TimeoutError"
        );
    }

    struct BlockingChannelReader(mpsc::Receiver<u8>);

    impl Read for BlockingChannelReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            match self.0.recv() {
                Ok(byte) => {
                    buf[0] = byte;
                    Ok(1)
                }
                Err(_) => Ok(0),
            }
        }
    }

    #[test]
    fn read_reader_with_timeout_reads_eof_and_times_out_when_stream_stays_open() {
        let ok_bytes = read_reader_with_timeout(
            io::Cursor::new(b"{\"ok\":true}".to_vec()),
            1024,
            Duration::from_millis(200),
        )
        .expect("cursor read");
        assert_eq!(ok_bytes, b"{\"ok\":true}");

        let (tx, rx) = mpsc::channel::<u8>();
        let err =
            read_reader_with_timeout(BlockingChannelReader(rx), 1024, Duration::from_millis(30))
                .expect_err("open stream must time out");
        assert_eq!(err.kind(), ErrorKind::TimedOut);
        assert_eq!(io_error_python_name(&err), "TimeoutError");
        drop(tx);

        let zero_err =
            read_reader_with_timeout(io::Cursor::new(b"{}".to_vec()), 1024, Duration::ZERO)
                .expect_err("zero budget must time out immediately");
        assert_eq!(zero_err.kind(), ErrorKind::TimedOut);
    }
}
