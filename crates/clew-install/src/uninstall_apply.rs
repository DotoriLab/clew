//! `clew uninstall` 도메인 제거 오케스트레이션 (`clew/core/install.py:uninstall`, V5-05).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    bin_dir_at, clew_sh_bin_file_at, dedupe_paths, evolve_skill_dir_at, global_instruction_file_at,
    hook_settings_file_at, orca_profile_settings_at,
};
use clew_contracts::{AgentId, Approval, ApprovalTier, InstallMode};
use clew_kernel::atomic::{clew_backup_path, is_link, write_atomic_bytes};
use clew_kernel::lock::acquire;
use clew_kernel::region::delete_if_created_by_region;
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use clew_kernel::settings_edit::{
    plan_json_mcp_command, plan_remove_json_mcp_server, plan_remove_toml_mcp_server,
    plan_toml_mcp_command, read_json_mcp_command, read_toml_mcp_command, uninstall_hooks_file,
};
use clew_kernel::state::set_pause_at;
use clew_packs::remove_all_packs_at;
use clew_rules::{recorded_vaults_at, remove_all_regions_at};
use serde_json::Value;

use crate::bin_swap::{
    ensure_lock_file_at, remove_from_path_unlocked_at, remove_installed_binaries_at, MCP_PREV_KEY,
};
use crate::extras_write::{remove_all_extra_files_at, remove_evolve_skill_at};
use crate::install_plan::{
    is_safe_orca_profile_settings, mcp_target_files_at, same_cmd_target, CLEW_SH_SERVER,
};
use crate::legacy::PROFILE_SETTINGS_MAX_BYTES;
use crate::shim_write::{remove_shim_at, restore_shim_files};
use crate::user_path::{path_without, UserPathBackend};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallOutcome {
    pub changed: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

fn valid_restore_mcp_command<'a>(old_cmd: Option<&'a str>, clew_sh_path: &Path) -> Option<&'a str> {
    let cmd = old_cmd?.trim();
    if cmd.is_empty() || same_cmd_target(cmd, clew_sh_path) {
        return None;
    }
    let cand = Path::new(cmd.trim_matches('"'));
    (!is_link(cand) && cand.is_file()).then_some(cmd)
}

fn restore_or_clean_mcp_clew_sh_at(
    home: &Path,
    clew_sh_path: &Path,
    prev_map: &BTreeMap<String, String>,
    changed: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) -> bool {
    let mut keep_binary = false;
    let (json_targets, toml_path) = mcp_target_files_at(home);
    let bin_name = clew_sh_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    for path in &json_targets {
        if is_link(path) || !path.is_file() {
            continue;
        }
        let current = read_json_mcp_command(path, CLEW_SH_SERVER);
        let Some(cur_cmd) = current else {
            if fs::read_to_string(path)
                .map(|t| t.contains(&bin_name))
                .unwrap_or(false)
            {
                keep_binary = true;
                warnings.push(format!(
                    "{}: MCP 설정을 해석하지 못해 {} 실행 파일을 유지한다",
                    path.display(),
                    clew_sh_path.display()
                ));
            }
            continue;
        };
        if !same_cmd_target(&cur_cmd, clew_sh_path) {
            continue;
        }
        let key = path.to_string_lossy().into_owned();
        let restore_cmd =
            valid_restore_mcp_command(prev_map.get(&key).map(String::as_str), clew_sh_path);
        let edit_res = match restore_cmd {
            Some(rcmd) => plan_json_mcp_command(path, CLEW_SH_SERVER, rcmd).map(|p| (p, false)),
            None => plan_remove_json_mcp_server(path, CLEW_SH_SERVER).map(|p| (p, true)),
        };
        match edit_res {
            Ok((Some(planned), was_removed)) => {
                if let Err(err) = write_atomic_bytes(path, &planned, false) {
                    warnings.push(format!(
                        "{}: MCP 등록 정리에 실패했다 ({err})",
                        path.display()
                    ));
                } else {
                    changed.push(path.clone());
                    if was_removed {
                        warnings.push(format!(
                            "{}: 원래 clew-sh 경로가 없어 MCP 등록을 함께 정리했다",
                            path.display()
                        ));
                    }
                }
            }
            Ok((None, _)) => {}
            Err(err) => warnings.push(format!(
                "{}: MCP 등록 정리에 실패했다 ({err})",
                path.display()
            )),
        }
        if read_json_mcp_command(path, CLEW_SH_SERVER)
            .is_some_and(|after| same_cmd_target(&after, clew_sh_path))
        {
            keep_binary = true;
            warnings.push(format!(
                "{}: clew-sh MCP 등록이 남아 있어 {} 실행 파일을 유지한다",
                path.display(),
                clew_sh_path.display()
            ));
        }
    }

    if !is_link(&toml_path) && toml_path.is_file() {
        let current = read_toml_mcp_command(&toml_path, CLEW_SH_SERVER);
        if let Some(cur_cmd) = current {
            if same_cmd_target(&cur_cmd, clew_sh_path) {
                let key = toml_path.to_string_lossy().into_owned();
                let restore_cmd =
                    valid_restore_mcp_command(prev_map.get(&key).map(String::as_str), clew_sh_path);
                let edit_res =
                    match restore_cmd {
                        Some(rcmd) => plan_toml_mcp_command(&toml_path, CLEW_SH_SERVER, rcmd)
                            .map(|p| (p, false)),
                        None => plan_remove_toml_mcp_server(&toml_path, CLEW_SH_SERVER)
                            .map(|p| (p, true)),
                    };
                match edit_res {
                    Ok((Some(planned), was_removed)) => {
                        if let Err(err) = write_atomic_bytes(&toml_path, &planned, false) {
                            warnings.push(format!(
                                "{}: MCP 등록 정리에 실패했다 ({err})",
                                toml_path.display()
                            ));
                        } else {
                            changed.push(toml_path.clone());
                            if was_removed {
                                warnings.push(format!(
                                    "{}: 원래 clew-sh 경로가 없어 MCP 등록을 함께 정리했다",
                                    toml_path.display()
                                ));
                            }
                        }
                    }
                    Ok((None, _)) => {}
                    Err(err) => warnings.push(format!(
                        "{}: MCP 등록 정리에 실패했다 ({err})",
                        toml_path.display()
                    )),
                }
                if read_toml_mcp_command(&toml_path, CLEW_SH_SERVER)
                    .is_some_and(|after| same_cmd_target(&after, clew_sh_path))
                {
                    keep_binary = true;
                    warnings.push(format!(
                        "{}: clew-sh MCP 등록이 남아 있어 {} 실행 파일을 유지한다",
                        toml_path.display(),
                        clew_sh_path.display()
                    ));
                }
            }
        } else if fs::read_to_string(&toml_path)
            .map(|t| t.contains(&bin_name))
            .unwrap_or(false)
        {
            keep_binary = true;
            warnings.push(format!(
                "{}: MCP 설정을 해석하지 못해 {} 실행 파일을 유지한다",
                toml_path.display(),
                clew_sh_path.display()
            ));
        }
    }

    keep_binary
}

fn remove_command_phase_at(
    home: &Path,
    backend: &mut dyn UserPathBackend,
    changed: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
    errors: &mut Vec<String>,
) -> Result<(), String> {
    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;
    let rt_path = home.join(".clew").join("runtime.json");
    let rt = read_runtime_at(&rt_path);

    let mut instructions: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| global_instruction_file_at(home, a))
        .collect();
    instructions.extend(recorded_vaults_at(home));

    for path in &instructions {
        if let Err(err) = delete_if_created_by_region(path) {
            errors.push(format!("{}: {err}", path.display()));
        }
    }
    let mut bak_targets = instructions;
    bak_targets.extend(
        AgentId::ALL
            .into_iter()
            .map(|a| hook_settings_file_at(home, a)),
    );
    for path in bak_targets {
        let bak = clew_backup_path(&path);
        if let Err(err) = fs::remove_file(&bak) {
            if err.kind() != std::io::ErrorKind::NotFound {
                errors.push(format!("{}: {err}", bak.display()));
            }
        }
    }
    if !errors.is_empty() {
        return Ok(());
    }

    let prev_mcp: BTreeMap<String, String> = rt
        .extra
        .get(MCP_PREV_KEY)
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let keep_clew_sh = restore_or_clean_mcp_clew_sh_at(
        home,
        &clew_sh_bin_file_at(home),
        &prev_mcp,
        changed,
        warnings,
    );
    let mut keep_stems = BTreeSet::new();
    if keep_clew_sh {
        keep_stems.insert("clew-sh".to_string());
    }
    let recorded_hashes = if rt.install_mode == Some(InstallMode::Slot) {
        crate::slot_doctor::slot_recorded_bin_hashes_at(home)
            .or_else(|| rt.bin_hashes.clone())
            .unwrap_or_default()
    } else {
        rt.bin_hashes.clone().unwrap_or_default()
    };
    let removed_bins = remove_installed_binaries_at(home, &recorded_hashes, &keep_stems, warnings)
        .map_err(|e| e.to_string())?;

    let removed_shim = match remove_shim_at(home, warnings) {
        Ok(s) => s,
        Err(err) => {
            let _ = restore_shim_files(&removed_bins);
            return Err(err.to_string());
        }
    };

    match remove_from_path_unlocked_at(home, backend) {
        Ok(removed_path) => {
            if !removed_path && cfg!(windows) {
                if let Ok((val, _)) = backend.read_user_path() {
                    let bin_dir = bin_dir_at(home).to_string_lossy().into_owned();
                    if path_without(&val, &bin_dir) != val {
                        warnings.push(format!(
                            "PATH의 {bin_dir}는 clew가 추가한 기록이 없어 남겼다"
                        ));
                    }
                }
            }
        }
        Err(err) => {
            let mut rollback_all = removed_bins;
            rollback_all.extend(removed_shim);
            let _ = restore_shim_files(&rollback_all);
            return Err(err.to_string());
        }
    }

    if rt_path.exists() {
        let mut next_rt = read_runtime_at(&rt_path);
        next_rt.path_added = None;
        next_rt.vault_files = None;
        next_rt.made_dirs = None;
        next_rt.extra.remove(MCP_PREV_KEY);
        if keep_clew_sh {
            let kept_hash = next_rt
                .bin_hashes
                .as_ref()
                .and_then(|m| m.get("clew-sh").cloned());
            next_rt.bin_hashes = kept_hash.map(|h| {
                let mut m = BTreeMap::new();
                m.insert("clew-sh".to_string(), h);
                m
            });
        } else {
            next_rt.bin_hashes = None;
            if next_rt.install_mode == Some(InstallMode::Slot) {
                crate::slot_doctor::cleanup_slots_on_uninstall_at(home);
                next_rt.install_mode = None;
            }
        }
        save_runtime_at_unlocked(&rt_path, &next_rt).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 훅 엔트리, `evolve` 스킬, 선택 파일, Orca 프로필 훅, 관리 구간, 스킬 팩, 설치 바이너리/shim/PATH를 제거하되
/// `profile/`과 `~/.clew/backup/`은 보존한다 (`clew/core/install.py:uninstall`, V5-05).
///
/// 반드시 등급 2(OS 인증) 이상의 `&Approval`을 받아야만 수행된다.
pub fn uninstall_at(
    home: &Path,
    local_data_dir: &Path,
    orca_profiles_override: Option<&[PathBuf]>,
    approval: &Approval,
    backend: &mut dyn UserPathBackend,
    test_now: Option<&str>,
) -> Result<UninstallOutcome, String> {
    clew_kernel::backup::with_backup_run_at(home, || {
        uninstall_inner_at(
            home,
            local_data_dir,
            orca_profiles_override,
            approval,
            backend,
            test_now,
        )
    })
}

fn uninstall_inner_at(
    home: &Path,
    local_data_dir: &Path,
    orca_profiles_override: Option<&[PathBuf]>,
    approval: &Approval,
    backend: &mut dyn UserPathBackend,
    test_now: Option<&str>,
) -> Result<UninstallOutcome, String> {
    if approval.tier() < ApprovalTier::Tier2 {
        return Err(format!(
            "clew uninstall에는 등급 2(OS 인증) 승인이 필요하다 (전달됨: 등급 {})",
            approval.tier().as_u8()
        ));
    }
    let mut changed = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    let rt_path = home.join(".clew").join("runtime.json");
    if rt_path.exists() && read_runtime_at(&rt_path) == Default::default() {
        warnings.push(format!(
            "{}을 읽지 못했다. PATH 항목은 직접 확인한다",
            rt_path.display()
        ));
    }

    if let Err(err) = set_pause_at(&local_data_dir.join("state.json"), true) {
        warnings.push(format!("수집을 멈추지 못했다: {err}"));
    }

    for path in dedupe_paths(
        AgentId::ALL
            .into_iter()
            .map(|a| hook_settings_file_at(home, a)),
    ) {
        match uninstall_hooks_file(&path, true) {
            Ok((done, notes)) => {
                for n in notes {
                    warnings.push(format!("{}: {n}", path.display()));
                }
                if done {
                    changed.push(path);
                }
            }
            Err(err) => errors.push(format!("{}: {err}", path.display())),
        }
    }

    let mut seen_skill_dirs = Vec::new();
    for agent in AgentId::ALL {
        let folder = evolve_skill_dir_at(home, agent);
        if dedupe_paths(vec![folder.clone()])
            .into_iter()
            .any(|d| seen_skill_dirs.contains(&d))
        {
            continue;
        }
        seen_skill_dirs.extend(dedupe_paths(vec![folder.clone()]));
        match remove_evolve_skill_at(home, &folder, agent, &mut warnings, test_now) {
            Ok(true) => {
                if folder.exists() {
                    warnings.push(format!(
                        "{}: clew가 넣지 않은 파일이 있어 폴더를 남겼다",
                        folder.display()
                    ));
                }
                changed.push(folder);
            }
            Ok(false) => {}
            Err(err) => errors.push(format!("{}: {err}", folder.display())),
        }
    }

    changed.extend(remove_all_extra_files_at(
        home,
        &mut warnings,
        &mut errors,
        test_now,
    ));

    let orca_targets = orca_profiles_override
        .map(|s| s.to_vec())
        .unwrap_or_else(|| orca_profile_settings_at(home));
    for path in orca_targets {
        if !is_safe_orca_profile_settings(home, &path) {
            warnings.push(format!(
                "{}: 확인한 뒤 링크로 바뀌어 건너뛴다",
                path.display()
            ));
            continue;
        }
        if fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > PROFILE_SETTINGS_MAX_BYTES {
            warnings.push(format!("너무 커서 건드리지 않는다: {}", path.display()));
            continue;
        }
        match uninstall_hooks_file(&path, false) {
            Ok((done, notes)) => {
                for n in notes {
                    warnings.push(format!("{}: {n}", path.display()));
                }
                if done {
                    changed.push(path);
                }
            }
            Err(clew_kernel::settings_edit::SettingsEditError::Io { path: _, error }) => {
                errors.push(format!("{}: {error}", path.display()));
            }
            Err(err) => warnings.push(format!("{}: {err}", path.display())),
        }
    }

    match remove_all_regions_at(home, &mut warnings) {
        Ok(reg_changed) => changed.extend(reg_changed),
        Err(reg_err) => {
            changed.extend(reg_err.changed.clone());
            errors.push(reg_err.to_string());
        }
    }

    match remove_all_packs_at(home, &mut warnings, test_now) {
        Ok(pack_changed) => changed.extend(pack_changed),
        Err(err) => errors.push(err),
    }

    if errors.is_empty() {
        changed.extend(crate::desktop_shortcut::remove_desktop_ui_shortcut_at(home));
        if let Err(err) =
            remove_command_phase_at(home, backend, &mut changed, &mut warnings, &mut errors)
        {
            errors.push(err);
        }
    }

    Ok(UninstallOutcome {
        changed,
        warnings,
        errors,
    })
}
