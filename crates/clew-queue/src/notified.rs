//! `<local_dir>/notified.<agent>.json` 알림 시각 · 제안 ID 관리 (`clew/core/notified.py` · V2-03 `notified`).
//! 훅 경로 쓰기이므로 재시도 대기 없이 형제 임시 파일(`<name>.<pid>.tmp`) 1회 원자 교체로 기록한다.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

use clew_contracts::{
    parse_notified_file, parse_utc_timestamp_secs, AgentId, NotifiedFile, NOTIFIED_MAX_BYTES,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::paths::notified_file;
use clew_platform::path_link_count;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Seen {
    pub last_secs: Option<i64>,
    pub last_iso: Option<String>,
    /// 마지막 알림 때 알렸던 제안 ID 집합 (`ids` 필드가 없던 구형 파일이면 `None`).
    pub ids: Option<BTreeSet<String>>,
}

impl Seen {
    pub const fn empty() -> Self {
        Self {
            last_secs: None,
            last_iso: None,
            ids: None,
        }
    }
}

/// 없거나 링크이거나 4KB 초과 · 손상된 파일은 `Seen::empty()`로 복구한다 (`notified.py:read`).
pub fn read_at(path: &Path) -> Seen {
    if is_link(path) {
        return Seen::empty();
    }
    let Ok(file) = File::open(path) else {
        return Seen::empty();
    };
    let mut buf = Vec::new();
    if file
        .take((NOTIFIED_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .is_err()
        || buf.len() > NOTIFIED_MAX_BYTES
    {
        return Seen::empty();
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return Seen::empty();
    };
    let trimmed = strip_bom(text);

    // 1) V2-03 정식 스키마(`NotifiedFile`) 우선 해석
    if let Ok(parsed) = parse_notified_file(trimmed) {
        let last_secs = parse_utc_timestamp_secs(&parsed.last);
        let ids = parsed.ids.map(|v| v.into_iter().collect());
        return Seen {
            last_secs,
            last_iso: last_secs.map(|_| parsed.last),
            ids,
        };
    }

    // 2) `ids` 배열 형식이 비표준인 구형 파일 호환 (`notified.py:38-41` 동일 의미)
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
        return Seen::empty();
    };
    if obj.get("v").and_then(Value::as_u64) != Some(1) {
        return Seen::empty();
    }
    let last_raw = obj.get("last").and_then(Value::as_str);
    let last_secs = last_raw.and_then(parse_utc_timestamp_secs);
    let last_iso = last_secs.and_then(|_| last_raw.map(str::to_owned));
    let ids = obj.get("ids").and_then(Value::as_array).and_then(|arr| {
        let mut set = BTreeSet::new();
        for item in arr {
            set.insert(item.as_str()?.to_string());
        }
        Some(set)
    });
    Seen {
        last_secs,
        last_iso,
        ids,
    }
}

pub fn read(agent: AgentId) -> Seen {
    read_at(&notified_file(agent))
}

/// 마지막 알림 시각(`now_utc_iso`)과 정렬된 제안 ID 목록을 재시도 대기 없이 1회 원자 교체로 기록한다.
pub fn write_last_at(path: &Path, now_utc_iso: &str, ids: &BTreeSet<String>) -> io::Result<()> {
    if is_link(path) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("알림 시각 파일이 링크라 쓰지 않는다: {}", path.display()),
        ));
    }
    if path_link_count(path)? > 1 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("하드링크된 알림 시각 파일 거부: {}", path.display()),
        ));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if is_link(parent) {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    format!("알림 시각 부모 폴더가 링크다: {}", parent.display()),
                ));
            }
            fs::create_dir_all(parent)?;
        }
    }

    let doc = NotifiedFile {
        v: 1,
        last: now_utc_iso.to_string(),
        ids: Some(ids.iter().cloned().collect()),
        extra: BTreeMap::new(),
    };
    doc.validate()
        .map_err(|e| io::Error::new(ErrorKind::InvalidInput, e.to_string()))?;
    let mut payload =
        serde_json::to_vec(&doc).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;
    payload.push(b'\n');

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "notified.json".to_string());
    let temp = path.with_file_name(format!("{file_name}.{}.tmp", std::process::id()));
    if is_link(&temp) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("임시 알림 파일이 링크다: {}", temp.display()),
        ));
    }

    let res = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temp)
        .and_then(|mut f| f.write_all(&payload))
        .and_then(|()| fs::rename(&temp, path));
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

pub fn write_last(agent: AgentId, now_utc_iso: &str, ids: &BTreeSet<String>) -> io::Result<()> {
    write_last_at(&notified_file(agent), now_utc_iso, ids)
}
