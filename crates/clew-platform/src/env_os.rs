//! OS 계정 실제 홈 및 허용 임시 폴더 후보 조회 (`clew/core/temp_home.py` 대응).
//! 프로세스 환경 변수(`HOME`, `USERPROFILE`, `TEMP`, `TMP`)를 신뢰하지 않고 OS/레지스트리에서 직접 조회한다.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::io::RawHandle;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    const TOKEN_QUERY: u32 = 0x0008;
    const HKEY_CURRENT_USER: usize = 0x8000_0001;
    const KEY_READ: u32 = 0x20019;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const HWND_BROADCAST: isize = 0xFFFF;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;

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
        fn RegOpenKeyExW(
            h_key: usize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut usize,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: usize,
            lp_value_name: *const u16,
            lp_reserved: *const u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            h_key: usize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(h_key: usize, lp_value_name: *const u16) -> i32;
        fn RegCloseKey(h_key: usize) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            h_wnd: isize,
            msg: u32,
            w_param: usize,
            l_param: isize,
            fu_flags: u32,
            u_timeout: u32,
            lpdw_result: *mut usize,
        ) -> isize;
    }

    #[link(name = "userenv")]
    extern "system" {
        fn GetUserProfileDirectoryW(
            h_token: RawHandle,
            lp_profile_dir: *mut u16,
            lpcch_size: *mut u32,
        ) -> i32;
    }

    fn to_wide_z(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn real_account_home() -> Option<PathBuf> {
        let mut token: RawHandle = null_mut();
        // SAFETY: 현재 프로세스 의사 핸들로 조회 전용 토큰을 열고 끝에서 닫는다.
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
        if opened == 0 || token.is_null() {
            return None;
        }
        let result = (|| {
            let mut size: u32 = 0;
            // SAFETY: 첫 호출은 필요한 UTF-16 버퍼 길이를 `size`에 받는다.
            unsafe {
                GetUserProfileDirectoryW(token, null_mut(), &mut size);
            }
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u16; size as usize];
            // SAFETY: `buf`는 `size` 길이만큼 할당되어 있다.
            let ok = unsafe { GetUserProfileDirectoryW(token, buf.as_mut_ptr(), &mut size) };
            if ok == 0 {
                return None;
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            if end == 0 {
                return None;
            }
            Some(PathBuf::from(OsString::from_wide(&buf[..end])))
        })();
        // SAFETY: `OpenProcessToken`이 성공한 핸들을 닫는다.
        unsafe {
            CloseHandle(token);
        }
        result
    }

    fn query_hkcu_env_string(key: usize, name: &str) -> Option<String> {
        let wide_name = to_wide_z(name);
        let mut val_type: u32 = 0;
        let mut byte_len: u32 = 0;
        // SAFETY: 열린 레지스트리 키에서 값의 바이트 길이를 먼저 조회한다.
        let rc = unsafe {
            RegQueryValueExW(
                key,
                wide_name.as_ptr(),
                null(),
                &mut val_type,
                null_mut(),
                &mut byte_len,
            )
        };
        if rc != 0 || !matches!(val_type, REG_SZ | REG_EXPAND_SZ) || byte_len < 2 {
            return None;
        }
        let u16_len = (byte_len as usize).div_ceil(2);
        let mut buf = vec![0u16; u16_len];
        let mut actual_bytes = (u16_len * 2) as u32;
        // SAFETY: `buf`는 `actual_bytes` 크기만큼 할당되어 있다.
        let rc2 = unsafe {
            RegQueryValueExW(
                key,
                wide_name.as_ptr(),
                null(),
                &mut val_type,
                buf.as_mut_ptr().cast::<u8>(),
                &mut actual_bytes,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let used_u16 = (actual_bytes as usize) / 2;
        let slice = &buf[..used_u16.min(buf.len())];
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        OsString::from_wide(&slice[..end]).into_string().ok()
    }

    fn expand_userprofile_only(raw: &str, real_home: &Path) -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let home_str = real_home.to_str()?;
        let lower = trimmed.to_ascii_lowercase();
        let needle = "%userprofile%";
        let mut out = String::with_capacity(trimmed.len() + home_str.len());
        let mut cursor = 0usize;
        while let Some(rel) = lower[cursor..].find(needle) {
            let pos = cursor + rel;
            out.push_str(&trimmed[cursor..pos]);
            out.push_str(home_str);
            cursor = pos + needle.len();
        }
        out.push_str(&trimmed[cursor..]);
        if out.contains('%') {
            return None;
        }
        let candidate = PathBuf::from(out);
        candidate.is_absolute().then_some(candidate)
    }

    pub fn os_temp_candidates(real_home: &Path) -> Vec<PathBuf> {
        let mut out = vec![real_home.join("AppData").join("Local").join("Temp")];
        let subkey = to_wide_z("Environment");
        let mut hkey: usize = 0;
        // SAFETY: HKCU\Environment를 읽기 전용으로 열고 끝에서 닫는다.
        let rc =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc == 0 && hkey != 0 {
            for var in ["TEMP", "TMP"] {
                if let Some(val) = query_hkcu_env_string(hkey, var) {
                    if let Some(path) = expand_userprofile_only(&val, real_home) {
                        out.push(path);
                    }
                }
            }
            // SAFETY: 열린 레지스트리 핸들을 닫는다.
            unsafe {
                RegCloseKey(hkey);
            }
        }
        out
    }

    pub fn read_system_user_path() -> std::io::Result<(String, u32)> {
        let subkey = to_wide_z("Environment");
        let mut hkey: usize = 0;
        // SAFETY: HKCU\Environment를 읽기 전용으로 열고 끝에서 닫는다.
        let rc =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok((String::new(), REG_EXPAND_SZ));
        }
        if rc != 0 {
            return Err(std::io::Error::from_raw_os_error(rc));
        }
        let result = (|| {
            let wide_name = to_wide_z("Path");
            let mut val_type: u32 = 0;
            let mut byte_len: u32 = 0;
            // SAFETY: 열린 레지스트리 키에서 Path 값의 바이트 길이를 조회한다.
            let q1 = unsafe {
                RegQueryValueExW(
                    hkey,
                    wide_name.as_ptr(),
                    null(),
                    &mut val_type,
                    null_mut(),
                    &mut byte_len,
                )
            };
            if q1 == ERROR_FILE_NOT_FOUND {
                return Ok((String::new(), REG_EXPAND_SZ));
            }
            if q1 != 0 {
                return Err(std::io::Error::from_raw_os_error(q1));
            }
            if !matches!(val_type, REG_SZ | REG_EXPAND_SZ) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "HKCU\\Environment\\Path가 문자열 타입이 아니다",
                ));
            }
            if byte_len < 2 {
                return Ok((String::new(), val_type));
            }
            let u16_len = (byte_len as usize).div_ceil(2);
            let mut buf = vec![0u16; u16_len];
            let mut actual_bytes = (u16_len * 2) as u32;
            // SAFETY: `buf`는 `actual_bytes` 길이만큼 할당되어 있다.
            let q2 = unsafe {
                RegQueryValueExW(
                    hkey,
                    wide_name.as_ptr(),
                    null(),
                    &mut val_type,
                    buf.as_mut_ptr().cast::<u8>(),
                    &mut actual_bytes,
                )
            };
            if q2 != 0 {
                return Err(std::io::Error::from_raw_os_error(q2));
            }
            let used_u16 = (actual_bytes as usize) / 2;
            let slice = &buf[..used_u16.min(buf.len())];
            let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            Ok((
                OsString::from_wide(&slice[..end])
                    .to_string_lossy()
                    .into_owned(),
                val_type,
            ))
        })();
        // SAFETY: 열린 레지스트리 키를 닫는다.
        unsafe {
            RegCloseKey(hkey);
        }
        result
    }

    pub fn write_system_user_path(value: &str, kind: u32) -> std::io::Result<()> {
        let subkey = to_wide_z("Environment");
        let mut hkey: usize = 0;
        // SAFETY: HKCU\Environment를 값 변경 권한으로 열고 끝에서 닫는다.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if rc != 0 {
            return Err(std::io::Error::from_raw_os_error(rc));
        }
        let wide_name = to_wide_z("Path");
        let write_rc = if !value.is_empty() {
            let wide_val = to_wide_z(value);
            let reg_kind = if matches!(kind, REG_SZ | REG_EXPAND_SZ) {
                kind
            } else {
                REG_EXPAND_SZ
            };
            // SAFETY: NUL 종료된 UTF-16 버퍼와 정확한 바이트 길이를 전달한다.
            unsafe {
                RegSetValueExW(
                    hkey,
                    wide_name.as_ptr(),
                    0,
                    reg_kind,
                    wide_val.as_ptr().cast::<u8>(),
                    (wide_val.len() * 2) as u32,
                )
            }
        } else {
            // SAFETY: 빈 문자열일 때는 원래 없던 PC에 빈 값을 남기지 않기 위해 Path 값을 제거한다.
            let del = unsafe { RegDeleteValueW(hkey, wide_name.as_ptr()) };
            if del == ERROR_FILE_NOT_FOUND {
                0
            } else {
                del
            }
        };
        // SAFETY: 열린 레지스트리 키를 닫는다.
        unsafe {
            RegCloseKey(hkey);
        }
        if write_rc != 0 {
            return Err(std::io::Error::from_raw_os_error(write_rc));
        }
        let env_wide = to_wide_z("Environment");
        let mut msg_res: usize = 0;
        // SAFETY: 새 터미널이 갱신된 사용자 PATH를 읽도록 1초 타임아웃 브로드캐스트를 보낸다.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                env_wide.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                &mut msg_res,
            );
        }
        Ok(())
    }
}

#[cfg(unix)]
mod imp {
    use std::ffi::{c_char, c_int, CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::null_mut;

    #[cfg(target_os = "macos")]
    #[repr(C)]
    struct Passwd {
        pw_name: *mut c_char,
        pw_passwd: *mut c_char,
        pw_uid: u32,
        pw_gid: u32,
        pw_change: isize,
        pw_class: *mut c_char,
        pw_gecos: *mut c_char,
        pw_dir: *mut c_char,
        pw_shell: *mut c_char,
        pw_expire: isize,
        pw_fields: c_int,
    }

    #[cfg(not(target_os = "macos"))]
    #[repr(C)]
    struct Passwd {
        pw_name: *mut c_char,
        pw_passwd: *mut c_char,
        pw_uid: u32,
        pw_gid: u32,
        pw_gecos: *mut c_char,
        pw_dir: *mut c_char,
        pw_shell: *mut c_char,
    }

    extern "C" {
        fn getuid() -> u32;
        fn getpwuid_r(
            uid: u32,
            pwd: *mut Passwd,
            buf: *mut c_char,
            buflen: usize,
            result: *mut *mut Passwd,
        ) -> c_int;
    }

    pub fn real_account_home() -> Option<PathBuf> {
        // SAFETY: `getuid`는 항상 안전하며, `getpwuid_r`에 충분한 스택/힙 버퍼를 제공한다.
        unsafe {
            let uid = getuid();
            let mut pwd: Passwd = std::mem::zeroed();
            let mut buf = vec![0 as c_char; 4096];
            let mut result: *mut Passwd = null_mut();
            let rc = getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut result);
            if rc != 0 || result.is_null() || pwd.pw_dir.is_null() {
                return None;
            }
            let bytes = CStr::from_ptr(pwd.pw_dir).to_bytes();
            if bytes.is_empty() {
                return None;
            }
            Some(PathBuf::from(OsStr::from_bytes(bytes)))
        }
    }

    pub fn os_temp_candidates(_real_home: &Path) -> Vec<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            vec![
                PathBuf::from("/private/tmp"),
                PathBuf::from("/private/var/tmp"),
                PathBuf::from("/private/var/folders"),
                PathBuf::from("/tmp"),
                PathBuf::from("/var/tmp"),
                PathBuf::from("/var/folders"),
            ]
        }
        #[cfg(not(target_os = "macos"))]
        {
            vec![PathBuf::from("/tmp"), PathBuf::from("/var/tmp")]
        }
    }

    pub fn read_system_user_path() -> std::io::Result<(String, u32)> {
        Ok((std::env::var("PATH").unwrap_or_default(), 0))
    }

    pub fn write_system_user_path(_value: &str, _kind: u32) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn real_account_home() -> Option<PathBuf> {
    imp::real_account_home()
}

pub fn os_temp_candidates(real_home: &Path) -> Vec<PathBuf> {
    imp::os_temp_candidates(real_home)
}

pub fn read_system_user_path() -> std::io::Result<(String, u32)> {
    imp::read_system_user_path()
}

pub fn write_system_user_path(value: &str, kind: u32) -> std::io::Result<()> {
    imp::write_system_user_path(value, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_account_home_and_temp_candidates_are_non_empty() {
        let home = real_account_home().expect("OS 계정 홈 조회 실패");
        assert!(home.is_absolute());
        let cands = os_temp_candidates(&home);
        assert!(!cands.is_empty());
    }
}
