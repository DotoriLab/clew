//! OS 저수준 계층: 비블로킹 배타 파일 잠금, 원자 파일 교체, 링크/하드링크 조회,
//! OS 계정 홈·임시 루트·시스템 폴더·CSPRNG 조회, 격리 하위 프로세스 실행(`process`).
//! `layers.json`에서 유일하게 FFI `unsafe`가 허용된 크레이트다.

pub mod acl;
pub mod challenge;
pub mod dialog;
mod dialog_posix;
pub mod env_os;
pub mod fs_ops;
pub mod lock;
pub mod os_auth;
pub mod process;
pub mod process_tools;
pub mod sys_util;

pub use acl::restrict_to_owner;
#[cfg(windows)]
pub use acl::verify_owner_only_dacl;
pub use challenge::{
    generate_challenge_code, is_file_interactive_tty, is_stdin_interactive_tty,
    random_code_challenge, random_code_challenge_with, ChallengeOutcome, ChallengeTerminal,
    StdioChallengeTerminal, CHALLENGE_ALPHABET, CHALLENGE_CODE_LEN,
};
pub use dialog::{
    confirm_dialog, confirm_dialog_in_context, confirm_dialog_with, confirm_dialog_with_scope,
    is_headless_display, is_headless_display_with, sanitize_and_truncate_dialog_body,
    sanitize_dialog_title, ConfirmDialogFn, DialogOutcome, DIALOG_BODY_MAX_BYTES,
    DIALOG_TITLE_MAX_CHARS, NO_WINDOW_ENV,
};
pub use env_os::{
    os_temp_candidates, read_system_user_path, real_account_home, write_system_user_path,
};
pub use fs_ops::{file_link_count, is_reparse_or_symlink, path_link_count, replace_file};
pub use lock::{try_lock_exclusive, unlock_file, LockError};
pub use os_auth::{
    os_authenticate, os_authenticate_in_context, os_authenticate_with, os_authenticate_with_scope,
    sanitize_credui_caption, sanitize_credui_message, secure_zero_bytes, secure_zero_u16,
    split_windows_credential_identity, AuthOutcome, FnOsAuthenticator, OsAuthFn, OsAuthenticator,
    SystemOsAuthenticator, MAX_CREDUI_CAPTION_CHARS, MAX_CREDUI_MESSAGE_CHARS,
};
pub use process::{
    check_python_syntax, check_python_syntax_with_exe, git_show_toplevel, git_status_porcelain_z,
    parse_git_porcelain_z, resolve_in_path, resolve_in_path_with, resolve_in_path_with_cwd,
    resolve_python_in_path, resolve_python_in_path_with, resolve_python_in_path_with_cwd,
    run_git_readonly, run_process, GitReadOnlyCommand, ProcessError, ProcessOutput, ProcessSpec,
    DEFAULT_GIT_TIMEOUT, DEFAULT_PYTHON_SYNTAX_TIMEOUT,
};
pub use sys_util::{
    fill_os_random, random_hex, unix_to_local_datetime, windows_system_dir, LocalDateTime,
};
