//! Linux(`zenity`/`kdialog`) · macOS(`osascript`) 네이티브 GUI 확인 창 백엔드.
//! 헤드리스 환경이나 GUI 도구가 없으면 `DialogOutcome::Unavailable`을 돌려주어
//! `clew-consent`의 6자리 난수 코드 입력 폴백으로 이어진다.

use crate::dialog::DialogOutcome;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::process::{resolve_in_path, run_process, ProcessError, ProcessSpec};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::ffi::OsString;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "macos"))]
const POSIX_DIALOG_TIMEOUT: Duration = Duration::from_secs(90);

/// POSIX GUI 확인 창 종료 코드를 `DialogOutcome`으로 변환한다.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub(crate) fn map_posix_dialog_exit(code: Option<i32>, timed_out: bool) -> DialogOutcome {
    if timed_out {
        return DialogOutcome::Denied;
    }
    match code {
        Some(0) => DialogOutcome::Approved,
        Some(1) | Some(5) => DialogOutcome::Denied,
        _ => DialogOutcome::Unavailable,
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn posix_confirm_dialog_backend(title: &str, body: &str) -> DialogOutcome {
    if let Some(zenity) = resolve_in_path("zenity") {
        let mut spec = ProcessSpec::new(zenity);
        spec.args = vec![
            OsString::from("--question"),
            OsString::from("--no-markup"),
            OsString::from("--width=540"),
            OsString::from("--title"),
            OsString::from(title),
            OsString::from("--text"),
            OsString::from(body),
            OsString::from("--ok-label=승인"),
            OsString::from("--cancel-label=취소"),
        ];
        spec.timeout = POSIX_DIALOG_TIMEOUT;
        match run_process(&spec) {
            Ok(out) => {
                let mapped = map_posix_dialog_exit(out.exit_code, false);
                if mapped != DialogOutcome::Unavailable {
                    return mapped;
                }
            }
            Err(ProcessError::TimedOut { .. }) => return DialogOutcome::Denied,
            Err(_) => {}
        }
    }

    if let Some(kdialog) = resolve_in_path("kdialog") {
        let mut spec = ProcessSpec::new(kdialog);
        spec.args = vec![
            OsString::from("--yesno"),
            OsString::from(body),
            OsString::from("--title"),
            OsString::from(title),
            OsString::from("--yes-label"),
            OsString::from("승인"),
            OsString::from("--no-label"),
            OsString::from("취소"),
        ];
        spec.timeout = POSIX_DIALOG_TIMEOUT;
        match run_process(&spec) {
            Ok(out) => return map_posix_dialog_exit(out.exit_code, false),
            Err(ProcessError::TimedOut { .. }) => return DialogOutcome::Denied,
            Err(_) => {}
        }
    }

    DialogOutcome::Unavailable
}

#[cfg(target_os = "macos")]
pub(crate) fn posix_confirm_dialog_backend(title: &str, body: &str) -> DialogOutcome {
    const SCRIPT: &str = "on run argv\n\
display dialog (item 2 of argv) with title (item 1 of argv) buttons {\"취소\", \"승인\"} default button \"취소\" cancel button \"취소\" with icon caution\n\
end run";

    let Some(osascript) = resolve_in_path("osascript") else {
        return DialogOutcome::Unavailable;
    };
    let mut spec = ProcessSpec::new(osascript);
    spec.args = vec![
        OsString::from("-e"),
        OsString::from(SCRIPT),
        OsString::from("--"),
        OsString::from(title),
        OsString::from(body),
    ];
    spec.timeout = POSIX_DIALOG_TIMEOUT;
    match run_process(&spec) {
        Ok(out) => map_posix_dialog_exit(out.exit_code, false),
        Err(ProcessError::TimedOut { .. }) => DialogOutcome::Denied,
        Err(_) => DialogOutcome::Unavailable,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn posix_confirm_dialog_backend(_title: &str, _body: &str) -> DialogOutcome {
    DialogOutcome::Unavailable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_dialog_exit_mapping_handles_approve_deny_timeout_and_error() {
        assert_eq!(
            map_posix_dialog_exit(Some(0), false),
            DialogOutcome::Approved
        );
        assert_eq!(map_posix_dialog_exit(Some(1), false), DialogOutcome::Denied);
        assert_eq!(map_posix_dialog_exit(Some(5), false), DialogOutcome::Denied);
        assert_eq!(map_posix_dialog_exit(None, true), DialogOutcome::Denied);
        assert_eq!(
            map_posix_dialog_exit(Some(255), false),
            DialogOutcome::Unavailable
        );
        assert_eq!(
            map_posix_dialog_exit(None, false),
            DialogOutcome::Unavailable
        );
    }
}
