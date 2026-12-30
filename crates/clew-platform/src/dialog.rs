//! 확인 창(`confirm_dialog`): Windows Win32 `MessageBoxW`(기본 초점=아니오 `MB_DEFBUTTON2`) 및
//! 비-Windows · 헤드리스 · 임시 HOME 한정 `CLEW_NO_WINDOW=1` 안전 폴백(`DialogOutcome::Unavailable`).

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::env_os::{os_temp_candidates, real_account_home};

pub const NO_WINDOW_ENV: &str = "CLEW_NO_WINDOW";
pub const DIALOG_TITLE_MAX_CHARS: usize = 128;
pub const DIALOG_BODY_MAX_BYTES: usize = 32 * 1024;
const TRUNCATION_SUFFIX: &str = "\n… (표시 한도를 넘어 이하 생략)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogOutcome {
    /// 사용자가 명시적으로 승인(예)을 선택했다.
    Approved,
    /// 사용자가 취소 · 아니오 · 닫기 · Esc를 눌렀다.
    Denied,
    /// 헤드리스 세션, 임시 HOME 내 `CLEW_NO_WINDOW=1`, 또는 네이티브 창 미지원 OS다.
    Unavailable,
}

pub type ConfirmDialogFn = fn(&str, &str) -> DialogOutcome;

#[cfg(windows)]
pub(crate) fn is_interactive_window_station() -> bool {
    const UOI_FLAGS: i32 = 1;
    const WSF_VISIBLE: u32 = 0x0001;

    #[repr(C)]
    #[derive(Default)]
    struct UserObjectFlags {
        f_inherit: i32,
        f_reserved: i32,
        dw_flags: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetProcessWindowStation() -> *mut core::ffi::c_void;
        fn GetUserObjectInformationW(
            h_obj: *mut core::ffi::c_void,
            n_index: i32,
            pv_info: *mut core::ffi::c_void,
            n_length: u32,
            lpn_length_needed: *mut u32,
        ) -> i32;
    }

    // SAFETY: `GetProcessWindowStation`이 돌려주는 핸들은 프로세스 수명 동안 유효하며 닫지 않는다.
    let hwinsta = unsafe { GetProcessWindowStation() };
    if hwinsta.is_null() {
        return false;
    }
    let mut flags = UserObjectFlags::default();
    let mut needed: u32 = 0;
    // SAFETY: `flags`는 `UserObjectFlags` 크기만큼 초기화된 유효한 스택 구조체다.
    let ok = unsafe {
        GetUserObjectInformationW(
            hwinsta,
            UOI_FLAGS,
            (&mut flags as *mut UserObjectFlags).cast::<core::ffi::c_void>(),
            core::mem::size_of::<UserObjectFlags>() as u32,
            &mut needed,
        )
    };
    ok != 0 && (flags.dw_flags & WSF_VISIBLE) != 0
}

#[cfg(not(windows))]
pub(crate) fn is_interactive_window_station() -> bool {
    false
}

fn non_empty_os(val: Option<&OsStr>) -> bool {
    val.is_some_and(|v| !v.is_empty())
}

/// 플랫폼별 GUI 디스플레이 가용 여부를 순수 인자로 판정한다 (`true` = 헤드리스).
pub fn is_headless_display_with(
    is_windows: bool,
    is_macos: bool,
    ssh_conn: Option<&OsStr>,
    ssh_tty: Option<&OsStr>,
    display: Option<&OsStr>,
    wayland_display: Option<&OsStr>,
    win_interactive_station: bool,
) -> bool {
    if is_windows {
        return !win_interactive_station;
    }
    if is_macos {
        let over_ssh = non_empty_os(ssh_conn) || non_empty_os(ssh_tty);
        return over_ssh && !non_empty_os(display);
    }
    !non_empty_os(display) && !non_empty_os(wayland_display)
}

pub fn is_headless_display() -> bool {
    let ssh_conn = env::var_os("SSH_CONNECTION");
    let ssh_tty = env::var_os("SSH_TTY");
    let display = env::var_os("DISPLAY");
    let wayland = env::var_os("WAYLAND_DISPLAY");
    is_headless_display_with(
        cfg!(windows),
        cfg!(target_os = "macos"),
        ssh_conn.as_deref(),
        ssh_tty.as_deref(),
        display.as_deref(),
        wayland.as_deref(),
        is_interactive_window_station(),
    )
}

fn norm_parts(path: &Path) -> Vec<String> {
    path.components()
        .map(|c| {
            let s = c.as_os_str().to_string_lossy();
            if cfg!(windows) {
                s.to_lowercase()
            } else {
                s.into_owned()
            }
        })
        .collect()
}

/// 현재 프로세스의 `USERPROFILE`/`HOME`이 실제 계정 홈이 아닌 OS 임시 루트 아래일 때만 `true`.
pub(crate) fn is_process_env_temp_home() -> bool {
    #[cfg(windows)]
    let keys = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let keys = ["HOME"];

    let Some(cand_home) = keys
        .iter()
        .find_map(|k| env::var_os(k).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
    else {
        return false;
    };
    let Some(real_home) = real_account_home() else {
        return false;
    };
    let Ok(real_canon) = fs::canonicalize(&real_home) else {
        return false;
    };
    let Ok(cand_canon) = fs::canonicalize(&cand_home) else {
        return false;
    };
    let real_parts = norm_parts(&real_canon);
    let cand_parts = norm_parts(&cand_canon);
    if cand_parts == real_parts {
        return false;
    }
    for root in os_temp_candidates(&real_home) {
        let Ok(rc) = fs::canonicalize(&root) else {
            continue;
        };
        let has_normal = rc.components().any(|c| matches!(c, Component::Normal(_)));
        if !has_normal || rc.parent().is_none() {
            continue;
        }
        let r_parts = norm_parts(&rc);
        if real_parts.len() >= r_parts.len() && real_parts[..r_parts.len()] == r_parts {
            continue;
        }
        if cand_parts.len() > r_parts.len() && cand_parts[..r_parts.len()] == r_parts {
            return true;
        }
    }
    false
}

pub(crate) fn is_bidi_display_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{061C}'
    )
}

/// 표시 문자열에서 C0/DEL/C1 제어 문자와 양방향(bidi) 제어 문자를 제거한다 (1B-8).
/// - `allow_newlines_and_tabs = true`: `\r\n`·`\r`은 `\n`으로 정규화하고 `\n`·`\t`만 유지한다.
/// - `allow_newlines_and_tabs = false`: `\r`·`\n`·`\t`를 공백 `' '`으로 바꾸고 나머지 제어 문자를 제거한다.
pub(crate) fn sanitize_display_text(text: &str, allow_newlines_and_tabs: bool) -> String {
    let normalized = if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text.to_string()
    };
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if is_bidi_display_char(ch) {
            continue;
        }
        if allow_newlines_and_tabs {
            if ch == '\r' {
                out.push('\n');
            } else if ch == '\n' || ch == '\t' || !ch.is_control() {
                out.push(ch);
            }
        } else if matches!(ch, '\n' | '\r' | '\t') {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn clamp_chars_with_ellipsis(clean: String, max_chars: usize) -> String {
    if clean.chars().count() <= max_chars {
        return clean;
    }
    if max_chars <= 3 {
        return ".".repeat(max_chars);
    }
    let mut out: String = clean.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

pub fn sanitize_dialog_title(title: &str) -> String {
    clamp_chars_with_ellipsis(sanitize_display_text(title, false), DIALOG_TITLE_MAX_CHARS)
}

/// 제어·양방향 문자를 제거하고 UTF-8 문자 경계를 지켜 최대 32KB로 자르며 생략 표시를 덧붙인다.
pub fn sanitize_and_truncate_dialog_body(body: &str) -> String {
    let clean = sanitize_display_text(body, true);
    if clean.len() <= DIALOG_BODY_MAX_BYTES {
        return clean;
    }
    let mut cut = DIALOG_BODY_MAX_BYTES;
    while cut > 0 && !clean.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut out = String::with_capacity(cut + TRUNCATION_SUFFIX.len());
    out.push_str(&clean[..cut]);
    out.push_str(TRUNCATION_SUFFIX);
    out
}

#[cfg(windows)]
fn native_confirm_dialog_backend(title: &str, body: &str) -> DialogOutcome {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    const MB_YESNO: u32 = 0x0000_0004;
    const MB_ICONWARNING: u32 = 0x0000_0030;
    const MB_DEFBUTTON2: u32 = 0x0000_0100;
    const MB_SETFOREGROUND: u32 = 0x0001_0000;
    const MB_TOPMOST: u32 = 0x0004_0000;
    const IDYES: i32 = 6;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            h_wnd: *mut core::ffi::c_void,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }

    if !is_interactive_window_station() {
        return DialogOutcome::Unavailable;
    }
    let wide_title: Vec<u16> = OsStr::new(title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let wide_body: Vec<u16> = OsStr::new(body)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let flags = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST;
    // SAFETY: `wide_body`와 `wide_title`은 제어·NUL 문자가 제거되고 0으로 종료된 UTF-16 버퍼다.
    let rc = unsafe { MessageBoxW(null_mut(), wide_body.as_ptr(), wide_title.as_ptr(), flags) };
    match rc {
        IDYES => DialogOutcome::Approved,
        0 => DialogOutcome::Unavailable,
        _ => DialogOutcome::Denied,
    }
}

#[cfg(not(windows))]
fn native_confirm_dialog_backend(title: &str, body: &str) -> DialogOutcome {
    crate::dialog_posix::posix_confirm_dialog_backend(title, body)
}

pub fn confirm_dialog_with_scope(
    title: &str,
    body: &str,
    no_window_env: Option<&str>,
    allow_no_window: bool,
    is_headless: bool,
    backend: ConfirmDialogFn,
) -> DialogOutcome {
    if is_headless || (allow_no_window && no_window_env == Some("1")) {
        return DialogOutcome::Unavailable;
    }
    let clean_title = sanitize_dialog_title(title);
    let clean_body = sanitize_and_truncate_dialog_body(body);
    backend(&clean_title, &clean_body)
}

pub fn confirm_dialog_with(
    title: &str,
    body: &str,
    no_window_env: Option<&str>,
    backend: ConfirmDialogFn,
) -> DialogOutcome {
    confirm_dialog_with_scope(
        title,
        body,
        no_window_env,
        is_process_env_temp_home(),
        is_headless_display(),
        backend,
    )
}

pub fn confirm_dialog_in_context(
    title: &str,
    body: &str,
    allow_no_window_env: bool,
) -> DialogOutcome {
    let no_win = env::var(NO_WINDOW_ENV).ok();
    confirm_dialog_with_scope(
        title,
        body,
        no_win.as_deref(),
        allow_no_window_env,
        is_headless_display(),
        native_confirm_dialog_backend,
    )
}

pub fn confirm_dialog(title: &str, body: &str) -> DialogOutcome {
    confirm_dialog_in_context(title, body, is_process_env_temp_home())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn panic_backend(_title: &str, _body: &str) -> DialogOutcome {
        panic!("CLEW_NO_WINDOW=1 또는 헤드리스에서는 GUI 백엔드가 호출되면 안 됨");
    }

    fn approve_backend(title: &str, body: &str) -> DialogOutcome {
        assert!(!title.contains('\0'));
        assert!(!body.contains('\0'));
        DialogOutcome::Approved
    }

    fn deny_backend(_title: &str, _body: &str) -> DialogOutcome {
        DialogOutcome::Denied
    }

    #[test]
    fn no_window_env_blocks_gui_only_in_temp_or_headless_scope() {
        let out = confirm_dialog_with_scope("제목", "본문", Some("1"), true, false, panic_backend);
        assert_eq!(out, DialogOutcome::Unavailable);

        let headless_out =
            confirm_dialog_with_scope("제목", "본문", None, false, true, panic_backend);
        assert_eq!(headless_out, DialogOutcome::Unavailable);

        let visible_real =
            confirm_dialog_with_scope("제\0목", "본\0문", Some("1"), false, false, approve_backend);
        assert_eq!(visible_real, DialogOutcome::Approved);

        let no = confirm_dialog_with_scope("제목", "본문", None, false, false, deny_backend);
        assert_eq!(no, DialogOutcome::Denied);
    }

    #[test]
    fn dialog_title_and_body_strip_c0_c1_bidi_and_indicate_truncation() {
        let dirty_title = "확인\x07\x1b\u{009b}\u{202E}창\r\n제목\u{2066}\u{200E}";
        assert_eq!(sanitize_dialog_title(dirty_title), "확인창 제목");

        let long_title = "제목글자".repeat(50);
        let clamped_title = sanitize_dialog_title(&long_title);
        assert!(clamped_title.ends_with("..."));
        assert_eq!(clamped_title.chars().count(), DIALOG_TITLE_MAX_CHARS);

        let dirty_body = "줄1\r\n줄2\t탭\x00\x08\x7f\u{0085}\u{202D}\u{2069}\u{200F}끝";
        assert_eq!(
            sanitize_and_truncate_dialog_body(dirty_body),
            "줄1\n줄2\t탭끝"
        );
    }

    #[test]
    fn headless_matrix_covers_windows_station_macos_ssh_and_linux_displays() {
        assert!(!is_headless_display_with(
            true, false, None, None, None, None, true
        ));
        assert!(is_headless_display_with(
            true, false, None, None, None, None, false
        ));

        assert!(!is_headless_display_with(
            false, true, None, None, None, None, false
        ));
        assert!(is_headless_display_with(
            false,
            true,
            Some(OsStr::new("10.0.0.1 1234 10.0.0.2 22")),
            None,
            None,
            None,
            false
        ));
        assert!(!is_headless_display_with(
            false,
            true,
            Some(OsStr::new("10.0.0.1 1234 10.0.0.2 22")),
            None,
            Some(OsStr::new(":0")),
            None,
            false
        ));

        assert!(is_headless_display_with(
            false,
            false,
            None,
            None,
            Some(OsStr::new("")),
            None,
            false
        ));
        assert!(!is_headless_display_with(
            false,
            false,
            None,
            None,
            Some(OsStr::new(":0")),
            None,
            false
        ));
        assert!(!is_headless_display_with(
            false,
            false,
            None,
            None,
            None,
            Some(OsStr::new("wayland-0")),
            false
        ));
    }

    #[test]
    fn body_truncation_respects_multibyte_char_boundaries_and_strips_nul() {
        let multi = "가나다라마바사\0".repeat(3000);
        assert!(multi.len() > DIALOG_BODY_MAX_BYTES);
        let truncated = sanitize_and_truncate_dialog_body(&multi);
        assert!(!truncated.contains('\0'));
        assert!(truncated.ends_with("… (표시 한도를 넘어 이하 생략)"));
        assert!(truncated.len() <= DIALOG_BODY_MAX_BYTES + TRUNCATION_SUFFIX.len());
    }

    #[test]
    #[ignore = "실제 Win32 MessageBoxW GUI 창을 띄우므로 수동 검증 전용"]
    fn manual_win32_confirm_dialog_smoke() {
        let out = confirm_dialog(
            "clew 확인 창 수동 시험",
            "이 창에서 아니오를 눌러 닫으십시오.",
        );
        assert!(matches!(
            out,
            DialogOutcome::Approved | DialogOutcome::Denied | DialogOutcome::Unavailable
        ));
    }
}
