//! 대기열 원자 JSON 교체 · 제안 ID 생성 · 주간 카운터(`stats.json`) 쓰기 (`clew/core/pending.py` · `stats.py` 대응, V6-02).

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use clew_contracts::PendingEntry;
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::clock::{unix_days_from_ymd, ymd_from_unix_days, UtcDateTime};
use clew_platform::{path_link_count, random_hex};
use serde_json::{json, Map, Value};

use crate::cleanup::{matches_rule_id_regex, python_str_repr};
use crate::pending::QUEUE_CAP;

pub const STATS_WEEKS_KEPT: usize = 12;
const REPLACE_RETRIES: usize = 5;
const REPLACE_RETRY_DELAY: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsKind {
    Approve,
    Reject,
    Edit,
}

impl StatsKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Edit => "edit",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "approve" => Some(Self::Approve),
            "reject" => Some(Self::Reject),
            "edit" => Some(Self::Edit),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum QueueWriteError {
    InvalidId(String),
    QueueFull,
    LinkedPath(PathBuf),
    Serialize(String),
    Io(io::Error),
}

impl fmt::Display for QueueWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(msg) => f.write_str(msg),
            Self::QueueFull => f.write_str("큐 가득"),
            Self::LinkedPath(p) => write!(f, "링크·정션·하드링크 경로 거부: {}", p.display()),
            Self::Serialize(msg) => f.write_str(msg),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for QueueWriteError {}

impl From<io::Error> for QueueWriteError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// `YYYYMMDDTHHMMSSZ-xxxxxx` 새 제안 ID를 생성한다 (`pending.py:new_id`).
pub fn new_proposal_id_at(
    pending_dir: &Path,
    rules_dir: &Path,
    now: &UtcDateTime,
) -> Result<String, QueueWriteError> {
    if is_link(pending_dir) {
        return Err(QueueWriteError::LinkedPath(pending_dir.to_path_buf()));
    }
    if is_link(rules_dir) {
        return Err(QueueWriteError::LinkedPath(rules_dir.to_path_buf()));
    }
    let stamp = now.format_compact_utc();
    loop {
        let suffix = random_hex(3)?;
        let proposal_id = format!("{stamp}-{suffix}");
        let q_path = pending_dir.join(format!("{proposal_id}.json"));
        let r_path = rules_dir.join(format!("{proposal_id}.md"));
        if !q_path.exists() && !r_path.exists() {
            return Ok(proposal_id);
        }
    }
}

/// `pending/inbox/<16-hex>.json` 제출 파일 경로를 예약하고 `inbox/` 폴더를 보장한다 (`evolve.py:prepare`).
pub fn new_inbox_path_at(pending_dir: &Path) -> Result<PathBuf, QueueWriteError> {
    if is_link(pending_dir) {
        return Err(QueueWriteError::LinkedPath(pending_dir.to_path_buf()));
    }
    let inbox_dir = pending_dir.join("inbox");
    if is_link(&inbox_dir) {
        return Err(QueueWriteError::LinkedPath(inbox_dir));
    }
    fs::create_dir_all(&inbox_dir)?;
    loop {
        let hex = random_hex(8)?;
        let candidate = inbox_dir.join(format!("{hex}.json"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
}

/// `clew_kernel::atomic::write_atomic_bytes`로 UTF-8 2칸 들여쓰기 JSON을 원자 교체한다 (`pending.py:replace_json`).
pub fn replace_json_value_at(target: &Path, data: &Value) -> Result<(), QueueWriteError> {
    if is_link(target) {
        return Err(QueueWriteError::LinkedPath(target.to_path_buf()));
    }
    if path_link_count(target)? > 1 {
        return Err(QueueWriteError::LinkedPath(target.to_path_buf()));
    }
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() && is_link(parent) {
            return Err(QueueWriteError::LinkedPath(parent.to_path_buf()));
        }
    }

    let mut encoded = serde_json::to_string_pretty(data)
        .map_err(|e| QueueWriteError::Serialize(e.to_string()))?;
    encoded.push('\n');

    for attempt in 0..=REPLACE_RETRIES {
        match write_atomic_bytes(target, encoded.as_bytes(), false) {
            Ok(()) => return Ok(()),
            Err(err)
                if err.kind() == ErrorKind::PermissionDenied
                    && attempt < REPLACE_RETRIES
                    && fs::metadata(target)
                        .map(|m| !m.permissions().readonly())
                        .unwrap_or(true) =>
            {
                thread::sleep(REPLACE_RETRY_DELAY);
            }
            Err(err) => return Err(QueueWriteError::Io(err)),
        }
    }
    Ok(())
}

pub fn replace_json_at(target: &Path, data: &Map<String, Value>) -> Result<(), QueueWriteError> {
    replace_json_value_at(target, &Value::Object(data.clone()))
}

/// `pending/` 아래의 `*.json` 일반 파일 수(손상·`v != 1` 포함, `.tmp` 제외)를 센다 (`pending.py:count_queue`).
pub fn count_all_json_files_at(pending_dir: &Path) -> Result<usize, QueueWriteError> {
    if is_link(pending_dir) {
        return Err(QueueWriteError::LinkedPath(pending_dir.to_path_buf()));
    }
    let rd = match fs::read_dir(pending_dir) {
        Ok(r) => r,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(QueueWriteError::Io(err)),
    };
    let count = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("json") && !is_link(p) && p.is_file()
        })
        .count();
    Ok(count)
}

/// 제안 JSON 객체를 `pending/<id>.json`에 원자 저장한다. 신규 ID일 때만 상한(`QUEUE_CAP`)을 검사한다 (`pending.py:write`).
pub fn write_raw_entry_at(
    pending_dir: &Path,
    entry: &Map<String, Value>,
) -> Result<PathBuf, QueueWriteError> {
    if is_link(pending_dir) {
        return Err(QueueWriteError::LinkedPath(pending_dir.to_path_buf()));
    }
    let Some(proposal_id) = entry.get("id").and_then(Value::as_str) else {
        return Err(QueueWriteError::InvalidId(
            "제안 id 형식이 틀렸다: None".to_string(),
        ));
    };
    if !matches_rule_id_regex(proposal_id) {
        return Err(QueueWriteError::InvalidId(format!(
            "제안 id 형식이 틀렸다: {}",
            python_str_repr(proposal_id)
        )));
    }
    let target = pending_dir.join(format!("{proposal_id}.json"));
    if !target.exists() && count_all_json_files_at(pending_dir)? >= QUEUE_CAP {
        return Err(QueueWriteError::QueueFull);
    }
    replace_json_at(&target, entry)?;
    Ok(target)
}

pub fn write_entry_at(
    pending_dir: &Path,
    entry: &PendingEntry,
) -> Result<PathBuf, QueueWriteError> {
    let val = serde_json::to_value(entry).map_err(|e| QueueWriteError::Serialize(e.to_string()))?;
    let Some(map) = val.as_object() else {
        return Err(QueueWriteError::Serialize(
            "PendingEntry 직렬화 결과가 객체가 아니다".to_string(),
        ));
    };
    write_raw_entry_at(pending_dir, map)
}

/// `pending/<id>.json` 1건을 지운다 (`pending.py:delete`).
pub fn delete_queued_at(pending_dir: &Path, proposal_id: &str) -> Result<(), QueueWriteError> {
    if !matches_rule_id_regex(proposal_id) {
        return Err(QueueWriteError::InvalidId(format!(
            "제안 id 형식이 틀렸다: {}",
            python_str_repr(proposal_id)
        )));
    }
    if is_link(pending_dir) {
        return Err(QueueWriteError::LinkedPath(pending_dir.to_path_buf()));
    }
    let target = pending_dir.join(format!("{proposal_id}.json"));
    if is_link(&target) {
        return Err(QueueWriteError::LinkedPath(target));
    }
    match fs::remove_file(&target) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(QueueWriteError::Io(err)),
    }
}

fn iso_week_of_days(unix_days: i64) -> String {
    let weekday_mon0 = (unix_days + 3).rem_euclid(7);
    let thursday_days = unix_days + (3 - weekday_mon0);
    let (iso_year, _, _) = ymd_from_unix_days(thursday_days);
    let jan1_days = unix_days_from_ymd(iso_year, 1, 1);
    let iso_week = ((thursday_days - jan1_days) / 7) + 1;
    format!("{iso_year:04}-W{iso_week:02}")
}

pub fn iso_week_of_utc(now: &UtcDateTime) -> String {
    iso_week_of_days(now.unix_secs.div_euclid(86_400))
}

fn parse_count_field(obj: Option<&Map<String, Value>>, key: &str) -> u64 {
    match obj.and_then(|m| m.get(key)).and_then(Value::as_i64) {
        Some(n) if n >= 0 => n as u64,
        _ => 0,
    }
}

/// 이번 주의 `approve` · `reject` · `edit` 주간 카운터를 1 늘리고 최근 12주만 유지한다 (`stats.py:bump`).
pub fn bump_stats_at(
    stats_path: &Path,
    kind: StatsKind,
    now: &UtcDateTime,
) -> Result<(), QueueWriteError> {
    if is_link(stats_path) {
        return Err(QueueWriteError::LinkedPath(stats_path.to_path_buf()));
    }
    let base_days = now.unix_secs.div_euclid(86_400);
    let kept: Vec<String> = (0..STATS_WEEKS_KEPT)
        .map(|back| iso_week_of_days(base_days - (back as i64) * 7))
        .collect();

    let stored_weeks: Map<String, Value> = match fs::read(stats_path) {
        Ok(bytes) => std::str::from_utf8(&bytes)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(strip_bom(t)).ok())
            .and_then(|v| {
                let obj = v.as_object()?;
                (obj.get("v").and_then(Value::as_i64) == Some(1))
                    .then(|| obj.get("weeks").and_then(Value::as_object).cloned())
                    .flatten()
            })
            .unwrap_or_default(),
        Err(err) if err.kind() == ErrorKind::NotFound => Map::new(),
        Err(err) => return Err(QueueWriteError::Io(err)),
    };

    let mut weeks_out = Map::new();
    for week in &kept {
        if let Some(val) = stored_weeks.get(week) {
            let sub = val.as_object();
            weeks_out.insert(
                week.clone(),
                json!({
                    "approve": parse_count_field(sub, "approve"),
                    "reject": parse_count_field(sub, "reject"),
                    "edit": parse_count_field(sub, "edit"),
                }),
            );
        }
    }
    let cur_week = &kept[0];
    if !weeks_out.contains_key(cur_week) {
        weeks_out.insert(
            cur_week.clone(),
            json!({ "approve": 0u64, "reject": 0u64, "edit": 0u64 }),
        );
    }
    if let Some(cur_obj) = weeks_out.get_mut(cur_week).and_then(Value::as_object_mut) {
        let prev = cur_obj
            .get(kind.as_str())
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cur_obj.insert(kind.as_str().to_string(), Value::from(prev + 1));
    }

    replace_json_value_at(stats_path, &json!({ "v": 1, "weeks": weeks_out }))
}
