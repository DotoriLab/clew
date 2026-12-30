//! V8-08 슬롯 설치(`~/.clew/app/<ver>/`, `current.txt`), 6단계 업그레이드 · `--rollback` 및 `packs/` 우선 탐색 (`PLAN.md` 4.7절 · 결정 D19).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_agents::bin_dir_at;
use clew_contracts::{
    is_valid_slot_version, Approval, ApprovalTier, InstallMode, SlotManifest,
    SLOT_CURRENT_FILE_NAME, SLOT_PREVIOUS_FILE_NAME,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::lock::acquire;
use clew_kernel::paths::is_temp_home_for;
use clew_packs::{active_slot_packs_root_at, read_valid_current_slot_version_at};

use crate::bin_swap::ensure_lock_file_at;
use crate::doctor_runtime::{detect_checkout_root_at, runtime_install_mode_at};
use crate::slot_archive::{verify_and_open_bundle, verify_slot_tree_at};
use crate::slot_swap::{activate_staged_slot_at, list_committed_other_slots, stage_slot_dir_at};

const MAX_SLOT_POINTER_BYTES: usize = 256;

/// 임시 HOME 시험 전용 중단 주입 환경 변수 (실제 계정 HOME에서는 절대 무시).
pub const TEST_SLOT_CRASH_ENV: &str = "CLEW_TEST_SLOT_CRASH_AFTER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotCrashPoint {
    AfterStep3,
    AfterStep4FirstBin,
    AfterStep4AllBins,
    AfterStep5Commit,
}

impl SlotCrashPoint {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "step3" => Some(Self::AfterStep3),
            "step4_first" => Some(Self::AfterStep4FirstBin),
            "step4" => Some(Self::AfterStep4AllBins),
            "step5" => Some(Self::AfterStep5Commit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotInstallOutcome {
    pub previous_version: Option<String>,
    pub active_version: String,
    pub slot_dir: PathBuf,
    pub updated_bins: Vec<PathBuf>,
    pub pruned_slots: Vec<String>,
}

pub fn app_dir_at(home: &Path) -> PathBuf {
    home.join(".clew").join("app")
}

pub fn current_slot_file_at(home: &Path) -> PathBuf {
    app_dir_at(home).join(SLOT_CURRENT_FILE_NAME)
}

pub fn previous_slot_file_at(home: &Path) -> PathBuf {
    app_dir_at(home).join(SLOT_PREVIOUS_FILE_NAME)
}

pub fn slot_dir_at(home: &Path, version: &str) -> PathBuf {
    app_dir_at(home).join(version)
}

pub fn read_current_slot_at(home: &Path) -> Result<String, String> {
    read_valid_current_slot_version_at(home)
}

pub fn read_previous_slot_at(home: &Path) -> Result<Option<String>, String> {
    let prev_path = previous_slot_file_at(home);
    if fs::symlink_metadata(&prev_path).is_err() {
        return Ok(None);
    }
    if is_link(&prev_path) {
        return Err(format!(
            "~/.clew/app/previous.txt가 링크다: {}",
            prev_path.display()
        ));
    }
    let file =
        File::open(&prev_path).map_err(|_| "~/.clew/app/previous.txt 형식이 틀렸다".to_string())?;
    let mut raw = Vec::new();
    if file
        .take((MAX_SLOT_POINTER_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() > MAX_SLOT_POINTER_BYTES
    {
        return Err("~/.clew/app/previous.txt 형식이 틀렸다".to_string());
    }
    let Ok(text) = std::str::from_utf8(&raw) else {
        return Err("~/.clew/app/previous.txt 형식이 틀렸다".to_string());
    };
    let ver = strip_bom(text).trim_matches(['\r', '\n']);
    if ver.is_empty() || ver.contains(['\r', '\n']) || !is_valid_slot_version(ver) {
        return Err("~/.clew/app/previous.txt 형식이 틀렸다".to_string());
    }
    Ok(Some(ver.to_string()))
}

/// `packs/` 조회 우선순위: `install_mode == "slot"`이면 `current.txt` 슬롯의 `packs/` 우선 -> 그 외에는 `dev_repo_root/packs/`.
pub fn resolve_packs_root_at(home: &Path) -> Option<PathBuf> {
    if runtime_install_mode_at(home) == Some(InstallMode::Slot) {
        return active_slot_packs_root_at(home);
    }
    detect_checkout_root_at(home).map(|r| r.join("packs"))
}

fn resolve_test_crash_point(
    home: &Path,
    explicit: Option<SlotCrashPoint>,
) -> Option<SlotCrashPoint> {
    if explicit.is_some() {
        return explicit;
    }
    let raw = std::env::var(TEST_SLOT_CRASH_ENV).ok()?;
    if !is_temp_home_for(home, &[home]) {
        return None;
    }
    SlotCrashPoint::parse(&raw)
}

fn ensure_slot_base_paths_not_links(home: &Path) -> Result<(), String> {
    if is_link(home) {
        return Err(format!("HOME 경로가 링크 · 정션이다: {}", home.display()));
    }
    for p in [
        home.join(".clew"),
        app_dir_at(home),
        current_slot_file_at(home),
        previous_slot_file_at(home),
        bin_dir_at(home),
        home.join(".clew").join("runtime.json"),
    ] {
        if fs::symlink_metadata(&p).is_ok() && is_link(&p) {
            return Err(format!("설치 경로가 링크 · 정션이다: {}", p.display()));
        }
    }
    Ok(())
}

pub fn preview_slot_bundle_at(
    home: &Path,
    bundle_path: &Path,
    explicit_sha256: Option<&str>,
) -> Result<(Option<String>, SlotManifest), String> {
    ensure_slot_base_paths_not_links(home)?;
    let opened = verify_and_open_bundle(bundle_path, explicit_sha256)?;
    let prev = read_current_slot_at(home).ok();
    Ok((prev, opened.manifest.clone()))
}

pub fn install_slot_bundle_at(
    home: &Path,
    bundle_path: &Path,
    explicit_sha256: Option<&str>,
    approval: &Approval,
) -> Result<SlotInstallOutcome, String> {
    install_slot_bundle_with_fault_at(home, bundle_path, explicit_sha256, approval, None)
}

pub fn install_slot_bundle_with_fault_at(
    home: &Path,
    bundle_path: &Path,
    explicit_sha256: Option<&str>,
    approval: &Approval,
    explicit_crash: Option<SlotCrashPoint>,
) -> Result<SlotInstallOutcome, String> {
    approval
        .require_tier(ApprovalTier::Tier1)
        .map_err(|e| e.to_string())?;
    ensure_slot_base_paths_not_links(home)?;

    let opened = verify_and_open_bundle(bundle_path, explicit_sha256)?;

    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;
    ensure_slot_base_paths_not_links(home)?;

    let prev_ver = read_current_slot_at(home).ok();
    let crash = resolve_test_crash_point(home, explicit_crash);
    let slot_dir = stage_slot_dir_at(home, &opened.root, &opened.manifest)?;
    let (updated_bins, pruned_slots) = activate_staged_slot_at(
        home,
        &slot_dir,
        &opened.manifest,
        prev_ver.as_deref(),
        crash,
    )?;

    Ok(SlotInstallOutcome {
        previous_version: prev_ver,
        active_version: opened.manifest.version.clone(),
        slot_dir,
        updated_bins,
        pruned_slots,
    })
}

pub fn find_rollback_target_at(home: &Path) -> Result<(String, String, SlotManifest), String> {
    ensure_slot_base_paths_not_links(home)?;
    let current = read_current_slot_at(home)?;
    let target_ver = match read_previous_slot_at(home)? {
        Some(prev_ver) => {
            if prev_ver == current {
                return Err(format!("되돌릴 이전 슬롯이 없다 (현재 버전: {current})"));
            }
            prev_ver
        }
        None => {
            let candidates = list_committed_other_slots(home, &current);
            let Some((ver, _)) = candidates.into_iter().next() else {
                return Err(format!("되돌릴 이전 슬롯이 없다 (현재 버전: {current})"));
            };
            ver
        }
    };
    let target_dir = slot_dir_at(home, &target_ver);
    let manifest = verify_slot_tree_at(&target_dir, false, true)?;
    if manifest.version != target_ver {
        return Err(format!(
            "이전 슬롯 manifest.json 버전({})이 기대값({target_ver})과 다르다",
            manifest.version
        ));
    }
    Ok((current, target_ver, manifest))
}

pub fn rollback_slot_at(home: &Path, approval: &Approval) -> Result<SlotInstallOutcome, String> {
    rollback_slot_with_fault_at(home, approval, None)
}

pub fn rollback_slot_with_fault_at(
    home: &Path,
    approval: &Approval,
    explicit_crash: Option<SlotCrashPoint>,
) -> Result<SlotInstallOutcome, String> {
    approval
        .require_tier(ApprovalTier::Tier1)
        .map_err(|e| e.to_string())?;
    ensure_slot_base_paths_not_links(home)?;

    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;
    ensure_slot_base_paths_not_links(home)?;

    let (current_ver, target_ver, manifest) = find_rollback_target_at(home)?;
    let target_dir = slot_dir_at(home, &target_ver);
    let crash = resolve_test_crash_point(home, explicit_crash);
    let (updated_bins, pruned_slots) = activate_staged_slot_at(
        home,
        &target_dir,
        &manifest,
        Some(current_ver.as_str()),
        crash,
    )?;

    Ok(SlotInstallOutcome {
        previous_version: Some(current_ver),
        active_version: target_ver,
        slot_dir: target_dir,
        updated_bins,
        pruned_slots,
    })
}
