//! V8-08 `doctor` · `audit` 슬롯 무결성 대조기 (`install_mode == "slot"`일 때 `bin/` ↔ `current.txt` 슬롯 `manifest.json`).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use clew_agents::bin_dir_at;
use clew_contracts::{parse_slot_manifest, slot_bin_rel_path, SlotManifest, SLOT_MANIFEST_NAME};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::{remove_tree, sha256_file};
use clew_packs::read_valid_current_slot_version_at;

use crate::bin_swap::{bin_dest_at, MANAGED_BIN_STEMS};
use crate::slot::{app_dir_at, current_slot_file_at, slot_dir_at};

const MAX_SLOT_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

pub fn read_active_slot_manifest_at(home: &Path) -> Result<(String, SlotManifest), String> {
    let app_dir = app_dir_at(home);
    if fs::symlink_metadata(&app_dir).is_ok() && is_link(&app_dir) {
        return Err(format!(
            "~/.clew/app 폴더가 링크 · 정션이다: {}",
            app_dir.display()
        ));
    }
    let current_file = current_slot_file_at(home);
    if fs::symlink_metadata(&current_file).is_ok() && is_link(&current_file) {
        return Err(format!(
            "~/.clew/app/current.txt가 링크다: {}",
            current_file.display()
        ));
    }
    let ver = read_valid_current_slot_version_at(home)?;
    let sdir = slot_dir_at(home, &ver);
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
    let file = File::open(&man_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("슬롯 manifest.json이 없다: {}", man_path.display())
        } else {
            format!("슬롯 manifest.json을 읽지 못했다: {}", man_path.display())
        }
    })?;
    let mut raw = Vec::new();
    if file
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
    Ok((ver, manifest))
}

/// `install_mode == "slot"`일 때 `uninstall` 및 `init`이 참조할 현재 슬롯의 `bin_hashes`.
pub fn slot_recorded_bin_hashes_at(home: &Path) -> Option<BTreeMap<String, String>> {
    read_active_slot_manifest_at(home)
        .ok()
        .map(|(_, man)| man.bin_hashes)
}

/// `clew uninstall` 수행 시(유지할 실행 파일이 없을 때) `~/.clew/app` 슬롯 트리를 정리한다.
pub fn cleanup_slots_on_uninstall_at(home: &Path) {
    let app_dir = app_dir_at(home);
    if fs::symlink_metadata(&app_dir).is_ok() && !is_link(&app_dir) {
        let _ = remove_tree(&app_dir);
    }
}

/// `install_mode == "slot"`일 때 `~/.clew/bin/` 실행 파일 해시를 `current.txt` 슬롯의 `manifest.json`과 대조한다.
pub fn slot_bin_problems_at(home: &Path, fix: &str) -> Vec<(String, String)> {
    let bin_folder = bin_dir_at(home);
    if is_link(&bin_folder) {
        return vec![(
            format!(
                "~/.clew/bin 폴더가 링크 · 정션이다: {}",
                bin_folder.display()
            ),
            fix.to_string(),
        )];
    }

    let (ver, manifest) = match read_active_slot_manifest_at(home) {
        Ok(pair) => pair,
        Err(reason) => return vec![(reason, fix.to_string())],
    };

    let sdir = slot_dir_at(home, &ver);
    let mut problems = Vec::new();
    for stem in MANAGED_BIN_STEMS {
        let Some(expected) = manifest.bin_hashes.get(stem) else {
            continue;
        };
        let target = bin_dest_at(home, stem);
        if is_link(&target) {
            problems.push((
                format!("설치된 실행 파일이 링크다: {}", target.display()),
                fix.to_string(),
            ));
        } else if !target.is_file() {
            problems.push((
                format!("설치된 실행 파일이 없다: {}", target.display()),
                fix.to_string(),
            ));
        } else {
            match sha256_file(&target) {
                Ok(actual) => {
                    if &actual != expected {
                        problems.push((
                            format!(
                                "실행 파일 해시가 슬롯 manifest.json과 다르다 ({stem}): {}",
                                target.display()
                            ),
                            fix.to_string(),
                        ));
                    }
                }
                Err(err) => problems.push((
                    format!(
                        "설치된 실행 파일을 읽지 못했다 ({stem}): {} ({err})",
                        target.display()
                    ),
                    fix.to_string(),
                )),
            }
        }

        let rel = slot_bin_rel_path(&manifest.os, stem);
        let mut slot_bin = sdir.clone();
        for seg in rel.split('/') {
            slot_bin.push(seg);
        }
        if is_link(&slot_bin) || !slot_bin.is_file() {
            problems.push((
                format!(
                    "슬롯 실행 파일이 없거나 링크다 ({stem}): {}",
                    slot_bin.display()
                ),
                fix.to_string(),
            ));
        } else if let Ok(slot_actual) = sha256_file(&slot_bin) {
            if &slot_actual != expected {
                problems.push((
                    format!(
                        "슬롯 실행 파일 해시가 manifest.json과 다르다 ({stem}): {}",
                        slot_bin.display()
                    ),
                    fix.to_string(),
                ));
            }
        }
    }
    problems
}
