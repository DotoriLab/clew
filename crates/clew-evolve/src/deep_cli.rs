//! `evolve --deep` / `--review` 외부 경량 CLI 절대 경로 탐색(V0-13 · SEC-12) · 플랫폼 격리 실행기 · JSON 응답 추출기.

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_platform::{resolve_in_path_with_cwd, run_process, ProcessError, ProcessSpec};
use serde_json::{Map, Value};

pub const DEEP_CLI_TIMEOUT_SECS: u64 = 60;
const DEEP_CLI_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepCliSpec {
    pub backend: &'static str,
    pub program: PathBuf,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepCliError {
    NoLocalCli,
    ExecFailed { backend: String, detail: String },
}

pub trait DeepCliRunner {
    fn run_prompt(&mut self, prompt: &str) -> Result<(String, String), DeepCliError>;
}

pub struct FnDeepCliRunner<F>(pub F);

impl<F> DeepCliRunner for FnDeepCliRunner<F>
where
    F: FnMut(&str) -> Result<(String, String), DeepCliError>,
{
    fn run_prompt(&mut self, prompt: &str) -> Result<(String, String), DeepCliError> {
        (self.0)(prompt)
    }
}

/// V0-13 / SEC-12 절대 경로 전용 로컬 경량 CLI 탐색(`clew_platform::resolve_in_path_with_cwd` 위임).
pub fn find_deep_cli_in_path(
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
    cwd: Option<&Path>,
) -> Option<DeepCliSpec> {
    if let Some(claude) = resolve_in_path_with_cwd("claude", path_var, pathext_var, cwd) {
        return Some(DeepCliSpec {
            backend: "claude-haiku",
            program: claude,
            args: vec![
                "-p".into(),
                "--model".into(),
                "haiku".into(),
                "--tools".into(),
                String::new(),
                "--setting-sources".into(),
                String::new(),
                "--no-session-persistence".into(),
                "--output-format".into(),
                "text".into(),
            ],
        });
    }
    if let Some(codex) = resolve_in_path_with_cwd("codex", path_var, pathext_var, cwd) {
        return Some(DeepCliSpec {
            backend: "codex-ro",
            program: codex,
            args: vec![
                "exec".into(),
                "--sandbox".into(),
                "read-only".into(),
                "-".into(),
            ],
        });
    }
    None
}

/// `clew_platform::run_process`를 통해 절대 경로 검증 · 환경 변수 정리 · 타임아웃 · 파이프 수집을 수행한다 (`PLAN_v2` 4.1 규칙 6).
pub fn run_deep_cli_spec(
    spec: &DeepCliSpec,
    prompt: &str,
    timeout: Duration,
) -> Result<(String, String), DeepCliError> {
    let backend = spec.backend.to_string();
    let mut proc_spec = ProcessSpec::new(spec.program.clone());
    proc_spec.args = spec.args.iter().map(OsString::from).collect();
    proc_spec.stdin_bytes = Some(prompt.as_bytes().to_vec());
    proc_spec.timeout = timeout;
    proc_spec.max_output_bytes = DEEP_CLI_MAX_OUTPUT_BYTES;
    proc_spec.remove_env_keys = vec![
        "CLEW_TEST_AUTO_APPROVE".to_string(),
        "LD_PRELOAD".to_string(),
        "DYLD_INSERT_LIBRARIES".to_string(),
        "PYTHONINSPECT".to_string(),
        "PYTHONSTARTUP".to_string(),
    ];

    let out = run_process(&proc_spec).map_err(|err| {
        let detail = match err {
            ProcessError::TimedOut(dur) => format!("timed out after {} seconds", dur.as_secs()),
            other => other.to_string(),
        };
        DeepCliError::ExecFailed {
            backend: backend.clone(),
            detail,
        }
    })?;

    let stdout = out.stdout_utf8_lossy();
    let stderr = out.stderr_utf8_lossy();
    if !out.success() {
        let combined = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let first_line = combined.lines().next().unwrap_or("");
        let detail = if first_line.is_empty() {
            format!("exit {}", out.exit_code.unwrap_or(1))
        } else {
            first_line.chars().take(120).collect()
        };
        return Err(DeepCliError::ExecFailed { backend, detail });
    }
    Ok((backend, stdout))
}

pub struct SystemDeepCliRunner;

impl DeepCliRunner for SystemDeepCliRunner {
    fn run_prompt(&mut self, prompt: &str) -> Result<(String, String), DeepCliError> {
        let path_var = env::var_os("PATH");
        let pathext_var = env::var_os("PATHEXT");
        let cwd = env::current_dir().ok();
        let Some(spec) =
            find_deep_cli_in_path(path_var.as_deref(), pathext_var.as_deref(), cwd.as_deref())
        else {
            return Err(DeepCliError::NoLocalCli);
        };
        run_deep_cli_spec(&spec, prompt, Duration::from_secs(DEEP_CLI_TIMEOUT_SECS))
    }
}

/// LLM 출력 텍스트에서 코드 펜스 또는 최외곽 `{...}` JSON 객체를 추출한다 (`evolve_deep.py:_extract_json`).
pub fn extract_llm_json_object(raw: &str) -> Result<Map<String, Value>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("빈 응답".to_string());
    }
    let mut candidate: Option<&str> = None;
    if let Some(fence_start) = trimmed.find("```") {
        let after_ticks = &trimmed[fence_start + 3..];
        let after_tag = after_ticks
            .strip_prefix("json")
            .unwrap_or(after_ticks)
            .trim_start();
        if let Some(fence_end) = after_tag.find("```") {
            let inside = after_tag[..fence_end].trim();
            if let (Some(s), Some(e)) = (inside.find('{'), inside.rfind('}')) {
                if e > s {
                    candidate = Some(&inside[s..=e]);
                }
            }
        }
    }
    let slice = match candidate {
        Some(c) => c,
        None => match (trimmed.find('{'), trimmed.rfind('}')) {
            (Some(s), Some(e)) if e > s => &trimmed[s..=e],
            _ => trimmed,
        },
    };
    match serde_json::from_str::<Value>(slice) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("최상위 JSON 객체가 아니다".to_string()),
        Err(e) => Err(e.to_string()),
    }
}
