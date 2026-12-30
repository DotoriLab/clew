#![forbid(unsafe_code)]
//! clew L2 에이전트 어댑터 도메인: 훅 입출력 파서(`hook_io`), 이벤트 표(`events`),
//! 설정 훅 엔트리 생성·인식(`hook_entry`), 프로젝트 격리 규칙 로더(`project_rules`),
//! 에이전트별 경로·템플릿 어댑터(`adapter`), 세션 제목 포매터(`title_fmt`).

pub mod adapter;
pub mod events;
pub mod hook_entry;
pub mod hook_io;
pub mod hook_output;
pub mod project_rules;
pub mod project_rules_status;
pub mod project_rules_write;
pub mod title_fmt;

pub use adapter::{
    adapter_fragments, agent_def_extension, agent_defs_dir_at, agent_event_commands, bin_dir_at,
    clew_bin_file_at, clew_sh_bin_file_at, codex_rules_status, codex_rules_target_at, dedupe_paths,
    evolve_skill_dir_at, exe_name, global_instruction_file_at, hook_bin_file_at,
    hook_settings_file_at, is_clew_agent_def_file, is_clew_skill, is_safe_orca_profile_settings_at,
    orca_fragments, orca_profile_settings, orca_profile_settings_at, orca_profile_targets_at,
    orca_profiles_root_at, orca_vault_fragments, skills_dir_at, verification_status,
    CodexRulesStatus,
};
pub use events::{
    core_hook_bindings, extra_hook_spec, extra_hooks_for_agent, extras_spec, pre_tool_matcher,
    supports_turn_start_notice, CoreHookBinding, HookEventKind,
};
pub use hook_entry::{
    build_hook_entry, build_hook_entry_with_prefix, extract_hook_kind, format_native_hook_command,
    is_clew_hook_command, HookEntryError, CLEW_HOOK_SCOPE, HOOKS_SCOPE,
};
pub use hook_io::{
    parse_hook_stdin, parse_hook_value, render_pre_tool_output, render_session_start_context,
    render_stop_output, HookInput, HookStdinOutcome, PreToolDecision, StdinErrorKind, StopDecision,
    MAX_STDIN_BYTES,
};
pub use project_rules::{
    add_rule, add_rule_at, approve_rule, approve_rule_at, approved_rules, approved_rules_at,
    encode_manifest_ascii_json, format_list_output, guard_findings, list_rule_statuses,
    list_rule_statuses_at, list_rules, list_rules_at, prepare_add_rule, prepare_add_rule_at,
    prepare_remove_rule, prepare_remove_rule_at, project_id, project_rules_dir,
    project_rules_dir_at, read_rule, read_rule_at, remove_rule, remove_rule_at,
    render_project_rules, render_project_rules_at, rule_path, rule_path_at, run_session_start_hook,
    run_session_start_hook_at, unapproved_rules_summary, unapproved_rules_summary_at,
    validate_body, validate_slug, AddRulePreview, ProjectRulesError, RemoveRulePreview,
    MAX_RULE_BYTES, MAX_TOTAL_BYTES, PROJECT_RULE_APPROVAL_TIER,
};
pub use title_fmt::{
    build_title, build_title_with, detect_project_tag, normalize_tag, MAX_TITLE_LEN,
};
