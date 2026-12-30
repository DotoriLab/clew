//! `<local_dir>/signals/signals.<agent>.jsonl` + `<local_dir>/signals.<agent>.lock`
//! 배타 잠금 append · 읽기 · 범위 조회(`span`) · 60일 정리(`prune`) (`clew/core/signal_store.py` · V2-03 `signals` 스키마).

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use clew_contracts::{
    parse_signal_record, parse_utc_timestamp_secs, AgentId, ContractError, SignalKind, SignalRecord,
};
use clew_kernel::atomic::is_link;
use clew_kernel::paths::local_dir;
use clew_kernel::{acquire_lock, KernelLockError};
use clew_platform::{path_link_count, replace_file};
use serde_json::Value;

use crate::privacy::{find, find_with_users};
use crate::signal::build_signals;

pub const SIGNAL_RETENTION_DAYS: u32 = 60;
const APPEND_LOCK_ATTEMPTS: usize = 3;
const APPEND_RETRY_DELAY: Duration = Duration::from_millis(5);

fn signal_file_at(local_root: &Path, agent: AgentId) -> PathBuf {
    local_root
        .join("signals")
        .join(format!("signals.{}.jsonl", agent.as_str()))
}

fn signal_lock_at(local_root: &Path, agent: AgentId) -> PathBuf {
    local_root.join(format!("signals.{}.lock", agent.as_str()))
}

/// V2-03 `SignalRecord` 검증 후 단일 줄 ASCII JSON + `\n`으로 직렬화한다.
pub fn encode_record(record: &SignalRecord) -> Result<String, ContractError> {
    record.validate()?;
    let mut line = serde_json::to_string(record).map_err(|e| ContractError::Json(e.to_string()))?;
    line.push('\n');
    Ok(line)
}

/// 개인정보 필터(`privacy::find`)에 걸린 레코드만 제외하고 나머지를 유지한다.
pub fn filter_private_records(records: &[SignalRecord]) -> Vec<SignalRecord> {
    records
        .iter()
        .filter(|rec| encode_record(rec).is_ok_and(|line| find(&line).is_empty()))
        .cloned()
        .collect()
}

pub fn filter_private_records_with_users(
    records: &[SignalRecord],
    users: &[&str],
) -> Vec<SignalRecord> {
    records
        .iter()
        .filter(|rec| encode_record(rec).is_ok_and(|line| find_with_users(&line, users).is_empty()))
        .cloned()
        .collect()
}

/// 신호 잠금(`<local_dir>/signals.<agent>.lock`)을 최대 3회(Busy 시 5ms 대기) 시도해 기록을 추가한다.
/// `records`가 비어 있으면 폴더나 잠금 파일을 만들지 않고 즉시 `Ok(false)`를 반환한다.
pub fn append_at(local_root: &Path, agent: AgentId, records: &[SignalRecord]) -> io::Result<bool> {
    if records.is_empty() {
        return Ok(false);
    }
    let mut payload = Vec::new();
    for rec in records {
        let encoded = encode_record(rec)
            .map_err(|e| io::Error::new(ErrorKind::InvalidInput, e.to_string()))?;
        payload.extend_from_slice(encoded.as_bytes());
    }

    let sig_dir = local_root.join("signals");
    let target = signal_file_at(local_root, agent);
    let lock_path = signal_lock_at(local_root, agent);

    for check in [
        local_root,
        sig_dir.as_path(),
        target.as_path(),
        lock_path.as_path(),
    ] {
        if is_link(check) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("링크 경로에는 신호를 기록하지 않는다: {}", check.display()),
            ));
        }
    }
    fs::create_dir_all(&sig_dir)?;
    if path_link_count(&target)? > 1 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("하드링크된 신호 파일 거부: {}", target.display()),
        ));
    }

    for attempt in 0..APPEND_LOCK_ATTEMPTS {
        match acquire_lock(Some(&lock_path)) {
            Ok(_held) => {
                if is_link(&target) || path_link_count(&target)? > 1 {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "잠금 뒤 신호 파일 링크 무결성 실패",
                    ));
                }
                let mut file = OpenOptions::new().create(true).append(true).open(&target)?;
                file.write_all(&payload)?;
                return Ok(true);
            }
            Err(KernelLockError::Busy) => {
                if attempt + 1 == APPEND_LOCK_ATTEMPTS {
                    return Ok(false);
                }
                thread::sleep(APPEND_RETRY_DELAY);
            }
            Err(KernelLockError::Linked(p)) => {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    format!("신호 잠금 파일이 링크다: {}", p.display()),
                ))
            }
            Err(KernelLockError::Io(err)) => return Err(err),
        }
    }
    Ok(false)
}

pub fn append(agent: AgentId, records: &[SignalRecord]) -> io::Result<bool> {
    append_at(&local_dir(), agent, records)
}

/// 입력 JSON에서 신호를 만들고 개인정보 필터를 통과한 레코드만 `signals.<agent>.jsonl`에 기록한다.
pub fn collect_and_append_at(
    local_root: &Path,
    agent: AgentId,
    kind: SignalKind,
    data: &Value,
    salt: &str,
    now_utc_iso: &str,
) -> io::Result<usize> {
    let built = build_signals(agent, kind, data, salt, now_utc_iso);
    let clean = filter_private_records(&built);
    if clean.is_empty() {
        return Ok(0);
    }
    let wrote = append_at(local_root, agent, &clean)?;
    Ok(if wrote { clean.len() } else { 0 })
}

pub fn read_at(local_root: &Path, agent: AgentId) -> Vec<SignalRecord> {
    let path = signal_file_at(local_root, agent);
    if is_link(&path) {
        return Vec::new();
    }
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.strip_prefix('\u{feff}').unwrap_or(line).trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(rec) = parse_signal_record(trimmed) {
            out.push(rec);
        }
    }
    out
}

pub fn read(agent: AgentId) -> Vec<SignalRecord> {
    read_at(&local_dir(), agent)
}

pub fn span_at(local_root: &Path, agent: AgentId) -> (usize, Option<String>, Option<String>) {
    let mut count = 0usize;
    let mut first: Option<(i64, String)> = None;
    let mut last: Option<(i64, String)> = None;
    for rec in read_at(local_root, agent) {
        let Some(secs) = parse_utc_timestamp_secs(&rec.ts) else {
            continue;
        };
        count += 1;
        if first.as_ref().is_none_or(|(min_s, _)| secs < *min_s) {
            first = Some((secs, rec.ts.clone()));
        }
        if last.as_ref().is_none_or(|(max_s, _)| secs > *max_s) {
            last = Some((secs, rec.ts));
        }
    }
    (count, first.map(|(_, s)| s), last.map(|(_, s)| s))
}

pub fn span(agent: AgentId) -> (usize, Option<String>, Option<String>) {
    span_at(&local_dir(), agent)
}

fn prune_single_file(target: &Path, cutoff_secs: i64) -> io::Result<usize> {
    if is_link(target) || path_link_count(target)? > 1 {
        return Ok(0);
    }
    let raw = fs::read(target)?;
    let mut kept_bytes = Vec::with_capacity(raw.len());
    let mut total_lines = 0usize;
    let mut kept_lines = 0usize;

    for slice in raw.split_inclusive(|&b| b == b'\n') {
        total_lines += 1;
        let keep = match std::str::from_utf8(slice) {
            Ok(line_str) => {
                let trimmed = line_str.strip_prefix('\u{feff}').unwrap_or(line_str).trim();
                match serde_json::from_str::<Value>(trimmed)
                    .ok()
                    .and_then(|v| v.get("ts").and_then(Value::as_str).map(str::to_owned))
                    .and_then(|ts| parse_utc_timestamp_secs(&ts))
                {
                    Some(ts_secs) => ts_secs >= cutoff_secs,
                    None => true,
                }
            }
            Err(_) => true,
        };
        if keep {
            kept_lines += 1;
            kept_bytes.extend_from_slice(slice);
        }
    }

    if kept_lines == total_lines {
        return Ok(0);
    }
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "signals.jsonl".to_string());
    let temp = target.with_file_name(format!("{file_name}.{}.tmp", std::process::id()));
    let res = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temp)
        .and_then(|mut f| {
            f.write_all(&kept_bytes)?;
            f.sync_all()
        })
        .and_then(|()| replace_file(&temp, target));
    if res.is_err() {
        let _ = fs::remove_file(&temp);
        return res.map(|()| 0);
    }
    Ok(total_lines - kept_lines)
}

/// 60일(`days`) 이전 신호 줄을 에이전트 신호 잠금 아래 원자 교체로 정리한다.
pub fn prune_at(local_root: &Path, now_secs: i64, days: u32) -> usize {
    let cutoff = now_secs - i64::from(days) * 86_400;
    let mut removed = 0usize;
    for agent in AgentId::ALL {
        let target = signal_file_at(local_root, agent);
        if !target.is_file() {
            continue;
        }
        let lock_path = signal_lock_at(local_root, agent);
        let Ok(_held) = acquire_lock(Some(&lock_path)) else {
            continue;
        };
        if let Ok(n) = prune_single_file(&target, cutoff) {
            removed += n;
        }
    }
    removed
}

pub fn prune(now_secs: i64, days: u32) -> usize {
    prune_at(&local_dir(), now_secs, days)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_under_signal_lock_skips_empty_and_prunes_expired_lines() {
        let dir = std::env::temp_dir().join(format!("clew-signals-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 빈 레코드 목록은 signals 폴더나 lock 파일을 생성하지 않아야 한다.
        assert!(!append_at(&dir, AgentId::Claude, &[]).unwrap());
        assert!(!dir.join("signals").exists());
        assert!(!dir.join("signals.claude.lock").exists());

        let old_rec = SignalRecord {
            v: 1,
            ts: "2026-01-01T00:00:00Z".into(),
            agent: AgentId::Claude,
            kind: SignalKind::TurnStart,
            proj: "0092cdce".into(),
            permission_mode: Some("plan".into()),
            termination_reason: None,
            execution_num: None,
            error_class: None,
        };
        let new_rec = SignalRecord {
            ts: "2026-04-01T00:00:00Z".into(),
            kind: SignalKind::TurnEnd,
            ..old_rec.clone()
        };

        assert!(append_at(&dir, AgentId::Claude, &[old_rec, new_rec]).unwrap());
        assert!(dir.join("signals.claude.lock").is_file());

        // 다른 핸들이 신호 잠금을 잡고 있으면 3회 재시도 뒤 조용히 false로 반환한다.
        let held = acquire_lock(Some(&dir.join("signals.claude.lock"))).unwrap();
        let extra = SignalRecord {
            ts: "2026-04-02T00:00:00Z".into(),
            v: 1,
            agent: AgentId::Claude,
            kind: SignalKind::TurnStart,
            proj: "0092cdce".into(),
            permission_mode: None,
            termination_reason: None,
            execution_num: None,
            error_class: None,
        };
        assert!(!append_at(&dir, AgentId::Claude, &[extra]).unwrap());
        drop(held);

        let (cnt, first, last) = span_at(&dir, AgentId::Claude);
        assert_eq!(cnt, 2);
        assert_eq!(first.as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(last.as_deref(), Some("2026-04-01T00:00:00Z"));

        let now_apr = parse_utc_timestamp_secs("2026-04-05T00:00:00Z").unwrap();
        assert_eq!(prune_at(&dir, now_apr, SIGNAL_RETENTION_DAYS), 1);
        assert_eq!(read_at(&dir, AgentId::Claude).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
