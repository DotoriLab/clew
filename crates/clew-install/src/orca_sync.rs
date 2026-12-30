//! `init` · `sync` 도메인 쓰기의 Orca 다중 프로필 자동 동기화 (`V5-10`, 결정 D3 · `research/42`).
//!
//! - 편집 대상은 `orca/claude-profiles/<id>` 하위 `home` 폴더의 `settings.json` 단일 파일뿐이다(`settings-sync.json`,
//!   `profile.json`, `.claude.json` 등은 열지도 쓰지도 않는다).
//! - 쓰기 순서는 항상 `~/.claude` 및 관리 구간 반영이 먼저이고, Orca 프로필은 나중에 쓴다.
//! - 개별 프로필의 링크·크기 초과·손상 JSON·잠금 실패는 경고로 남기고 건강한 프로필과 에이전트 파일은 완료한다.

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{hook_bin_file_at, is_safe_orca_profile_settings_at, orca_profile_targets_at};
use clew_contracts::{AgentId, Approval, ApprovalTier, DEFAULT_EXTRAS};
use clew_kernel::atomic::write_atomic_bytes;
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile::split_known_extras;
use clew_kernel::profile_audit::inspect_unapproved_profile_commits_at;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::settings_edit::plan_install_entries;
use clew_rules::{no_regions_at, plan_at, sync_all_at, SyncPlanError, SyncWriteError};
use serde_json::Value;

use crate::install_plan::build_agent_hook_entries;
use crate::legacy::PROFILE_SETTINGS_MAX_BYTES;
use crate::query::split_extras_at;

pub type PlannedOrcaFiles = Vec<(PathBuf, Vec<u8>)>;

#[derive(Debug, Clone, Default)]
pub struct OrcaSyncOptions<'a> {
    pub dev_repo_root: Option<&'a Path>,
    pub cmd_prefix_override: Option<&'a str>,
    pub orca_profiles_override: Option<Vec<PathBuf>>,
}

fn active_known_extras(raw_profile: &Value) -> Vec<String> {
    match raw_profile.get("extras") {
        Some(Value::Array(arr)) => {
            let list: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            split_known_extras(&list).0
        }
        Some(_) => Vec::new(),
        None => DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect(),
    }
}

/// 현재 `profile.json` 설정을 기준으로 Orca 프로필들의 `settings.json` 훅 동기화 계획을 계산한다.
pub fn plan_orca_profiles_sync_at(
    home: &Path,
    opts: &OrcaSyncOptions<'_>,
) -> Result<(PlannedOrcaFiles, Vec<String>), String> {
    let loaded = read_profile_repo_at(home).map_err(|e| e.to_string())?;
    if !loaded.agents.contains(&AgentId::Claude) {
        return Ok((Vec::new(), Vec::new()));
    }

    let hook_bin = hook_bin_file_at(home);
    let wanted = active_known_extras(&loaded.raw);
    let (installed_extras, _) = split_extras_at(home, &wanted, &loaded.agents, &loaded.language);
    let claude_entries = build_agent_hook_entries(
        AgentId::Claude,
        &installed_extras,
        &hook_bin,
        opts.cmd_prefix_override,
    )?;

    let (candidates, skipped) = match &opts.orca_profiles_override {
        Some(list) => (list.clone(), Vec::new()),
        None => orca_profile_targets_at(home),
    };
    let mut warnings = Vec::new();
    for skipped_path in skipped {
        warnings.push(format!(
            "링크 또는 중복 경로라 건너뛴다: {}",
            skipped_path.display()
        ));
    }

    let mut plans = Vec::new();
    for path in candidates {
        if !is_safe_orca_profile_settings_at(home, &path) {
            warnings.push(format!(
                "링크 또는 중복 경로라 건너뛴다: {}",
                path.display()
            ));
            continue;
        }
        if fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > PROFILE_SETTINGS_MAX_BYTES {
            warnings.push(format!("너무 커서 건드리지 않는다: {}", path.display()));
            continue;
        }
        match plan_install_entries(&path, &claude_entries) {
            Ok(Some(bytes)) => plans.push((path, bytes)),
            Ok(None) => {}
            Err(err) => warnings.push(format!("{}: {err}", path.display())),
        }
    }

    Ok((plans, warnings))
}

fn check_orca_sync_authorization(
    home: &Path,
    planned_paths: &[PathBuf],
    approval: Option<&Approval>,
    first_install: bool,
) -> Result<(), SyncWriteError> {
    if planned_paths.is_empty() {
        return Ok(());
    }
    let audit = inspect_unapproved_profile_commits_at(home)
        .map_err(|e| SyncWriteError::Audit(e.to_string()))?;
    if audit.touches_rules {
        let have = approval.map_or(0, |a| a.tier().as_u8());
        if !approval.is_some_and(|a| a.tier() >= ApprovalTier::Tier2) {
            return Err(SyncWriteError::InsufficientTier {
                have,
                need: ApprovalTier::Tier2.as_u8(),
            });
        }
        return Ok(());
    }
    let confirmed = approval.is_some_and(|a| a.tier() >= ApprovalTier::Tier1);
    let effective_first = first_install && no_regions_at(home);
    if !confirmed && !effective_first {
        let clew_dir = home.join(".clew");
        let mut refs: Vec<&Path> = planned_paths.iter().map(PathBuf::as_path).collect();
        refs.push(clew_dir.as_path());
        if !is_temp_home_for(home, &refs) {
            return Err(SyncWriteError::ConfirmRequired {
                count: planned_paths.len(),
            });
        }
    }
    Ok(())
}

fn apply_orca_plans(
    home: &Path,
    orca_plans: Vec<(PathBuf, Vec<u8>)>,
    warnings: &mut Vec<String>,
) -> Vec<PathBuf> {
    let mut written = Vec::new();
    for (path, data) in orca_plans {
        if !is_safe_orca_profile_settings_at(home, &path) {
            warnings.push(format!(
                "{}: 확인한 뒤 링크로 바뀌거나 사라져 건너뛴다",
                path.display()
            ));
            continue;
        }
        match write_atomic_bytes(&path, &data, false) {
            Ok(()) => written.push(path),
            Err(err) => warnings.push(format!(
                "{}: {err}. 이 프로필은 Orca가 다음 세션 시작 때 동기화한다",
                path.display()
            )),
        }
    }
    written
}

/// Orca 프로필들의 `settings.json`만 단독으로 자동 동기화한다 (`V5-10`).
pub fn sync_orca_profiles_at(
    home: &Path,
    opts: &OrcaSyncOptions<'_>,
    approval: Option<&Approval>,
    first_install: bool,
) -> Result<(Vec<PathBuf>, Vec<String>), SyncWriteError> {
    let (orca_plans, mut warnings) = plan_orca_profiles_sync_at(home, opts)
        .map_err(|m| SyncWriteError::Plan(SyncPlanError::Other(m)))?;
    let planned_paths: Vec<PathBuf> = orca_plans.iter().map(|(p, _)| p.clone()).collect();
    check_orca_sync_authorization(home, &planned_paths, approval, first_install)?;
    let written = apply_orca_plans(home, orca_plans, &mut warnings);
    Ok((written, warnings))
}

/// 에이전트 관리 구간(`clew_rules::sync_all_at`)을 먼저 반영하고 뒤이어 Orca 다중 프로필 훅을 자동 동기화한다 (`V5-10`, 결정 D3).
pub fn sync_with_orca_at(
    home: &Path,
    opts: &OrcaSyncOptions<'_>,
    approval: Option<&Approval>,
    first_install: bool,
) -> Result<(Vec<PathBuf>, Vec<String>), SyncWriteError> {
    let region_plan = plan_at(home, opts.dev_repo_root)?;
    let (orca_plans, orca_plan_warns) = plan_orca_profiles_sync_at(home, opts)
        .map_err(|m| SyncWriteError::Plan(SyncPlanError::Other(m)))?;

    let mut all_targets: Vec<PathBuf> = region_plan.plans.iter().map(|(p, _)| p.clone()).collect();
    all_targets.extend(orca_plans.iter().map(|(p, _)| p.clone()));
    check_orca_sync_authorization(home, &all_targets, approval, first_install)?;

    let (mut changed, mut warnings) =
        sync_all_at(home, opts.dev_repo_root, approval, first_install)?;
    warnings.extend(orca_plan_warns);
    let orca_written = apply_orca_plans(home, orca_plans, &mut warnings);
    changed.extend(orca_written);
    Ok((changed, warnings))
}

/// 등급 1 이상(미승인 `rules/` 커밋 존재 시 등급 2) `Approval`을 명시적으로 요구하는 통합 `sync` + Orca 동기화 진입점.
pub fn sync_approved_with_orca_at(
    home: &Path,
    opts: &OrcaSyncOptions<'_>,
    approval: &Approval,
) -> Result<(Vec<PathBuf>, Vec<String>), SyncWriteError> {
    if approval.tier() < ApprovalTier::Tier1 {
        let region_plan = plan_at(home, opts.dev_repo_root)?;
        let (orca_plans, _) = plan_orca_profiles_sync_at(home, opts)
            .map_err(|m| SyncWriteError::Plan(SyncPlanError::Other(m)))?;
        let has_changes = !region_plan.plans.is_empty() || !orca_plans.is_empty();
        let need = if has_changes
            && inspect_unapproved_profile_commits_at(home)
                .map_err(|e| SyncWriteError::Audit(e.to_string()))?
                .touches_rules
        {
            ApprovalTier::Tier2.as_u8()
        } else {
            ApprovalTier::Tier1.as_u8()
        };
        return Err(SyncWriteError::InsufficientTier {
            have: approval.tier().as_u8(),
            need,
        });
    }
    sync_with_orca_at(home, opts, Some(approval), false)
}
