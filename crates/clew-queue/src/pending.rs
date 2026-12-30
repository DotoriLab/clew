//! `~/.clew/pending/<id>.json` 대기열 읽기 및 만료·스누즈 판정 (`clew/core/pending.py` · V2-03 `pending_queue`).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_contracts::{
    parse_pending_entry, parse_utc_timestamp_secs, PendingEntry, PENDING_QUEUE_CAP,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::paths::pending_dir;
use clew_kernel::rule_file::is_valid_rule_id;

pub const QUEUE_CAP: usize = PENDING_QUEUE_CAP;
pub const EXPIRE_DAYS: u32 = 30;
pub const SNOOZE_MAX_DAYS: u32 = 30;
pub const PENDING_FILE_MAX_BYTES: usize = 65_536;

fn sorted_json_files(dir: &Path) -> Vec<PathBuf> {
    if is_link(dir) || !dir.is_dir() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("json") && !is_link(p) && p.is_file()
        })
        .collect();
    files.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    files
}

fn read_v1_entry(path: &Path) -> Option<PendingEntry> {
    let stem = path.file_stem()?.to_str()?;
    if !is_valid_rule_id(stem) {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take((PENDING_FILE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > PENDING_FILE_MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&buf).ok()?;
    let entry = parse_pending_entry(strip_bom(text)).ok()?;
    (entry.v == 1 && entry.id == stem).then_some(entry)
}

pub fn count_queue_at(dir: &Path) -> usize {
    sorted_json_files(dir).len()
}

pub fn count_queue() -> usize {
    count_queue_at(&pending_dir())
}

/// 정렬된 앞쪽 `limit`개 파일만 열어 유효한 `v == 1` 대기 항목 목록을 돌려준다 (`pending.py:list_queue`).
pub fn list_queue_at(dir: &Path, limit: Option<usize>) -> Vec<PendingEntry> {
    let files = sorted_json_files(dir);
    let slice = match limit {
        Some(n) => &files[..n.min(files.len())],
        None => &files[..],
    };
    slice.iter().filter_map(|p| read_v1_entry(p)).collect()
}

pub fn list_queue(limit: Option<usize>) -> Vec<PendingEntry> {
    list_queue_at(&pending_dir(), limit)
}

pub fn load_at(dir: &Path, proposal_id: &str) -> Result<PendingEntry, String> {
    if !is_valid_rule_id(proposal_id) {
        return Err(format!("제안 id 형식이 틀렸다: {proposal_id:?}"));
    }
    let path = dir.join(format!("{proposal_id}.json"));
    if is_link(&path) {
        return Err(format!("제안 파일이 링크다: {}", path.display()));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > PENDING_FILE_MAX_BYTES {
        return Err(format!("{}: 64KB 상한 초과", path.display()));
    }
    let text = std::str::from_utf8(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let entry = parse_pending_entry(strip_bom(text)).map_err(|e| e.to_string())?;
    if entry.id != proposal_id {
        return Err(format!(
            "제안 파일 id 불일치: 파일={proposal_id}, 내용={}",
            entry.id
        ));
    }
    Ok(entry)
}

pub fn load(proposal_id: &str) -> Result<PendingEntry, String> {
    load_at(&pending_dir(), proposal_id)
}

pub fn is_snoozed(entry: &PendingEntry, now_secs: i64) -> bool {
    entry
        .snoozed_until
        .as_deref()
        .and_then(parse_utc_timestamp_secs)
        .is_some_and(|until| until > now_secs)
}

pub fn is_expired(entry: &PendingEntry, now_secs: i64) -> bool {
    parse_utc_timestamp_secs(&entry.created)
        .is_some_and(|created| now_secs - created > i64::from(EXPIRE_DAYS) * 86_400)
}
