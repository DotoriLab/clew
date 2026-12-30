//! V8-08 슬롯 스테이징(걸음 2) · 바이너리 원자 교체(걸음 3~4) · `current.txt` 확정(걸음 5) · `.old`/구 슬롯 정리(걸음 6).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use clew_agents::bin_dir_at;
use clew_contracts::{
    is_valid_slot_version, slot_bin_rel_path, InstallMode, SlotManifest,
    SLOT_COMMITTED_MARKER_NAME, SLOT_CURRENT_FILE_NAME, SLOT_PREVIOUS_FILE_NAME,
};
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::pack_store::{remove_tree, sha256_file};
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use clew_platform::{replace_file, restrict_to_owner};

use crate::bin_swap::{bin_dest_at, MANAGED_BIN_STEMS};
use crate::slot::{
    app_dir_at, current_slot_file_at, previous_slot_file_at, read_current_slot_at,
    read_previous_slot_at, slot_dir_at, SlotCrashPoint,
};
use crate::slot_archive::verify_slot_tree_at;

fn is_slot_committed_at(slot_dir: &Path) -> bool {
    let marker = slot_dir.join(SLOT_COMMITTED_MARKER_NAME);
    !is_link(&marker) && marker.is_file()
}

fn mark_slot_committed_at(slot_dir: &Path) -> Result<(), String> {
    if is_link(slot_dir) || !slot_dir.is_dir() {
        return Err(format!("유효한 슬롯 폴더가 아니다: {}", slot_dir.display()));
    }
    let marker = slot_dir.join(SLOT_COMMITTED_MARKER_NAME);
    if fs::symlink_metadata(&marker).is_ok() && is_link(&marker) {
        return Err(format!("슬롯 확정 표식이 링크다: {}", marker.display()));
    }
    write_atomic_bytes(&marker, b"committed\n", false)
        .map_err(|e| format!("슬롯 확정 표식 쓰기 실패: {e}"))
}

fn copy_slot_tree_verified(
    bundle_root: &Path,
    manifest: &SlotManifest,
    dest_slot: &Path,
) -> Result<(), String> {
    for rel in manifest.files.keys() {
        let mut src = bundle_root.to_path_buf();
        let mut dst = dest_slot.to_path_buf();
        for seg in rel.split('/') {
            src.push(seg);
            dst.push(seg);
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let bytes = fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?;
        let mut f = File::create(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        f.write_all(&bytes)
            .and_then(|()| f.sync_all())
            .map_err(|e| format!("{}: {e}", dst.display()))?;
        #[cfg(unix)]
        if rel.starts_with("bin/") {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o755));
        }
    }
    let mut man_bytes =
        serde_json::to_vec_pretty(manifest).map_err(|e| format!("manifest 직렬화 실패: {e}"))?;
    man_bytes.push(b'\n');
    write_atomic_bytes(&dest_slot.join("manifest.json"), &man_bytes, false)
        .map_err(|e| format!("슬롯 manifest.json 쓰기 실패: {e}"))?;
    let _ = verify_slot_tree_at(dest_slot, false, true)?;
    Ok(())
}

/// 걸음 2: `~/.clew/app/<ver>/`에 스테이징하고 자체 해시 점검을 완료한다 (`bin/`·`current.txt` 무변경).
pub(crate) fn stage_slot_dir_at(
    home: &Path,
    bundle_root: &Path,
    manifest: &SlotManifest,
) -> Result<PathBuf, String> {
    let app_dir = app_dir_at(home);
    fs::create_dir_all(&app_dir).map_err(|e| format!("{}: {e}", app_dir.display()))?;
    let _ = restrict_to_owner(&app_dir);

    let final_slot = slot_dir_at(home, &manifest.version);
    if fs::symlink_metadata(&final_slot).is_ok() && is_link(&final_slot) {
        return Err(format!("슬롯 폴더가 링크다: {}", final_slot.display()));
    }
    let staging = app_dir.join(format!(
        ".staging-{}-{}",
        manifest.version,
        std::process::id()
    ));
    if fs::symlink_metadata(&staging).is_ok() {
        remove_tree(&staging).map_err(|e| format!("스테이징 정리 실패: {e}"))?;
    }
    fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;

    if let Err(err) = copy_slot_tree_verified(bundle_root, manifest, &staging) {
        let _ = remove_tree(&staging);
        return Err(err);
    }

    let preserve_committed = (read_current_slot_at(home).ok().as_deref()
        == Some(manifest.version.as_str())
        || read_previous_slot_at(home).ok().flatten().as_deref()
            == Some(manifest.version.as_str()))
        && is_slot_committed_at(&final_slot);

    let replacing = app_dir.join(format!(
        ".replacing-{}-{}",
        manifest.version,
        std::process::id()
    ));
    if fs::symlink_metadata(&replacing).is_ok() {
        let _ = remove_tree(&replacing);
    }
    if final_slot.exists() {
        fs::rename(&final_slot, &replacing)
            .map_err(|e| format!("기존 동일 버전 슬롯 퇴거 실패: {e}"))?;
    }
    if let Err(e) = fs::rename(&staging, &final_slot) {
        if !final_slot.exists() && replacing.exists() {
            let _ = fs::rename(&replacing, &final_slot);
        }
        let _ = remove_tree(&staging);
        return Err(format!("슬롯 배치 실패 ({}): {e}", final_slot.display()));
    }
    let _ = remove_tree(&replacing);
    if preserve_committed {
        let _ = mark_slot_committed_at(&final_slot);
    }
    let _ = verify_slot_tree_at(&final_slot, false, true)?;
    Ok(final_slot)
}

#[cfg(not(unix))]
fn choose_versioned_old_path(dest: &Path, old_ver_tag: &str) -> Result<PathBuf, String> {
    let dname = dest
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let tag = if is_valid_slot_version(old_ver_tag) {
        old_ver_tag
    } else {
        "prev"
    };
    for attempt in 0..16u32 {
        let cand_name = if attempt == 0 {
            format!("{dname}.{tag}.old")
        } else {
            format!("{dname}.{tag}.{attempt}.old")
        };
        let cand = dest.with_file_name(cand_name);
        if fs::symlink_metadata(&cand).is_ok()
            && (is_link(&cand) || fs::remove_file(&cand).is_err())
        {
            continue;
        }
        return Ok(cand);
    }
    Err(format!(
        "실행 중인 이전 실행 파일을 치울 .old 경로를 확보하지 못했다: {}",
        dest.display()
    ))
}

fn cleanup_all_old_binaries_at(home: &Path) {
    let bin_dir = bin_dir_at(home);
    if is_link(&bin_dir) || !bin_dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(&bin_dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".old") && !is_link(&p) {
            let _ = fs::remove_file(&p);
        }
    }
}

pub(crate) fn list_committed_other_slots(
    home: &Path,
    exclude_ver: &str,
) -> Vec<(String, SystemTime)> {
    let app_dir = app_dir_at(home);
    let Ok(rd) = fs::read_dir(&app_dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == exclude_ver
            || name == SLOT_CURRENT_FILE_NAME
            || name == SLOT_PREVIOUS_FILE_NAME
            || name.starts_with('.')
            || is_link(&path)
            || !path.is_dir()
            || !is_valid_slot_version(name)
            || !is_slot_committed_at(&path)
        {
            continue;
        }
        if let Ok(man) = verify_slot_tree_at(&path, false, false) {
            if man.version == name {
                let mtime = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((name.to_string(), mtime));
            }
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    found
}

fn prune_older_slots_at(
    home: &Path,
    active_ver: &str,
    preferred_prev: Option<&str>,
) -> Vec<String> {
    let app_dir = app_dir_at(home);
    let Ok(rd) = fs::read_dir(&app_dir) else {
        return Vec::new();
    };
    let keep_prev: Option<String> = preferred_prev
        .filter(|p| *p != active_ver && is_valid_slot_version(p))
        .filter(|p| slot_dir_at(home, p).is_dir())
        .map(str::to_owned)
        .or_else(|| {
            read_previous_slot_at(home)
                .ok()
                .flatten()
                .filter(|p| p != active_ver && slot_dir_at(home, p).is_dir())
        })
        .or_else(|| {
            list_committed_other_slots(home, active_ver)
                .into_iter()
                .next()
                .map(|(v, _)| v)
        });

    let mut pruned = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == SLOT_CURRENT_FILE_NAME
            || name == SLOT_PREVIOUS_FILE_NAME
            || name == active_ver
            || keep_prev.as_deref() == Some(name)
        {
            continue;
        }
        if name.starts_with(".staging-") || name.starts_with(".replacing-") {
            let _ = remove_tree(&path);
            continue;
        }
        if !is_link(&path) && path.is_dir() && remove_tree(&path).is_ok() {
            pruned.push(name.to_string());
        }
    }
    pruned.sort();
    pruned
}

/// 걸음 3 ~ 6: `bin/*.new` 배치 -> `clew-hook` 최우선 교체 -> `current.txt` 원자 확정 -> `*.old` · 구 슬롯 정리.
pub(crate) fn activate_staged_slot_at(
    home: &Path,
    slot_dir: &Path,
    manifest: &SlotManifest,
    prev_ver: Option<&str>,
    crash_point: Option<SlotCrashPoint>,
) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let bin_dir = bin_dir_at(home);
    fs::create_dir_all(&bin_dir).map_err(|e| format!("{}: {e}", bin_dir.display()))?;
    let _ = restrict_to_owner(&bin_dir);

    let mut swap_plan: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for stem in MANAGED_BIN_STEMS {
        let Some(expected_sha) = manifest.bin_hashes.get(stem) else {
            continue;
        };
        let rel = slot_bin_rel_path(&manifest.os, stem);
        let mut slot_bin = slot_dir.to_path_buf();
        for seg in rel.split('/') {
            slot_bin.push(seg);
        }
        let dest = bin_dest_at(home, stem);
        if fs::symlink_metadata(&dest).is_ok() && is_link(&dest) {
            return Err(format!("설치 대상 실행 파일이 링크다: {}", dest.display()));
        }
        let dname = dest
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let new_path = dest.with_file_name(format!("{dname}.new"));
        if fs::symlink_metadata(&new_path).is_ok() && is_link(&new_path) {
            return Err(format!("임시 .new 파일이 링크다: {}", new_path.display()));
        }
        let raw = fs::read(&slot_bin).map_err(|e| format!("{}: {e}", slot_bin.display()))?;
        let mut nf = File::create(&new_path).map_err(|e| format!("{}: {e}", new_path.display()))?;
        nf.write_all(&raw)
            .and_then(|()| nf.sync_all())
            .map_err(|e| format!("{}: {e}", new_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&new_path, fs::Permissions::from_mode(0o755));
        }
        let staged_sha =
            sha256_file(&new_path).map_err(|e| format!("{}: {e}", new_path.display()))?;
        if &staged_sha != expected_sha {
            return Err(format!("bin 스테이징 해시 불일치 ({stem})"));
        }
        swap_plan.push((stem.to_string(), new_path, dest));
    }

    if crash_point == Some(SlotCrashPoint::AfterStep3) {
        return Err("TEST_CRASH_AFTER_STEP3".to_string());
    }

    #[cfg(not(unix))]
    let old_tag = prev_ver.unwrap_or("prev");
    let mut updated_bins = Vec::with_capacity(swap_plan.len());
    for (idx, (_, new_path, dest)) in swap_plan.iter().enumerate() {
        #[cfg(unix)]
        {
            replace_file(new_path, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        }
        #[cfg(not(unix))]
        {
            if dest.exists() {
                let old_path = choose_versioned_old_path(dest, old_tag)?;
                replace_file(dest, &old_path).map_err(|e| format!("{}: {e}", dest.display()))?;
                if let Err(err) = replace_file(new_path, dest) {
                    if !dest.exists() && old_path.exists() {
                        let _ = replace_file(&old_path, dest);
                    }
                    return Err(format!("{}: {err}", dest.display()));
                }
            } else {
                replace_file(new_path, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            }
        }
        updated_bins.push(dest.clone());
        if idx == 0 && crash_point == Some(SlotCrashPoint::AfterStep4FirstBin) {
            return Err("TEST_CRASH_AFTER_STEP4_FIRST".to_string());
        }
    }

    if crash_point == Some(SlotCrashPoint::AfterStep4AllBins) {
        return Err("TEST_CRASH_AFTER_STEP4".to_string());
    }

    let distinct_prev = prev_ver.filter(|p| *p != manifest.version && is_valid_slot_version(p));
    if let Some(prev) = distinct_prev {
        let prev_dir = slot_dir_at(home, prev);
        if !is_link(&prev_dir) && prev_dir.is_dir() {
            let _ = mark_slot_committed_at(&prev_dir);
        }
    }

    let current_bytes = format!("{}\n", manifest.version);
    write_atomic_bytes(&current_slot_file_at(home), current_bytes.as_bytes(), false)
        .map_err(|e| format!("current.txt 원자 교체 실패: {e}"))?;
    mark_slot_committed_at(slot_dir)?;

    if let Some(prev) = distinct_prev {
        let prev_bytes = format!("{prev}\n");
        write_atomic_bytes(&previous_slot_file_at(home), prev_bytes.as_bytes(), false)
            .map_err(|e| format!("previous.txt 원자 교체 실패: {e}"))?;
    }

    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    rt.extra.remove("python");
    rt.install_mode = Some(InstallMode::Slot);
    rt.dev_repo_root = None;
    rt.bin_hashes = None;
    save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;

    if crash_point == Some(SlotCrashPoint::AfterStep5Commit) {
        return Err("TEST_CRASH_AFTER_STEP5".to_string());
    }

    cleanup_all_old_binaries_at(home);
    let pruned = prune_older_slots_at(home, &manifest.version, prev_ver);
    Ok((updated_bins, pruned))
}
