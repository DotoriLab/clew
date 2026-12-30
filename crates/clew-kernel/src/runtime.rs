//! `~/.clew/runtime.json` 읽고-고치고-쓰기 (`clew/core/runtime.py` · V2-03 `runtime` 스키마 5규칙).
//! 1) `~/.clew/clew.lock` 획득 → 2) 기존 파일 읽기(없거나 손상 시 `{}`) →
//! 3) 소유 키만 변경 → 4) 모르는 키 보존 → 5) 백업 없이 원자 교체.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use clew_contracts::serde_json::{self, Value};
use clew_contracts::{parse_runtime_file, ContractError, InstallMode, RuntimeFile};

use crate::atomic::{is_link, strip_bom, write_atomic_bytes};
use crate::lock::{acquire, HeldLock, KernelLockError};
use crate::paths::{lock_file, runtime_file};

pub const RUNTIME_MAX_BYTES: usize = 65_536;

#[derive(Debug)]
pub enum RuntimeError {
    Lock(KernelLockError),
    Contract(ContractError),
    Io(io::Error),
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lock(e) => write!(f, "{e}"),
            Self::Contract(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "runtime.json I/O 실패: {e}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

fn read_bounded_utf8(path: &Path) -> io::Result<String> {
    if is_link(path) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("runtime.json이 링크다: {}", path.display()),
        ));
    }
    let file = File::open(path)?;
    let mut buf = Vec::new();
    file.take((RUNTIME_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)?;
    if buf.len() > RUNTIME_MAX_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "runtime.json이 64KB를 초과함",
        ));
    }
    String::from_utf8(buf).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))
}

fn parse_string_vec(val: &Value) -> Option<Vec<String>> {
    let arr = val.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(item.as_str()?.to_string());
    }
    Some(out)
}

fn parse_resilient_runtime(text: &str) -> RuntimeFile {
    let trimmed = strip_bom(text);
    if let Ok(valid) = serde_json::from_str::<RuntimeFile>(trimmed) {
        return valid;
    }
    let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(trimmed) else {
        return RuntimeFile::default();
    };
    let mut rt = RuntimeFile::default();
    if let Some(v) = map.remove("path_added") {
        rt.path_added = v.as_bool();
    }
    if let Some(v) = map.remove("vault_files") {
        rt.vault_files = parse_string_vec(&v);
    }
    if let Some(v) = map.remove("made_dirs") {
        rt.made_dirs = parse_string_vec(&v);
    }
    if let Some(v) = map.remove("bin_hashes") {
        if let Some(obj) = v.as_object() {
            let mut hashes = std::collections::BTreeMap::new();
            for (k, val) in obj {
                if let Some(hex) = val.as_str() {
                    hashes.insert(k.clone(), hex.to_string());
                }
            }
            rt.bin_hashes = Some(hashes);
        }
    }
    if let Some(v) = map.remove("dev_repo_root") {
        rt.dev_repo_root = v.as_str().map(str::to_owned);
    }
    if let Some(v) = map.remove("install_mode") {
        rt.install_mode = match v.as_str() {
            Some("local") => Some(InstallMode::Local),
            Some("dev") => Some(InstallMode::Dev),
            _ => None,
        };
    }
    rt.extra = map.into_iter().collect();
    rt
}

/// 없거나 깨진 `runtime.json`은 빈 `RuntimeFile`로 돌려준다 (`runtime.py:read_runtime` 동일).
pub fn read_runtime_at(path: &Path) -> RuntimeFile {
    match read_bounded_utf8(path) {
        Ok(text) => parse_resilient_runtime(&text),
        Err(_) => RuntimeFile::default(),
    }
}

pub fn read_runtime() -> RuntimeFile {
    read_runtime_at(&runtime_file())
}

/// `doctor` 진단용 엄격 계약 검증 읽기 (`RuntimeFile::validate` 수행).
pub fn read_runtime_strict_at(path: &Path) -> Result<RuntimeFile, RuntimeError> {
    let text = read_bounded_utf8(path).map_err(RuntimeError::Io)?;
    parse_runtime_file(strip_bom(&text)).map_err(RuntimeError::Contract)
}

pub fn read_runtime_strict() -> Result<RuntimeFile, RuntimeError> {
    read_runtime_strict_at(&runtime_file())
}

pub fn save_runtime_at_unlocked(path: &Path, data: &RuntimeFile) -> Result<(), RuntimeError> {
    data.validate().map_err(RuntimeError::Contract)?;
    let mut bytes = serde_json::to_vec(data)
        .map_err(|e| RuntimeError::Contract(ContractError::Json(e.to_string())))?;
    bytes.push(b'\n');
    write_atomic_bytes(path, &bytes, false).map_err(RuntimeError::Io)
}

/// 이미 `HeldLock`을 보유한 호출자가 같은 프로세스 재잠금 충돌 없이 읽고-고치고-쓰기를 수행한다.
pub fn update_runtime_with_lock_at<F>(
    _held: &HeldLock,
    path: &Path,
    mutator: F,
) -> Result<RuntimeFile, RuntimeError>
where
    F: FnOnce(&mut RuntimeFile),
{
    let mut current = read_runtime_at(path);
    mutator(&mut current);
    save_runtime_at_unlocked(path, &current)?;
    Ok(current)
}

pub fn update_runtime_with_lock<F>(held: &HeldLock, mutator: F) -> Result<RuntimeFile, RuntimeError>
where
    F: FnOnce(&mut RuntimeFile),
{
    update_runtime_with_lock_at(held, &runtime_file(), mutator)
}

/// V2-03 5규칙(`clew.lock` 획득 → 읽기 → 소유 키 갱신 → 모르는 키 보존 → 백업 없는 원자 교체)을 수행한다.
pub fn update_runtime_at<F>(
    path: &Path,
    lock_path: &Path,
    mutator: F,
) -> Result<RuntimeFile, RuntimeError>
where
    F: FnOnce(&mut RuntimeFile),
{
    if let Some(parent) = lock_path.parent() {
        if !parent.as_os_str().is_empty() && !is_link(parent) {
            fs::create_dir_all(parent).map_err(RuntimeError::Io)?;
        }
    }
    let held = acquire(Some(lock_path)).map_err(RuntimeError::Lock)?;
    update_runtime_with_lock_at(&held, path, mutator)
}

pub fn update_runtime<F>(mutator: F) -> Result<RuntimeFile, RuntimeError>
where
    F: FnOnce(&mut RuntimeFile),
{
    update_runtime_at(&runtime_file(), &lock_file(), mutator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rmw_preserves_unknown_keys_and_recovers_from_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("clew-kern-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let rt_path = dir.join("runtime.json");
        let lk_path = dir.join("clew.lock");

        // 초기 파일에 모르는 키와 구 버전 python 키가 함께 있는 상태 (모르는 키 보존 확인)
        fs::write(
            &rt_path,
            r#"{"python":"C:/Python312/python.exe","unknown_str":"keep-me","unknown_obj":{"a":1}}"#,
        )
        .unwrap();

        let updated = update_runtime_at(&rt_path, &lk_path, |rt| {
            rt.path_added = Some(true);
            rt.dev_repo_root = Some("D:/Work/clew".to_string());
        })
        .expect("rmw update");

        assert_eq!(
            updated.extra.get("python"),
            Some(&Value::from("C:/Python312/python.exe"))
        );
        assert_eq!(updated.path_added, Some(true));
        assert_eq!(updated.dev_repo_root.as_deref(), Some("D:/Work/clew"));
        assert_eq!(
            updated.extra.get("unknown_str"),
            Some(&Value::from("keep-me"))
        );

        let strict = read_runtime_strict_at(&rt_path).expect("strict validate");
        assert_eq!(strict, updated);
        assert!(!dir.join(".runtime.json.clew-bak").exists());

        // 손상된 파일은 빈 객체로 복구 후 새 키를 기록한다.
        fs::write(&rt_path, b"{corrupt").unwrap();
        let recovered = update_runtime_at(&rt_path, &lk_path, |rt| {
            rt.install_mode = Some(InstallMode::Local);
        })
        .expect("recover update");
        assert_eq!(recovered.install_mode, Some(InstallMode::Local));
        assert!(recovered.extra.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
