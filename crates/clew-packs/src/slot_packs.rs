//! V8-08 슬롯 설치(`install_mode == "slot"`) 활성 슬롯의 `packs/` 번들 경로 조회.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_contracts::{is_valid_slot_version, InstallMode, SLOT_CURRENT_FILE_NAME};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::runtime::read_runtime_at;

const MAX_CURRENT_TXT_BYTES: usize = 256;

/// `<home>/.clew/app/current.txt`를 링크 거부 · 단일 줄 버전 형식으로 검증해 읽는다.
pub fn read_valid_current_slot_version_at(home: &Path) -> Result<String, String> {
    let clew_dir = home.join(".clew");
    let app_dir = clew_dir.join("app");
    let current_path = app_dir.join(SLOT_CURRENT_FILE_NAME);
    if is_link(&clew_dir) || is_link(&app_dir) || is_link(&current_path) {
        return Err(format!(
            "current.txt 또는 상위 폴더가 링크 · 정션이다: {}",
            current_path.display()
        ));
    }
    let file = File::open(&current_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "~/.clew/app/current.txt가 없다".to_string()
        } else {
            format!("current.txt 읽기 실패: {e}")
        }
    })?;
    let mut buf = Vec::new();
    file.take((MAX_CURRENT_TXT_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("current.txt 읽기 실패: {e}"))?;
    if buf.len() > MAX_CURRENT_TXT_BYTES {
        return Err("~/.clew/app/current.txt 형식이 틀렸다".to_string());
    }
    let raw = std::str::from_utf8(&buf)
        .map_err(|_| "~/.clew/app/current.txt 형식이 틀렸다".to_string())?;
    let trimmed = strip_bom(raw).trim_matches(['\r', '\n']);
    if trimmed.is_empty() || trimmed.contains(['\r', '\n']) || !is_valid_slot_version(trimmed) {
        return Err("~/.clew/app/current.txt 형식이 틀렸다".to_string());
    }
    Ok(trimmed.to_string())
}

/// `runtime.json`의 `install_mode == "slot"`일 때 `current.txt`가 가리키는 슬롯의 `packs/` 폴더를 돌려준다.
pub fn active_slot_packs_root_at(home: &Path) -> Option<PathBuf> {
    let rt = read_runtime_at(&home.join(".clew").join("runtime.json"));
    if rt.install_mode != Some(InstallMode::Slot) {
        return None;
    }
    let ver = read_valid_current_slot_version_at(home).ok()?;
    let slot_dir = home.join(".clew").join("app").join(&ver);
    if is_link(&slot_dir) || !slot_dir.is_dir() {
        return None;
    }
    let packs_dir = slot_dir.join("packs");
    if is_link(&packs_dir) || !fs::metadata(&packs_dir).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    Some(packs_dir)
}
