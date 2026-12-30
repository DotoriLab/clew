//! 선택 핸들러 3 (`verify_gate`): Claude `Stop` 훅에서 읽기 전용 git 2종과 결정 D10
//! `PATH` Python 1회 호출(`-I -X utf8 -B`)로 수정·추가된 `.py` 구문을 사전 점검한다.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clew_agents::{HookInput, StopDecision};
use clew_kernel::atomic::is_link;
use clew_platform::{
    check_python_syntax, parse_git_porcelain_z, run_git_readonly, GitReadOnlyCommand, ProcessError,
    DEFAULT_GIT_TIMEOUT, DEFAULT_PYTHON_SYNTAX_TIMEOUT,
};

pub const MAX_FILES: usize = 20;

pub const fn process_error_python_name(err: &ProcessError) -> &'static str {
    match err {
        ProcessError::TimedOut(_) => "TimeoutError",
        ProcessError::NotFound(_) | ProcessError::NonAbsoluteProgram(_) | ProcessError::Io(_) => {
            "SubprocessError"
        }
    }
}

/// 디스패처가 할당한 마감 시각(`deadline`) 안에서 하위 프로세스 1회의 타임아웃을 캡핑한다.
/// 남은 예산이 0이면 하위 프로세스를 띄우지 않고 즉시 `ProcessError::TimedOut`을 돌려준다.
pub fn cap_step_timeout(
    now: Instant,
    deadline: Instant,
    step_max: Duration,
) -> Result<Duration, ProcessError> {
    let remaining = deadline.saturating_duration_since(now);
    if remaining.is_zero() {
        Err(ProcessError::TimedOut(Duration::ZERO))
    } else {
        Ok(step_max.min(remaining))
    }
}

fn run_git_step(
    cwd: &Path,
    cmd: GitReadOnlyCommand,
    deadline: Instant,
) -> Result<Option<String>, ProcessError> {
    let step_timeout = cap_step_timeout(Instant::now(), deadline, DEFAULT_GIT_TIMEOUT)?;
    match run_git_readonly(cwd, cmd, step_timeout) {
        Ok(out) if out.success() => Ok(Some(out.stdout_utf8_lossy())),
        Ok(_) => Ok(None),
        Err(ProcessError::TimedOut(d)) => Err(ProcessError::TimedOut(d)),
        Err(_) => Ok(None),
    }
}

pub fn find_changed_py_files_until(
    cwd: &Path,
    deadline: Instant,
) -> Result<Vec<(String, PathBuf)>, ProcessError> {
    if !cwd.is_dir() {
        return Ok(Vec::new());
    }
    let Some(top_raw) = run_git_step(cwd, GitReadOnlyCommand::RevParseShowToplevel, deadline)?
    else {
        return Ok(Vec::new());
    };
    let trimmed = top_raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let repo_root = PathBuf::from(trimmed);
    if !repo_root.is_dir() {
        return Ok(Vec::new());
    }

    let Some(porcelain) = run_git_step(cwd, GitReadOnlyCommand::StatusPorcelainZ, deadline)? else {
        return Ok(Vec::new());
    };

    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for rel in parse_git_porcelain_z(&porcelain) {
        if !rel.ends_with(".py") || seen.contains(&rel) {
            continue;
        }
        let full = repo_root.join(&rel);
        if is_link(&full) || !full.is_file() {
            continue;
        }
        seen.insert(rel.clone());
        result.push((rel, full));
    }
    Ok(result)
}

pub fn decide_with_budget(
    input: &HookInput,
    fallback_cwd: Option<&Path>,
    budget: Duration,
) -> Result<StopDecision, ProcessError> {
    if !input.is_object || input.stop_hook_active {
        return Ok(StopDecision::Allow);
    }
    let work_dir: PathBuf = match input.cwd.as_deref() {
        Some(c) if !c.is_empty() => PathBuf::from(c),
        _ => match fallback_cwd {
            Some(p) => p.to_path_buf(),
            None => return Ok(StopDecision::Allow),
        },
    };

    let deadline = Instant::now() + budget;
    let mut changed = find_changed_py_files_until(&work_dir, deadline)?;
    let mut warning = None;
    if changed.len() > MAX_FILES {
        warning = Some(format!(
            "clew verify-gate: 변경 .py 파일 {}개 중 앞 {MAX_FILES}개만 구문 검사했다",
            changed.len()
        ));
        changed.truncate(MAX_FILES);
    }

    let errors = if changed.is_empty() {
        Vec::new()
    } else {
        let py_timeout = cap_step_timeout(Instant::now(), deadline, DEFAULT_PYTHON_SYNTAX_TIMEOUT)?;
        // 결정 D10: PATH에 Python이 미설치(None)면 건너뛴다.
        check_python_syntax(&changed, py_timeout)?.unwrap_or_default()
    };

    if !errors.is_empty() {
        let joined = errors.join(", ");
        Ok(StopDecision::Block {
            reason: format!(
                "수정한 Python 파일에 구문 오류가 있다: {joined}. 수정하고 다시 확인한다."
            ),
            system_message: warning,
        })
    } else if let Some(msg) = warning {
        Ok(StopDecision::SystemMessage(msg))
    } else {
        Ok(StopDecision::Allow)
    }
}

#[cfg(test)]
mod tests {
    use clew_agents::parse_hook_value;
    use clew_contracts::AgentId;

    use super::*;

    #[test]
    fn cap_step_timeout_clamps_to_remaining_budget_and_errors_when_expired() {
        let now = Instant::now();
        let tight_deadline = now + Duration::from_millis(350);
        let capped_git = cap_step_timeout(now, tight_deadline, DEFAULT_GIT_TIMEOUT).unwrap();
        assert_eq!(capped_git, Duration::from_millis(350));

        let ample_deadline = now + Duration::from_secs(8);
        let uncapped_git = cap_step_timeout(now, ample_deadline, DEFAULT_GIT_TIMEOUT).unwrap();
        assert_eq!(uncapped_git, DEFAULT_GIT_TIMEOUT);

        let expired = cap_step_timeout(now, now, DEFAULT_PYTHON_SYNTAX_TIMEOUT);
        assert!(matches!(expired, Err(ProcessError::TimedOut(_))));
    }

    #[test]
    fn decide_with_budget_aborts_immediately_when_budget_is_zero() {
        let dir = std::env::temp_dir().join(format!("clew-vg-budget-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let inp = parse_hook_value(
            AgentId::Claude,
            serde_json::json!({ "cwd": dir.to_string_lossy() }),
        );
        let res = decide_with_budget(&inp, Some(&dir), Duration::ZERO);
        assert!(matches!(res, Err(ProcessError::TimedOut(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
