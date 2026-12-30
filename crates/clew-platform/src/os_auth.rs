//! OS 사용자 인증(`os_authenticate`): Windows `CredUIPromptForWindowsCredentialsW` +
//! `CredUnPackAuthenticationBufferW` + `LogonUserW`(`ERROR_LOGON_TYPE_NOT_GRANTED` 한정 폴백) +
//! 현재 프로세스 소유자 SID 일치 검증 및 민감 자격 증명 버퍼 volatile 0 덮어쓰기.

use std::env;
use std::sync::atomic::{compiler_fence, Ordering};

use crate::dialog::{
    clamp_chars_with_ellipsis, is_headless_display, is_process_env_temp_home,
    sanitize_display_text, NO_WINDOW_ENV,
};

pub const MAX_CREDUI_CAPTION_CHARS: usize = 128;
pub const MAX_CREDUI_MESSAGE_CHARS: usize = 1024;
const ERROR_LOGON_TYPE_NOT_GRANTED: i32 = 1385;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthOutcome {
    /// OS 자격 증명(PIN · 생체 · 암호) 검증 및 현재 계정 소유자 일치 확인이 완료되었다.
    Approved,
    /// 사용자가 취소했거나 잘못된 자격 증명을 입력했거나 다른 계정을 입력했다.
    Denied,
    /// 헤드리스 세션, 임시 HOME 내 `CLEW_NO_WINDOW=1`, 또는 네이티브 OS 인증 미지원 플랫폼이다.
    Unavailable,
}

pub type OsAuthFn = fn(&str, &str) -> AuthOutcome;

pub trait OsAuthenticator {
    fn authenticate(&self, caption: &str, message: &str) -> AuthOutcome;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemOsAuthenticator;

impl OsAuthenticator for SystemOsAuthenticator {
    fn authenticate(&self, caption: &str, message: &str) -> AuthOutcome {
        os_authenticate(caption, message)
    }
}

#[derive(Clone, Copy)]
pub struct FnOsAuthenticator(pub OsAuthFn);

impl OsAuthenticator for FnOsAuthenticator {
    fn authenticate(&self, caption: &str, message: &str) -> AuthOutcome {
        (self.0)(caption, message)
    }
}

/// 제목(단일 줄)에서 C0/C1·양방향 제어 문자를 제거하고 128자를 넘으면 `...`로 자른다 (1B-8).
pub fn sanitize_credui_caption(caption: &str) -> String {
    clamp_chars_with_ellipsis(
        sanitize_display_text(caption, false),
        MAX_CREDUI_CAPTION_CHARS,
    )
}

/// 본문에서 개행·탭 외 C0/C1·양방향 제어 문자를 제거하고 1024자를 넘으면 `...`로 자른다 (1B-8).
pub fn sanitize_credui_message(message: &str) -> String {
    clamp_chars_with_ellipsis(
        sanitize_display_text(message, true),
        MAX_CREDUI_MESSAGE_CHARS,
    )
}

/// `ERROR_LOGON_TYPE_NOT_GRANTED` (1385)일 때만 다음 로그온 종류로 폴백하고,
/// 잘못된 암호 등 일반 인증 실패는 첫 시도 직후 중단해 계정 잠금을 방지한다 (1B-5).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn try_logon_types_with<T, F>(types: &[u32], mut attempt: F) -> Result<T, i32>
where
    F: FnMut(u32) -> Result<T, i32>,
{
    let mut last_err = 0;
    for &lt in types {
        match attempt(lt) {
            Ok(v) => return Ok(v),
            Err(code) => {
                last_err = code;
                if code != ERROR_LOGON_TYPE_NOT_GRANTED {
                    break;
                }
            }
        }
    }
    Err(last_err)
}

/// `CredUnPackAuthenticationBufferW`가 풀어낸 사용자명·도메인을 `LogonUserW` 규격 `(user, Option<domain>)`으로 나눈다.
pub fn split_windows_credential_identity(
    unpacked_user: &str,
    unpacked_domain: &str,
) -> (String, Option<String>) {
    let u = unpacked_user.trim();
    let d = unpacked_domain.trim();
    if let Some((dom_part, user_part)) = u.split_once('\\') {
        let dom = if !d.is_empty() { d } else { dom_part };
        return (user_part.to_string(), Some(dom.to_string()));
    }
    if u.contains('@') {
        return (u.to_string(), None);
    }
    if !d.is_empty() {
        (u.to_string(), Some(d.to_string()))
    } else {
        (u.to_string(), Some(".".to_string()))
    }
}

pub fn secure_zero_u16(buf: &mut [u16]) {
    for slot in buf.iter_mut() {
        // SAFETY: 유효한 가변 슬라이스의 각 원소를 컴파일러가 제거하지 못하도록 volatile로 0 덮어쓴다.
        unsafe {
            core::ptr::write_volatile(slot, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

pub fn secure_zero_bytes(buf: &mut [u8]) {
    for slot in buf.iter_mut() {
        // SAFETY: 유효한 가변 바이트 슬라이스를 volatile로 0 덮어쓴다.
        unsafe {
            core::ptr::write_volatile(slot, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

#[cfg(windows)]
fn native_os_auth_backend(caption: &str, message: &str) -> AuthOutcome {
    use std::ffi::{c_void, OsStr, OsString};
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::io::RawHandle;
    use std::ptr::{null, null_mut};

    use crate::acl::win_acl::token_matches_current_user;
    use crate::dialog::is_interactive_window_station;

    const CREDUIWIN_ENUMERATE_CURRENT_USER: u32 = 0x0000_0200;
    const CRED_PACK_PROTECTED_CREDENTIALS: u32 = 0x0000_0001;
    const ERROR_CANCELLED: u32 = 1223;
    const LOGON32_LOGON_INTERACTIVE: u32 = 2;
    const LOGON32_LOGON_NETWORK: u32 = 3;
    const LOGON32_LOGON_UNLOCK: u32 = 7;
    const LOGON32_PROVIDER_DEFAULT: u32 = 0;

    #[repr(C)]
    struct CredUiInfoW {
        cb_size: u32,
        hwnd_parent: *mut c_void,
        psz_message_text: *const u16,
        psz_caption_text: *const u16,
        hbm_banner: *mut c_void,
    }

    #[link(name = "credui")]
    extern "system" {
        fn CredUIPromptForWindowsCredentialsW(
            p_ui_info: *const CredUiInfoW,
            dw_auth_error: u32,
            pul_auth_package: *mut u32,
            pv_in_auth_buffer: *const c_void,
            ul_in_auth_buffer_size: u32,
            ppv_out_auth_buffer: *mut *mut c_void,
            pul_out_auth_buffer_size: *mut u32,
            pf_save: *mut i32,
            dw_flags: u32,
        ) -> u32;

        fn CredUnPackAuthenticationBufferW(
            dw_flags: u32,
            p_auth_buffer: *mut c_void,
            cb_auth_buffer: u32,
            psz_user_name: *mut u16,
            pcch_max_user_name: *mut u32,
            psz_domain_name: *mut u16,
            pcch_max_domain_name: *mut u32,
            psz_password: *mut u16,
            pcch_max_password: *mut u32,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn LogonUserW(
            lpsz_username: *const u16,
            lpsz_domain: *const u16,
            lpsz_password: *const u16,
            dw_logon_type: u32,
            dw_logon_provider: u32,
            ph_token: *mut RawHandle,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CloseHandle(h_object: RawHandle) -> i32;
    }

    if !is_interactive_window_station() {
        return AuthOutcome::Unavailable;
    }

    let wide_caption: Vec<u16> = OsStr::new(caption)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let wide_msg: Vec<u16> = OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ui_info = CredUiInfoW {
        cb_size: core::mem::size_of::<CredUiInfoW>() as u32,
        hwnd_parent: null_mut(),
        psz_message_text: wide_msg.as_ptr(),
        psz_caption_text: wide_caption.as_ptr(),
        hbm_banner: null_mut(),
    };

    let mut auth_pkg: u32 = 0;
    let mut out_buf: *mut c_void = null_mut();
    let mut out_size: u32 = 0;
    // SAFETY: `ui_info`의 UTF-16 문자열들은 NUL 종료되어 있으며 반환된 `out_buf`는 `CoTaskMemFree`로 해제한다.
    let rc = unsafe {
        CredUIPromptForWindowsCredentialsW(
            &ui_info,
            0,
            &mut auth_pkg,
            null(),
            0,
            &mut out_buf,
            &mut out_size,
            null_mut(),
            CREDUIWIN_ENUMERATE_CURRENT_USER,
        )
    };
    if rc == ERROR_CANCELLED {
        return AuthOutcome::Denied;
    }
    if rc != 0 || out_buf.is_null() || out_size == 0 {
        if !out_buf.is_null() {
            // SAFETY: 비정상 반환 시에도 할당된 버퍼가 있으면 해제한다.
            unsafe {
                CoTaskMemFree(out_buf);
            }
        }
        return AuthOutcome::Unavailable;
    }

    let mut user_buf = vec![0u16; 514];
    let mut domain_buf = vec![0u16; 514];
    let mut pass_buf = vec![0u16; 1026];
    let mut user_len = (user_buf.len() - 1) as u32;
    let mut domain_len = (domain_buf.len() - 1) as u32;
    let mut pass_len = (pass_buf.len() - 1) as u32;

    // SAFETY: 고정 할당된 UTF-16 버퍼들과 유효한 `out_buf`를 넘겨 보호 자격 증명까지 언패킹한다.
    let unpacked = unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_PROTECTED_CREDENTIALS,
            out_buf,
            out_size,
            user_buf.as_mut_ptr(),
            &mut user_len,
            domain_buf.as_mut_ptr(),
            &mut domain_len,
            pass_buf.as_mut_ptr(),
            &mut pass_len,
        )
    };

    // SAFETY: `out_buf`는 `out_size` 바이트만큼 CredUI가 할당한 유효한 메모리이므로 해제 전 0으로 지운다.
    unsafe {
        let raw_slice = core::slice::from_raw_parts_mut(out_buf.cast::<u8>(), out_size as usize);
        secure_zero_bytes(raw_slice);
        CoTaskMemFree(out_buf);
    }

    if unpacked == 0 {
        secure_zero_u16(&mut user_buf);
        secure_zero_u16(&mut domain_buf);
        secure_zero_u16(&mut pass_buf);
        return AuthOutcome::Denied;
    }

    let read_wide_z = |slice: &[u16]| -> String {
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        OsString::from_wide(&slice[..end])
            .to_string_lossy()
            .into_owned()
    };
    let raw_user = read_wide_z(&user_buf);
    let raw_domain = read_wide_z(&domain_buf);
    let (login_user, login_domain) = split_windows_credential_identity(&raw_user, &raw_domain);

    let mut wide_user: Vec<u16> = OsStr::new(&login_user)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut wide_domain: Vec<u16> = login_domain
        .as_deref()
        .map(|d| {
            OsStr::new(d)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        })
        .unwrap_or_default();
    let domain_ptr = if login_domain.is_some() {
        wide_domain.as_ptr()
    } else {
        null()
    };

    let verified = if login_user.is_empty() {
        false
    } else {
        let logon_types = [
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_LOGON_UNLOCK,
            LOGON32_LOGON_NETWORK,
        ];
        try_logon_types_with(&logon_types, |logon_type| {
            let mut logon_token: RawHandle = null_mut();
            // SAFETY: NUL 종료된 사용자·도메인·암호 UTF-16 버퍼로 LSA 로그온 검증을 수행한다.
            let ok = unsafe {
                LogonUserW(
                    wide_user.as_ptr(),
                    domain_ptr,
                    pass_buf.as_ptr(),
                    logon_type,
                    LOGON32_PROVIDER_DEFAULT,
                    &mut logon_token,
                )
            };
            if ok != 0 && !logon_token.is_null() {
                let matched = token_matches_current_user(logon_token);
                // SAFETY: 검증에 사용한 토큰 핸들을 즉시 닫는다.
                unsafe {
                    CloseHandle(logon_token);
                }
                Ok(matched)
            } else {
                Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
            }
        })
        .unwrap_or(false)
    };

    secure_zero_u16(&mut user_buf);
    secure_zero_u16(&mut domain_buf);
    secure_zero_u16(&mut pass_buf);
    secure_zero_u16(&mut wide_user);
    secure_zero_u16(&mut wide_domain);

    if verified {
        AuthOutcome::Approved
    } else {
        AuthOutcome::Denied
    }
}

#[cfg(not(windows))]
fn native_os_auth_backend(_caption: &str, _message: &str) -> AuthOutcome {
    AuthOutcome::Unavailable
}

pub fn os_authenticate_with_scope(
    caption: &str,
    message: &str,
    no_window_env: Option<&str>,
    allow_no_window: bool,
    is_headless: bool,
    backend: OsAuthFn,
) -> AuthOutcome {
    if is_headless || (allow_no_window && no_window_env == Some("1")) {
        return AuthOutcome::Unavailable;
    }
    let clean_caption = sanitize_credui_caption(caption);
    let clean_msg = sanitize_credui_message(message);
    backend(&clean_caption, &clean_msg)
}

pub fn os_authenticate_with(
    caption: &str,
    message: &str,
    no_window_env: Option<&str>,
    backend: OsAuthFn,
) -> AuthOutcome {
    os_authenticate_with_scope(
        caption,
        message,
        no_window_env,
        is_process_env_temp_home(),
        is_headless_display(),
        backend,
    )
}

pub fn os_authenticate_in_context(
    caption: &str,
    message: &str,
    allow_no_window_env: bool,
) -> AuthOutcome {
    let no_win = env::var(NO_WINDOW_ENV).ok();
    os_authenticate_with_scope(
        caption,
        message,
        no_win.as_deref(),
        allow_no_window_env,
        is_headless_display(),
        native_os_auth_backend,
    )
}

pub fn os_authenticate(caption: &str, message: &str) -> AuthOutcome {
    os_authenticate_in_context(caption, message, is_process_env_temp_home())
}

#[cfg(test)]
#[path = "os_auth_tests.rs"]
mod tests;
