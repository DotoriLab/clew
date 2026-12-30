//! 1회용 난수 코드 입력(`random_code_challenge`): OS CSPRNG(`BCryptGenRandom` / `/dev/urandom`) 기반
//! 짧은 확인 코드 생성 및 실제 대화형 콘솔 TTY 검증 (파이프 stdin · 일반 파일 · Windows `NUL` 거부).

use std::fs::File;
use std::io::{self, BufRead, Read, Write};

use crate::sys_util::fill_os_random;

pub const CHALLENGE_CODE_LEN: usize = 6;
/// 혼동하기 쉬운 문자(`0`, `O`, `1`, `I`)를 제외한 32자 알파벳 (`byte & 0x1F`로 모듈로 편향 0%).
pub const CHALLENGE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const MAX_CHALLENGE_INPUT_BYTES: u64 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeOutcome {
    /// 대화형 TTY에서 CSPRNG 난수 코드와 정확히 일치하는 입력을 받았다.
    Approved,
    /// 입력이 불일치하거나 빈 줄 · EOF가 들어왔다.
    Denied,
    /// 파이프 · 리다이렉트 파일 · `NUL` 등 대화형 콘솔 TTY가 아니라 거부되었다.
    NotInteractive,
}

pub trait ChallengeTerminal {
    fn is_interactive_tty(&self) -> bool;
    fn prompt_and_read_line(&mut self, prompt: &str) -> io::Result<Option<String>>;
}

/// OS CSPRNG로 6자리 1회용 확인 코드를 생성한다.
pub fn generate_challenge_code() -> io::Result<String> {
    let mut raw = [0u8; CHALLENGE_CODE_LEN];
    fill_os_random(&mut raw)?;
    let mut code = String::with_capacity(CHALLENGE_CODE_LEN);
    for b in raw {
        code.push(CHALLENGE_ALPHABET[(b & 0x1F) as usize] as char);
    }
    Ok(code)
}

#[cfg(windows)]
fn is_raw_handle_console_tty(handle: std::os::windows::io::RawHandle) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleMode(
            h_console_handle: std::os::windows::io::RawHandle,
            lp_mode: *mut u32,
        ) -> i32;
    }

    if handle.is_null() || (handle as isize) == -1 {
        return false;
    }
    let mut mode: u32 = 0;
    // SAFETY: `GetConsoleMode`는 실제 콘솔 버퍼 핸들에서만 0이 아닌 값을 반환하며, 파이프·일반 파일·`NUL`에서는 0을 반환한다.
    unsafe { GetConsoleMode(handle, &mut mode) != 0 }
}

#[cfg(unix)]
fn is_raw_fd_tty(fd: std::os::fd::RawFd) -> bool {
    extern "C" {
        fn isatty(fd: core::ffi::c_int) -> core::ffi::c_int;
    }
    if fd < 0 {
        return false;
    }
    // SAFETY: `isatty`는 `tcgetattr`를 통해 실제 터미널 디스크립터인지 검사하며 파이프·파일·`/dev/null`에서 0을 반환한다.
    unsafe { isatty(fd) == 1 }
}

/// 열린 `File` 핸들이 실제 대화형 콘솔/터미널인지 판정한다 (`NUL` · `/dev/null` · 파이프 · 일반 파일 모두 `false`).
pub fn is_file_interactive_tty(file: &File) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        is_raw_handle_console_tty(file.as_raw_handle())
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        is_raw_fd_tty(file.as_raw_fd())
    }
}

/// 현재 프로세스의 표준 입력(`stdin`)이 실제 대화형 콘솔/터미널인지 판정한다.
pub fn is_stdin_interactive_tty() -> bool {
    #[cfg(windows)]
    {
        const STD_INPUT_HANDLE: u32 = (-10i32) as u32;

        #[link(name = "kernel32")]
        extern "system" {
            fn GetStdHandle(n_std_handle: u32) -> std::os::windows::io::RawHandle;
        }

        // SAFETY: 표준 입력 핸들을 조회해 콘솔 모드를 확인하며 핸들은 닫지 않는다.
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        is_raw_handle_console_tty(handle)
    }
    #[cfg(unix)]
    {
        is_raw_fd_tty(0)
    }
}

#[derive(Debug, Default)]
pub struct StdioChallengeTerminal;

impl ChallengeTerminal for StdioChallengeTerminal {
    fn is_interactive_tty(&self) -> bool {
        is_stdin_interactive_tty()
    }

    fn prompt_and_read_line(&mut self, prompt: &str) -> io::Result<Option<String>> {
        let mut stderr = io::stderr();
        stderr.write_all(prompt.as_bytes())?;
        stderr.flush()?;

        let stdin = io::stdin();
        let mut limited = stdin.lock().take(MAX_CHALLENGE_INPUT_BYTES);
        let mut line = String::new();
        let n = limited.read_line(&mut line)?;
        if n == 0 {
            Ok(None)
        } else {
            Ok(Some(line))
        }
    }
}

pub fn random_code_challenge_with<T: ChallengeTerminal>(
    summary: &str,
    terminal: &mut T,
    code_gen: fn() -> io::Result<String>,
) -> io::Result<ChallengeOutcome> {
    if !terminal.is_interactive_tty() {
        return Ok(ChallengeOutcome::NotInteractive);
    }
    let code = code_gen()?;
    if code.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "생성된 난수 확인 코드가 비어 있음",
        ));
    }
    let prompt = format!(
        "{summary}\n진행하려면 확인 코드 [{code}] 를 정확히 입력하십시오 (취소: 빈 줄 또는 Ctrl+C): "
    );
    match terminal.prompt_and_read_line(&prompt)? {
        Some(typed) if typed.trim() == code => Ok(ChallengeOutcome::Approved),
        Some(_) | None => Ok(ChallengeOutcome::Denied),
    }
}

pub fn random_code_challenge(summary: &str) -> io::Result<ChallengeOutcome> {
    let mut term = StdioChallengeTerminal;
    random_code_challenge_with(summary, &mut term, generate_challenge_code)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::process::{Command, Stdio};

    use super::*;

    struct FakeTerminal {
        tty: bool,
        input: Option<String>,
        prompts: Vec<String>,
        read_called: bool,
    }

    impl ChallengeTerminal for FakeTerminal {
        fn is_interactive_tty(&self) -> bool {
            self.tty
        }

        fn prompt_and_read_line(&mut self, prompt: &str) -> io::Result<Option<String>> {
            self.read_called = true;
            self.prompts.push(prompt.to_string());
            Ok(self.input.take())
        }
    }

    fn fixed_code() -> io::Result<String> {
        Ok("K7M9P2".to_string())
    }

    #[test]
    fn csprng_challenge_code_uses_unambiguous_32_alphabet() {
        let c1 = generate_challenge_code().expect("CSPRNG 코드 생성 1");
        let c2 = generate_challenge_code().expect("CSPRNG 코드 생성 2");
        assert_eq!(c1.len(), CHALLENGE_CODE_LEN);
        assert_eq!(c2.len(), CHALLENGE_CODE_LEN);
        assert_ne!(c1, c2);
        for b in c1.bytes().chain(c2.bytes()) {
            assert!(
                CHALLENGE_ALPHABET.contains(&b),
                "모호한 문자 포함됨: {}",
                b as char
            );
            assert!(!matches!(b, b'0' | b'O' | b'1' | b'I'));
        }
    }

    #[test]
    fn rejects_nul_device_regular_file_and_anonymous_pipe_handles() {
        let dir = std::env::temp_dir().join(format!("clew-plat-tty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let reg_path = dir.join("stdin.txt");
        fs::write(&reg_path, b"K7M9P2\n").unwrap();
        let reg_file = File::open(&reg_path).unwrap();
        assert!(
            !is_file_interactive_tty(&reg_file),
            "일반 파일이 대화형 TTY로 오판됨"
        );

        #[cfg(windows)]
        {
            let nul = File::open("NUL").expect("Windows NUL 열기");
            assert!(
                !is_file_interactive_tty(&nul),
                "Windows NUL 문자 장치가 대화형 TTY로 오판됨"
            );
        }
        #[cfg(unix)]
        {
            let dev_null = File::open("/dev/null").expect("/dev/null 열기");
            assert!(
                !is_file_interactive_tty(&dev_null),
                "/dev/null이 대화형 TTY로 오판됨"
            );
        }

        #[cfg(windows)]
        let mut child = Command::new(
            crate::windows_system_dir()
                .expect("System32")
                .join("cmd.exe"),
        )
        .args(["/d", "/c", "echo K7M9P2"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
        #[cfg(unix)]
        let mut child = Command::new("/bin/sh")
            .args(["-c", "echo K7M9P2"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let pipe_out = child.stdout.take().unwrap();
        #[cfg(windows)]
        let pipe_file = File::from(std::os::windows::io::OwnedHandle::from(pipe_out));
        #[cfg(unix)]
        let pipe_file = File::from(std::os::fd::OwnedFd::from(pipe_out));
        assert!(
            !is_file_interactive_tty(&pipe_file),
            "익명 파이프 핸들이 대화형 TTY로 오판됨"
        );
        let _ = child.wait();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn challenge_rejects_non_tty_before_reading_and_verifies_exact_match_on_tty() {
        let mut piped = FakeTerminal {
            tty: false,
            input: Some("K7M9P2\n".to_string()),
            prompts: Vec::new(),
            read_called: false,
        };
        assert_eq!(
            random_code_challenge_with("설정 반영", &mut piped, fixed_code).unwrap(),
            ChallengeOutcome::NotInteractive
        );
        assert!(!piped.read_called, "비대화형일 때 입력을 읽으면 안 됨");

        let mut ok_tty = FakeTerminal {
            tty: true,
            input: Some("  K7M9P2 \r\n".to_string()),
            prompts: Vec::new(),
            read_called: false,
        };
        assert_eq!(
            random_code_challenge_with("설정 반영", &mut ok_tty, fixed_code).unwrap(),
            ChallengeOutcome::Approved
        );
        assert!(ok_tty.prompts[0].contains("K7M9P2"));

        for wrong in [
            Some("k7m9p2\n".to_string()),
            Some("y\n".to_string()),
            Some("yes\n".to_string()),
            Some("\n".to_string()),
            None,
        ] {
            let mut bad_tty = FakeTerminal {
                tty: true,
                input: wrong,
                prompts: Vec::new(),
                read_called: false,
            };
            assert_eq!(
                random_code_challenge_with("설정 반영", &mut bad_tty, fixed_code).unwrap(),
                ChallengeOutcome::Denied
            );
        }
    }
}
