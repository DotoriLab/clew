#![forbid(unsafe_code)]
//! clew L2 제안 대기열 · 알림 도메인: 대기열 조회(`pending`), 알림 상태 기록(`notified`),
//! 턴 시작 대기 제안 알림(`notice`), 제안 본문 개인정보·마커 검사(`proposal`).

pub mod cleanup;
pub mod edit_flow;
pub mod notice;
pub mod notified;
pub mod pending;
pub mod preview;
pub mod proposal;
pub mod proposal_build;
pub mod queue_write;
pub mod signal_agg;
pub mod transitions;

pub use cleanup::{
    acquire_and_cleanup_at, cleanup_for_pending_cmd_at, cleanup_unlocked_at, cleanup_with_lock_at,
    is_python_printable_char, list_raw_v1_at, load_raw_at, matches_rule_id_regex, python_str_repr,
    sanitize_printable_shown, CleanupStats, RawLoadError, RawPendingEntry, INBOX_STALE_SECS,
    TMP_STALE_SECS,
};
pub use edit_flow::{
    load_editable_at, parse_editor_command, prepare_edit_with_editor_at, prepare_edit_with_text_at,
    write_verified_edit_locked_at,
};
pub use notice::{
    active_count, active_count_at, active_proposals, active_proposals_at, fallback_line,
    fallback_line_at, notice_line, notice_line_at, notice_text, supports_hook_notice, REMIND_SECS,
};
pub use notified::{
    read as read_notified, read_at as read_notified_at, write_last, write_last_at, Seen,
};
pub use pending::{
    count_queue, count_queue_at, is_expired, is_snoozed, list_queue, list_queue_at, load, load_at,
    EXPIRE_DAYS, PENDING_FILE_MAX_BYTES, QUEUE_CAP, SNOOZE_MAX_DAYS,
};
pub use preview::{check_proposal_body, render_preview_at, unified_diff_lines, PreviewError};
pub use proposal::{
    check_proposal_privacy_and_markers, check_proposal_privacy_and_markers_with_users,
    ProposalContentError,
};
pub use proposal_build::{
    build_proposal_at, build_proposal_with_users_at, check_body_detailed, check_summary_text,
    read_submission_at, revise_entry_at, revise_entry_with_users_at, SubmitError, MAX_INBOX_BYTES,
    MAX_PREVIEW_BYTES, MAX_SUBMISSION_ITEMS, MAX_SUMMARY_CHARS, MAX_USED_RULES,
};
pub use queue_write::{
    bump_stats_at, count_all_json_files_at, delete_queued_at, iso_week_of_utc, new_inbox_path_at,
    new_proposal_id_at, replace_json_at, replace_json_value_at, write_entry_at, write_raw_entry_at,
    QueueWriteError, StatsKind, STATS_WEEKS_KEPT,
};
pub use signal_agg::{
    aggregate_signals_at, summarize_signals_for_prompt_at, DailySignalRow, RepeatedErrorRow,
    SignalAggregate,
};
pub use transitions::{
    apply_reject_at, is_near_duplicate_summary, later_at, load_for_reject_at, prepare_approve_at,
    prepare_reject_at, prune_signals_at, snooze_unlocked_at, verify_approve_unchanged_at,
    FileFingerprint, PreparedApprove, PreparedEdit, PreparedReject, QueueTransitionError,
    EDITOR_TOO_FAST_SECS,
};
