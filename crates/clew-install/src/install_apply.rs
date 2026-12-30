//! `clew init` 도메인 설치 오케스트레이션 (V5-05 · V7-02).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    clew_sh_bin_file_at, hook_bin_file_at, hook_settings_file_at, orca_profile_targets_at,
};
use clew_contracts::{AgentId, Approval, ApprovalTier, DEFAULT_EXTRAS};
use clew_kernel::atomic::{check_writable, is_link, write_atomic_bytes};
use clew_kernel::lock::acquire;
use clew_kernel::profile_repo::{
    check_extra_names, compute_next_extras, init_profile_at, merge_agents_at, read_profile_repo_at,
    set_extras_at, set_orca_at,
};
use clew_kernel::runtime::read_runtime_at;
use clew_kernel::settings_edit::{plan_install_entries, plan_rewrite_hook_commands};
use clew_kernel::state::ensure_salt_at;
use clew_rules::{check_vault_dir_at, dedupe_plans, sync_all_at, SyncWriteError};
use serde_json::Value;

use crate::allow_write::{apply_mcp_allow_write_at, validate_allow_write_dir_at};
use crate::bin_swap::{
    bin_dest_at, ensure_lock_file_at, has_usable_native_bin_at, install_binaries_at,
    is_recorded_native_bin_at, remove_obsolete_python_shim_at, resolve_bin_sources_at,
    write_runtime_install_unlocked_at,
};
use crate::extras_write::{
    keep_user_copy_at, plan_evolve_skills_at, plan_extra_files_at, write_extra_files_unlocked_at,
};
use crate::install_plan::{
    build_agent_hook_entries, build_hook_command_str, check_instruction_files_at,
    check_shim_ownership_at, is_safe_orca_profile_settings, native_event_kind_map,
    rewrite_mcp_clew_sh_paths_at,
};
use crate::legacy::PROFILE_SETTINGS_MAX_BYTES;
use crate::query::{
    is_clew_run_py, is_clew_shim, is_quiet_skip_at, profile_language_at, run_file_at, shim_file_at,
    split_extras_at,
};
use crate::shim_snapshot::save_path_shim_snapshot_at;
use crate::user_path::UserPathBackend;

#[derive(Debug, Clone)]
pub struct InstallOptions<'a> {
    pub agents: Vec<AgentId>,
    pub orca: bool,
    pub orca_vault: Option<String>,
    pub with_extras: Vec<String>,
    pub without_extras: Vec<String>,
    pub allow_write_dirs: Vec<PathBuf>,
    pub approval: Option<&'a Approval>,
    pub first_install: bool,
    pub bin_src_dir: Option<PathBuf>,
    pub env_bin_src_dir: Option<String>,
    pub dev_repo_root: Option<PathBuf>,
    pub cmd_prefix_override: Option<String>,
    pub orca_profiles_override: Option<Vec<PathBuf>>,
    pub local_data_dir: PathBuf,
    pub test_now: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    pub changed: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub sync_deferred: bool,
}

fn compute_next_extras_at_preflight(home: &Path, add: &[String], drop: &[String]) -> Vec<String> {
    let existing = read_profile_repo_at(home)
        .ok()
        .and_then(|p| p.raw.get("extras").cloned());
    let base = existing.as_ref().and_then(Value::as_array).map(|arr| {
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    let defaults: Vec<String> = DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect();
    compute_next_extras(base.as_deref().unwrap_or(&defaults), add, drop)
}

/// 3대 에이전트 훅 설정, `~/.clew/bin/` 바이너리/shim, `profile/`, `runtime.json`, `state.json`, 관리 구간을 설치한다
/// (`clew/core/install.py:install`, V5-05).
pub fn install_at(
    home: &Path,
    opts: &InstallOptions<'_>,
    backend: &mut dyn UserPathBackend,
) -> Result<InstallOutcome, String> {
    let mut discarded = Vec::new();
    install_with_warnings_at(home, opts, backend, &mut discarded)
}

/// 중간 실패 시에도 이미 수집된 경고 목록(`warnings_out`)을 호출자에게 보존해 돌려준다.
pub fn install_with_warnings_at(
    home: &Path,
    opts: &InstallOptions<'_>,
    backend: &mut dyn UserPathBackend,
    warnings_out: &mut Vec<String>,
) -> Result<InstallOutcome, String> {
    clew_kernel::backup::with_backup_run_at(home, || {
        install_inner_at(home, opts, backend, warnings_out)
    })
}

fn format_hook_plan_err(path: &Path, err: clew_kernel::settings_edit::SettingsEditError) -> String {
    use clew_kernel::settings_edit::SettingsEditError;
    match err {
        SettingsEditError::InvalidJson(_)
        | SettingsEditError::NotObject
        | SettingsEditError::PathNotObject(_)
        | SettingsEditError::PathNotArray(_)
        | SettingsEditError::ReplacementNotClew(_)
        | SettingsEditError::InvalidToml(_) => format!("{}: {err}", path.display()),
        other => other.to_string(),
    }
}

fn install_inner_at(
    home: &Path,
    opts: &InstallOptions<'_>,
    backend: &mut dyn UserPathBackend,
    notes: &mut Vec<String>,
) -> Result<InstallOutcome, String> {
    if let Some(vault) = &opts.orca_vault {
        check_vault_dir_at(home, opts.dev_repo_root.as_deref(), vault)?;
    }
    check_extra_names(&opts.with_extras)?;
    check_extra_names(&opts.without_extras)?;
    if !opts.without_extras.is_empty() {
        let Some(app) = opts.approval else {
            return Err(
                "선택 기능 해제(--without)에는 등급 2(OS 인증) 승인이 필요하다".to_string(),
            );
        };
        if app.tier() < ApprovalTier::Tier2 {
            return Err(format!(
                "선택 기능 해제(--without)에는 등급 2(OS 인증) 승인이 필요하다 (전달됨: 등급 {})",
                app.tier().as_u8()
            ));
        }
    }
    let mut validated_allow_write = Vec::new();
    if !opts.allow_write_dirs.is_empty() {
        let Some(app) = opts.approval else {
            return Err("--allow-write 등록에는 등급 2(OS 인증) 승인이 필요하다".to_string());
        };
        if app.tier() < ApprovalTier::Tier2 {
            return Err(format!(
                "--allow-write 등록에는 등급 2(OS 인증) 승인이 필요하다 (전달됨: 등급 {})",
                app.tier().as_u8()
            ));
        }
        for dir in &opts.allow_write_dirs {
            let raw = dir.to_string_lossy();
            let clean = validate_allow_write_dir_at(&raw, home)?;
            if !validated_allow_write.contains(&clean) {
                validated_allow_write.push(clean);
            }
        }
    }
    let add = &opts.with_extras;
    let drop = &opts.without_extras;
    let bin_sources = resolve_bin_sources_at(
        home,
        opts.bin_src_dir.as_deref(),
        opts.env_bin_src_dir.as_deref(),
        None,
        opts.dev_repo_root.as_deref(),
    );
    let has_clew_bin = bin_sources.contains_key("clew") || has_usable_native_bin_at(home, "clew");
    let has_hook_bin =
        bin_sources.contains_key("clew-hook") || has_usable_native_bin_at(home, "clew-hook");
    let has_native_cli =
        bin_sources.contains_key("clew") || is_recorded_native_bin_at(home, "clew", None);
    check_shim_ownership_at(home, true)?;
    check_instruction_files_at(home, &opts.agents)?;
    let hook_bin = hook_bin_file_at(home);

    for stem in bin_sources.keys() {
        let dest_bin = bin_dest_at(home, stem);
        if fs::symlink_metadata(&dest_bin).is_ok() && is_link(&dest_bin) {
            return Err(format!(
                "설치 대상 실행 파일이 링크다: {}",
                dest_bin.display()
            ));
        }
    }

    let wanted = compute_next_extras_at_preflight(home, add, drop);
    let language = profile_language_at(home);
    let (installed_extras, skipped) = split_extras_at(home, &wanted, &opts.agents, &language);

    let mut hooks = Vec::new();
    let mut desired_hooks = Vec::new();
    let mut claude_hook_entries: Option<Vec<(Vec<String>, Value)>> = None;
    for &agent in &opts.agents {
        let path = hook_settings_file_at(home, agent);
        let entries = build_agent_hook_entries(
            agent,
            &installed_extras,
            &hook_bin,
            opts.cmd_prefix_override.as_deref(),
        )?;
        if agent == AgentId::Claude {
            claude_hook_entries = Some(entries.clone());
        }
        let planned =
            plan_install_entries(&path, &entries).map_err(|e| format_hook_plan_err(&path, e))?;
        if let Some(bytes) = planned {
            desired_hooks.push((path.clone(), bytes.clone()));
            hooks.push((path, bytes));
        } else if path.is_file() {
            desired_hooks.push((path.clone(), fs::read(&path).map_err(|e| e.to_string())?));
        }
    }
    dedupe_plans(desired_hooks)?;
    hooks = dedupe_plans(hooks)?;

    let (orca_candidates, orca_skipped) = match &opts.orca_profiles_override {
        Some(list) => (list.clone(), Vec::new()),
        None => orca_profile_targets_at(home),
    };
    for skipped_path in orca_skipped {
        notes.push(format!(
            "링크 또는 중복 경로라 건너뛴다: {}",
            skipped_path.display()
        ));
    }
    let mut orca_hooks = Vec::new();
    let native_map = native_event_kind_map();
    for path in orca_candidates {
        if !is_safe_orca_profile_settings(home, &path) {
            notes.push(format!(
                "링크 또는 중복 경로라 건너뛴다: {}",
                path.display()
            ));
            continue;
        }
        if fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > PROFILE_SETTINGS_MAX_BYTES {
            notes.push(format!("너무 커서 건드리지 않는다: {}", path.display()));
            continue;
        }
        let plan_res = if let Some(entries) = &claude_hook_entries {
            plan_install_entries(&path, entries)
        } else {
            plan_rewrite_hook_commands(
                &path,
                |kind| build_hook_command_str(AgentId::Claude, kind, &hook_bin),
                Some(&native_map),
            )
        };
        match plan_res {
            Ok(Some(bytes)) => orca_hooks.push((path, bytes)),
            Ok(None) => {}
            Err(err) => notes.push(format!("{}: {err}", path.display())),
        }
    }

    let (skills, skill_warns) = plan_evolve_skills_at(home, &opts.agents)?;
    notes.extend(skill_warns);
    for (name, reason) in skipped {
        if !is_quiet_skip_at(home, &name, &opts.agents, &language) {
            notes.push(format!("{name}: {reason}. 건너뛰었다"));
        }
    }
    let extra_files = plan_extra_files_at(home, &opts.agents, &installed_extras, &language)?;

    check_writable(&home.join(".clew").join("runtime.json")).map_err(|e| e.to_string())?;
    for (p, _) in hooks.iter().chain(skills.iter()) {
        check_writable(p).map_err(|e| e.to_string())?;
    }
    let clew_dir = home.join(".clew");
    if is_link(&clew_dir) {
        return Err(format!(
            "clew 폴더가 링크 · 정션이다: {}\n실제 폴더로 바꾼 뒤 다시 실행한다.",
            clew_dir.display()
        ));
    }
    if !has_clew_bin || !has_hook_bin {
        return Err(
            "네이티브 실행 파일(clew · clew-hook)이 없다: 먼저 `cargo xtask install`을 실행한다"
                .to_string(),
        );
    }

    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;

    let has_python_shim = is_clew_shim(&shim_file_at(home)) || is_clew_run_py(&run_file_at(home));
    if has_native_cli || has_python_shim {
        let up = backend.read_user_path().map_err(|e| e.to_string())?;
        let path_added = read_runtime_at(&home.join(".clew").join("runtime.json"))
            .path_added
            .unwrap_or(false);
        save_path_shim_snapshot_at(home, (&up.0, up.1), path_added, has_python_shim, None)?;
    }

    init_profile_at(home, &opts.agents)?;
    merge_agents_at(home, &opts.agents)?;
    if opts.orca || opts.orca_vault.is_some() {
        set_orca_at(home, opts.orca_vault.as_deref())?;
    }
    if !add.is_empty() || !drop.is_empty() {
        set_extras_at(home, add, drop)?;
    }

    let (written_bins, bin_hashes) = install_binaries_at(home, &bin_sources)?;
    write_runtime_install_unlocked_at(
        home,
        opts.dev_repo_root.as_deref(),
        (!bin_hashes.is_empty()).then_some(&bin_hashes),
        None,
    )?;
    remove_obsolete_python_shim_at(home);

    let mut sync_deferred = false;
    let changed_sync = match sync_all_at(
        home,
        opts.dev_repo_root.as_deref(),
        opts.approval,
        opts.first_install,
    ) {
        Ok((paths, sync_warns)) => {
            notes.extend(sync_warns);
            paths
        }
        Err(SyncWriteError::ConfirmRequired { .. } | SyncWriteError::InsufficientTier { .. }) => {
            sync_deferred = true;
            Vec::new()
        }
        Err(other) => return Err(other.to_string()),
    };

    ensure_salt_at(&opts.local_data_dir.join("state.json")).map_err(|e| e.to_string())?;

    let mut hook_written = Vec::new();
    for (path, data) in hooks {
        write_atomic_bytes(&path, &data, true).map_err(|e| e.to_string())?;
        hook_written.push(path);
    }
    let mut orca_written = Vec::new();
    for (path, data) in orca_hooks {
        if !is_safe_orca_profile_settings(home, &path) {
            notes.push(format!(
                "{}: 확인한 뒤 링크로 바뀌거나 사라져 건너뛴다",
                path.display()
            ));
            continue;
        }
        match write_atomic_bytes(&path, &data, false) {
            Ok(()) => orca_written.push(path),
            Err(err) => notes.push(format!(
                "{}: {err}. 이 프로필은 Orca가 다음 세션 시작 때 동기화한다",
                path.display()
            )),
        }
    }

    let existing_sh_bin = clew_sh_bin_file_at(home);
    let mut mcp_written = Vec::new();
    if bin_sources.contains_key("clew-sh")
        || (!is_link(&existing_sh_bin) && existing_sh_bin.is_file())
    {
        let (mw, prev) = rewrite_mcp_clew_sh_paths_at(home, &existing_sh_bin, notes);
        if !prev.is_empty() {
            write_runtime_install_unlocked_at(home, None, None, Some(&prev))?;
        }
        mcp_written = mw;
    }
    if !validated_allow_write.is_empty() {
        for p in apply_mcp_allow_write_at(home, &validated_allow_write, notes) {
            if !mcp_written.contains(&p) {
                mcp_written.push(p);
            }
        }
    }

    let mut skill_written = Vec::new();
    for (path, data) in skills {
        keep_user_copy_at(home, &path, &data, notes, opts.test_now.as_deref())
            .map_err(|e| e.to_string())?;
        write_atomic_bytes(&path, &data, false).map_err(|e| e.to_string())?;
        skill_written.push(path);
    }
    let extra_written = write_extra_files_unlocked_at(
        home,
        &extra_files,
        &wanted,
        &language,
        notes,
        opts.test_now.as_deref(),
    )?;

    let mut all_changed = changed_sync;
    all_changed.extend(written_bins);
    all_changed.extend(hook_written);
    all_changed.extend(orca_written);
    all_changed.extend(mcp_written);
    all_changed.extend(skill_written);
    all_changed.extend(extra_written);

    Ok(InstallOutcome {
        changed: all_changed,
        warnings: notes.clone(),
        sync_deferred,
    })
}
