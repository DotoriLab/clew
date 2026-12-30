//! 소유자 전용 ACL(`restrict_to_owner`):
//! - Windows: 현재 프로세스 토큰의 소유자 SID 단일 ACE + 상속 차단(`PROTECTED_DACL_SECURITY_INFORMATION`) DACL 적용.
//! - Unix: 디렉토리 `0700` · 파일 `0600` 설정.
//! - 심볼릭 링크 · 리파스 포인트(정션)는 따라가지 않고 즉시 거부한다.

use std::fs;
use std::io;
use std::path::Path;

use crate::fs_ops::is_reparse_or_symlink;

#[cfg(windows)]
pub(crate) mod win_acl {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::RawHandle;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER_CLASS: u32 = 1;
    const ACL_REVISION: u32 = 2;
    const OBJECT_INHERIT_ACE: u32 = 0x01;
    const CONTAINER_INHERIT_ACE: u32 = 0x02;
    const FILE_ALL_ACCESS: u32 = 0x001F_01FF;
    const SE_FILE_OBJECT: u32 = 1;
    const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
    const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
    const SE_DACL_PRESENT: u16 = 0x0004;
    const SE_DACL_PROTECTED: u16 = 0x1000;
    const ACL_SIZE_INFORMATION_CLASS: u32 = 2;
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

    #[repr(C)]
    #[derive(Default)]
    struct AclSizeInformation {
        ace_count: u32,
        acl_bytes_in_use: u32,
        acl_bytes_free: u32,
    }

    #[repr(C)]
    struct AccessAllowedAceHeader {
        ace_type: u8,
        ace_flags: u8,
        ace_size: u16,
        mask: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> RawHandle;
        fn CloseHandle(h_object: RawHandle) -> i32;
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process_handle: RawHandle,
            desired_access: u32,
            token_handle: *mut RawHandle,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: RawHandle,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
        fn IsValidSid(p_sid: *mut c_void) -> i32;
        fn GetLengthSid(p_sid: *mut c_void) -> u32;
        fn CopySid(
            n_destination_sid_length: u32,
            p_destination_sid: *mut c_void,
            p_source_sid: *mut c_void,
        ) -> i32;
        fn EqualSid(p_sid1: *mut c_void, p_sid2: *mut c_void) -> i32;
        fn InitializeAcl(p_acl: *mut c_void, n_acl_length: u32, dw_acl_revision: u32) -> i32;
        fn AddAccessAllowedAceEx(
            p_acl: *mut c_void,
            dw_ace_revision: u32,
            ace_flags: u32,
            access_mask: u32,
            p_sid: *mut c_void,
        ) -> i32;
        fn SetNamedSecurityInfoW(
            p_object_name: *mut u16,
            object_type: u32,
            security_info: u32,
            psid_owner: *const c_void,
            psid_group: *const c_void,
            p_dacl: *const c_void,
            p_sacl: *const c_void,
        ) -> u32;
        fn GetNamedSecurityInfoW(
            p_object_name: *const u16,
            object_type: u32,
            security_info: u32,
            ppsid_owner: *mut *mut c_void,
            ppsid_group: *mut *mut c_void,
            pp_dacl: *mut *mut c_void,
            pp_sacl: *mut *mut c_void,
            pp_security_descriptor: *mut *mut c_void,
        ) -> u32;
        fn GetSecurityDescriptorControl(
            p_security_descriptor: *mut c_void,
            p_control: *mut u16,
            lpdw_revision: *mut u32,
        ) -> i32;
        fn GetAclInformation(
            p_acl: *mut c_void,
            p_acl_information: *mut c_void,
            n_acl_information_length: u32,
            dw_acl_information_class: u32,
        ) -> i32;
        fn GetAce(p_acl: *mut c_void, dw_ace_index: u32, p_ace: *mut *mut c_void) -> i32;
    }

    pub fn token_user_sid_words(token: RawHandle) -> io::Result<Vec<u32>> {
        let mut needed: u32 = 0;
        // SAFETY: 첫 호출은 `TokenUser` 버퍼에 필요한 바이트 길이를 `needed`에 조회한다.
        unsafe {
            GetTokenInformation(token, TOKEN_USER_CLASS, null_mut(), 0, &mut needed);
        }
        if needed == 0 || needed > 65_536 {
            return Err(io::Error::last_os_error());
        }
        let mut raw_buf = vec![0u64; (needed as usize).div_ceil(8)];
        let cap_bytes = (raw_buf.len() * 8) as u32;
        // SAFETY: 8바이트 정렬된 `raw_buf`에 `TOKEN_USER`(`SID_AND_ATTRIBUTES`)를 조회한다.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TOKEN_USER_CLASS,
                raw_buf.as_mut_ptr().cast::<c_void>(),
                cap_bytes,
                &mut needed,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `TOKEN_USER`의 첫 필드는 `PSID` 포인터다.
        let psid = unsafe { *(raw_buf.as_ptr().cast::<*mut c_void>()) };
        // SAFETY: `GetTokenInformation`이 성공한 버퍼 내부의 `psid` 유효성과 길이를 확인한다.
        if psid.is_null() || unsafe { IsValidSid(psid) } == 0 {
            return Err(io::Error::other("유효하지 않은 프로세스 소유자 SID"));
        }
        // SAFETY: 유효성이 검증된 `psid`의 바이트 길이를 읽는다.
        let sid_len = unsafe { GetLengthSid(psid) };
        if sid_len == 0 || sid_len > 1024 {
            return Err(io::Error::other("비정상적인 SID 길이"));
        }
        let mut sid_words = vec![0u32; (sid_len as usize).div_ceil(4)];
        let dst_bytes = (sid_words.len() * 4) as u32;
        // SAFETY: 4바이트 정렬된 `sid_words` 버퍼로 `psid` 전체를 복사한다.
        let copied = unsafe { CopySid(dst_bytes, sid_words.as_mut_ptr().cast::<c_void>(), psid) };
        if copied == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(sid_words)
    }

    pub fn current_process_user_sid() -> io::Result<Vec<u32>> {
        let mut token: RawHandle = null_mut();
        // SAFETY: 현재 프로세스의 조회 전용 토큰을 열고 즉시 닫는다.
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
        if opened == 0 || token.is_null() {
            return Err(io::Error::last_os_error());
        }
        let res = token_user_sid_words(token);
        // SAFETY: `OpenProcessToken`으로 얻은 핸들을 닫는다.
        unsafe {
            CloseHandle(token);
        }
        res
    }

    pub fn token_matches_current_user(candidate_token: RawHandle) -> bool {
        let Ok(mut cur_sid) = current_process_user_sid() else {
            return false;
        };
        let Ok(mut cand_sid) = token_user_sid_words(candidate_token) else {
            return false;
        };
        // SAFETY: 두 `Vec<u32>`는 모두 `CopySid`로 복사된 유효한 SID 버퍼다.
        unsafe {
            EqualSid(
                cur_sid.as_mut_ptr().cast::<c_void>(),
                cand_sid.as_mut_ptr().cast::<c_void>(),
            ) != 0
        }
    }

    pub fn apply_owner_only_dacl(path: &Path, is_dir: bool) -> io::Result<()> {
        let mut owner_sid = current_process_user_sid()?;
        let psid = owner_sid.as_mut_ptr().cast::<c_void>();
        // SAFETY: `current_process_user_sid`가 검증한 유효한 SID 포인터다.
        let sid_len = unsafe { GetLengthSid(psid) } as usize;
        let acl_bytes = (64 + sid_len).next_multiple_of(4);
        let mut acl_words = vec![0u32; acl_bytes / 4];
        let acl_ptr = acl_words.as_mut_ptr().cast::<c_void>();

        // SAFETY: 4바이트 정렬된 `acl_words` 버퍼를 `ACL_REVISION`으로 초기화한다.
        if unsafe { InitializeAcl(acl_ptr, acl_bytes as u32, ACL_REVISION) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let ace_flags = if is_dir {
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
        } else {
            0
        };
        // SAFETY: 초기화된 ACL 버퍼에 현재 소유자 SID 1개의 `FILE_ALL_ACCESS` ACE를 추가한다.
        if unsafe { AddAccessAllowedAceEx(acl_ptr, ACL_REVISION, ace_flags, FILE_ALL_ACCESS, psid) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }

        let mut wide_path: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: NUL 종료 UTF-16 경로와 유효한 DACL 포인터로 부모 상속을 차단한 소유자 전용 DACL을 적용한다.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                wide_path.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null(),
                null(),
                acl_ptr,
                null(),
            )
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        Ok(())
    }

    pub fn verify_owner_only_dacl(path: &Path) -> io::Result<bool> {
        let mut owner_sid = current_process_user_sid()?;
        let wide_path: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut dacl_ptr: *mut c_void = null_mut();
        let mut sd_ptr: *mut c_void = null_mut();
        // SAFETY: 파일의 DACL 보안 서술자를 조회하며 반환된 `sd_ptr`는 끝에서 `LocalFree`로 해제한다.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                wide_path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut dacl_ptr,
                null_mut(),
                &mut sd_ptr,
            )
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let verified = (|| {
            if sd_ptr.is_null() || dacl_ptr.is_null() {
                return false;
            }
            let mut control: u16 = 0;
            let mut rev: u32 = 0;
            // SAFETY: 유효한 보안 서술자 `sd_ptr`의 제어 플래그를 읽는다.
            let ctrl_ok = unsafe { GetSecurityDescriptorControl(sd_ptr, &mut control, &mut rev) };
            if ctrl_ok == 0
                || (control & SE_DACL_PRESENT) == 0
                || (control & SE_DACL_PROTECTED) == 0
            {
                return false;
            }
            let mut info = AclSizeInformation::default();
            // SAFETY: `dacl_ptr`의 ACE 개수를 조회한다.
            let info_ok = unsafe {
                GetAclInformation(
                    dacl_ptr,
                    (&mut info as *mut AclSizeInformation).cast::<c_void>(),
                    core::mem::size_of::<AclSizeInformation>() as u32,
                    ACL_SIZE_INFORMATION_CLASS,
                )
            };
            if info_ok == 0 || info.ace_count != 1 {
                return false;
            }
            let mut ace_ptr: *mut c_void = null_mut();
            // SAFETY: `ace_count == 1`이 확인된 `dacl_ptr`에서 0번 ACE 포인터를 얻는다.
            if unsafe { GetAce(dacl_ptr, 0, &mut ace_ptr) } == 0 || ace_ptr.is_null() {
                return false;
            }
            // SAFETY: `ACCESS_ALLOWED_ACE` 헤더와 오프셋 8의 SID를 읽어 소유자 SID와 비교한다.
            unsafe {
                let hdr = &*(ace_ptr.cast::<AccessAllowedAceHeader>());
                if hdr.ace_type != ACCESS_ALLOWED_ACE_TYPE
                    || (hdr.mask & FILE_ALL_ACCESS) != FILE_ALL_ACCESS
                {
                    return false;
                }
                let ace_sid = ace_ptr.cast::<u8>().add(8).cast::<c_void>();
                EqualSid(ace_sid, owner_sid.as_mut_ptr().cast::<c_void>()) != 0
            }
        })();
        if !sd_ptr.is_null() {
            // SAFETY: `GetNamedSecurityInfoW`가 할당한 보안 서술자를 해제한다.
            unsafe {
                LocalFree(sd_ptr);
            }
        }
        Ok(verified)
    }
}

/// 지정한 파일 또는 폴더를 현재 계정 소유자만 접근할 수 있도록 권한을 제한한다.
pub fn restrict_to_owner(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if is_reparse_or_symlink(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "심볼릭 링크·정션에는 소유자 ACL을 적용하지 않는다: {}",
                path.display()
            ),
        ));
    }
    #[cfg(windows)]
    {
        win_acl::apply_owner_only_dacl(path, meta.is_dir())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if meta.is_dir() { 0o700 } else { 0o600 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
}

#[cfg(windows)]
pub fn verify_owner_only_dacl(path: &Path) -> io::Result<bool> {
    if is_reparse_or_symlink(path) {
        return Ok(false);
    }
    win_acl::verify_owner_only_dacl(path)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn restricts_temp_dir_and_file_to_owner_only_and_rejects_missing_or_symlink() {
        let base = std::env::temp_dir().join(format!("clew-plat-acl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        assert!(restrict_to_owner(&base.join("missing.jsonl")).is_err());

        let audit_dir = base.join("audit");
        fs::create_dir_all(&audit_dir).unwrap();
        let secret_file = audit_dir.join("approvals.jsonl");
        fs::write(&secret_file, b"{\"v\":1}\n").unwrap();

        #[cfg(windows)]
        assert!(
            !verify_owner_only_dacl(&secret_file).unwrap(),
            "적용 전 기본 임시 파일은 부모 상속 DACL이므로 보호된 단일 소유자 DACL이 아니어야 함"
        );

        restrict_to_owner(&audit_dir).expect("폴더 소유자 전용 ACL 설정");
        restrict_to_owner(&secret_file).expect("파일 소유자 전용 ACL 설정");

        #[cfg(windows)]
        {
            assert!(
                verify_owner_only_dacl(&audit_dir).unwrap(),
                "폴더에 보호된 단일 소유자 SID DACL이 설정되어야 함"
            );
            assert!(
                verify_owner_only_dacl(&secret_file).unwrap(),
                "파일에 보호된 단일 소유자 SID DACL이 설정되어야 함"
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&audit_dir).unwrap().permissions().mode() & 0o777;
            let file_mode = fs::metadata(&secret_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }

        assert_eq!(fs::read(&secret_file).unwrap(), b"{\"v\":1}\n");
        fs::write(&secret_file, b"{\"v\":1}\n{\"v\":1}\n").unwrap();

        #[cfg(windows)]
        {
            let junc = base.join("audit_junction");
            let status = std::process::Command::new(
                crate::windows_system_dir()
                    .expect("System32")
                    .join("cmd.exe"),
            )
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                &junc.to_string_lossy(),
                &audit_dir.to_string_lossy(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
            assert!(status.success());
            assert!(
                restrict_to_owner(&junc).is_err(),
                "정션 경로에 ACL 설정이 허용되면 안 됨"
            );
            let _ = fs::remove_dir(&junc);
        }
        #[cfg(unix)]
        {
            let link = base.join("approvals_link.jsonl");
            std::os::unix::fs::symlink(&secret_file, &link).unwrap();
            assert!(
                restrict_to_owner(&link).is_err(),
                "심볼릭 링크 경로에 chmod가 허용되면 안 됨"
            );
        }

        let _ = fs::remove_dir_all(&base);
    }
}
