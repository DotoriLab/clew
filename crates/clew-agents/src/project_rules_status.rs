//! 프로젝트별 격리 규칙 읽기(`read_rule`) · 승인 상태 목록(`list_rule_statuses`) · 미승인 사유 요약(`unapproved_rules_summary`)
//! (`clew/core/project_rules.py` · `clew/commands/project.py` 조회 부분 대응, V6-06).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_contracts::sha256_hex;
use clew_kernel::atomic::is_link;
use clew_kernel::paths::local_dir;
use clew_kernel::rule_file::is_valid_rule_slug;

use crate::project_rules::{
    approved_rules_at, guard_findings, list_rules_at, read_manifest, ProjectRulesError,
    MAX_RULE_BYTES, MAX_TOTAL_BYTES,
};
use crate::project_rules_write::rule_path_at;

/// 지정한 프로젝트 규칙 본문을 읽어 돌려준다 (`project_rules.py:read_rule`).
pub fn read_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
) -> Result<String, ProjectRulesError> {
    let target = rule_path_at(local_root, cwd, name)?;
    if !target.is_file() {
        return Err(ProjectRulesError::RuleNotFound(name.to_string()));
    }
    fs::read_to_string(&target).map_err(ProjectRulesError::Io)
}

pub fn read_rule(cwd: &Path, name: &str) -> Result<String, ProjectRulesError> {
    read_rule_at(&local_dir(), cwd, name)
}

/// 현재 프로젝트의 규칙 `(이름, 승인여부)` 목록을 정렬해 돌려준다 (`project.py:_cmd_list`).
pub fn list_rule_statuses_at(
    local_root: &Path,
    cwd: &Path,
) -> Result<Vec<(String, bool)>, ProjectRulesError> {
    let names = list_rules_at(local_root, cwd)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let approved: BTreeSet<String> = approved_rules_at(local_root, cwd)?
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    Ok(names
        .into_iter()
        .map(|n| {
            let ok = approved.contains(&n);
            (n, ok)
        })
        .collect())
}

pub fn list_rule_statuses(cwd: &Path) -> Result<Vec<(String, bool)>, ProjectRulesError> {
    list_rule_statuses_at(&local_dir(), cwd)
}

/// `clew project list`와 동일한 출력 문자열을 만든다.
pub fn format_list_output(statuses: &[(String, bool)]) -> String {
    if statuses.is_empty() {
        return "등록된 프로젝트 규칙이 없다.\n".to_string();
    }
    let mut out = String::new();
    for (name, is_approved) in statuses {
        if *is_approved {
            out.push_str(name);
            out.push('\n');
        } else {
            out.push_str(&format!("{name} (미승인 · 주입 안 함)\n"));
        }
    }
    out
}

/// 전체 프로젝트에서 주입되지 않는 규칙 `(프로젝트ID, 이름, 사유["해시"|"크기"|"가드"])` 목록 (`project_rules.py:unapproved_rules_summary`).
pub fn unapproved_rules_summary_at(local_root: &Path) -> Vec<(String, String, &'static str)> {
    let projects_root = local_root.join("projects");
    if is_link(local_root) || is_link(&projects_root) || !projects_root.is_dir() {
        return Vec::new();
    }
    let Ok(proj_rd) = fs::read_dir(&projects_root) else {
        return Vec::new();
    };
    let mut proj_dirs: Vec<PathBuf> = proj_rd.filter_map(Result::ok).map(|e| e.path()).collect();
    proj_dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut found = Vec::new();
    for proj_dir in proj_dirs {
        if is_link(&proj_dir) || !proj_dir.is_dir() {
            continue;
        }
        let Some(proj_id) = proj_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let rules_dir = proj_dir.join("rules");
        if is_link(&rules_dir) || !rules_dir.is_dir() {
            continue;
        }
        let manifest = read_manifest(&rules_dir);
        let Ok(rule_rd) = fs::read_dir(&rules_dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rule_rd.filter_map(Result::ok).map(|e| e.path()).collect();
        entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

        let mut total = 0usize;
        for entry in entries {
            if entry.extension().and_then(|e| e.to_str()) != Some("md")
                || is_link(&entry)
                || !entry.is_file()
            {
                continue;
            }
            let Some(name) = entry.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_valid_rule_slug(name) {
                continue;
            }
            let Some(expected) = manifest.get(name) else {
                found.push((proj_id.to_string(), name.to_string(), "해시"));
                continue;
            };
            let Ok(file) = File::open(&entry) else {
                found.push((proj_id.to_string(), name.to_string(), "크기"));
                continue;
            };
            let mut data = Vec::new();
            if file
                .take((MAX_RULE_BYTES + 1) as u64)
                .read_to_end(&mut data)
                .is_err()
                || data.len() > MAX_RULE_BYTES
                || total.saturating_add(data.len()) > MAX_TOTAL_BYTES
            {
                found.push((proj_id.to_string(), name.to_string(), "크기"));
                continue;
            }
            if &sha256_hex(&data) != expected {
                found.push((proj_id.to_string(), name.to_string(), "해시"));
                continue;
            }
            let Ok(text) = std::str::from_utf8(&data) else {
                found.push((proj_id.to_string(), name.to_string(), "가드"));
                continue;
            };
            if !guard_findings(text).is_empty() {
                found.push((proj_id.to_string(), name.to_string(), "가드"));
                continue;
            }
            total += data.len();
        }
    }
    found
}

pub fn unapproved_rules_summary() -> Vec<(String, String, &'static str)> {
    unapproved_rules_summary_at(&local_dir())
}
