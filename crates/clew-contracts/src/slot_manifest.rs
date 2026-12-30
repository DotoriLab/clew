//! V8-08 · V8-04 슬롯(`~/.clew/app/<ver>/`) 및 배포 묶음 `manifest.json` 순수 계약 타입 · 검증기.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::file_contracts::ensure_no_duplicate_json_keys;
use crate::schemas::{has_control_or_bidi, is_hex_any, is_hex_lower};
use crate::ContractError;

pub const SLOT_MANIFEST_NAME: &str = "manifest.json";
pub const SLOT_SHA256SUMS_NAME: &str = "SHA256SUMS";
pub const SLOT_CURRENT_FILE_NAME: &str = "current.txt";
pub const SLOT_PREVIOUS_FILE_NAME: &str = "previous.txt";
pub const SLOT_COMMITTED_MARKER_NAME: &str = ".committed";
pub const SLOT_BIN_STEMS: [&str; 4] = ["clew-hook", "clew-sh", "clew", "clew-ui"];

fn is_reserved_slot_name(ver: &str) -> bool {
    if ver.eq_ignore_ascii_case(SLOT_CURRENT_FILE_NAME)
        || ver.eq_ignore_ascii_case(SLOT_PREVIOUS_FILE_NAME)
        || ver.eq_ignore_ascii_case(SLOT_MANIFEST_NAME)
        || ver.eq_ignore_ascii_case(SLOT_SHA256SUMS_NAME)
    {
        return true;
    }
    let stem = ver.split('.').next().unwrap_or(ver);
    if stem.eq_ignore_ascii_case("CON")
        || stem.eq_ignore_ascii_case("PRN")
        || stem.eq_ignore_ascii_case("AUX")
        || stem.eq_ignore_ascii_case("NUL")
    {
        return true;
    }
    if stem.len() == 4 {
        let prefix = &stem[..3];
        let digit = stem.as_bytes()[3];
        if (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && matches!(digit, b'1'..=b'9')
        {
            return true;
        }
    }
    false
}

/// 슬롯 버전 문자열(`current.txt` · `app/<ver>/` 폴더명 · `<이름>.<옛 버전>.old` 접미사) 안전성 검증.
pub fn is_valid_slot_version(ver: &str) -> bool {
    let bytes = ver.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    if ver.contains("..")
        || ver.ends_with('.')
        || ver.ends_with(".new")
        || ver.ends_with(".old")
        || is_reserved_slot_name(ver)
    {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// 슬롯 `manifest.json`의 `files` 키(`bin/...` 또는 `packs/...` POSIX 상대 경로) 검증.
pub fn is_safe_slot_rel_path(rel: &str) -> bool {
    if rel.is_empty() || rel.len() > 240 || has_control_or_bidi(rel, false) {
        return false;
    }
    if rel.contains('\\') || rel.contains(':') || rel.starts_with('/') || rel.ends_with('/') {
        return false;
    }
    if !(rel.starts_with("bin/") || rel.starts_with("packs/")) {
        return false;
    }
    rel.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub fn slot_bin_rel_path(os: &str, stem: &str) -> String {
    if os == "windows" {
        format!("bin/{stem}.exe")
    } else {
        format!("bin/{stem}")
    }
}

/// `~/.clew/app/<ver>/manifest.json` 및 `xtask dist` 슬롯 묶음 매니페스트 계약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotManifest {
    pub v: u32,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub files: BTreeMap<String, String>,
    pub bin_hashes: BTreeMap<String, String>,
}

impl SlotManifest {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.v != 1 {
            return Err(ContractError::Validation(format!(
                "slot manifest.v는 1이어야 함: {}",
                self.v
            )));
        }
        if !is_valid_slot_version(&self.version) {
            return Err(ContractError::Validation(format!(
                "유효하지 않은 슬롯 version: {}",
                self.version
            )));
        }
        if self.os.trim().is_empty() || has_control_or_bidi(&self.os, false) {
            return Err(ContractError::Validation(
                "slot manifest.os가 비어 있음".into(),
            ));
        }
        if self.arch.trim().is_empty() || has_control_or_bidi(&self.arch, false) {
            return Err(ContractError::Validation(
                "slot manifest.arch가 비어 있음".into(),
            ));
        }
        if !self.bin_hashes.contains_key("clew-hook") || !self.bin_hashes.contains_key("clew") {
            return Err(ContractError::Validation(
                "slot manifest.bin_hashes에 필수 실행 파일(clew-hook, clew)이 없음".into(),
            ));
        }
        for (stem, hex) in &self.bin_hashes {
            if !SLOT_BIN_STEMS.contains(&stem.as_str()) {
                return Err(ContractError::Validation(format!(
                    "알 수 없는 slot bin stem: {stem}"
                )));
            }
            if !is_hex_lower(hex, 64) {
                return Err(ContractError::Validation(format!(
                    "slot bin_hashes[{stem}]이 64자 소문자 SHA-256이 아님: {hex}"
                )));
            }
            let expected_rel = slot_bin_rel_path(&self.os, stem);
            if self.files.get(&expected_rel) != Some(hex) {
                return Err(ContractError::Validation(format!(
                    "slot files[{expected_rel}]과 bin_hashes[{stem}] 해시가 일치하지 않음"
                )));
            }
        }
        if self.files.is_empty() {
            return Err(ContractError::Validation(
                "slot manifest.files가 비어 있음".into(),
            ));
        }
        for (rel, hex) in &self.files {
            if !is_safe_slot_rel_path(rel) {
                return Err(ContractError::Validation(format!(
                    "허용되지 않는 slot 상대 경로: {rel}"
                )));
            }
            if !is_hex_lower(hex, 64) {
                return Err(ContractError::Validation(format!(
                    "slot files[{rel}]이 64자 소문자 SHA-256이 아님: {hex}"
                )));
            }
            if rel.starts_with("bin/") {
                let matched = self
                    .bin_hashes
                    .keys()
                    .any(|stem| &slot_bin_rel_path(&self.os, stem) == rel);
                if !matched {
                    return Err(ContractError::Validation(format!(
                        "bin_hashes에 등록되지 않은 bin 파일이 files에 있음: {rel}"
                    )));
                }
            }
        }
        Ok(())
    }
}

pub fn parse_slot_manifest(json: &str) -> Result<SlotManifest, ContractError> {
    ensure_no_duplicate_json_keys(json)?;
    let parsed: SlotManifest =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    parsed.validate()?;
    Ok(parsed)
}

/// `.sha256` 사이드카 파일(`<64-hex>  <name>` 또는 `<64-hex>`)에서 첫 줄의 소문자 64자 SHA-256을 추출한다.
pub fn parse_sha256_sidecar(text: &str) -> Option<String> {
    let stripped = text.strip_prefix('\u{feff}').unwrap_or(text);
    let line = stripped.lines().map(str::trim).find(|l| !l.is_empty())?;
    let hex_token = line.split_whitespace().next()?;
    is_hex_any(hex_token, 64).then(|| hex_token.to_ascii_lowercase())
}
