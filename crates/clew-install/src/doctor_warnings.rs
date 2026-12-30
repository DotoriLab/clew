//! `clew doctor` 경고 8종 및 통합 진단기 (`clew/core/doctor.py:_WARNING_CHECKS` · `diagnose` 대응, V4-09).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_agents::{guard_findings, MAX_RULE_BYTES, MAX_TOTAL_BYTES};
use clew_contracts::{sha256_hex, AgentId};
use clew_kernel::atomic::is_link;
use clew_kernel::clock::from_unix_timestamp;
use clew_kernel::rule_file::is_valid_rule_slug;
use clew_kernel::state::read_consent_and_pause_at;
use clew_rules::{
    count_rules_at, plan_sync_at, size_warnings, turn_costs_at, SyncPlanError, TurnCostError,
};
use serde_json::Value;

use crate::doctor::{profile_agents_at, profile_extras_split_at, DoctorEnv, DoctorExternalProbe};
use crate::doctor_checks::{check_problems_at, push_check_result};
use crate::doctor_runtime::{dev_install_mode_warnings_at, DEV_INSTALL_MODE_FIX};

const SIGNAL_DAYS: i64 = 60;
const HOOK_ERRORS_FIX: &str =
    "기록의 handler와 error를 보고 원인을 고친 뒤 hook_errors.*.jsonl* 파일만 지운다";
const PROJECT_MANIFEST_NAME: &str = ".approved.json";
const MAX_PROJECT_MANIFEST_BYTES: usize = 65_536;

fn python_str_lit(s: &str) -> String {
    let use_double = s.contains('\'') && !s.contains('"');
    let q = if use_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(q);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

fn python_value_repr(val: &Value) -> String {
    match val {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => python_str_lit(s),
        Value::Array(arr) => format!(
            "[{}]",
            arr.iter()
                .map(python_value_repr)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", python_str_lit(k), python_value_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

pub(crate) fn python_value_str(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => python_value_repr(other),
    }
}

fn check_unknown_extras(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let unknown = profile_extras_split_at(&env.home).1;
    if unknown.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![(
        format!(
            "profile.json의 extras에 모르는 이름이 있어 무시한다: {}",
            unknown.join(", ")
        ),
        "clew update".to_string(),
    )])
}

fn check_stale_regions(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    if profile_agents_at(&env.home).is_none() {
        return Ok(Vec::new());
    }
    let plans = match plan_sync_at(&env.home, env.checkout_root.as_deref()) {
        Ok(p) => p,
        Err(SyncPlanError::Region(_)) => return Ok(Vec::new()),
        Err(SyncPlanError::Git(g)) => return Err(g.to_string()),
        Err(SyncPlanError::Other(msg)) => return Err(msg),
    };
    if plans.is_empty() {
        return Ok(Vec::new());
    }
    let files: Vec<String> = plans
        .into_iter()
        .map(|(p, _)| p.display().to_string())
        .collect();
    Ok(vec![(
        format!("관리 구간이 최신이 아니다: {}", files.join(", ")),
        "clew sync".to_string(),
    )])
}

fn check_old_signals(
    env: &DoctorEnv,
    probe: &dyn DoctorExternalProbe,
) -> Result<Vec<(String, String)>, String> {
    let cutoff =
        from_unix_timestamp(env.now_utc.unix_secs - SIGNAL_DAYS * 86_400, 0).format_iso_utc();
    for agent in AgentId::ALL {
        let (_, first, _) = probe.signal_span(agent)?;
        if first.as_deref().is_some_and(|ts| ts < cutoff.as_str()) {
            return Ok(vec![(
                format!("{SIGNAL_DAYS}일 지난 신호가 있다"),
                "clew pending (큐 명령이 시작할 때 지운다)".to_string(),
            )]);
        }
    }
    Ok(Vec::new())
}

fn check_collection(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let (consent, paused) = read_consent_and_pause_at(&env.local_root.join("state.json"));
    let mut rows = Vec::new();
    if consent.is_none() {
        rows.push((
            "동의 기록이 없어 수집하지 않는다".to_string(),
            "clew privacy consent".to_string(),
        ));
    }
    if paused {
        rows.push((
            "수집이 멈춰 있다".to_string(),
            "clew privacy resume".to_string(),
        ));
    }
    Ok(rows)
}

fn check_size(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    if profile_agents_at(&env.home).is_none() {
        return Ok(Vec::new());
    }
    let costs = match turn_costs_at(&env.home) {
        Ok(c) => c,
        Err(TurnCostError::Other(msg))
            if msg.contains("관리 구간 마커") || msg.contains("UTF-8이 아니다") =>
        {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err.to_string()),
    };
    Ok(size_warnings(&costs)
        .into_iter()
        .map(|line| {
            let reason = line.strip_prefix("경고: ").unwrap_or(&line).to_string();
            (reason, "/evolve 또는 clew rollback".to_string())
        })
        .collect())
}

fn check_cleanup(
    env: &DoctorEnv,
    probe: &dyn DoctorExternalProbe,
) -> Result<Vec<(String, String)>, String> {
    if profile_agents_at(&env.home).is_none() {
        return Ok(Vec::new());
    }
    let found = probe.lifecycle_candidates()?;
    let mut lines: Vec<String> = found
        .unused
        .into_iter()
        .map(|r| format!("정리 후보: {r} 60일 미사용"))
        .collect();
    for (a, b, ratio) in found.duplicates {
        lines.push(format!("정리 후보: {a} · {b} 중복 ({ratio:.2})"));
    }
    if !found.judged {
        let count =
            count_rules_at(&env.home.join(".clew").join("profile")).map_err(|e| e.to_string())?;
        if count > 0 {
            lines.push(format!(
                "정리 판정 보류: 최근 60일 /evolve {}일 (3일 미만)",
                found.evolve_days
            ));
        }
    }
    Ok(lines
        .into_iter()
        .map(|l| (l, "/evolve".to_string()))
        .collect())
}

fn read_project_manifest(rules_dir: &Path) -> BTreeMap<String, String> {
    let path = rules_dir.join(PROJECT_MANIFEST_NAME);
    if is_link(&path) {
        return BTreeMap::new();
    }
    let Ok(file) = File::open(&path) else {
        return BTreeMap::new();
    };
    let mut buf = Vec::new();
    if file
        .take((MAX_PROJECT_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .is_err()
        || buf.len() > MAX_PROJECT_MANIFEST_BYTES
    {
        return BTreeMap::new();
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(text) else {
        return BTreeMap::new();
    };
    obj.into_iter()
        .filter_map(|(k, v)| Some((k, v.as_str()?.to_string())))
        .collect()
}

pub fn count_unapproved_project_rules_at(local_root: &Path) -> usize {
    let projects_root = local_root.join("projects");
    if is_link(local_root) || is_link(&projects_root) || !projects_root.is_dir() {
        return 0;
    }
    let Ok(proj_rd) = fs::read_dir(&projects_root) else {
        return 0;
    };
    let mut proj_dirs: Vec<PathBuf> = proj_rd.filter_map(Result::ok).map(|e| e.path()).collect();
    proj_dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut unapproved = 0usize;
    for proj_dir in proj_dirs {
        if is_link(&proj_dir) || !proj_dir.is_dir() {
            continue;
        }
        let rules_dir = proj_dir.join("rules");
        if is_link(&rules_dir) || !rules_dir.is_dir() {
            continue;
        }
        let manifest = read_project_manifest(&rules_dir);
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
                unapproved += 1;
                continue;
            };
            let Ok(file) = File::open(&entry) else {
                unapproved += 1;
                continue;
            };
            let mut data = Vec::new();
            if file
                .take((MAX_RULE_BYTES + 1) as u64)
                .read_to_end(&mut data)
                .is_err()
                || data.len() > MAX_RULE_BYTES
                || total.saturating_add(data.len()) > MAX_TOTAL_BYTES
                || &sha256_hex(&data) != expected
            {
                unapproved += 1;
                continue;
            }
            let Ok(text) = std::str::from_utf8(&data) else {
                unapproved += 1;
                continue;
            };
            if !guard_findings(text).is_empty() {
                unapproved += 1;
                continue;
            }
            total += data.len();
        }
    }
    unapproved
}

fn check_unapproved_project_rules(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let cnt = count_unapproved_project_rules_at(&env.local_root);
    if cnt == 0 {
        return Ok(Vec::new());
    }
    Ok(vec![(
        format!("미승인 프로젝트 규칙 {cnt}개가 주입되지 않는다"),
        "clew project list로 확인 후 clew project add로 다시 승인한다".to_string(),
    )])
}

fn check_hook_errors(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    if is_link(&env.local_root) || !env.local_root.is_dir() {
        return Ok(Vec::new());
    }
    let Ok(rd) = fs::read_dir(&env.local_root) else {
        return Ok(Vec::new());
    };
    let mut count = 0usize;
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if is_link(&path) || !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.starts_with("hook_errors.") || !fname.contains(".jsonl") {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            count += bytes
                .split(|&b| b == b'\n')
                .filter(|line| line.iter().any(|b| !b.is_ascii_whitespace()))
                .count();
        }
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    Ok(vec![(
        format!(
            "훅 예외 기록 {count}건이 있다: {}",
            env.local_root.display()
        ),
        HOOK_ERRORS_FIX.to_string(),
    )])
}

pub type DiagnosticRows = Vec<(String, String)>;

/// 문제 10종과 경고 8종을 모두 실행해 `(문제 목록, 경고 목록)`을 돌려준다 (`doctor.py:diagnose`).
pub fn diagnose_at(
    env: &DoctorEnv,
    probe: &dyn DoctorExternalProbe,
) -> (DiagnosticRows, DiagnosticRows) {
    let mut warnings = Vec::new();
    let mut warn_failures = Vec::new();
    push_check_result(
        "unknown_extras",
        "clew update",
        check_unknown_extras(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "stale_regions",
        "clew sync",
        check_stale_regions(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "old_signals",
        "clew pending",
        check_old_signals(env, probe),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "collection",
        "clew privacy consent",
        check_collection(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "size",
        "clew cost",
        check_size(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "cleanup",
        "/evolve",
        check_cleanup(env, probe),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "unapproved_project_rules",
        "clew project list로 확인 후 clew project add로 다시 승인한다",
        check_unapproved_project_rules(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "hook_errors",
        HOOK_ERRORS_FIX,
        check_hook_errors(env),
        &mut warnings,
        &mut warn_failures,
    );
    push_check_result(
        "dev_install_mode",
        DEV_INSTALL_MODE_FIX,
        Ok(dev_install_mode_warnings_at(env)),
        &mut warnings,
        &mut warn_failures,
    );

    let mut problems = check_problems_at(env);
    problems.extend(warn_failures);
    (problems, warnings)
}
