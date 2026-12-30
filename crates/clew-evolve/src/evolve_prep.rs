//! 규칙 진화 입력 준비(`--prepare`), 제출 저장(`--submit`), 사용 기록(`rule_use.json`)
//! (`clew/core/evolve.py:55-106` · `clew/core/lifecycle.py:record` 대응, V6-02).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use clew_contracts::AgentId;
use clew_kernel::atomic::strip_bom;
use clew_kernel::clock::{unix_days_from_ymd, UtcDateTime};
use clew_kernel::profile_repo::GitError;
use clew_kernel::rule_file::parse_rule;
use clew_kernel::KernelLockError;
use clew_queue::{
    aggregate_signals_at, build_proposal_at, count_queue_at, new_inbox_path_at, read_submission_at,
    replace_json_value_at, write_raw_entry_at, QueueWriteError, SubmitError, QUEUE_CAP,
};
use clew_rules::{committed_rules_at, size_warnings, turn_costs_at, RulesReadError};
use serde_json::{json, Map, Value};

use crate::lifecycle::{candidates_at, UNUSED_DAYS};

const EVOLVE_INSTRUCTIONS_MD: &str = include_str!("../templates/evolve_instructions.md");

#[derive(Debug)]
pub enum EvolveError {
    NoProfile,
    Busy(String),
    ApprovalRequired {
        action: &'static str,
        need: u8,
    },
    InsufficientApproval {
        action: &'static str,
        have: u8,
        need: u8,
    },
    Submit(SubmitError),
    Value(String),
    Git(GitError),
    Io(String),
}

impl fmt::Display for EvolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProfile => f.write_str("profile 저장소가 없다. `clew init`을 먼저 실행한다."),
            Self::Busy(msg) | Self::Value(msg) | Self::Io(msg) => f.write_str(msg),
            Self::ApprovalRequired { action, need } => {
                write!(f, "{action} 실행에는 등급 {need} 승인이 필수다.")
            }
            Self::InsufficientApproval { action, have, need } => {
                write!(f, "{action} 승인 등급 부족: 요구={need}, 실제={have}")
            }
            Self::Submit(err) => write!(f, "{err}"),
            Self::Git(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for EvolveError {}

impl From<RulesReadError> for EvolveError {
    fn from(err: RulesReadError) -> Self {
        match err {
            RulesReadError::Git(g) => Self::Git(g),
            RulesReadError::Value(m) => Self::Value(m),
        }
    }
}

pub(crate) fn map_evolve_lock_err(err: KernelLockError) -> EvolveError {
    match err {
        KernelLockError::Busy => EvolveError::Busy(err.to_string()),
        KernelLockError::Linked(p) => {
            EvolveError::Io(format!("잠금 파일이 링크다: {}", p.display()))
        }
        KernelLockError::Io(e) => EvolveError::Io(e.to_string()),
    }
}

fn parse_valid_iso_date(raw: &str) -> Option<i64> {
    let b = raw.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i32 = raw[0..4].parse().ok()?;
    let m: u32 = raw[5..7].parse().ok()?;
    let d: u32 = raw[8..10].parse().ok()?;
    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=9999).contains(&y) || d == 0 || d > max_d {
        return None;
    }
    Some(unix_days_from_ymd(y, m, d))
}

/// 오늘을 `evolve_days`에 추가하고 커밋된 규칙의 사용 날짜를 `rule_use.json`에 기록한다 (`lifecycle.py:record`).
pub fn record_rule_use_at(
    profile_root: &Path,
    rule_use_path: &Path,
    used: &[String],
    now: &UtcDateTime,
) -> Result<usize, EvolveError> {
    let today = now.format_date_iso();
    let committed: BTreeSet<String> = committed_rules_at(profile_root)?
        .into_iter()
        .map(|(name, _)| {
            Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(name)
        })
        .collect();

    let now_days = now.unix_secs.div_euclid(86_400);
    let oldest = now_days - UNUSED_DAYS;
    let mut days_set = BTreeSet::new();
    let mut stored_used = BTreeMap::new();

    match fs::read(rule_use_path) {
        Ok(bytes) => {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(strip_bom(text)) {
                    if obj.get("v").and_then(Value::as_i64) == Some(1) {
                        if let Some(arr) = obj.get("evolve_days").and_then(Value::as_array) {
                            for v in arr {
                                if let Some(s) = v.as_str() {
                                    if parse_valid_iso_date(s).is_some_and(|d| d >= oldest) {
                                        days_set.insert(s.to_string());
                                    }
                                }
                            }
                        }
                        if let Some(u_obj) = obj.get("used").and_then(Value::as_object) {
                            for (k, v) in u_obj {
                                if let Some(s) = v.as_str() {
                                    if parse_valid_iso_date(s).is_some() {
                                        stored_used.insert(k.clone(), s.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(EvolveError::Io(err.to_string())),
    }

    days_set.insert(today.clone());
    let found: BTreeSet<String> = used
        .iter()
        .filter(|id| committed.contains(id.as_str()))
        .cloned()
        .collect();

    let mut kept = Map::new();
    for (rule, day) in stored_used {
        if committed.contains(&rule) {
            kept.insert(rule, Value::String(day));
        }
    }
    for rule in &found {
        kept.insert(rule.clone(), Value::String(today.clone()));
    }

    let doc = json!({
        "v": 1,
        "evolve_days": days_set.into_iter().collect::<Vec<_>>(),
        "used": Value::Object(kept),
    });
    replace_json_value_at(rule_use_path, &doc).map_err(|e| EvolveError::Io(e.to_string()))?;
    Ok(found.len())
}

/// 커밋된 승인 규칙 목록을 `[{"id", "agents", "text"}, ...]` 형식으로 읽는다 (`evolve.py:_current_rules`).
pub fn current_personal_rules_at(profile_root: &Path) -> Result<Vec<Value>, EvolveError> {
    let mut rules = Vec::new();
    for (name, text) in committed_rules_at(profile_root)? {
        let Ok((agents, body)) = parse_rule(&text) else {
            continue;
        };
        let id = Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or(name);
        let agent_strs: Vec<&str> = agents.iter().map(|a| a.as_str()).collect();
        rules.push(json!({
            "id": id,
            "agents": agent_strs,
            "text": body,
        }));
    }
    Ok(rules)
}

/// 관리 구간 바이트 예산을 초과한 에이전트 목록을 돌려준다 (`evolve.py:_over_budget`).
pub fn over_budget_agents_at(home: &Path) -> Vec<AgentId> {
    let Ok(items) = turn_costs_at(home) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter(|item| !size_warnings(std::slice::from_ref(item)).is_empty())
        .map(|item| item.agent)
        .collect()
}

pub(crate) fn build_cleanup_json_at(
    home: &Path,
    local_root: &Path,
    now: &UtcDateTime,
) -> Result<(Vec<String>, Value), EvolveError> {
    let profile_root = home.join(".clew").join("profile");
    let cands = candidates_at(&profile_root, &local_root.join("rule_use.json"), now)?;
    let dup_json: Vec<Value> = cands
        .duplicates
        .iter()
        .map(|(a, b, r)| json!([a, b, r]))
        .collect();
    let over: Vec<&str> = over_budget_agents_at(home)
        .into_iter()
        .map(AgentId::as_str)
        .collect();
    let unused = cands.unused.clone();
    let val = json!({
        "judged": cands.judged,
        "evolve_days": cands.evolve_days,
        "unused": cands.unused,
        "duplicates": dup_json,
        "over_budget": over,
    });
    Ok((unused, val))
}

fn write_json_indent_one(val: &Value, depth: usize, out: &mut String) -> Result<(), EvolveError> {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            let s = serde_json::to_string(val).map_err(|e| EvolveError::Value(e.to_string()))?;
            out.push_str(&s);
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
            } else {
                out.push_str("[\n");
                let child_pad = " ".repeat(depth + 1);
                for (i, item) in arr.iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&child_pad);
                    write_json_indent_one(item, depth + 1, out)?;
                }
                out.push('\n');
                out.push_str(&" ".repeat(depth));
                out.push(']');
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
            } else {
                out.push_str("{\n");
                let child_pad = " ".repeat(depth + 1);
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&child_pad);
                    let key_s =
                        serde_json::to_string(k).map_err(|e| EvolveError::Value(e.to_string()))?;
                    out.push_str(&key_s);
                    out.push_str(": ");
                    write_json_indent_one(v, depth + 1, out)?;
                }
                out.push('\n');
                out.push_str(&" ".repeat(depth));
                out.push('}');
            }
        }
    }
    Ok(())
}

fn to_json_indent_one(val: &Value) -> Result<String, EvolveError> {
    let mut out = String::new();
    write_json_indent_one(val, 0, &mut out)?;
    Ok(out)
}

/// `clew evolve --prepare --agent <agent>` 지시문 + JSON 입력을 조립한다 (`evolve.py:prepare`).
pub fn prepare_evolve_at(
    home: &Path,
    local_root: &Path,
    agent: AgentId,
    now: &UtcDateTime,
) -> Result<String, EvolveError> {
    let pending_dir = home.join(".clew").join("pending");
    let q_count = count_queue_at(&pending_dir);
    if q_count >= QUEUE_CAP {
        return Ok(format!(
            "큐 가득: 대기 {q_count}건. `clew pending`으로 보고 approve 또는 reject한 뒤 다시 실행한다."
        ));
    }
    let inbox_file = new_inbox_path_at(&pending_dir).map_err(|e| EvolveError::Io(e.to_string()))?;
    let instructions = strip_bom(EVOLVE_INSTRUCTIONS_MD)
        .replace("{agent}", agent.as_str())
        .replace("{inbox}", &inbox_file.to_string_lossy());
    let profile_root = home.join(".clew").join("profile");
    let (_, cleanup_val) = build_cleanup_json_at(home, local_root, now)?;
    let data = json!({
        "signals": aggregate_signals_at(local_root, agent, 14, now).to_json_value(),
        "rules": current_personal_rules_at(&profile_root)?,
        "cleanup": cleanup_val,
    });
    let formatted_data = to_json_indent_one(&data)?;
    Ok(format!(
        "{}\n\n## 입력\n\n{formatted_data}",
        instructions.trim_end()
    ))
}

/// `clew evolve --submit <파일> --agent <agent>` 제출 파일을 검증·저장하고 사용 규칙을 기록한다 (`evolve.py:submit`).
pub fn submit_evolve_at(
    home: &Path,
    local_root: &Path,
    submission_path: &Path,
    agent: AgentId,
    now: &UtcDateTime,
) -> Result<Vec<String>, EvolveError> {
    let pending_dir = home.join(".clew").join("pending");
    let (items, used) =
        read_submission_at(&pending_dir, submission_path).map_err(EvolveError::Submit)?;
    let mut lines = Vec::new();
    let mut write_failed = false;

    for (idx, item) in items.iter().enumerate() {
        let number = idx + 1;
        match build_proposal_at(home, item, agent.as_str(), now) {
            Err(reason) => lines.push(format!("거부: {number} {reason}")),
            Ok(built) => match write_raw_entry_at(&pending_dir, &built) {
                Ok(_) => {
                    let id = built.get("id").and_then(Value::as_str).unwrap_or("");
                    let sum = built.get("summary").and_then(Value::as_str).unwrap_or("");
                    lines.push(format!("저장: {id} {sum}"));
                }
                Err(QueueWriteError::QueueFull) => {
                    lines.push(format!("거부: {number} 큐 가득"));
                }
                Err(QueueWriteError::InvalidId(msg) | QueueWriteError::Serialize(msg)) => {
                    lines.push(format!("거부: {number} {msg}"));
                }
                Err(QueueWriteError::LinkedPath(_) | QueueWriteError::Io(_)) => {
                    write_failed = true;
                    lines.push(format!("거부: {number} 쓰기 실패"));
                }
            },
        }
    }

    if !write_failed {
        let profile_root = home.join(".clew").join("profile");
        match record_rule_use_at(&profile_root, &local_root.join("rule_use.json"), &used, now) {
            Ok(cnt) => lines.push(format!("사용 기록: 규칙 {cnt}개")),
            Err(err) => lines.push(format!("경고: 사용 기록을 쓰지 못했다: {err}")),
        }
    }
    lines.push(format!("대기 {}건", count_queue_at(&pending_dir)));
    Ok(lines)
}
