#![forbid(unsafe_code)]
//! clew L2 신호 도메인: 익명 신호 생성(`signal`), 배타 잠금 JSONL 저장소(`store`),
//! 저장 직전 개인정보 필터(`privacy`), 오프라인 반복·유사도 스캐너(`transcript_scan`).

pub mod privacy;
pub mod signal;
pub mod store;
pub mod transcript_scan;

pub use privacy::{find as find_privacy_hits, find_with_users, os_users};
pub use signal::{
    build_signals, classify_error, normcase_normpath_posix, normcase_normpath_windows, project_hash,
};
pub use store::{
    append, append_at, collect_and_append_at, encode_record, filter_private_records, prune,
    prune_at, read, read_at, span, span_at, SIGNAL_RETENTION_DAYS,
};
pub use transcript_scan::{is_near_duplicate, scan_events, word_pair_jaccard, LoopSummary};
