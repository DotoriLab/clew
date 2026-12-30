//! OS 비블로킹 배타 잠금 (Python `clew/core/lock.py`와 100% 상호 운용).
//! - Windows: 오프셋 0, 1바이트 배타 잠금 (`LockFileEx` <-> `msvcrt.locking(LK_NBLCK, 1)`)
//! - POSIX: 파일 전체 `flock(LOCK_EX | LOCK_NB)` (`fcntl.flock`과 동일, `F_SETLK` 레코드 잠금 미사용)

use std::fmt;
use std::fs::File;
use std::io;

#[derive(Debug)]
pub enum LockError {
    Busy,
    Io(io::Error),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("이미 다른 프로세스가 배타 잠금을 보유 중이다"),
            Self::Io(err) => write!(f, "잠금 I/O 오류: {err}"),
        }
    }
}

impl std::error::Error for LockError {}

#[cfg(windows)]
mod imp {
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use std::ptr::null_mut;

    use super::LockError;

    const LOCKFILE_FAIL_IMMEDIATELY: u32 = 0x0000_0001;
    const LOCKFILE_EXCLUSIVE_LOCK: u32 = 0x0000_0002;
    const ERROR_LOCK_VIOLATION: i32 = 33;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: RawHandle,
    }

    impl Overlapped {
        fn zero_offset() -> Self {
            Self {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: null_mut(),
            }
        }
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LockFileEx(
            h_file: RawHandle,
            dw_flags: u32,
            dw_reserved: u32,
            n_number_of_bytes_to_lock_low: u32,
            n_number_of_bytes_to_lock_high: u32,
            lp_overlapped: *mut Overlapped,
        ) -> i32;

        fn UnlockFileEx(
            h_file: RawHandle,
            dw_reserved: u32,
            n_number_of_bytes_to_unlock_low: u32,
            n_number_of_bytes_to_unlock_high: u32,
            lp_overlapped: *mut Overlapped,
        ) -> i32;
    }

    pub fn try_lock_exclusive(file: &File) -> Result<(), LockError> {
        let mut overlapped = Overlapped::zero_offset();
        // SAFETY: 유효한 열린 파일 핸들과 스택 위 `Overlapped`(오프셋 0, 길이 1바이트)만 넘긴다.
        let ok = unsafe {
            LockFileEx(
                file.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut overlapped,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_LOCK_VIOLATION)
            || err.kind() == io::ErrorKind::WouldBlock
        {
            Err(LockError::Busy)
        } else {
            Err(LockError::Io(err))
        }
    }

    pub fn unlock_file(file: &File) -> io::Result<()> {
        let mut overlapped = Overlapped::zero_offset();
        // SAFETY: 잠갔던 동일 오프셋 0, 길이 1바이트 구간을 해제한다.
        let ok = unsafe { UnlockFileEx(file.as_raw_handle(), 0, 1, 0, &mut overlapped) };
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::ffi::c_int;
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;

    use super::LockError;

    const LOCK_EX: c_int = 2;
    const LOCK_NB: c_int = 4;
    const LOCK_UN: c_int = 8;

    extern "C" {
        fn flock(fd: c_int, operation: c_int) -> c_int;
    }

    pub fn try_lock_exclusive(file: &File) -> Result<(), LockError> {
        loop {
            // SAFETY: 열린 파일 디스크립터에 비블로킹 BSD flock 호출만 수행한다.
            let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
            if rc == 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if err.kind() == io::ErrorKind::WouldBlock {
                return Err(LockError::Busy);
            }
            return Err(LockError::Io(err));
        }
    }

    pub fn unlock_file(file: &File) -> io::Result<()> {
        loop {
            // SAFETY: 열린 파일 디스크립터의 flock 잠금을 해제한다.
            let rc = unsafe { flock(file.as_raw_fd(), LOCK_UN) };
            if rc == 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
    }
}

pub fn try_lock_exclusive(file: &File) -> Result<(), LockError> {
    imp::try_lock_exclusive(file)
}

pub fn unlock_file(file: &File) -> io::Result<()> {
    imp::unlock_file(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;

    #[test]
    fn same_process_two_handles_contend_and_reacquire_after_unlock() {
        let dir = std::env::temp_dir().join(format!("clew-plat-lock-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let lock_path = dir.join("test.lock");

        let f1 = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();
        let f2 = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();

        try_lock_exclusive(&f1).expect("첫 잠금 획득");
        assert!(matches!(try_lock_exclusive(&f2), Err(LockError::Busy)));

        unlock_file(&f1).expect("잠금 해제");
        try_lock_exclusive(&f2).expect("해제 후 두 번째 핸들 잠금 획득");
        unlock_file(&f2).expect("두 번째 핸들 잠금 해제");

        drop(f1);
        drop(f2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
