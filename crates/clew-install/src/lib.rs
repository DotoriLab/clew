#![forbid(unsafe_code)]
//! clew L2 설치 · 레거시 탐지 · 이름 충돌 · 진단 도메인 (V4-09 · V7-02).

pub mod agent_defs;
pub mod allow_write;
pub mod bin_swap;
pub mod desktop_shortcut;
pub mod doctor;
pub mod doctor_checks;
pub mod doctor_i18n;
pub mod doctor_runtime;
pub mod doctor_warnings;
pub mod extras_write;
pub mod install_apply;
pub mod install_plan;
pub mod legacy;
pub mod orca_sync;
pub mod query;
pub mod shim_snapshot;
pub mod shim_write;
pub mod slot;
pub mod slot_archive;
pub mod slot_doctor;
mod slot_swap;
pub mod uninstall_apply;
pub mod update_privacy;
pub mod user_path;
pub mod watch;

pub use agent_defs::{
    agent_def_conflicts_at, agent_def_missing_at, agent_def_names, load_embedded_agent_sources,
    parse_agent_source, render_agent_def, render_all_agent_defs, AgentSource,
};
pub use allow_write::{
    apply_mcp_allow_write_at, validate_allow_write_dir_at, validate_allow_write_dirs_at,
};
pub use bin_swap::{
    add_to_path_at, bin_dest_at, cleanup_stale_swap_files, has_usable_native_bin_at,
    install_binaries_at, is_recorded_native_bin_at, remove_from_path_unlocked_at,
    remove_installed_binaries_at, resolve_bin_sources_at, retire_binary, swap_binary,
    write_runtime_install_unlocked_at, MANAGED_BIN_STEMS, MCP_PREV_KEY,
};
pub use desktop_shortcut::{
    desktop_dir_at, install_desktop_ui_shortcut_at, remove_desktop_ui_shortcut_at,
};
pub use doctor::{
    extra_file_states_at, extra_states_at, hook_status_at, notice_lines_at,
    orca_profile_notices_at, other_hooks_at, safe_fix_plan, DoctorEnv, DoctorExternalProbe,
    DoctorLifecycleReport, CORE_EVENTS,
};
pub use doctor_checks::{check_problems_at, format_python_json_decode_error};
pub use doctor_i18n::{
    translate_fix_en, translate_hook_line_en, translate_notice_line_en, translate_orca_notice_en,
    translate_reason_en,
};
pub use doctor_runtime::{
    bin_problems_at, detect_checkout_root_at, git_problem, is_checkout_dir,
    runtime_install_mode_at, runtime_problem_at,
};
pub use doctor_warnings::{count_unapproved_project_rules_at, diagnose_at, DiagnosticRows};
pub use extras_write::{
    evolve_skill_desired_at, keep_user_copy_at, plan_evolve_skills_at, plan_extra_files_at,
    prune_made_dirs_unlocked_at, remove_all_extra_files_at, remove_evolve_skill_at,
    write_extra_files_unlocked_at, PlannedExtraFiles, CODEX_CLEW_RULES_BYTES,
};
pub use install_apply::{install_at, install_with_warnings_at, InstallOptions, InstallOutcome};
pub use install_plan::{check_repo_path, planned_agents_at, CLEW_SH_SERVER};
pub use legacy::{
    find_legacy, find_legacy_at, format_legacy_error, has_legacy_hook_in_command, DOCTOR_FIX,
    DOCTOR_PROBLEM, INIT_MESSAGE, PROFILE_SETTINGS_MAX_BYTES,
};
pub use orca_sync::{
    plan_orca_profiles_sync_at, sync_approved_with_orca_at, sync_orca_profiles_at,
    sync_with_orca_at, OrcaSyncOptions,
};
pub use query::{
    clew_files_at, detect_agents_at, extra_claude_settings_at, extra_skip_reason_at,
    is_clew_run_py, is_clew_shim, is_quiet_skip_at, isolated_shadowing_clew_command_at,
    profile_language_at, run_file_at, shadowing_clew_command, shadowing_clew_command_at,
    shadowing_clew_command_with, shim_file_at, split_extras_at, SkipCode,
};
pub use shim_snapshot::{
    check_restore_shim_targets_at, merge_restored_user_path, read_path_shim_snapshot_at,
    restore_path_shim_snapshot_at, rollback_path_and_shim_at, save_path_shim_snapshot_at,
    shim_snapshot_file_at, LoadedShimSnapshot,
};
pub use shim_write::{is_clew_run_py_text, is_clew_shim_bytes, remove_shim_at, restore_shim_files};
pub use slot::{
    app_dir_at, current_slot_file_at, find_rollback_target_at, install_slot_bundle_at,
    install_slot_bundle_with_fault_at, preview_slot_bundle_at, previous_slot_file_at,
    read_current_slot_at, read_previous_slot_at, resolve_packs_root_at, rollback_slot_at,
    rollback_slot_with_fault_at, slot_dir_at, SlotCrashPoint, SlotInstallOutcome,
    TEST_SLOT_CRASH_ENV,
};
pub use slot_archive::{
    resolve_system_tar_exe, verify_and_open_bundle, verify_slot_tree_at, OpenedSlotBundle,
};
pub use slot_doctor::{
    cleanup_slots_on_uninstall_at, read_active_slot_manifest_at, slot_bin_problems_at,
    slot_recorded_bin_hashes_at,
};
pub use uninstall_apply::{uninstall_at, UninstallOutcome};
pub use update_privacy::{
    apply_update_at, check_update_at, consent_notice_at, consent_text_at, pause_collection_at,
    record_consent_at, resume_collection_at, scan_wipe_targets_at, wipe_at, wipe_plan_at,
    UpdatePreview,
};
pub use user_path::{
    path_with, path_without, posix_path_hint_at, resolve_user_path_backend_for,
    FakeUserPathBackend, FileUserPathBackend, SandboxTextUserPathBackend, SystemUserPathBackend,
    UserPathBackend, REG_EXPAND_SZ_KIND, REG_SZ_KIND, TEST_USER_PATH_FILE_ENV,
};
pub use watch::{
    capture_at, diff_snapshot_at, save_snapshot_at, snapshot_file_at, tracked_paths_at,
};
