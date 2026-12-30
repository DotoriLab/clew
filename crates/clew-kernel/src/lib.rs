#![forbid(unsafe_code)]
//! clew L1 커널: 경로(`paths`), 원자 쓰기(`atomic`), 배타 잠금(`lock`), 시계(`clock`),
//! 세션 상태(`state`), 설치 상태(`runtime`), 다국어(`i18n`), 오류·경고 기록(`errlog`),
//! 프로필 조회(`profile`, `profile_repo`), 규칙 파일 형식(`rule_file`), 관리 구간(`region`),
//! 설정 조회(`settings_edit`), 토큰 근사(`tokens`), 스킬 팩 표식·해시(`pack_store`).

pub mod atomic;
pub mod backup;
pub mod clock;
pub mod errlog;
pub mod i18n;
pub mod lock;
pub mod pack_store;
pub mod pack_store_write;
pub mod paths;
pub mod profile;
pub mod profile_audit;
pub mod profile_git;
pub mod profile_repo;
pub mod profile_repo_write;
pub mod py_err;
pub mod queue_clean;
pub mod region;
pub mod rule_file;
pub mod runtime;
pub mod settings_edit;
pub mod settings_json_edit;
pub mod settings_json_span;
pub mod settings_mcp_args;
pub mod settings_toml_edit;
pub mod state;
pub mod tokens;
pub mod txn;

pub use lock::{acquire as acquire_lock, try_acquire_existing, HeldLock, KernelLockError};
pub use txn::{with_transaction, FileTransaction, TxnError};
