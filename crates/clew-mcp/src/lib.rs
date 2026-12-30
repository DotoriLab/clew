#![forbid(unsafe_code)]
//! clew L2 MCP 도메인 (`crates/clew-mcp/`, V6-04): `.mcp.json` 카탈로그 검증 · 비밀/인증 헤더 차단,
//! 3대 에이전트 설정 조각 렌더링, 공식 CLI 인자 조립·엄격 검증 및 등급 2 `Approval` 필수 적용·다중 대상 일괄 원자 설정 등록/제거.

pub mod apply;
pub mod apply_validate;
pub mod catalog;
pub mod config_read;
pub mod config_store;
pub mod config_toml;
pub mod render;
pub mod secret_check;

pub use apply::{
    apply_catalog_approved, apply_catalog_with_resolver, build_apply_commands,
    build_remove_commands, check_cli_server_name, check_placeholders, remove_catalog_approved,
    remove_catalog_with_resolver, require_external_mcp_approval, require_mcp_remove_approval,
    validate_apply_commands, validate_remove_commands, ApplyResult, APPLY_AGENTS,
};
pub use catalog::{
    load_catalog, validate_server_spec, McpError, McpSecretFinding, APPLY_TIMEOUT,
    CLEW_SH_SERVER_NAME, EXTERNAL_MCP_APPROVAL_TIER, MCP_REMOVE_APPROVAL_TIER,
};
pub use config_read::{
    antigravity_mcp_config_file_at, antigravity_settings_file_at, claude_mcp_config_file_at,
    clew_sh_bin_path_at, clew_sh_catalog_at, codex_mcp_config_file_at,
    list_registered_mcp_servers_at, mcp_config_file_at, resolve_clew_sh_catalog_at,
    RegisteredMcpServer,
};
pub use config_store::{
    register_external_mcp_at, rewrite_antigravity_clew_sh_at, rewrite_clew_sh_registrations_at,
    unregister_mcp_servers_at,
};
pub use render::{
    format_command, format_command_posix, format_command_windows, is_bare_toml_key,
    render_antigravity, render_catalog, render_catalog_by_name, render_claude, render_codex,
    render_codex_toml, render_for_agent, toml_basic_string, toml_key,
};
pub use secret_check::{
    contains_brace_env_ref, find_secrets, inspect_plaintext_header_warnings, is_env_reference_shape,
};
