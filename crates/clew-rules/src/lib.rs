#![forbid(unsafe_code)]
//! clew L2 규칙 · 렌더링 · 모드 읽기 도메인 (`clew/core/rules.py` · `render.py` · `modes.py` 읽기 및 `turn_costs` · `size_warnings`, V4-04).

pub mod modes;
pub mod render;
pub mod rules;
pub mod sync;
pub mod sync_write;
pub mod turn_cost;

#[cfg(test)]
mod sync_tests;

pub use modes::{
    default_modes, is_skill_active_in_modes, is_skill_active_in_modes_at, load_modes,
    load_modes_at, mode_status, mode_status_at, parse_mode_tokens, pool_skill_names_sorted_at,
    pool_skills, pool_skills_at, read_active_modes, read_active_modes_at, render_routing_table,
    render_routing_table_at, ModeEntry, ModeStatus, PROTECTED_SKILLS,
};
pub use render::{render, render_at, render_vault, RenderError};
pub use rules::{
    committed_names, committed_names_at, committed_rules, committed_rules_at, count_rules,
    count_rules_at, RulesReadError,
};
pub use sync::{
    check_vault_dir_at, dedupe_plans, no_regions_at, plan_apply_region_bytes, plan_at,
    plan_remove_region_bytes, plan_sync, plan_sync_at, recorded_vaults_at, SyncPlan, SyncPlanError,
};
pub use sync_write::{
    remove_all_regions_at, save_recorded_vaults_at, sync_all_at, sync_approved_at, SyncRemoveError,
    SyncWriteError,
};
pub use turn_cost::{
    size_warnings, turn_costs, turn_costs_at, TurnCostError, TurnCostItem, FILE_LIMIT, WARN_BYTES,
};
