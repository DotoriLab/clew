//! 원자 파일 교체 도우미 및 심볼릭 링크 · 정션 · 하드링크 조회.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// 심볼릭 링크 또는 Windows 리파스 포인트(정션·마운트 지점 포함) 여부.
pub fn is_reparse_or_symlink(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        if meta.file_type().is_symlink() {
            return true;
        }
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// 열린 파일 핸들의 하드링크 수 (`st_nlink` / `nNumberOfLinks`).
pub fn file_link_count(file: &File) -> io::Result<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, RawHandle};

        #[repr(C)]
        #[derive(Default)]
        struct FileTime {
            low: u32,
            high: u32,
        }

        #[repr(C)]
        #[derive(Default)]
        struct ByHandleFileInformation {
            dw_file_attributes: u32,
            ft_creation_time: FileTime,
            ft_last_access_time: FileTime,
            ft_last_write_time: FileTime,
            dw_volume_serial_number: u32,
            n_file_size_high: u32,
            n_file_size_low: u32,
            n_number_of_links: u32,
            n_file_index_high: u32,
            n_file_index_low: u32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetFileInformationByHandle(
                h_file: RawHandle,
                lp_file_information: *mut ByHandleFileInformation,
            ) -> i32;
        }

        let mut info = ByHandleFileInformation::default();
        // SAFETY: 유효한 열린 `File` 핸들과 초기화된 구조체 포인터를 넘긴다.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        if ok != 0 {
            Ok(u64::from(info.n_number_of_links))
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(file.metadata()?.nlink())
    }
}

/// 경로의 하드링크 수. 파일이 없으면 `Ok(1)`로 돌려준다.
pub fn path_link_count(path: &Path) -> io::Result<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // 읽기 권한 없이도 메타데이터만 열 수 있도록 access_mode(0)으로 조회한다.
        match fs::OpenOptions::new().access_mode(0).open(path) {
            Ok(file) => file_link_count(&file),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(1),
            Err(err) => Err(err),
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match fs::symlink_metadata(path) {
            Ok(meta) => Ok(meta.nlink()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(1),
            Err(err) => Err(err),
        }
    }
}

/// 같은 파일시스템 내 임시 파일을 대상 경로로 원자 교체한다.
/// Windows에서 읽기 전용이 아닌 대상이 백신·인덱서에 잠깐 잡힌 `PermissionDenied`는 짧게 재시도한다.
pub fn replace_file(temp: &Path, target: &Path) -> io::Result<()> {
    const RETRIES: usize = 4;
    for attempt in 0..=RETRIES {
        match fs::rename(temp, target) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let target_readonly = fs::metadata(target)
                    .map(|m| m.permissions().readonly())
                    .unwrap_or(false);
                let retryable = cfg!(windows)
                    && err.kind() == io::ErrorKind::PermissionDenied
                    && !target_readonly
                    && attempt < RETRIES;
                if retryable {
                    thread::sleep(Duration::from_millis(15));
                    continue;
                }
                return Err(err);
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardlink_count_and_atomic_replace_work() {
        let dir = std::env::temp_dir().join(format!("clew-plat-fs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, b"v1").unwrap();
        assert_eq!(path_link_count(&a).unwrap(), 1);

        fs::hard_link(&a, &b).unwrap();
        assert_eq!(path_link_count(&a).unwrap(), 2);
        fs::remove_file(&b).unwrap();
        assert_eq!(path_link_count(&a).unwrap(), 1);

        let tmp = dir.join("a.tmp");
        fs::write(&tmp, b"v2").unwrap();
        replace_file(&tmp, &a).unwrap();
        assert!(!tmp.exists());
        assert_eq!(fs::read(&a).unwrap(), b"v2");

        let _ = fs::remove_dir_all(&dir);
    }
}
