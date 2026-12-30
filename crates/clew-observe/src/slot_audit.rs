//! V8-08 `clew-observe::audit` 슬롯(`install_mode == "slot"`) 바이너리 무결성 대조기.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_agents::{bin_dir_at, clew_bin_file_at, clew_sh_bin_file_at, exe_name, hook_bin_file_at};
use clew_contracts::{
    is_valid_slot_version, parse_slot_manifest, slot_bin_rel_path, SlotManifest, SLOT_BIN_STEMS,
    SLOT_CURRENT_FILE_NAME, SLOT_MANIFEST_NAME,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::sha256_file;

const MAX_CURRENT_TXT_BYTES: usize = 256;
const MAX_SLOT_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

fn target_bin_path(home: &Path, stem: &str) -> PathBuf {
    match stem {
        "clew-hook" => hook_bin_file_at(home),
        "clew-sh" => clew_sh_bin_file_at(home),
        "clew" => clew_bin_file_at(home),
        other => bin_dir_at(home).join(exe_name(other)),
    }
}

fn read_slot_manifest_for_audit(home: &Path) -> Result<(String, SlotManifest), String> {
    let app_dir = home.join(".clew").join("app");
    if fs::symlink_metadata(&app_dir).is_ok() && is_link(&app_dir) {
        return Err(format!(
            "~/.clew/app 폴더가 링크 · 정션이다: {}",
            app_dir.display()
        ));
    }
    let current_path = app_dir.join(SLOT_CURRENT_FILE_NAME);
    if fs::symlink_metadata(&current_path).is_ok() && is_link(&current_path) {
        return Err(format!(
            "~/.clew/app/current.txt가 링크다: {}",
            current_path.display()
        ));
    }
    let cur_file = File::open(&current_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "~/.clew/app/current.txt가 없다".to_string()
        } else {
            "~/.clew/app/current.txt 형식이 틀렸다".to_string()
        }
    })?;
    let mut cur_buf = Vec::new();
    if cur_file
        .take((MAX_CURRENT_TXT_BYTES + 1) as u64)
        .read_to_end(&mut cur_buf)
        .is_err()
        || cur_buf.len() > MAX_CURRENT_TXT_BYTES
    {
        return Err("~/.clew/app/current.txt 형식이 틀렸다".to_string());
    }
    let Ok(cur_str) = std::str::from_utf8(&cur_buf) else {
        return Err("~/.clew/app/current.txt 형식이 틀렸다".to_string());
    };
    let ver = strip_bom(cur_str).trim_matches(['\r', '\n']);
    if ver.is_empty() || ver.contains(['\r', '\n']) || !is_valid_slot_version(ver) {
        return Err("~/.clew/app/current.txt 형식이 틀렸다".to_string());
    }

    let sdir = app_dir.join(ver);
    if fs::symlink_metadata(&sdir).is_ok() && is_link(&sdir) {
        return Err(format!("슬롯 폴더가 링크 · 정션이다: {}", sdir.display()));
    }
    if !sdir.is_dir() {
        return Err(format!("현재 슬롯 폴더가 없다 ({ver}): {}", sdir.display()));
    }
    let man_path = sdir.join(SLOT_MANIFEST_NAME);
    if fs::symlink_metadata(&man_path).is_ok() && is_link(&man_path) {
        return Err(format!(
            "슬롯 manifest.json이 링크다: {}",
            man_path.display()
        ));
    }
    let man_file = File::open(&man_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("슬롯 manifest.json이 없다: {}", man_path.display())
        } else {
            format!("슬롯 manifest.json을 읽지 못했다: {}", man_path.display())
        }
    })?;
    let mut raw = Vec::new();
    if man_file
        .take((MAX_SLOT_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() > MAX_SLOT_MANIFEST_BYTES
    {
        return Err(format!(
            "슬롯 manifest.json을 읽지 못했다: {}",
            man_path.display()
        ));
    }
    let Ok(text) = std::str::from_utf8(&raw) else {
        return Err(format!(
            "슬롯 manifest.json 형식이 틀렸다: {}",
            man_path.display()
        ));
    };
    let Ok(manifest) = parse_slot_manifest(strip_bom(text)) else {
        return Err(format!(
            "슬롯 manifest.json 형식이 틀렸다: {}",
            man_path.display()
        ));
    };
    if manifest.version != ver {
        return Err(format!(
            "슬롯 manifest.json 버전({})이 current.txt({ver})와 다르다",
            manifest.version
        ));
    }
    Ok((ver.to_string(), manifest))
}

pub(crate) fn check_slot_bin_integrity_at(home: &Path, fix: &str) -> Vec<String> {
    let bin_folder = bin_dir_at(home);
    if is_link(&bin_folder) {
        return vec![format!(
            "~/.clew/bin 폴더가 링크 · 정션이다: {}",
            bin_folder.display()
        )];
    }
    let (ver, manifest) = match read_slot_manifest_for_audit(home) {
        Ok(p) => p,
        Err(reason) => return vec![reason],
    };
    let sdir = home.join(".clew").join("app").join(&ver);
    let mut issues = Vec::new();
    for stem in SLOT_BIN_STEMS {
        let Some(expected) = manifest.bin_hashes.get(stem) else {
            continue;
        };
        let target = target_bin_path(home, stem);
        if is_link(&target) {
            issues.push(format!("설치된 실행 파일이 링크다: {}", target.display()));
        } else if !target.is_file() {
            issues.push(format!("설치된 실행 파일이 없다: {}", target.display()));
        } else if let Ok(actual) = sha256_file(&target) {
            if &actual != expected {
                issues.push(format!(
                    "실행 파일 해시가 슬롯 manifest.json과 다르다 ({stem}): {}",
                    target.display()
                ));
            }
        } else {
            issues.push(format!(
                "설치된 실행 파일을 읽지 못했다 ({stem}): {} (수리: {fix})",
                target.display()
            ));
        }

        let rel = slot_bin_rel_path(&manifest.os, stem);
        let mut slot_bin = sdir.clone();
        for seg in rel.split('/') {
            slot_bin.push(seg);
        }
        if is_link(&slot_bin) || !slot_bin.is_file() {
            issues.push(format!(
                "슬롯 실행 파일이 없거나 링크다 ({stem}): {}",
                slot_bin.display()
            ));
        } else if let Ok(slot_actual) = sha256_file(&slot_bin) {
            if &slot_actual != expected {
                issues.push(format!(
                    "슬롯 실행 파일 해시가 manifest.json과 다르다 ({stem}): {}",
                    slot_bin.display()
                ));
            }
        }
    }
    issues
}
