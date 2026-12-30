//! 선택 핸들러 4 (`project_rules`): Claude `SessionStart`에서 승인된 프로젝트 격리 규칙 주입.

use std::path::{Path, PathBuf};

use clew_agents::{render_project_rules, HookInput, ProjectRulesError};
use serde_json::Value;

/// 해석된 `HookInput`의 `cwd`(없으면 `fallback_cwd`)에서 승인 해시·상한·가드를 통과한
/// 프로젝트 규칙 마크다운 `additionalContext` 본문을 돌려준다.
pub fn build_context(
    input: &HookInput,
    fallback_cwd: Option<&Path>,
) -> Result<Option<String>, ProjectRulesError> {
    if !input.is_object {
        return Ok(None);
    }
    let target_cwd: PathBuf = match input.raw_json.get("cwd") {
        None | Some(Value::Null) => match fallback_cwd {
            Some(p) => p.to_path_buf(),
            None => return Ok(None),
        },
        Some(Value::String(s)) if s.is_empty() => match fallback_cwd {
            Some(p) => p.to_path_buf(),
            None => return Ok(None),
        },
        Some(Value::String(s)) => PathBuf::from(s),
        Some(_) => return Ok(None),
    };

    let rendered = render_project_rules(&target_cwd)?;
    if rendered.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "# 프로젝트 규칙 (clew project)\n\n{}\n",
        rendered.trim()
    )))
}
