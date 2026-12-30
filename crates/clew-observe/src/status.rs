//! `clew status` 1줄 상태 조회 및 영문 포맷 변환 (`clew/core/status.py` · `clew/commands/status.py` 대응).

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};

use clew_contracts::{
    parse_utc_timestamp_secs, AgentId, ConsentValue, SnapshotAgentSignals, SnapshotCollection,
    SnapshotTokenCost, StatusSnapshot,
};
use clew_kernel::atomic::strip_bom;
use clew_kernel::clock::timestamp_secs;
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::state::read_consent_and_pause_at;
use clew_queue::{EXPIRE_DAYS, QUEUE_CAP};
use clew_rules::{
    count_rules_at, load_modes_at, pool_skills_at, read_active_modes_at, turn_costs_at,
};
use serde_json::Value;

use crate::cost::skill_description_cost_at;

const COUNTED_SIGNAL_KINDS: &[&str] = &["turn_start", "turn_end", "error"];

/// 승인 규칙 수 문자열. `profile/`이 없으면 `"0"`, git 실패 시 `"?"` (`status.py:rule_count`).
pub fn rule_count_at(home: &Path) -> String {
    let profile_root = home.join(".clew").join("profile");
    match count_rules_at(&profile_root) {
        Ok(n) => n.to_string(),
        Err(_) => "?".to_string(),
    }
}

/// 수집 상태 문구: `"켜짐"` 또는 `"꺼짐 (동의 미기록 · 멈춤)"` (`status.py:collection_text`).
pub fn collection_text_at(state_path: &Path) -> String {
    let mut reasons = Vec::new();
    let (consent, paused) = read_consent_and_pause_at(state_path);
    match consent {
        None => reasons.push("동의 미기록"),
        Some(c) if c.value == ConsentValue::No => reasons.push("동의 아니오"),
        Some(_) => {}
    }
    if paused {
        reasons.push("멈춤");
    }
    if reasons.is_empty() {
        "켜짐".to_string()
    } else {
        format!("꺼짐 ({})", reasons.join(" · "))
    }
}

fn is_strict_json_int_one(val: Option<&Value>) -> bool {
    val.and_then(Value::as_i64) == Some(1)
}

/// `pending.py:list_queue` + `notice.py:active_count`의 관용적 `v == 1` 파싱 규칙과 동일하게 활성 대기 건수를 센다.
pub fn active_pending_count_lenient_at(pending_dir: &Path, now_secs: i64) -> usize {
    if !pending_dir.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(pending_dir) else {
        return 0;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json") && p.is_file())
        .collect();
    files.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));

    let oldest = now_secs - i64::from(EXPIRE_DAYS) * 86_400;
    let mut active_ids = std::collections::BTreeSet::new();

    for path in files.into_iter().take(QUEUE_CAP) {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(strip_bom(text)) else {
            continue;
        };
        if !is_strict_json_int_one(obj.get("v"))
            || obj.get("id").and_then(Value::as_str) != Some(stem)
        {
            continue;
        }
        let Some(created_secs) = obj
            .get("created")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
        else {
            continue;
        };
        if created_secs < oldest {
            continue;
        }
        let snoozed = obj
            .get("snoozed_until")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
            .is_some_and(|until| until > now_secs);
        if !snoozed {
            active_ids.insert(stem.to_string());
        }
    }
    active_ids.len()
}

/// `signal_store.py:span`과 동일하게 신호 줄 범위 `(건수, 최초 ts, 마지막 ts)`를 조회한다.
pub fn signal_span_lenient_at(
    local_root: &Path,
    agent: AgentId,
) -> io::Result<(usize, Option<String>, Option<String>)> {
    let path = local_root
        .join("signals")
        .join(format!("signals.{}.jsonl", agent.as_str()));
    let file = match File::open(&path) {
        Ok(f) => f,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok((0, None, None)),
        Err(err) => return Err(err),
    };

    let reader = BufReader::new(file);
    let mut count = 0usize;
    let mut first: Option<(i64, String)> = None;
    let mut last: Option<(i64, String)> = None;

    for line_res in reader.split(b'\n') {
        let line_bytes = line_res?;
        let Ok(raw_line) = std::str::from_utf8(&line_bytes) else {
            continue;
        };
        let trimmed = strip_bom(raw_line).trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(ts_str) = obj.get("ts").and_then(Value::as_str) else {
            continue;
        };
        let Some(ts_secs) = parse_utc_timestamp_secs(ts_str) else {
            continue;
        };
        let valid_record = is_strict_json_int_one(obj.get("v"))
            && obj.get("agent").is_some_and(Value::is_string)
            && obj
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| COUNTED_SIGNAL_KINDS.contains(&k))
            && obj.get("proj").is_some_and(Value::is_string);
        if !valid_record {
            continue;
        }
        count += 1;
        if first.as_ref().is_none_or(|(min_s, _)| ts_secs < *min_s) {
            first = Some((ts_secs, ts_str.to_string()));
        }
        if last.as_ref().is_none_or(|(max_s, _)| ts_secs > *max_s) {
            last = Some((ts_secs, ts_str.to_string()));
        }
    }
    Ok((count, first.map(|(_, s)| s), last.map(|(_, s)| s)))
}

/// 한국어 기준 `clew status` 1줄을 생성한다 (`status.py:status_line`).
pub fn status_line_at(home: &Path, local_root: &Path, now_secs: i64) -> io::Result<String> {
    let mut last_stamp: Option<String> = None;
    for agent in AgentId::ALL {
        if let Some(stamp) = signal_span_lenient_at(local_root, agent)?.2 {
            if last_stamp.as_ref().is_none_or(|cur| &stamp > cur) {
                last_stamp = Some(stamp);
            }
        }
    }
    let pending_count =
        active_pending_count_lenient_at(&home.join(".clew").join("pending"), now_secs);
    let rules = rule_count_at(home);
    let last_display = last_stamp.as_deref().unwrap_or("없음");

    let base =
        format!("clew: 제안 {pending_count}건 · 승인 규칙 {rules}개 · 마지막 신호 {last_display}");
    let collection = collection_text_at(&local_root.join("state.json"));
    if collection == "켜짐" {
        Ok(base)
    } else {
        Ok(format!("{base} · 수집 {collection}"))
    }
}

pub fn status_line() -> io::Result<String> {
    status_line_at(&home_dir(), &local_dir(), timestamp_secs())
}

/// `schemas/snapshot.json` 스키마와 100% 일치하는 `clew status --json` 스냅샷을 구성한다 (V4-14).
pub fn status_snapshot_at(
    home: &Path,
    local_root: &Path,
    now_secs: i64,
) -> io::Result<StatusSnapshot> {
    let mut last_signal: Option<String> = None;
    let mut signals = Vec::with_capacity(AgentId::ALL.len());
    for agent in AgentId::ALL {
        let (count, first_ts, last_ts) = signal_span_lenient_at(local_root, agent)?;
        if let Some(stamp) = &last_ts {
            if last_signal.as_ref().is_none_or(|cur| stamp > cur) {
                last_signal = Some(stamp.clone());
            }
        }
        signals.push(SnapshotAgentSignals {
            agent,
            count,
            first_ts,
            last_ts,
        });
    }

    let pending_count =
        active_pending_count_lenient_at(&home.join(".clew").join("pending"), now_secs);
    let rule_count = count_rules_at(&home.join(".clew").join("profile")).ok();

    let state_path = local_root.join("state.json");
    let (consent_rec, paused) = read_consent_and_pause_at(&state_path);
    let consent = consent_rec.map(|c| c.value);
    let enabled = consent == Some(ConsentValue::Yes) && !paused;
    let text = collection_text_at(&state_path);

    let active_modes = read_active_modes_at(&home.join(".clew").join("mode.json"));
    let available_modes: Vec<String> = load_modes_at(home).into_iter().map(|(k, _)| k).collect();
    let pool_skill_count = pool_skills_at(&home.join(".clew").join("skills")).len();

    let token_costs = match turn_costs_at(home) {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                let desc = skill_description_cost_at(home, row.agent);
                let total_tokens = row
                    .file_tokens
                    .saturating_add(desc.skill_tokens)
                    .saturating_add(desc.agent_tokens);
                SnapshotTokenCost {
                    agent: row.agent,
                    region_bytes: row.region_bytes,
                    region_tokens: row.region_tokens,
                    file_bytes: row.file_bytes,
                    file_tokens: row.file_tokens,
                    skill_tokens: desc.skill_tokens,
                    agent_tokens: desc.agent_tokens,
                    total_tokens,
                    synced: row.synced,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    Ok(StatusSnapshot {
        v: 1,
        pending_count,
        rule_count,
        last_signal,
        collection: SnapshotCollection {
            enabled,
            consent,
            paused,
            text,
        },
        signals,
        active_modes,
        available_modes,
        pool_skill_count,
        token_costs,
    })
}

pub fn status_snapshot() -> io::Result<StatusSnapshot> {
    status_snapshot_at(&home_dir(), &local_dir(), timestamp_secs())
}

fn translate_reason_en(reason: &str) -> &str {
    match reason {
        "동의 미기록" => "consent not recorded",
        "동의 아니오" => "consent declined",
        "멈춤" => "paused",
        other => other,
    }
}

/// `clew/commands/status.py:_format_en`과 동일하게 상태 1줄을 영문으로 변환한다.
pub fn format_status_line_en(line: &str) -> String {
    let Some(after_prefix) = line.strip_prefix("clew: 제안 ") else {
        return line.to_string();
    };
    let Some((pending, rest1)) = after_prefix.split_once("건 · 승인 규칙 ") else {
        return line.to_string();
    };
    let Some((rules, rest2)) = rest1.split_once("개 · 마지막 신호 ") else {
        return line.to_string();
    };
    let (last_raw, reasons_opt) = match rest2.split_once(" · 수집 꺼짐 (") {
        Some((l, r_tail)) => match r_tail.strip_suffix(')') {
            Some(reasons) => (l, Some(reasons)),
            None => return line.to_string(),
        },
        None => (rest2, None),
    };

    let last = if last_raw == "없음" {
        "none"
    } else {
        last_raw
    };
    let mut out = format!("clew: {pending} pending · {rules} rules · last signal {last}");
    if let Some(reasons) = reasons_opt {
        let translated: Vec<&str> = reasons.split(" · ").map(translate_reason_en).collect();
        out.push_str(&format!(" · collection off ({})", translated.join(" · ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::state::{set_consent_at, set_pause_at};

    #[test]
    fn builds_korean_and_english_status_lines_with_lenient_pending_and_signals() {
        let base = std::env::temp_dir().join(format!("clew-obs-status-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let local = base.join("local");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&local).unwrap();

        let now = parse_utc_timestamp_secs("2026-12-04T00:00:00Z").unwrap();
        let line0 = status_line_at(&home, &local, now).unwrap();
        assert_eq!(
            line0,
            "clew: 제안 0건 · 승인 규칙 0개 · 마지막 신호 없음 · 수집 꺼짐 (동의 미기록)"
        );
        assert_eq!(
            format_status_line_en(&line0),
            "clew: 0 pending · 0 rules · last signal none · collection off (consent not recorded)"
        );

        let state_path = local.join("state.json");
        set_consent_at(&state_path, ConsentValue::Yes, Some("2026-12-04T00:00:00Z")).unwrap();
        let line1 = status_line_at(&home, &local, now).unwrap();
        assert_eq!(line1, "clew: 제안 0건 · 승인 규칙 0개 · 마지막 신호 없음");
        assert_eq!(
            format_status_line_en(&line1),
            "clew: 0 pending · 0 rules · last signal none"
        );

        set_pause_at(&state_path, true).unwrap();
        let line2 = status_line_at(&home, &local, now).unwrap();
        assert_eq!(
            format_status_line_en(&line2),
            "clew: 0 pending · 0 rules · last signal none · collection off (paused)"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
