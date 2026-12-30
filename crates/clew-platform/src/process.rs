//! 하위 프로세스 격리 실행 코어: 절대 `PATH` 탐색(현재/작업 폴더 배제), 환경 변수 정리,
//! 타임아웃 · 동시 파이프 캡처 (`verify_gate` git · D10 `.py` 도우미는 `process_tools` 모듈).

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;

pub use crate::process_tools::{
    check_python_syntax, check_python_syntax_with_exe, git_show_toplevel, git_status_porcelain_z,
    parse_git_porcelain_z, resolve_python_in_path, resolve_python_in_path_with,
    resolve_python_in_path_with_cwd, run_git_readonly, GitReadOnlyCommand, DEFAULT_GIT_TIMEOUT,
    DEFAULT_PYTHON_SYNTAX_TIMEOUT,
};

const DEFAULT_MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const PIPE_JOIN_GRACE: Duration = Duration::from_millis(60);

#[derive(Debug)]
pub enum ProcessError {
    NotFound(String),
    NonAbsoluteProgram(PathBuf),
    TimedOut(Duration),
    Io(io::Error),
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(name) => write!(f, "PATH에서 실행 파일을 찾을 수 없음: {name}"),
            Self::NonAbsoluteProgram(p) => {
                write!(f, "절대 경로가 아닌 실행 파일 거부: {}", p.display())
            }
            Self::TimedOut(dur) => write!(f, "하위 프로세스 시간 초과 ({dur:?})"),
            Self::Io(err) => write!(f, "하위 프로세스 I/O 오류: {err}"),
        }
    }
}

impl std::error::Error for ProcessError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }

    pub fn stdout_utf8_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_utf8_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

#[derive(Debug, Clone)]
pub struct ProcessSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub stdin_bytes: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_output_bytes: usize,
    /// 대소문자 무시 접두어로 제거할 환경 변수 접두어 목록 (예: `"PYTHON"`, `"GIT_"`).
    pub remove_env_prefixes: Vec<String>,
    /// 정확히 일치(Windows 대소문자 무시)할 때 제거할 환경 변수 이름 목록.
    pub remove_env_keys: Vec<String>,
    pub set_envs: Vec<(OsString, OsString)>,
}

impl ProcessSpec {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            args: Vec::new(),
            cwd: None,
            stdin_bytes: None,
            timeout: Duration::from_secs(5),
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            remove_env_prefixes: Vec::new(),
            remove_env_keys: Vec::new(),
            set_envs: Vec::new(),
        }
    }
}

fn is_bare_program_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':'])
}

fn is_windows_store_zero_byte_stub(candidate: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let lower = candidate.to_string_lossy().to_ascii_lowercase();
    if !lower.contains(r"\microsoft\windowsapps\") && !lower.contains("/microsoft/windowsapps/") {
        return false;
    }
    fs::metadata(candidate).map_or(true, |m| m.len() == 0)
}

fn is_executable_file(candidate: &Path) -> bool {
    let Ok(meta) = fs::metadata(candidate) else {
        return false;
    };
    let basic_ok = meta.is_file() && !is_windows_store_zero_byte_stub(candidate);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        basic_ok && (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        basic_ok
    }
}

#[cfg(windows)]
fn parse_pathext(pathext_var: Option<&OsStr>) -> Vec<String> {
    let raw = pathext_var
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(".COM;.EXE;.BAT;.CMD");
    let mut exts = Vec::new();
    for part in raw.split(';') {
        let trimmed = part.trim();
        if trimmed.len() >= 2 && trimmed.starts_with('.') {
            exts.push(trimmed.to_ascii_lowercase());
        }
    }
    if exts.is_empty() {
        vec![
            ".com".to_string(),
            ".exe".to_string(),
            ".bat".to_string(),
            ".cmd".to_string(),
        ]
    } else {
        exts
    }
}

fn lexical_norm_dir_key(path: &Path) -> String {
    let mut normalized = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    let raw = normalized.to_string_lossy();
    if cfg!(windows) {
        let mut s = raw.replace('/', "\\");
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            s = stripped.to_string();
        }
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
        s.to_lowercase()
    } else {
        let mut s = raw.into_owned();
        while s.len() > 1 && s.ends_with('/') {
            s.pop();
        }
        s
    }
}

fn is_same_directory(a: &Path, b: &Path) -> bool {
    if lexical_norm_dir_key(a) == lexical_norm_dir_key(b) {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        return lexical_norm_dir_key(&ca) == lexical_norm_dir_key(&cb);
    }
    false
}

/// 지정한 `PATH` / `PATHEXT` 값에서 실행 파일 이름을 검색하되,
/// 상대 `PATH` 항목과 정규화된 `cwd`(절대 경로 포함) 항목은 탐색 대상에서 제외한다 (결정 D10).
pub fn resolve_in_path_with_cwd(
    name: &str,
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    if !is_bare_program_name(name) {
        return None;
    }
    let path_os = path_var?;
    #[cfg(windows)]
    let exts = parse_pathext(pathext_var);
    #[cfg(not(windows))]
    let _ = pathext_var;

    for dir in env::split_paths(path_os) {
        if dir.as_os_str().is_empty() || !dir.is_absolute() {
            continue;
        }
        if cwd.is_some_and(|cur| is_same_directory(&dir, cur)) {
            continue;
        }
        #[cfg(windows)]
        {
            let lower_name = name.to_ascii_lowercase();
            let has_known_ext = exts.iter().any(|ext| lower_name.ends_with(ext.as_str()));
            if has_known_ext {
                let direct = dir.join(name);
                if is_executable_file(&direct) {
                    return Some(direct);
                }
            }
            for ext in &exts {
                let candidate = dir.join(format!("{name}{ext}"));
                if is_executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// 지정한 `PATH` / `PATHEXT` 값에서 실행 파일 이름을 검색한다.
/// 현재 프로세스 작업 폴더(`env::current_dir()`)와 상대 `PATH` 항목은 절대 탐색하지 않는다.
pub fn resolve_in_path_with(
    name: &str,
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
) -> Option<PathBuf> {
    let cwd = env::current_dir().ok();
    resolve_in_path_with_cwd(name, path_var, pathext_var, cwd.as_deref())
}

/// 프로세스 `PATH`에서 절대 경로 항목만 탐색해 실행 파일 절대 경로를 찾는다.
pub fn resolve_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH");
    let pathext_var = env::var_os("PATHEXT");
    resolve_in_path_with(name, path_var.as_deref(), pathext_var.as_deref())
}

fn read_capped_stream<R: Read>(mut reader: R, cap: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remain = cap.saturating_sub(out.len());
                if n > remain {
                    truncated = true;
                }
                if remain > 0 {
                    let take = remain.min(n);
                    out.extend_from_slice(&chunk[..take]);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (out, truncated)
}

fn should_scrub_env_key(key: &OsStr, prefixes: &[String], exact_keys: &[String]) -> bool {
    let lossy = key.to_string_lossy();
    let upper = lossy.to_ascii_uppercase();
    if prefixes
        .iter()
        .any(|p| !p.is_empty() && upper.starts_with(&p.to_ascii_uppercase()))
    {
        return true;
    }
    exact_keys.iter().any(|k| lossy.eq_ignore_ascii_case(k))
}

/// 격리된 하위 프로세스를 실행하고 타임아웃 · 환경 정리 · 파이프 캡처를 수행한다.
pub fn run_process(spec: &ProcessSpec) -> Result<ProcessOutput, ProcessError> {
    if !spec.program.is_absolute() {
        return Err(ProcessError::NonAbsoluteProgram(spec.program.clone()));
    }
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(if spec.stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    }

    if !spec.remove_env_prefixes.is_empty() || !spec.remove_env_keys.is_empty() {
        let keys_to_remove: Vec<OsString> = env::vars_os()
            .filter_map(|(k, _)| {
                should_scrub_env_key(&k, &spec.remove_env_prefixes, &spec.remove_env_keys)
                    .then_some(k)
            })
            .collect();
        for key in keys_to_remove {
            cmd.env_remove(key);
        }
    }

    for (k, v) in &spec.set_envs {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn().map_err(ProcessError::Io)?;

    if let Some(input) = spec.stdin_bytes.clone() {
        if let Some(mut sin) = child.stdin.take() {
            thread::spawn(move || {
                let _ = sin.write_all(&input);
                let _ = sin.flush();
            });
        }
    }

    let cap = spec.max_output_bytes;
    let (out_tx, out_rx) = mpsc::channel();
    if let Some(sout) = child.stdout.take() {
        thread::spawn(move || {
            let _ = out_tx.send(read_capped_stream(sout, cap));
        });
    } else {
        let _ = out_tx.send((Vec::new(), false));
    }

    let (err_tx, err_rx) = mpsc::channel();
    if let Some(serr) = child.stderr.take() {
        thread::spawn(move || {
            let _ = err_tx.send(read_capped_stream(serr, cap));
        });
    } else {
        let _ = err_tx.send((Vec::new(), false));
    }

    let deadline = Instant::now() + spec.timeout;
    let mut poll_sleep = Duration::from_millis(1);
    let status = loop {
        match child.try_wait().map_err(ProcessError::Io)? {
            Some(status) => break status,
            None => {
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_rx.recv_timeout(PIPE_JOIN_GRACE);
                    let _ = err_rx.recv_timeout(PIPE_JOIN_GRACE);
                    return Err(ProcessError::TimedOut(spec.timeout));
                }
                let remain = deadline.saturating_duration_since(now);
                thread::sleep(poll_sleep.min(remain));
                poll_sleep = (poll_sleep * 2).min(Duration::from_millis(5));
            }
        }
    };

    let out_wait = deadline
        .saturating_duration_since(Instant::now())
        .max(PIPE_JOIN_GRACE);
    let (stdout, stdout_truncated) = out_rx.recv_timeout(out_wait).unwrap_or((Vec::new(), false));
    let err_wait = deadline
        .saturating_duration_since(Instant::now())
        .max(PIPE_JOIN_GRACE);
    let (stderr, stderr_truncated) = err_rx.recv_timeout(err_wait).unwrap_or((Vec::new(), false));
    Ok(ProcessOutput {
        exit_code: status.code(),
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
    })
}
