//! `clew pending` 대기열 원본 조회 · 터미널 출력 정화 · 잠금(`clew.lock`) 안 만료 정리 쓰기
//! (`clew/core/pending.py` · `clew/commands/pending.py` 대응, V4-09).

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clew_contracts::parse_utc_timestamp_secs;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::queue_clean::{
    clean_stale_pending_artifacts_under_lock, clean_stale_pending_artifacts_unlocked,
    remove_unlinked_file, run_under_clew_lock, run_under_existing_lock_or_if_absent,
};
use clew_kernel::{HeldLock, KernelLockError};
use serde_json::{Map, Value};

use crate::pending::{EXPIRE_DAYS, PENDING_FILE_MAX_BYTES};

pub const TMP_STALE_SECS: i64 = 300;
pub const INBOX_STALE_SECS: i64 = 86_400;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CleanupStats {
    pub expired: usize,
    pub tmp: usize,
    pub inbox: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPendingEntry {
    pub map: Map<String, Value>,
}

#[derive(Debug)]
pub enum RawLoadError {
    NotFound,
    Value(String),
    Io(io::Error),
}

impl fmt::Display for RawLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("제안 파일이 없다"),
            Self::Value(msg) => f.write_str(msg),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for RawLoadError {}

/// Python `repr(s)`와 동일하게 단일 따옴표 기준 문자열 리터럴을 만든다 (`f"{proposal_id!r}"` 대응).
pub fn python_str_repr(s: &str) -> String {
    let use_double = s.contains('\'') && !s.contains('"');
    let quote = if use_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if !is_python_printable_char(c) => {
                let code = c as u32;
                if code <= 0xFF {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xFFFF {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python `ch.isprintable()`과 동일한 출력 가능 문자 판정 (ASCII 공백 `0x20`만 출력 가능, 제어·포맷·구분자 제외).
pub fn is_python_printable_char(ch: char) -> bool {
    if ch == ' ' {
        return true;
    }
    if ch.is_control() || ch.is_whitespace() {
        return false;
    }
    let cp = ch as u32;
    !matches!(
        cp,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x206F
            | 0xE000..=0xF8FF
            | 0xFDD0..=0xFDEF
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
            | 0xF0000..=0xFFFFD
            | 0x100000..=0x10FFFD
    ) && (cp & 0xFFFE) != 0xFFFE
}

/// 터미널 제어·비가시 문자를 `'?'`로 치환한다 (`commands/pending.py:shown`).
pub fn sanitize_printable_shown(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if is_python_printable_char(ch) {
                ch
            } else {
                '?'
            }
        })
        .collect()
}

fn value_as_python_str(val: Option<&Value>) -> String {
    match val {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "None".to_string(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

impl RawPendingEntry {
    pub fn shown_field(&self, field: &str) -> String {
        sanitize_printable_shown(&value_as_python_str(self.map.get(field)))
    }

    pub fn is_snoozed(&self, now_secs: i64) -> bool {
        self.map
            .get("snoozed_until")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
            .is_some_and(|until| until > now_secs)
    }

    pub fn is_expired(&self, now_secs: i64) -> bool {
        self.map
            .get("created")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
            .is_some_and(|created| now_secs - created > i64::from(EXPIRE_DAYS) * 86_400)
    }

    pub fn payload(&self) -> Option<&Value> {
        self.map.get("payload")
    }
}

fn list_sorted_json_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    if is_link(dir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("pending 폴더가 링크·정션이다: {}", dir.display()),
        ));
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("json") && !is_link(p) && p.is_file()
        })
        .collect();
    files.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    Ok(files)
}

fn read_raw_json_object(path: &Path) -> Result<Map<String, Value>, RawLoadError> {
    if is_link(path) {
        return Err(RawLoadError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("제안 파일이 링크다: {}", path.display()),
        )));
    }
    let file = match File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(RawLoadError::NotFound),
        Err(err) => return Err(RawLoadError::Io(err)),
    };
    let mut buf = Vec::new();
    file.take((PENDING_FILE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(RawLoadError::Io)?;
    if buf.len() > PENDING_FILE_MAX_BYTES {
        return Err(RawLoadError::Value(
            "제안 파일이 64KB를 넘는다.".to_string(),
        ));
    }
    let text = std::str::from_utf8(&buf).map_err(|e| RawLoadError::Value(e.to_string()))?;
    match serde_json::from_str::<Value>(strip_bom(text)) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(RawLoadError::Value(
            "제안 파일의 최상위는 객체여야 한다.".to_string(),
        )),
        Err(e) => Err(RawLoadError::Value(e.to_string())),
    }
}

fn read_raw_v1(path: &Path) -> Option<RawPendingEntry> {
    let stem = path.file_stem()?.to_str()?;
    let map = read_raw_json_object(path).ok()?;
    let v_ok = map.get("v").and_then(Value::as_i64) == Some(1);
    let id_ok = map.get("id").and_then(Value::as_str) == Some(stem);
    (v_ok && id_ok).then_some(RawPendingEntry { map })
}

/// `pending_dir`에서 `(v == 1 유효 항목 목록, 읽지 못한 *.json 파일 수)`를 한 번에 읽는다 (`pending.py:list_queue` + `count_queue`).
pub fn list_raw_v1_at(pending_dir: &Path) -> io::Result<(Vec<RawPendingEntry>, usize)> {
    let files = list_sorted_json_files(pending_dir)?;
    let total = files.len();
    let entries: Vec<RawPendingEntry> = files.iter().filter_map(|p| read_raw_v1(p)).collect();
    let unreadable = total.saturating_sub(entries.len());
    Ok((entries, unreadable))
}

/// Python `RULE_ID_RE = re.compile(r"[0-9]{8}T[0-9]{6}Z-[0-9a-f]{6}")`와 바이트 단위로 동일한 형식 검사.
pub fn matches_rule_id_regex(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 23
        && b[8] == b'T'
        && b[15] == b'Z'
        && b[16] == b'-'
        && b[0..8].iter().all(u8::is_ascii_digit)
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[17..23]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

/// `pending --show <id>`용 단일 제안 파일 로더 (`pending.py:load`).
pub fn load_raw_at(pending_dir: &Path, proposal_id: &str) -> Result<RawPendingEntry, RawLoadError> {
    if !matches_rule_id_regex(proposal_id) {
        return Err(RawLoadError::Value(format!(
            "제안 id 형식이 틀렸다: {}",
            python_str_repr(proposal_id)
        )));
    }
    let path = pending_dir.join(format!("{proposal_id}.json"));
    read_raw_json_object(&path).map(|map| RawPendingEntry { map })
}

fn remove_expired_entries(pending_dir: &Path, now_secs: i64) -> io::Result<usize> {
    let mut expired = 0usize;
    for path in list_sorted_json_files(pending_dir)? {
        if read_raw_v1(&path).is_some_and(|entry| entry.is_expired(now_secs))
            && remove_unlinked_file(&path)
        {
            expired += 1;
        }
    }
    Ok(expired)
}

/// 잠금 없이 만료 제안(30일+), 노후 `*.json.*.tmp`(300초+), 노후 `inbox/*.json`(86400초+)을 정리한다 (`pending.py:cleanup`).
pub fn cleanup_unlocked_at(pending_dir: &Path, now_secs: i64) -> io::Result<CleanupStats> {
    let inbox_dir = pending_dir.join("inbox");
    let expired = remove_expired_entries(pending_dir, now_secs)?;
    let (tmp, inbox) = clean_stale_pending_artifacts_unlocked(
        pending_dir,
        &inbox_dir,
        now_secs,
        TMP_STALE_SECS,
        INBOX_STALE_SECS,
    )?;
    Ok(CleanupStats {
        expired,
        tmp,
        inbox,
    })
}

/// 이미 보유한 `clew.lock`(`HeldLock`) 안에서 대기열을 정리한다.
pub fn cleanup_with_lock_at(
    held: &HeldLock,
    pending_dir: &Path,
    now_secs: i64,
) -> io::Result<CleanupStats> {
    let inbox_dir = pending_dir.join("inbox");
    let expired = remove_expired_entries(pending_dir, now_secs)?;
    let (tmp, inbox) = clean_stale_pending_artifacts_under_lock(
        held,
        pending_dir,
        &inbox_dir,
        now_secs,
        TMP_STALE_SECS,
        INBOX_STALE_SECS,
    )?;
    Ok(CleanupStats {
        expired,
        tmp,
        inbox,
    })
}

/// `clew.lock` 배타 잠금을 획득한 뒤 잠금 안에서 대기열을 정리한다 (`Busy` 시 `Err(KernelLockError::Busy)`).
pub fn acquire_and_cleanup_at(
    lock_path: &Path,
    pending_dir: &Path,
    now_secs: i64,
) -> Result<CleanupStats, String> {
    let inner = run_under_clew_lock(lock_path, |held| {
        cleanup_with_lock_at(held, pending_dir, now_secs)
    })
    .map_err(|e| e.to_string())?;
    inner.map_err(|e| e.to_string())
}

/// `clew pending` 명령용 정리: 기존 `clew.lock`이 있으면 잠금 안에서 정리하되,
/// 다른 명령이 `clew.lock`을 보유 중(`Busy`)이면 `pending` 조회를 막지 않고 정리를 건너뛰며,
/// `clew.lock` 파일이 아직 없으면 새 잠금 파일을 만들지 않고 정리한다.
pub fn cleanup_for_pending_cmd_at(
    lock_path: &Path,
    pending_dir: &Path,
    now_secs: i64,
) -> io::Result<Option<CleanupStats>> {
    match run_under_existing_lock_or_if_absent(
        lock_path,
        |held| cleanup_with_lock_at(held, pending_dir, now_secs),
        || cleanup_unlocked_at(pending_dir, now_secs),
    ) {
        Ok(Some(res)) => res.map(Some),
        Ok(None) => Ok(None),
        Err(KernelLockError::Linked(p)) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("잠금 파일이 링크다: {}", p.display()),
        )),
        Err(KernelLockError::Io(e)) => Err(e),
        Err(KernelLockError::Busy) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::acquire_lock;

    #[test]
    fn sanitizes_control_chars_cleans_expired_v1_only_and_honors_clew_lock() {
        assert_eq!(sanitize_printable_shown("a\x1b[2Jb\tc"), "a?[2Jb?c");
        assert_eq!(python_str_repr("../x"), "'../x'");

        let dir = std::env::temp_dir().join(format!("clew-queue-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pending = dir.join("pending");
        let inbox = pending.join("inbox");
        fs::create_dir_all(&inbox).unwrap();
        let lock_path = dir.join("clew.lock");

        let old_id = "20261101T000000Z-111111";
        let fresh_id = "20261203T000000Z-222222";
        let v2_id = "20260101T000000Z-333333";
        fs::write(
            pending.join(format!("{old_id}.json")),
            format!(
                r#"{{"v":1,"id":"{old_id}","created":"2026-11-01T00:00:00Z","summary":"old"}}"#
            ),
        )
        .unwrap();
        fs::write(
            pending.join(format!("{fresh_id}.json")),
            format!(
                r#"{{"v":1,"id":"{fresh_id}","created":"2026-12-03T00:00:00Z","summary":"a\u001b[2Jb"}}"#
            ),
        )
        .unwrap();
        fs::write(
            pending.join(format!("{v2_id}.json")),
            format!(r#"{{"v":2,"id":"{v2_id}","created":"2026-01-01T00:00:00Z"}}"#),
        )
        .unwrap();

        let now_secs = parse_utc_timestamp_secs("2026-12-04T08:00:00Z").unwrap();
        let stats = acquire_and_cleanup_at(&lock_path, &pending, now_secs).unwrap();
        assert_eq!(stats.expired, 1);
        assert!(!pending.join(format!("{old_id}.json")).exists());
        assert!(pending.join(format!("{fresh_id}.json")).exists());
        assert!(pending.join(format!("{v2_id}.json")).exists());

        let (entries, unreadable) = list_raw_v1_at(&pending).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(unreadable, 1);
        assert_eq!(entries[0].shown_field("summary"), "a?[2Jb");

        // 다른 프로세스가 clew.lock을 잡고 있으면 pending 명령용 정리는 Busy로 실패하지 않고 None을 돌려준다.
        let held = acquire_lock(Some(&lock_path)).unwrap();
        assert!(cleanup_for_pending_cmd_at(&lock_path, &pending, now_secs)
            .unwrap()
            .is_none());
        drop(held);

        let _ = fs::remove_dir_all(&dir);
    }
}
