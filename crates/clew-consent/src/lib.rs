#![forbid(unsafe_code)]
#![deny(clippy::disallowed_methods)]
//! `clew-consent` (L1): 승인 등급 판정(Tier 0/1/2), 위조 방지 `Approval` 발급,
//! 감사 기록(`~/.clew/audit/approvals.jsonl`) · 초기 기준선 · 미승인 커밋 판정,
//! 1회 허용 표식(D1 · D13) 발급/검증/소비, 임시 HOME 전용 무인 테스트 경계(`CLEW_TEST_AUTO_APPROVE`).

pub mod allow_once;
pub mod audit;
pub mod engine;
pub mod error;
pub mod tier;

#[cfg(test)]
mod audit_allow_tests;
#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod review_regression_tests;

pub use allow_once::{
    allow_once_file_at, consume_allow_once_at, issue_allow_once_at, issue_allow_once_locked,
    peek_allow_once_at, AllowOnceConsume, ALLOW_ONCE_FILE_MAX_BYTES,
};
pub use audit::{
    append_audit_record_at, append_audit_record_locked, approvals_file_at, audit_dir_at,
    ensure_initial_baseline_once_at, inspect_unapproved_commits_at, profile_head_sha_at,
    read_audit_records_at, record_approval_at, record_approval_locked, record_baseline_at,
    record_baseline_locked, record_current_head_baseline_at, record_new_profile_commits_at,
    record_profile_commit_at, record_profile_commit_cli_at, record_profile_commit_locked,
    UnapprovedCommitsReport, AUDIT_LOG_OVERFLOW_RECOVERY_MSG,
};
pub use clew_contracts::{
    parse_approval_audit_record, validate_approval_audit_json, AllowOnceToken, Approval,
    ApprovalAuditRecord, ApprovalMethod, ApprovalTier, AuditRecordKind, SafetyMode,
    ALLOW_ONCE_DEFAULT_TTL_SECS, ALLOW_ONCE_MAX_TTL_SECS, AUDIT_LOG_MAX_BYTES,
};
pub use engine::{
    is_temp_home_with_targets, is_test_auto_approve_active, request_approval, request_approval_at,
    request_approval_locked_at, request_approval_with_options_at, AssumeYesPolicy, ConsentRequest,
    TEST_AUTO_APPROVE_ENV,
};
pub use error::ConsentError;
pub use tier::{
    classify_init_tier, classify_safety_mode_change, classify_sync_tier, classify_tier,
    enforce_action_tier_floor, known_action_min_tier, ConsentAction,
};
