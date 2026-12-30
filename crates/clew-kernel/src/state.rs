//! `<local_dir>/state.json` 세션 수집 상태 읽기 · 쓰기 (`clew/core/state.py` · V2-03 `state` 스키마).
//! 훅은 읽기(`collection`, `collecting`, `read_salt`, `read_pause`, `read_consent`)만 호출하며,
//! 쓰기 경로는 손상된 파일에서 `{"pause": true}`를 병합해 일시 중지가 풀리지 않게 한다.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

use clew_contracts::serde_json::{self, Map, Value};
use clew_contracts::{is_utc_timestamp, ConsentRecord, ConsentValue, StateFile};
use clew_platform::{path_link_count, random_hex, replace_file};

use crate::atomic::{is_link, strip_bom};
use crate::clock::now_utc_iso;
use crate::paths::state_file;

pub const STATE_MAX_BYTES: usize = 65_536;

enum RawStateLoad {
    Missing,
    Corrupt,
    Object(Map<String, Value>),
}

fn is_valid_salt(raw: &str) -> bool {
    raw.len() == 32 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn load_raw_at(path: &Path) -> io::Result<RawStateLoad> {
    if is_link(path) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("state.json이 링크다: {}", path.display()),
        ));
    }
    let file = match File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(RawStateLoad::Missing),
        Err(err) => return Err(err),
    };
    let mut buf = Vec::new();
    file.take((STATE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)?;
    if buf.len() > STATE_MAX_BYTES {
        return Ok(RawStateLoad::Corrupt);
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return Ok(RawStateLoad::Corrupt);
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(strip_bom(text)) else {
        return Ok(RawStateLoad::Corrupt);
    };
    Ok(RawStateLoad::Object(map))
}

fn load_or_empty_at(path: &Path) -> Map<String, Value> {
    match load_raw_at(path) {
        Ok(RawStateLoad::Object(map)) => map,
        _ => Map::new(),
    }
}

fn load_for_write_at(path: &Path) -> io::Result<Map<String, Value>> {
    match load_raw_at(path)? {
        RawStateLoad::Missing => Ok(Map::new()),
        RawStateLoad::Corrupt => {
            let mut map = Map::new();
            map.insert("pause".to_string(), Value::Bool(true));
            Ok(map)
        }
        RawStateLoad::Object(map) => Ok(map),
    }
}

fn write_map_at(path: &Path, map: &Map<String, Value>) -> io::Result<()> {
    if is_link(path) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("state.json이 링크다: {}", path.display()),
        ));
    }
    if path_link_count(path)? > 1 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("하드링크된 state.json은 쓰지 않는다: {}", path.display()),
        ));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if is_link(parent) {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    format!("state.json 부모 폴더가 링크다: {}", parent.display()),
                ));
            }
            fs::create_dir_all(parent)?;
        }
    }
    let serialized = serde_json::to_vec(&Value::Object(map.clone()))
        .map_err(|e| io::Error::new(ErrorKind::InvalidData, e.to_string()))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "state.json".to_string());
    let temp = path.with_file_name(format!("{file_name}.{}.tmp", std::process::id()));
    if is_link(&temp) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("임시 파일 경로가 링크다: {}", temp.display()),
        ));
    }
    let res = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temp)
        .and_then(|mut f| {
            f.write_all(&serialized)?;
            f.sync_all()
        })
        .and_then(|()| replace_file(&temp, path));
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

fn consent_in_map(map: &Map<String, Value>) -> Option<ConsentRecord> {
    let obj = map.get("consent")?.as_object()?;
    let value = match obj.get("value")?.as_str()? {
        "yes" => ConsentValue::Yes,
        "no" => ConsentValue::No,
        _ => return None,
    };
    let at = obj.get("at")?.as_str()?;
    if !is_utc_timestamp(at) {
        return None;
    }
    Some(ConsentRecord {
        value,
        at: at.to_string(),
    })
}

pub fn read_state_strict_at(path: &Path) -> Result<StateFile, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > STATE_MAX_BYTES {
        return Err(format!("{}: 64KB 상한 초과", path.display()));
    }
    let text = std::str::from_utf8(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    clew_contracts::parse_state_file(strip_bom(text)).map_err(|e| e.to_string())
}

pub fn read_salt_at(path: &Path) -> Option<String> {
    let map = load_or_empty_at(path);
    map.get("salt")
        .and_then(Value::as_str)
        .filter(|s| is_valid_salt(s))
        .map(str::to_owned)
}

pub fn read_salt() -> Option<String> {
    read_salt_at(&state_file())
}

pub fn read_pause_at(path: &Path) -> bool {
    match load_raw_at(path) {
        Ok(RawStateLoad::Missing) => false,
        Ok(RawStateLoad::Object(map)) => {
            !matches!(map.get("pause"), None | Some(Value::Bool(false)))
        }
        Ok(RawStateLoad::Corrupt) | Err(_) => true,
    }
}

pub fn read_pause() -> bool {
    read_pause_at(&state_file())
}

pub fn read_consent_at(path: &Path) -> Option<ConsentRecord> {
    consent_in_map(&load_or_empty_at(path))
}

pub fn read_consent() -> Option<ConsentRecord> {
    read_consent_at(&state_file())
}

/// `state.json`을 단 1번만 읽어 `(동의 기록, 일시 중지 여부)`를 함께 돌려준다.
pub fn read_consent_and_pause_at(path: &Path) -> (Option<ConsentRecord>, bool) {
    match load_raw_at(path) {
        Ok(RawStateLoad::Missing) => (None, false),
        Ok(RawStateLoad::Object(map)) => {
            let consent = consent_in_map(&map);
            let paused = !matches!(map.get("pause"), None | Some(Value::Bool(false)));
            (consent, paused)
        }
        Ok(RawStateLoad::Corrupt) | Err(_) => (None, true),
    }
}

/// 훅 시간 예산을 위해 `state.json`을 단 1번만 읽어 `(수집 활성 여부, 유효한 salt)`를 돌려준다.
pub fn collection_at(path: &Path) -> (bool, Option<String>) {
    let map = load_or_empty_at(path);
    let Some(consent) = consent_in_map(&map) else {
        return (false, None);
    };
    let unpaused = matches!(map.get("pause"), None | Some(Value::Bool(false)));
    if consent.value != ConsentValue::Yes || !unpaused {
        return (false, None);
    }
    let salt = map
        .get("salt")
        .and_then(Value::as_str)
        .filter(|s| is_valid_salt(s))
        .map(str::to_owned);
    (true, salt)
}

pub fn collection() -> (bool, Option<String>) {
    collection_at(&state_file())
}

pub fn collecting_at(path: &Path) -> bool {
    collection_at(path).0
}

pub fn collecting() -> bool {
    collection().0
}

pub fn ensure_salt_at(path: &Path) -> io::Result<bool> {
    let mut map = load_for_write_at(path)?;
    if map
        .get("salt")
        .and_then(Value::as_str)
        .is_some_and(is_valid_salt)
    {
        return Ok(false);
    }
    map.insert("salt".to_string(), Value::String(random_hex(16)?));
    write_map_at(path, &map)?;
    Ok(true)
}

pub fn ensure_salt() -> io::Result<bool> {
    ensure_salt_at(&state_file())
}

pub fn new_salt_at(path: &Path) -> io::Result<()> {
    let mut map = load_for_write_at(path)?;
    map.insert("salt".to_string(), Value::String(random_hex(16)?));
    write_map_at(path, &map)
}

pub fn new_salt() -> io::Result<()> {
    new_salt_at(&state_file())
}

pub fn set_pause_at(path: &Path, on: bool) -> io::Result<()> {
    let mut map = load_for_write_at(path)?;
    map.insert("pause".to_string(), Value::Bool(on));
    write_map_at(path, &map)
}

pub fn set_pause(on: bool) -> io::Result<()> {
    set_pause_at(&state_file(), on)
}

pub fn set_consent_at(
    path: &Path,
    value: ConsentValue,
    at_utc_iso: Option<&str>,
) -> io::Result<()> {
    let stamp = match at_utc_iso {
        Some(ts) if is_utc_timestamp(ts) => ts.to_string(),
        Some(bad) => {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("consent 시각 형식이 올바르지 않음: {bad}"),
            ))
        }
        None => now_utc_iso(),
    };
    let mut map = load_for_write_at(path)?;
    let record = ConsentRecord { value, at: stamp };
    let val = serde_json::to_value(record)
        .map_err(|e| io::Error::new(ErrorKind::InvalidData, e.to_string()))?;
    map.insert("consent".to_string(), val);
    write_map_at(path, &map)
}

pub fn set_consent(value: ConsentValue, at_utc_iso: Option<&str>) -> io::Result<()> {
    set_consent_at(&state_file(), value, at_utc_iso)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_preserves_unknown_keys_and_defaults_corrupt_to_paused() {
        let dir = std::env::temp_dir().join(format!("clew-kern-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");

        // 파일 미존재: 수집 꺼짐, pause는 false
        assert_eq!(collection_at(&path), (false, None));
        assert!(!read_pause_at(&path));

        // 손상된 파일에서 ensure_salt를 부르면 pause=true가 기본 병합된다.
        fs::write(&path, b"{broken-json").unwrap();
        assert!(read_pause_at(&path));
        assert!(ensure_salt_at(&path).unwrap());
        assert!(read_pause_at(&path));
        let salt1 = read_salt_at(&path).expect("32자 salt 생성");
        assert!(!ensure_salt_at(&path).unwrap());

        // 모르는 최상위 키 보존 + 동의 기록 + 일시 중지 해제
        fs::write(
            &path,
            format!(r#"{{"salt":"{salt1}","pause":true,"future_key":99}}"#),
        )
        .unwrap();
        set_consent_at(&path, ConsentValue::Yes, Some("2026-12-27T00:00:00Z")).unwrap();
        assert_eq!(collection_at(&path), (false, None));
        set_pause_at(&path, false).unwrap();
        assert_eq!(collection_at(&path), (true, Some(salt1)));

        let strict = read_state_strict_at(&path).expect("V2-03 스키마 통과");
        assert_eq!(strict.extra.get("future_key"), Some(&Value::from(99)));

        let _ = fs::remove_dir_all(&dir);
    }
}
