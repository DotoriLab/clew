use super::*;

fn panic_auth(_caption: &str, _message: &str) -> AuthOutcome {
    panic!("창 표시가 차단된 조건에서는 OS 인증 백엔드가 호출되면 안 됨");
}

fn mock_ok(caption: &str, message: &str) -> AuthOutcome {
    assert!(!caption.contains('\0'));
    assert!(!message.contains('\0'));
    AuthOutcome::Approved
}

#[test]
fn no_window_honored_only_in_temp_home_or_headless_and_ignored_on_visible_real_home() {
    // 임시 HOME(allow_no_window=true) + CLEW_NO_WINDOW=1 -> Unavailable (백엔드 미호출)
    assert_eq!(
        os_authenticate_with_scope("인증", "설명", Some("1"), true, false, panic_auth),
        AuthOutcome::Unavailable
    );
    // 실제 헤드리스 세션(is_headless=true) -> CLEW_NO_WINDOW 없어도 Unavailable
    assert_eq!(
        os_authenticate_with_scope("인증", "설명", None, false, true, panic_auth),
        AuthOutcome::Unavailable
    );
    // 실제 계정 HOME(allow_no_window=false) + 화면 있는 세션(is_headless=false)에서는
    // CLEW_NO_WINDOW=1이 설정되어 있어도 무시하고 실제 OS 인증 백엔드를 호출해야 한다 (1B-9).
    assert_eq!(
        os_authenticate_with_scope("인\0증", "설\0명", Some("1"), false, false, mock_ok),
        AuthOutcome::Approved
    );

    let double = FnOsAuthenticator(|_c, _m| AuthOutcome::Denied);
    assert_eq!(double.authenticate("제목", "본문"), AuthOutcome::Denied);
}

#[test]
fn logon_type_fallback_retries_only_on_error_1385_not_wrong_password() {
    let types = [2u32, 7u32, 3u32];

    // 잘못된 암호(ERROR_LOGON_FAILURE = 1326)는 첫 시도 직후 중단해 계정 잠금을 막아야 한다 (1B-5).
    let mut wrong_pw_calls = 0usize;
    let res_bad_pw: Result<(), i32> = try_logon_types_with(&types, |_lt| {
        wrong_pw_calls += 1;
        Err(1326)
    });
    assert_eq!(res_bad_pw, Err(1326));
    assert_eq!(wrong_pw_calls, 1, "잘못된 암호에서 재시도하면 안 됨");

    // ERROR_LOGON_TYPE_NOT_GRANTED(1385)일 때만 다음 로그온 종류로 폴백해 성공할 수 있어야 한다.
    let mut seen_types = Vec::new();
    let res_fallback = try_logon_types_with(&types, |lt| {
        seen_types.push(lt);
        if lt == 2 {
            Err(1385)
        } else {
            Ok("token_ok")
        }
    });
    assert_eq!(res_fallback, Ok("token_ok"));
    assert_eq!(seen_types, vec![2, 7]);
}

#[test]
fn credui_strings_strip_c0_c1_bidi_and_append_ellipsis_on_clamp() {
    let dirty_caption = "경고\x07\x1b\u{0085}\u{202E}제목\n둘째줄\u{2066}\u{200F}";
    let clean_caption = sanitize_credui_caption(dirty_caption);
    assert_eq!(clean_caption, "경고제목 둘째줄");

    let overlong_caption = "가".repeat(200);
    let clamped_caption = sanitize_credui_caption(&overlong_caption);
    assert!(
        clamped_caption.ends_with("..."),
        "잘림 표시 누락: {clamped_caption}"
    );
    assert_eq!(clamped_caption.chars().count(), 128);

    let dirty_msg = "첫줄\r\n둘째줄\t탭\x00\x7f\u{009b}\u{202A}\u{200E}끝";
    let clean_msg = sanitize_credui_message(dirty_msg);
    assert_eq!(clean_msg, "첫줄\n둘째줄\t탭끝");

    let overlong_msg = "나".repeat(1200);
    let clamped_msg = sanitize_credui_message(&overlong_msg);
    assert!(clamped_msg.ends_with("..."));
    assert_eq!(clamped_msg.chars().count(), 1024);
}

#[test]
fn windows_credential_identity_splitting_handles_domain_upn_and_local() {
    assert_eq!(
        split_windows_credential_identity(r"CONTOSO\alice", ""),
        ("alice".to_string(), Some("CONTOSO".to_string()))
    );
    assert_eq!(
        split_windows_credential_identity("alice@example.com", ""),
        ("alice@example.com".to_string(), None)
    );
    assert_eq!(
        split_windows_credential_identity("alice", "WORKGROUP"),
        ("alice".to_string(), Some("WORKGROUP".to_string()))
    );
    assert_eq!(
        split_windows_credential_identity("alice", ""),
        ("alice".to_string(), Some(".".to_string()))
    );
}

#[test]
fn secure_zero_wipes_buffers() {
    let mut w = vec![0x1234u16, 0x5678u16];
    secure_zero_u16(&mut w);
    assert_eq!(w, vec![0, 0]);

    let mut b = vec![0xAAu8, 0xBBu8, 0xCCu8];
    secure_zero_bytes(&mut b);
    assert_eq!(b, vec![0, 0, 0]);
}

#[cfg(windows)]
#[test]
fn current_process_token_matches_own_user_sid() {
    use std::os::windows::io::RawHandle;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> RawHandle;
        fn CloseHandle(h_object: RawHandle) -> i32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process_handle: RawHandle,
            desired_access: u32,
            token_handle: *mut RawHandle,
        ) -> i32;
    }

    let mut tok: RawHandle = null_mut();
    // SAFETY: 현재 프로세스의 조회 토큰을 열어 `token_matches_current_user`를 검증한 뒤 닫는다.
    unsafe {
        assert_ne!(OpenProcessToken(GetCurrentProcess(), 0x0008, &mut tok), 0);
        assert!(crate::acl::win_acl::token_matches_current_user(tok));
        CloseHandle(tok);
    }
}

#[test]
#[ignore = "실제 Win32 CredUIPromptForWindowsCredentialsW 창을 띄우므로 수동 검증 전용"]
fn manual_win32_credui_authenticate_smoke() {
    let out = os_authenticate("clew OS 인증 수동 시험", "취소를 눌러 닫으십시오.");
    assert!(matches!(
        out,
        AuthOutcome::Approved | AuthOutcome::Denied | AuthOutcome::Unavailable
    ));
}
