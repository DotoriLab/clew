#![forbid(unsafe_code)]
//! clew L2 진화 · 주간 요약 읽기 도메인: 규칙 수명·60일 미사용·중복 후보 조회(`lifecycle`) 및
//! `clew weekly` 주간 위생 요약·스케줄 안내(`weekly`) (V4-09).

pub mod approval;
pub mod approval_plan;
pub mod auto;
pub mod deep;
pub mod deep_cli;
pub mod evolve_prep;
pub mod lifecycle;
pub mod review_rewrite;
pub mod rollback;
pub mod weekly;

pub use approval::{
    approve_locked_with_audit_at, approve_with_audit_at, check_audit_log_ready_at,
    edit_approve_locked_with_audit_at, has_tier2_commit_audit_at, ApproveError, ApproveOutcome,
    AuditCommitInfo, APPROVAL_SUBJECT, LEGACY_APPROVAL_SUBJECT, MAX_QUEUED_BYTES,
};
pub use auto::{
    auto_propose_at, auto_propose_locked_at, current_personal_rules_at, over_budget_agents_at,
    prepare_evolve_at, record_rule_use_at, submit_evolve_at, EvolveError,
};
pub use deep::{
    deep_propose_at, deep_propose_checked_at, extract_llm_json_object, find_deep_cli_in_path,
    review_proposal_at, rewrite_pending_text_at, rewrite_pending_text_locked_at, run_deep_cli_spec,
    DeepCliError, DeepCliRunner, DeepCliSpec, FnDeepCliRunner, ProposalReview, SystemDeepCliRunner,
    DEEP_CLI_TIMEOUT_SECS, DEEP_MAX_ITEMS,
};
pub use lifecycle::{
    candidates, candidates_at, sequence_similarity_ratio, use_summary, use_summary_at,
    LifecycleCandidates, DUP_RATIO, MIN_EVOLVE_DAYS, UNUSED_DAYS,
};
pub use rollback::{
    last_approval_at, rollback_locked_with_audit_at, rollback_with_audit_at, RollbackError,
    RollbackOutcome,
};
pub use weekly::{
    format_weekly_digest_with, format_weekly_digest_with_audit, schedule_hint,
    schedule_hint_for_os, WeeklyVaultSection,
};
