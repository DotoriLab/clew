//! OS 시스템 폴더 조회, 외부 크레이트 무의존 CSPRNG 바이트 생성, Unix 타임스탬프 현지 시각 변환.

use std::io;
use std::path::PathBuf;

/// OS 암호화 난수 생성기(`BCryptGenRandom` / `/dev/urandom`)로 `buf`를 채운다.
pub fn fill_os_random(buf: &mut [u8]) -> io::Result<()> {
    if buf.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::ptr::null_mut;

        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut core::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }

        let len = u32::try_from(buf.len()).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "난수 버퍼 크기가 u32를 초과함")
        })?;
        // SAFETY: `buf`는 `len` 바이트만큼 유효한 가변 슬라이스이며 시스템 기본 RNG를 사용한다.
        let status = unsafe {
            BCryptGenRandom(
                null_mut(),
                buf.as_mut_ptr(),
                len,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "BCryptGenRandom 실패: NTSTATUS={status:#x}"
            )))
        }
    }
    #[cfg(unix)]
    {
        use std::fs::File;
        use std::io::Read;

        let mut file = File::open("/dev/urandom")?;
        file.read_exact(buf)
    }
}

/// 소문자 16진수 무작위 토큰(`byte_len * 2`글자)을 생성한다 (`secrets.token_hex(byte_len)` 대응).
pub fn random_hex(byte_len: usize) -> io::Result<String> {
    let mut bytes = vec![0u8; byte_len];
    fill_os_random(&mut bytes)?;
    let mut out = String::with_capacity(byte_len * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Windows 시스템 폴더(`GetSystemDirectoryW`, 예: `C:\Windows\System32`)를 조회한다.
/// 비-Windows 환경에서는 `None`을 돌려준다.
pub fn windows_system_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        #[link(name = "kernel32")]
        extern "system" {
            fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
        }

        let mut buf = vec![0u16; 260];
        // SAFETY: `buf`는 260개의 `u16` 공간을 가진다.
        let mut len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        if len as usize >= buf.len() {
            buf.resize((len as usize) + 1, 0);
            // SAFETY: 필요한 길이 + 1만큼 재할당한 버퍼를 넘긴다.
            len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        }
        if len == 0 || (len as usize) >= buf.len() {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        path.is_absolute().then_some(path)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Unix 타임스탬프(초, UTC 1970-01-01T00:00:00Z 기준)를 OS 현지 시각으로 변환한다.
/// 범위를 벗어난 타임스탬프이거나 OS 변환이 실패하면 `None`을 돌려준다.
pub fn unix_to_local_datetime(unix_secs: i64) -> Option<LocalDateTime> {
    #[cfg(windows)]
    {
        const WINDOWS_EPOCH_DIFF_SECS: i128 = 11_644_473_600;
        const HNS_PER_SEC: i128 = 10_000_000;

        #[repr(C)]
        #[derive(Default)]
        struct FileTime {
            dw_low_date_time: u32,
            dw_high_date_time: u32,
        }

        #[repr(C)]
        #[derive(Default)]
        struct WinSystemTime {
            w_year: u16,
            w_month: u16,
            w_day_of_week: u16,
            w_day: u16,
            w_hour: u16,
            w_minute: u16,
            w_second: u16,
            w_milliseconds: u16,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn FileTimeToSystemTime(
                lp_file_time: *const FileTime,
                lp_system_time: *mut WinSystemTime,
            ) -> i32;
            fn SystemTimeToTzSpecificLocalTime(
                lp_time_zone_information: *const core::ffi::c_void,
                lp_universal_time: *const WinSystemTime,
                lp_local_time: *mut WinSystemTime,
            ) -> i32;
        }

        let ticks_i128 =
            (i128::from(unix_secs) + WINDOWS_EPOCH_DIFF_SECS).checked_mul(HNS_PER_SEC)?;
        let ticks = u64::try_from(ticks_i128).ok()?;
        let ft = FileTime {
            dw_low_date_time: ticks as u32,
            dw_high_date_time: (ticks >> 32) as u32,
        };
        let mut utc_st = WinSystemTime::default();
        let mut local_st = WinSystemTime::default();
        // SAFETY: `ft`, `utc_st`, `local_st`는 모두 유효한 스택 구조체이며 NULL 타임존은 현재 시스템 타임존을 뜻한다.
        let ok = unsafe {
            FileTimeToSystemTime(&ft, &mut utc_st) != 0
                && SystemTimeToTzSpecificLocalTime(core::ptr::null(), &utc_st, &mut local_st) != 0
        };
        if !ok {
            return None;
        }
        Some(LocalDateTime {
            year: i32::from(local_st.w_year),
            month: u32::from(local_st.w_month),
            day: u32::from(local_st.w_day),
            hour: u32::from(local_st.w_hour),
            minute: u32::from(local_st.w_minute),
            second: u32::from(local_st.w_second),
        })
    }
    #[cfg(unix)]
    {
        #[cfg(target_pointer_width = "64")]
        type TimeT = i64;
        #[cfg(not(target_pointer_width = "64"))]
        type TimeT = core::ffi::c_long;

        #[repr(C)]
        struct PosixTm {
            tm_sec: core::ffi::c_int,
            tm_min: core::ffi::c_int,
            tm_hour: core::ffi::c_int,
            tm_mday: core::ffi::c_int,
            tm_mon: core::ffi::c_int,
            tm_year: core::ffi::c_int,
            tm_wday: core::ffi::c_int,
            tm_yday: core::ffi::c_int,
            tm_isdst: core::ffi::c_int,
            _tail_pad: [usize; 8],
        }

        extern "C" {
            fn localtime_r(timep: *const TimeT, result: *mut PosixTm) -> *mut PosixTm;
        }

        let t = TimeT::try_from(unix_secs).ok()?;
        // SAFETY: `PosixTm`은 모든 정수·배열 필드가 0 초기화 가능한 POD 구조체이며 충분한 후미 여분을 가진다.
        let mut tm: PosixTm = unsafe { core::mem::zeroed() };
        // SAFETY: `t`와 `tm`은 유효한 스택 포인터이고 `localtime_r`은 스레드 안전하게 `tm`에 기록한다.
        let ptr = unsafe { localtime_r(&t, &mut tm) };
        if ptr.is_null() {
            return None;
        }
        Some(LocalDateTime {
            year: tm.tm_year.checked_add(1900)?,
            month: u32::try_from(tm.tm_mon.checked_add(1)?).ok()?,
            day: u32::try_from(tm.tm_mday).ok()?,
            hour: u32::try_from(tm.tm_hour).ok()?,
            minute: u32::try_from(tm.tm_min).ok()?,
            second: u32::try_from(tm.tm_sec).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_hex_generates_distinct_lowercase_hex() {
        let a = random_hex(16).expect("random_hex 16");
        let b = random_hex(16).expect("random_hex 16");
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    }

    #[cfg(windows)]
    #[test]
    fn windows_system_dir_returns_absolute_dir() {
        let dir = windows_system_dir().expect("GetSystemDirectoryW");
        assert!(dir.is_absolute());
        assert!(dir.is_dir());
    }

    #[test]
    fn unix_to_local_datetime_returns_valid_local_components_within_tz_bounds() {
        // 2026-01-05T00:00:00Z
        let ts = 1_767_571_200_i64;
        let dt = unix_to_local_datetime(ts).expect("local datetime");
        assert!((2025..=2026).contains(&dt.year), "{dt:?}");
        assert!((1..=12).contains(&dt.month), "{dt:?}");
        assert!((1..=31).contains(&dt.day), "{dt:?}");
        assert!(
            dt.hour <= 23 && dt.minute <= 59 && dt.second <= 60,
            "{dt:?}"
        );

        let next_hr = unix_to_local_datetime(ts + 3600).expect("local datetime +1h");
        assert_eq!((dt.hour + 1) % 24, next_hr.hour);
        assert_eq!(dt.minute, next_hr.minute);
    }
}
