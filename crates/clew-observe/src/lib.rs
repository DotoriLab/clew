#![forbid(unsafe_code)]
//! clew L2 관측 읽기 도메인: `status`(`--json` 스냅샷 포함), `cost`(링크 스킬 · `SessionStart` · `--actual`),
//! `report`(`stats`), `rules audit`, `doctor`/`weekly` 감사(`audit`), `title` 조회 로직 (V4-04 · V4c).

pub mod audit;
pub mod cost;
pub mod cost_actual;
pub mod rules_audit;
pub mod session_start_cost;
pub mod stats;
pub mod status;

pub use audit::{
    audit_at, count_python_delegated_commands, AuditFinding, AuditInputs, AuditReport,
    FIX_DEV_INSTALL_MODE, FIX_HOOK_ERRORS, FIX_LEFTOVER_BACKUPS, FIX_PLAINTEXT_MCP_AUTH,
    FIX_PY_CHECK_DISABLED, FIX_SHADOWING_CLEW, FIX_UNAPPROVED_COMMITS,
};
pub use clew_agents::title_fmt::{
    build_title, build_title_with, detect_project_tag, normalize_tag, MAX_TITLE_LEN,
};
pub use cost::{
    extract_toml_description, extract_yaml_description, format_size_warning_en, project_rules_cost,
    project_rules_cost_at, size_warnings, skill_description_cost, skill_description_cost_at,
    turn_costs, turn_costs_at, AgentDescriptionCost, DescEntry, ProjectRulesCost, TurnCostError,
    TurnCostItem, FILE_LIMIT, WARN_BYTES,
};
pub use cost_actual::{
    actual_costs, actual_costs_at, first_usage_in_transcript, latest_first_usage_at,
    latest_first_usage_status_at, ActualUsageSample, ActualUsageStatus, AgentActualCostRow,
};
pub use rules_audit::{audit_rules, audit_rules_at, RuleAuditRow};
pub use session_start_cost::{
    classify_session_start_matcher, session_start_costs, session_start_costs_at, SessionStartEntry,
};
pub use stats::{
    format_report_line, iso_week_of, iso_week_of_unix_days, read_stats, read_stats_at,
    recent_iso_weeks, zero_stats, WeekCounts, WEEKS_KEPT,
};
pub use status::{
    active_pending_count_lenient_at, collection_text_at, format_status_line_en, rule_count_at,
    signal_span_lenient_at, status_line, status_line_at, status_snapshot, status_snapshot_at,
};
