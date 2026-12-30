//! 14일 신호 집계(`aggregate`) 및 심화 진화 프롬프트용 요약(`summarize_for_prompt`)
//! (`clew/core/signal_store.py:118-194` 대응, V6-02).

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use clew_contracts::{parse_utc_timestamp_secs, AgentId};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::clock::{from_unix_timestamp, UtcDateTime};
use serde_json::{json, Map, Value};

const QUICK_RETRY_SECS: i64 = 30;
const REPEATED_ERROR_THRESHOLD: usize = 3;
const COUNTED_KINDS: &[&str] = &["turn_start", "turn_end", "error"];
const FIELD_NAMES: &[&str] = &["permission_mode", "terminationReason", "error_class"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailySignalRow {
    pub date: String,
    pub proj: String,
    pub turn_start: usize,
    pub turn_end: usize,
    pub error: usize,
    pub quick_retry: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedErrorRow {
    pub date: String,
    pub proj: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalAggregate {
    pub agent: AgentId,
    pub days: u32,
    pub daily: Vec<DailySignalRow>,
    pub repeated_errors: Vec<RepeatedErrorRow>,
    pub permission_mode: Vec<(String, usize)>,
    pub termination_reason: Vec<(String, usize)>,
    pub error_class: Vec<(String, usize)>,
}

fn pairs_to_json_map(pairs: &[(String, usize)]) -> Value {
    let mut map = Map::new();
    for (k, v) in pairs {
        map.insert(k.clone(), Value::from(*v));
    }
    Value::Object(map)
}

impl SignalAggregate {
    pub fn to_json_value(&self) -> Value {
        let daily_json: Vec<Value> = self
            .daily
            .iter()
            .map(|r| {
                json!({
                    "date": r.date,
                    "proj": r.proj,
                    "turn_start": r.turn_start,
                    "turn_end": r.turn_end,
                    "error": r.error,
                    "quick_retry": r.quick_retry,
                })
            })
            .collect();
        let rep_json: Vec<Value> = self
            .repeated_errors
            .iter()
            .map(|r| {
                json!({
                    "date": r.date,
                    "proj": r.proj,
                    "count": r.count,
                })
            })
            .collect();
        json!({
            "agent": self.agent.as_str(),
            "days": self.days,
            "daily": daily_json,
            "repeated_errors": rep_json,
            "fields": {
                "permission_mode": pairs_to_json_map(&self.permission_mode),
                "terminationReason": pairs_to_json_map(&self.termination_reason),
                "error_class": pairs_to_json_map(&self.error_class),
            }
        })
    }
}

struct ParsedSignalLine {
    ts_secs: i64,
    date_iso: String,
    kind: String,
    proj: String,
    fields: [Option<String>; 3],
}

fn read_recent_entries(
    local_root: &Path,
    agent: AgentId,
    cutoff_secs: i64,
) -> Vec<ParsedSignalLine> {
    let sig_dir = local_root.join("signals");
    let path = sig_dir.join(format!("signals.{}.jsonl", agent.as_str()));
    if is_link(local_root) || is_link(&sig_dir) || is_link(&path) {
        return Vec::new();
    }
    let Ok(file) = File::open(&path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut out = Vec::new();
    for line_res in reader.split(b'\n') {
        let Ok(bytes) = line_res else {
            continue;
        };
        let Ok(raw) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let trimmed = strip_bom(raw).trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if obj.get("v").and_then(Value::as_i64) != Some(1) {
            continue;
        }
        if !obj.get("agent").is_some_and(Value::is_string) {
            continue;
        }
        let Some(kind) = obj
            .get("kind")
            .and_then(Value::as_str)
            .filter(|k| COUNTED_KINDS.contains(k))
        else {
            continue;
        };
        let Some(proj) = obj.get("proj").and_then(Value::as_str) else {
            continue;
        };
        let Some(ts_str) = obj.get("ts").and_then(Value::as_str) else {
            continue;
        };
        let Some(ts_secs) = parse_utc_timestamp_secs(ts_str) else {
            continue;
        };
        if ts_secs < cutoff_secs {
            continue;
        }
        let date_iso = from_unix_timestamp(ts_secs, 0).format_date_iso();
        let fields = [
            obj.get(FIELD_NAMES[0])
                .and_then(Value::as_str)
                .map(str::to_owned),
            obj.get(FIELD_NAMES[1])
                .and_then(Value::as_str)
                .map(str::to_owned),
            obj.get(FIELD_NAMES[2])
                .and_then(Value::as_str)
                .map(str::to_owned),
        ];
        out.push(ParsedSignalLine {
            ts_secs,
            date_iso,
            kind: kind.to_string(),
            proj: proj.to_string(),
            fields,
        });
    }
    out.sort_by_key(|e| e.ts_secs);
    out
}

fn bump_ordered_counter(vec: &mut Vec<(String, usize)>, key: &str) {
    if let Some((_, cnt)) = vec.iter_mut().find(|(k, _)| k == key) {
        *cnt += 1;
    } else {
        vec.push((key.to_string(), 1));
    }
}

/// 최근 `days`일 신호를 날짜·프로젝트별로 집계하고 30초 빠른 재시도와 반복 오류(3회+)를 추출한다 (`signal_store.py:aggregate`).
pub fn aggregate_signals_at(
    local_root: &Path,
    agent: AgentId,
    days: u32,
    now: &UtcDateTime,
) -> SignalAggregate {
    let cutoff = now.unix_secs - i64::from(days) * 86_400;
    let entries = read_recent_entries(local_root, agent, cutoff);

    let mut daily_map: BTreeMap<(String, String), [usize; 4]> = BTreeMap::new();
    let mut ended: HashMap<String, i64> = HashMap::new();
    let mut pm_counts = Vec::new();
    let mut tr_counts = Vec::new();
    let mut ec_counts = Vec::new();

    for entry in entries {
        let counts = daily_map
            .entry((entry.date_iso.clone(), entry.proj.clone()))
            .or_insert([0, 0, 0, 0]);
        match entry.kind.as_str() {
            "turn_start" => {
                counts[0] += 1;
                if let Some(last_end) = ended.remove(&entry.proj) {
                    if entry.ts_secs - last_end <= QUICK_RETRY_SECS {
                        counts[3] += 1;
                    }
                }
            }
            "turn_end" => {
                counts[1] += 1;
                ended.insert(entry.proj.clone(), entry.ts_secs);
            }
            "error" => {
                counts[2] += 1;
            }
            _ => {}
        }
        if let Some(v) = &entry.fields[0] {
            bump_ordered_counter(&mut pm_counts, v);
        }
        if let Some(v) = &entry.fields[1] {
            bump_ordered_counter(&mut tr_counts, v);
        }
        if let Some(v) = &entry.fields[2] {
            bump_ordered_counter(&mut ec_counts, v);
        }
    }

    let mut daily = Vec::with_capacity(daily_map.len());
    let mut repeated_errors = Vec::new();
    for ((date, proj), c) in daily_map {
        if c[2] >= REPEATED_ERROR_THRESHOLD {
            repeated_errors.push(RepeatedErrorRow {
                date: date.clone(),
                proj: proj.clone(),
                count: c[2],
            });
        }
        daily.push(DailySignalRow {
            date,
            proj,
            turn_start: c[0],
            turn_end: c[1],
            error: c[2],
            quick_retry: c[3],
        });
    }

    SignalAggregate {
        agent,
        days,
        daily,
        repeated_errors,
        permission_mode: pm_counts,
        termination_reason: tr_counts,
        error_class: ec_counts,
    }
}

/// LLM 프롬프트용 경량 요약을 생성한다 (`signal_store.py:summarize_for_prompt`).
pub fn summarize_signals_for_prompt_at(
    local_root: &Path,
    agent: AgentId,
    days: u32,
    now: &UtcDateTime,
    top_anomalies: usize,
) -> Value {
    let raw = aggregate_signals_at(local_root, agent, days, now);
    let mut totals = [0usize; 4];
    let mut by_date: BTreeMap<String, [usize; 4]> = BTreeMap::new();
    for row in &raw.daily {
        let vals = [row.turn_start, row.turn_end, row.error, row.quick_retry];
        let d = by_date.entry(row.date.clone()).or_insert([0; 4]);
        for i in 0..4 {
            totals[i] += vals[i];
            d[i] += vals[i];
        }
    }

    let keys = ["turn_start", "turn_end", "error", "quick_retry"];
    let mut totals_map = Map::new();
    for (i, k) in keys.iter().enumerate() {
        if totals[i] > 0 {
            totals_map.insert((*k).to_string(), Value::from(totals[i]));
        }
    }

    let mut daily_totals = Vec::new();
    for (date, counts) in by_date {
        if counts.iter().any(|&v| v > 0) {
            let mut row_map = Map::new();
            row_map.insert("date".to_string(), Value::String(date));
            for (i, k) in keys.iter().enumerate() {
                if counts[i] > 0 {
                    row_map.insert((*k).to_string(), Value::from(counts[i]));
                }
            }
            daily_totals.push(Value::Object(row_map));
        }
    }

    let mut anomalies: Vec<&DailySignalRow> = raw
        .daily
        .iter()
        .filter(|r| r.error > 0 || r.quick_retry >= 3)
        .collect();
    anomalies.sort_by_key(|a| std::cmp::Reverse((a.error, a.quick_retry)));
    let top_json: Vec<Value> = anomalies
        .into_iter()
        .take(top_anomalies)
        .map(|r| {
            json!({
                "date": r.date,
                "error": r.error,
                "quick_retry": r.quick_retry,
                "turns": r.turn_start,
            })
        })
        .collect();

    let mut fields_map = Map::new();
    for (name, pairs) in [
        ("permission_mode", &raw.permission_mode),
        ("terminationReason", &raw.termination_reason),
        ("error_class", &raw.error_class),
    ] {
        if !pairs.is_empty() {
            fields_map.insert(name.to_string(), pairs_to_json_map(pairs));
        }
    }

    json!({
        "agent": agent.as_str(),
        "days": days,
        "totals": Value::Object(totals_map),
        "daily_totals": daily_totals,
        "top_anomalies": top_json,
        "repeated_errors": raw.repeated_errors.len(),
        "fields": Value::Object(fields_map),
    })
}
