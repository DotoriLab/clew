#![forbid(unsafe_code)]
//! clew L2 스킬 팩 · 마크다운 섹션 슬라이서 · 원격 SHA 고정 설치 도메인 (`clew/core/skill_slice.py` · `packs.py`, V4-04 · V5-05 · V6-03).

pub mod lens_migrate;
pub mod manifest;
pub mod modes_apply;
pub mod profile_import;
pub mod profile_snap;
pub mod remote;
pub mod remote_git;
pub mod remote_ops;
pub mod remote_stage;
pub mod skill_slice;
pub mod slot_packs;
pub mod store_read;
pub mod store_write;

pub use lens_migrate::{
    migrate_legacy_lenses_and_disabled_skills_at, LensMigrationReport, DISABLED_SKILLS_DIR,
};
pub use manifest::{
    load_shipped_manifest, parse_manifest_str, verify_official_manifest_entry_at,
    SHIPPED_MANIFEST_JSON,
};
pub use modes_apply::{
    apply_modes_at, collect_to_pool_at, write_active_modes_at, ModeApplyResult, PoolCollectResult,
};
pub use profile_snap::{
    build_profile_snapshot_at, describe_profile_import_preview_at,
    import_profile_snapshot_locked_at, is_safe_profile_rule_filename,
    load_and_validate_profile_snapshot, scan_profile_guard_issues, ProfileImportOutcome,
    ValidatedProfileSnapshot, MAX_PROFILE_IMPORT_BYTES,
};
pub use remote::{
    build_unlisted_github_pack_at, github_url, is_valid_commit_sha, parse_github_spec,
    require_manifest_pack_approval, require_unlisted_pack_approval, validate_commit_sha,
    validate_remote_url, validate_unlisted_commit_sha, PackError, PackUpdateRow, PackUpdateStatus,
    GIT_TIMEOUT, MANIFEST_PACK_APPROVAL_TIER, UNLISTED_PACK_APPROVAL_TIER,
};
pub use remote_git::{
    check_updates_at, download_pack_repo, ensure_no_git_links_in_scope, resolve_isolated_git_exe,
    resolve_remote_head_with, run_isolated_git_with_env,
};
pub use remote_ops::{
    format_pack_list_at, install_manifest_pack_at, install_unlisted_pack_at,
    install_unlisted_staged_bundle_at, remove_pack_approved_at, stage_summary, PREVIEW_CHARS,
    PREVIEW_FILES, PREVIEW_FINDINGS, PREVIEW_LINES,
};
pub use remote_stage::{
    collect_source_files_with_limits, stage_pack_bundle_at, stage_pack_bundle_with_options,
    verify_staged_pack, StagedPack, StagedPackBundle,
};
pub use skill_slice::{
    extract_sections, format_toc, parse_sections, resolve_skill_file, Section, SkillSliceError,
};
pub use slot_packs::{active_slot_packs_root_at, read_valid_current_slot_version_at};
pub use store_read::{
    all_installed_folders_at, installed_external_packs_at, installed_folders_at,
    is_valid_pack_name, load_manifest_at, pack_state_at, pack_summary_state_at,
    pool_folders_for_at, targets_for_pack_at, InstalledExternalPack, PackInstallState,
    PackManifestItem, PackReadError,
};
pub use store_write::{
    install_staged_pack_at, install_staged_pack_with_warnings_at, recover_pack_targets_at,
    removable_folders_at, remove_all_packs_at, remove_pack_at, PackInstallResult,
};
