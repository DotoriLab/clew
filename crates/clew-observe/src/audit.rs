//! V4-13 `doctor` · `weekly` 보안·운영 감사 항목 (`PLAN_v2.md` 4.9절, SEC-06 · SEC-23).
//! 평문 MCP 인증 헤더·백업·미승인 커밋 상세 스캐너는 `audit_scanners.rs`에 분리한다.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_event_commands, bin_dir_at, clew_bin_file_at, clew_sh_bin_file_at, exe_name,
    hook_bin_file_at, hook_settings_file_at, is_clew_hook_command,
};
use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::sha256_file;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::runtime::RUNTIME_MAX_BYTES;
use serde_json::{Map, Value};

#[path = "audit_scanners.rs"]
mod audit_scanners;
use audit_scanners::{
    scan_leftover_backups_at, scan_plaintext_mcp_headers_at, scan_unapproved_profile_commits_at,
};

#[path = "slot_audit.rs"]
mod slot_audit;
use slot_audit::check_slot_bin_integrity_at;

pub const FIX_PLAINTEXT_MCP_AUTH: &str =
    "인증 헤더 값을 ${ENV_VAR} 같은 환경 변수 참조로 바꾸고 노출된 키를 재발급한다";
pub const FIX_LEFTOVER_BACKUPS: &str = "내용을 확인한 뒤 불필요한 *.bak* 백업 파일을 정리한다";
pub const FIX_UNAPPROVED_COMMITS: &str =
    "profile 저장소의 직접 커밋을 확인하고 clew rollback 또는 재승인한다";
pub const FIX_DEV_INSTALL_MODE: &str =
    "정식 로컬 사본으로 전환하려면 cargo xtask install을 실행한다";
pub const FIX_PY_CHECK_DISABLED: &str = "Python 3.11 이상을 설치하고 PATH에 등록한다";
pub const FIX_SHADOWING_CLEW: &str =
    "이름이 겹치는 실행 파일을 치우거나 PATH에서 ~/.clew/bin을 앞으로 옮긴다";
pub const FIX_HOOK_ERRORS: &str =
    "기록의 handler와 error를 보고 원인을 고친 뒤 hook_errors.*.jsonl* 파일만 지운다";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditInputs {
    pub py_check_disabled: bool,
    pub shadowed_clew: Option<PathBuf>,
    pub repair_cmd: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditFinding {
    pub code: &'static str,
    pub reason: String,
    pub fix: String,
    /// 기존 `doctor` 코어(`hook_errors`, `bin_problems`)가 이미 출력하는 항목이면 `true`.
    pub already_in_doctor_core: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditReport {
    pub python_delegated_commands: usize,
    pub hook_error_count: usize,
    pub findings: Vec<AuditFinding>,
}

impl AuditReport {
    /// `doctor`에 새로 추가할 감사 경고 `(reason, fix)` 목록(기존 `doctor` 코어 중복 제외).
    pub fn doctor_extra_warnings(&self) -> Vec<(String, String)> {
        self.findings
            .iter()
            .filter(|f| !f.already_in_doctor_core)
            .map(|f| (f.reason.clone(), f.fix.clone()))
            .collect()
    }

    /// `weekly` 주간 감사 요약에 포함할 전체 감사 경고 문구 목록.
    pub fn weekly_reasons(&self) -> Vec<String> {
        self.findings.iter().map(|f| f.reason.clone()).collect()
    }
}

pub const fn count_python_delegated_commands() -> usize {
    0
}

fn count_hook_errors_at(local_root: &Path) -> usize {
    if is_link(local_root) || !local_root.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(local_root) else {
        return 0;
    };
    let mut count = 0usize;
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if is_link(&p) || !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if fname.starts_with("hook_errors.") && fname.contains(".jsonl") {
            if let Ok(bytes) = fs::read(&p) {
                count += bytes
                    .split(|&b| b == b'\n')
                    .filter(|line| line.iter().any(|b| !b.is_ascii_whitespace()))
                    .count();
            }
        }
    }
    count
}

fn read_runtime_json_at(home: &Path) -> Option<Map<String, Value>> {
    let path = home.join(".clew").join("runtime.json");
    if is_link(&path) {
        return None;
    }
    let file = File::open(&path).ok()?;
    let mut raw = Vec::new();
    file.take((RUNTIME_MAX_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > RUNTIME_MAX_BYTES {
        return None;
    }
    let text = strip_bom(std::str::from_utf8(&raw).ok()?);
    match serde_json::from_str::<Value>(text).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn is_sha256_lower(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn uses_native_hook_at(home: &Path) -> bool {
    let agents = read_profile_repo_at(home)
        .map(|p| p.agents)
        .unwrap_or_else(|_| AgentId::ALL.to_vec());
    let events = [
        "UserPromptSubmit",
        "PreToolUse",
        "Stop",
        "PreInvocation",
        "SessionStart",
    ];
    for agent in agents {
        for (_, cmd) in agent_event_commands(&hook_settings_file_at(home, agent), agent, &events) {
            if is_clew_hook_command(&cmd)
                && !cmd.contains("clew-hook.py")
                && !cmd.contains("-m clew.hook")
            {
                return true;
            }
        }
    }
    false
}

fn is_posix_clew_shim(path: &Path) -> bool {
    if cfg!(windows) || is_link(path) || !path.is_file() {
        return false;
    }
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() > 8192 {
        return false;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let second = lines.next().unwrap_or_default();
    matches!(
        first,
        "#!/bin/sh" | "#!/usr/bin/env sh" | "#!/usr/bin/env python3"
    ) && second == "# clew-shim"
}

fn check_bin_integrity_at(
    home: &Path,
    rt_opt: Option<&Map<String, Value>>,
    fix: &str,
) -> Vec<String> {
    let Some(data) = rt_opt else {
        return Vec::new();
    };
    if data.get("install_mode").and_then(Value::as_str) == Some("slot") {
        return check_slot_bin_integrity_at(home, fix);
    }
    let bin_folder = bin_dir_at(home);
    if is_link(&bin_folder) {
        return vec![format!(
            "~/.clew/bin 폴더가 링크 · 정션이다: {}",
            bin_folder.display()
        )];
    }
    let empty = Map::new();
    let hashes = match data.get("bin_hashes") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(m)) => m,
        Some(_) => return vec!["runtime.json의 bin_hashes 형식이 틀렸다".to_string()],
    };

    let mut issues = Vec::new();
    let hook_bin = hook_bin_file_at(home);
    if !hashes.contains_key("clew-hook") {
        if fs::symlink_metadata(&hook_bin).is_ok() {
            issues.push("runtime.json에 clew-hook 해시가 없다".to_string());
        } else if uses_native_hook_at(home) {
            issues.push(format!("설치된 실행 파일이 없다: {}", hook_bin.display()));
        }
    }
    let sh_bin = clew_sh_bin_file_at(home);
    if !hashes.contains_key("clew-sh") && fs::symlink_metadata(&sh_bin).is_ok() {
        issues.push("runtime.json에 clew-sh 해시가 없다".to_string());
    }
    let clew_bin = clew_bin_file_at(home);
    if !hashes.contains_key("clew")
        && fs::symlink_metadata(&clew_bin).is_ok()
        && !is_posix_clew_shim(&clew_bin)
    {
        issues.push("runtime.json에 clew 해시가 없다".to_string());
    }

    for (name, val) in hashes {
        let Some(expected) = val.as_str().filter(|s| is_sha256_lower(s)) else {
            issues.push(format!("runtime.json의 {name} 해시 형식이 틀렸다"));
            continue;
        };
        let target = match name.as_str() {
            "clew-hook" => hook_bin_file_at(home),
            "clew-sh" => clew_sh_bin_file_at(home),
            "clew" => clew_bin_file_at(home),
            other if other.contains('.') => bin_dir_at(home).join(other),
            other => bin_dir_at(home).join(exe_name(other)),
        };
        if is_link(&target) {
            issues.push(format!("설치된 실행 파일이 링크다: {}", target.display()));
        } else if !target.is_file() {
            issues.push(format!("설치된 실행 파일이 없다: {}", target.display()));
        } else if let Ok(actual) = sha256_file(&target) {
            if actual != expected {
                issues.push(format!(
                    "실행 파일 해시가 runtime.json과 다르다 ({name}): {}",
                    target.display()
                ));
            }
        } else {
            issues.push(format!(
                "설치된 실행 파일을 읽지 못했다 ({name}): {} (수리: {fix})",
                target.display()
            ));
        }
    }
    issues
}

/// `PLAN_v2.md` 4.9절의 감사 항목을 일괄 점검한다 (V4-13).
pub fn audit_at(home: &Path, local_root: &Path, inputs: &AuditInputs) -> AuditReport {
    let python_delegated_commands = count_python_delegated_commands();
    let hook_error_count = count_hook_errors_at(local_root);
    let rt_map = read_runtime_json_at(home);
    let mut findings = Vec::new();

    if hook_error_count > 0 {
        findings.push(AuditFinding {
            code: "hook_errors",
            reason: format!(
                "훅 예외 기록 {hook_error_count}건이 있다: {}",
                local_root.display()
            ),
            fix: FIX_HOOK_ERRORS.to_string(),
            already_in_doctor_core: true,
        });
    }

    for bin_issue in check_bin_integrity_at(home, rt_map.as_ref(), &inputs.repair_cmd) {
        findings.push(AuditFinding {
            code: "bin_integrity",
            reason: bin_issue,
            fix: inputs.repair_cmd.clone(),
            already_in_doctor_core: true,
        });
    }

    let mcp_hits = scan_plaintext_mcp_headers_at(home);
    if !mcp_hits.is_empty() {
        let sample = mcp_hits
            .iter()
            .take(3)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        findings.push(AuditFinding {
            code: "plaintext_mcp_auth",
            reason: format!("평문 MCP 인증 헤더가 있다 ({}건): {sample}", mcp_hits.len()),
            fix: FIX_PLAINTEXT_MCP_AUTH.to_string(),
            already_in_doctor_core: false,
        });
    }

    let backups = scan_leftover_backups_at(home);
    if !backups.is_empty() {
        let sample = backups
            .iter()
            .take(3)
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        findings.push(AuditFinding {
            code: "leftover_backups",
            reason: format!(
                "에이전트 설정 폴더에 백업 파일이 남아 있다 ({}개): {sample}",
                backups.len()
            ),
            fix: FIX_LEFTOVER_BACKUPS.to_string(),
            already_in_doctor_core: false,
        });
    }

    if let Some(commit_msg) = scan_unapproved_profile_commits_at(home) {
        findings.push(AuditFinding {
            code: "unapproved_profile_commits",
            reason: commit_msg,
            fix: FIX_UNAPPROVED_COMMITS.to_string(),
            already_in_doctor_core: false,
        });
    }

    if rt_map
        .as_ref()
        .and_then(|m| m.get("install_mode"))
        .and_then(Value::as_str)
        == Some("dev")
    {
        findings.push(AuditFinding {
            code: "dev_install_mode",
            reason: "개발 직결 모드(install_mode=dev)로 설치되어 있다".to_string(),
            fix: FIX_DEV_INSTALL_MODE.to_string(),
            already_in_doctor_core: true,
        });
    }

    if inputs.py_check_disabled {
        findings.push(AuditFinding {
            code: "py_check_disabled",
            reason: format!(
                "PATH에 Python이 없다: .py 검사 꺼짐 (남은 Python 위임 명령 {python_delegated_commands}개)"
            ),
            fix: FIX_PY_CHECK_DISABLED.to_string(),
            already_in_doctor_core: false,
        });
    }

    if let Some(rogue) = &inputs.shadowed_clew {
        findings.push(AuditFinding {
            code: "shadowing_clew",
            reason: format!(
                "PATH에서 ~/.clew/bin보다 앞쪽에 다른 clew 실행 파일이 있다: {}",
                rogue.display()
            ),
            fix: FIX_SHADOWING_CLEW.to_string(),
            already_in_doctor_core: false,
        });
    }

    AuditReport {
        python_delegated_commands,
        hook_error_count,
        findings,
    }
}

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
