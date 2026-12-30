//! 읽기 전용 git 2종(`rev-parse --show-toplevel`, `status --porcelain -z -uall`) 및
//! 결정 D10 `.py` 구문 검사(`PATH` Python `-I -X utf8 -B`, `PYTHON*` 환경 제거).

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::fs_ops::is_reparse_or_symlink;
use crate::process::{
    resolve_in_path, resolve_in_path_with_cwd, run_process, ProcessError, ProcessOutput,
    ProcessSpec,
};

pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(3);
pub const DEFAULT_PYTHON_SYNTAX_TIMEOUT: Duration = Duration::from_secs(5);

const PYTHON_SYNTAX_CHECK_SCRIPT: &str = r#"import json, sys
out = []
for rel, full in json.load(sys.stdin):
    try:
        with open(full, "rb") as f:
            src = f.read()
        compile(src, full, "exec", dont_inherit=True)
    except (SyntaxError, ValueError) as exc:
        lineno = getattr(exc, "lineno", None)
        out.append(f"{rel}:{lineno}" if lineno else rel)
    except OSError:
        pass
sys.stdout.write(json.dumps(out, ensure_ascii=False))
"#;

/// 결정 D10에 따라 `PATH`에서만 Python 인터프리터 절대 경로를 찾는다 (작업 폴더 `cwd` 및 Windows Store 0B 스텁 제외).
pub fn resolve_python_in_path_with_cwd(
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["python", "python3"];
    #[cfg(not(windows))]
    let names = ["python3", "python"];

    for name in names {
        if let Some(found) = resolve_in_path_with_cwd(name, path_var, pathext_var, cwd) {
            return Some(found);
        }
    }
    None
}

pub fn resolve_python_in_path_with(
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
) -> Option<PathBuf> {
    let cwd = env::current_dir().ok();
    resolve_python_in_path_with_cwd(path_var, pathext_var, cwd.as_deref())
}

pub fn resolve_python_in_path() -> Option<PathBuf> {
    let path_var = env::var_os("PATH");
    let pathext_var = env::var_os("PATHEXT");
    resolve_python_in_path_with(path_var.as_deref(), pathext_var.as_deref())
}

/// 훅 경로(`verify_gate`, `project_rules`)에서 허용된 읽기 전용 git 명령 2종.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitReadOnlyCommand {
    /// `git rev-parse --show-toplevel`
    RevParseShowToplevel,
    /// `git status --porcelain -z -uall`
    StatusPorcelainZ,
}

impl GitReadOnlyCommand {
    const fn args(self) -> &'static [&'static str] {
        match self {
            Self::RevParseShowToplevel => &["rev-parse", "--show-toplevel"],
            Self::StatusPorcelainZ => &["status", "--porcelain", "-z", "-uall"],
        }
    }
}

/// 허용된 읽기 전용 git 명령 2종만 `GIT_*` 환경을 정리하고 절대 경로로 실행한다.
pub fn run_git_readonly(
    cwd: &Path,
    command: GitReadOnlyCommand,
    timeout: Duration,
) -> Result<ProcessOutput, ProcessError> {
    let git_exe = resolve_in_path("git").ok_or_else(|| ProcessError::NotFound("git".into()))?;
    let mut spec = ProcessSpec::new(git_exe);
    spec.args = command.args().iter().map(OsString::from).collect();
    spec.cwd = Some(cwd.to_path_buf());
    spec.timeout = timeout;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
    run_process(&spec)
}

/// `cwd`가 git 저장소 안이면 최상위 폴더 경로를 돌려준다. 비-git · 미설치 · 타임아웃이면 `None`.
pub fn git_show_toplevel(cwd: &Path, timeout: Duration) -> Option<PathBuf> {
    if !cwd.is_dir() {
        return None;
    }
    let out = run_git_readonly(cwd, GitReadOnlyCommand::RevParseShowToplevel, timeout).ok()?;
    if !out.success() {
        return None;
    }
    let text = out.stdout_utf8_lossy();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_dir().then_some(path)
}

/// `git status --porcelain -z -uall` stdout을 돌려준다. 실패 시 `None`.
pub fn git_status_porcelain_z(cwd: &Path, timeout: Duration) -> Option<String> {
    if !cwd.is_dir() {
        return None;
    }
    let out = run_git_readonly(cwd, GitReadOnlyCommand::StatusPorcelainZ, timeout).ok()?;
    out.success().then(|| out.stdout_utf8_lossy())
}

/// `git status --porcelain -z` 출력에서 삭제되지 않은 현재 작업 트리 상대 경로를 추출한다 (`verify_gate.py:_parse_porcelain_z`).
pub fn parse_git_porcelain_z(output: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let tokens: Vec<&str> = output.split('\0').collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let entry = tokens[i];
        i += 1;
        if entry.len() < 4 {
            continue;
        }
        let status = &entry[..2];
        let path = &entry[3..];
        if status.contains('R') || status.contains('C') {
            i += 1;
        }
        if matches!(status, "D " | " D" | "DD") {
            continue;
        }
        if !path.is_empty() {
            paths.push(path.to_string());
        }
    }
    paths
}

fn encode_json_str_pair_array(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut out = String::from("[");
    for (idx, (rel, full)) in pairs.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('[');
        push_escaped_json_str(&mut out, rel);
        out.push(',');
        push_escaped_json_str(&mut out, full);
        out.push(']');
    }
    out.push(']');
    out.into_bytes()
}

fn push_escaped_json_str(buf: &mut String, s: &str) {
    buf.push('"');
    for ch in s.chars() {
        match ch {
            '"' => buf.push_str("\\\""),
            '\\' => buf.push_str("\\\\"),
            '\n' => buf.push_str("\\n"),
            '\r' => buf.push_str("\\r"),
            '\t' => buf.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(buf, "\\u{:04x}", c as u32);
            }
            c => buf.push(c),
        }
    }
    buf.push('"');
}

fn parse_simple_json_string_array(raw: &str) -> Option<Vec<String>> {
    let s = raw.trim();
    let inner = s.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'"') {
            return None;
        }
        i += 1;
        let mut item = String::new();
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                i += 1;
                break;
            }
            if b == b'\\' {
                i += 1;
                let esc = *bytes.get(i)?;
                match esc {
                    b'"' => item.push('"'),
                    b'\\' => item.push('\\'),
                    b'/' => item.push('/'),
                    b'n' => item.push('\n'),
                    b'r' => item.push('\r'),
                    b't' => item.push('\t'),
                    b'u' => {
                        let hex = inner.get(i + 1..i + 5)?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        item.push(char::from_u32(code)?);
                        i += 4;
                    }
                    _ => return None,
                }
                i += 1;
            } else {
                let ch = inner[i..].chars().next()?;
                item.push(ch);
                i += ch.len_utf8();
            }
        }
        out.push(item);
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() {
            if bytes[i] != b',' {
                return None;
            }
            i += 1;
        }
    }
    Some(out)
}

/// 결정 D10 `.py` 구문 검사: `PATH`의 Python 1회 호출(`-I -X utf8 -B`, `PYTHON*` 환경 제거)로
/// 심볼릭 링크가 아닌 `.py` 파일들의 `<상대경로:줄>` 구문 오류 목록을 돌려준다.
/// Python이 미설치(`None`)면 `Ok(None)`을 돌려준다.
pub fn check_python_syntax(
    files: &[(String, PathBuf)],
    timeout: Duration,
) -> Result<Option<Vec<String>>, ProcessError> {
    let Some(py_exe) = resolve_python_in_path() else {
        return Ok(None);
    };
    check_python_syntax_with_exe(&py_exe, files, timeout).map(Some)
}

pub fn check_python_syntax_with_exe(
    py_exe: &Path,
    files: &[(String, PathBuf)],
    timeout: Duration,
) -> Result<Vec<String>, ProcessError> {
    let mut pairs_owned: Vec<(String, String)> = Vec::new();
    for (rel, full) in files {
        if is_reparse_or_symlink(full) || !full.is_file() {
            continue;
        }
        if let Some(full_str) = full.to_str() {
            pairs_owned.push((rel.clone(), full_str.to_string()));
        }
    }
    if pairs_owned.is_empty() {
        return Ok(Vec::new());
    }
    let pairs_ref: Vec<(&str, &str)> = pairs_owned
        .iter()
        .map(|(r, f)| (r.as_str(), f.as_str()))
        .collect();

    let mut spec = ProcessSpec::new(py_exe.to_path_buf());
    spec.args = vec![
        OsString::from("-I"),
        OsString::from("-X"),
        OsString::from("utf8"),
        OsString::from("-B"),
        OsString::from("-c"),
        OsString::from(PYTHON_SYNTAX_CHECK_SCRIPT),
    ];
    spec.stdin_bytes = Some(encode_json_str_pair_array(&pairs_ref));
    spec.timeout = timeout;
    spec.remove_env_prefixes = vec!["PYTHON".to_string()];

    let out = run_process(&spec)?;
    if !out.success() {
        return Ok(Vec::new());
    }
    let text = out.stdout_utf8_lossy();
    Ok(parse_simple_json_string_array(&text).unwrap_or_default())
}
