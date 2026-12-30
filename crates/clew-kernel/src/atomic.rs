//! 공용 안전 파일 IO 및 원자 교체 (`tools/clew-ui/src/fs_safe.rs` 승격 9종 + 커널 바이트 원자 쓰기).

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use clew_platform::{is_reparse_or_symlink, path_link_count, replace_file};

const BOM: char = '\u{feff}';

// --- 읽기 전용 검사 (clew-ui 승격 공개 함수 1 ~ 7) ---

/// 심볼릭 링크와 Windows 정션·리파스 포인트 여부.
pub fn is_link(path: &Path) -> bool {
    is_reparse_or_symlink(path)
}

/// 미리보기 표시용 경로 문자열 (`clew/core/atomic.py:display_path`).
/// 링크·정션 등으로 실제 해석 경로(`resolve_existing_or_lexical`)가 다르면 `<path> -> <real>`로 표시한다.
pub fn display_path(path: &Path) -> String {
    let Some(raw_real) = crate::paths::resolve_existing_or_lexical(path) else {
        return path.display().to_string();
    };
    let real_str = raw_real.to_string_lossy();
    let real = if let Some(rest) = real_str.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = real_str.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        raw_real
    };
    let lexical = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let same = if cfg!(windows) {
        lexical
            .to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(
                real.to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\'),
            )
    } else {
        lexical == real
    };
    if same {
        path.display().to_string()
    } else {
        format!("{} -> {}", path.display(), real.display())
    }
}

/// `file`의 실제 위치가 `folder` 안인지 판정한다. 확인하지 못하면 `false`.
pub fn is_inside(file: &Path, folder: &Path) -> bool {
    matches!(
        (file.canonicalize(), folder.canonicalize()),
        (Ok(real), Ok(root)) if real.starts_with(&root)
    )
}

pub fn strip_bom(text: &str) -> &str {
    text.trim_start_matches(BOM)
}

pub fn refuse_link(path: &Path) -> Result<(), String> {
    if is_link(path) {
        Err(format!("{}: 링크라서 바꾸지 않는다", path.display()))
    } else {
        Ok(())
    }
}

pub fn io_error(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |error| format!("{}: {error}", path.display())
}

/// `None`은 파일이 없다는 뜻이다.
pub fn read_original(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(path)(error)),
    }
}

/// 새 내용에 원본의 줄바꿈(CRLF)과 BOM을 입힌다.
pub fn restore_encoding(mut text: String, like: &str) -> String {
    if like.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if like.starts_with(BOM) && !text.starts_with(BOM) {
        text.insert(0, BOM);
    }
    text
}

// --- 쓰기 (clew-ui 승격 공개 함수 8 ~ 9) ---

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

fn refuse_hardlink_str(path: &Path) -> Result<(), String> {
    if path_link_count(path).map_err(io_error(path))? > 1 {
        Err(format!(
            "{}: 하드링크가 있는 파일은 쓰지 않는다",
            path.display()
        ))
    } else {
        Ok(())
    }
}

/// `<file>.clew-ui-bak` = 직전 내용.
pub fn backup(path: &Path) -> Result<(), String> {
    let target = suffixed(path, ".clew-ui-bak");
    refuse_link(&target)?;
    fs::copy(path, &target).map_err(io_error(&target))?;
    Ok(())
}

struct WriteLock {
    path: PathBuf,
}

impl WriteLock {
    fn acquire(target: &Path) -> Result<Self, String> {
        let lock_path = suffixed(target, ".clew-ui-lock");
        refuse_link(&lock_path)?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .map_err(|e| {
                if e.kind() == ErrorKind::AlreadyExists {
                    format!("{}: 다른 쓰기 작업이 진행 중이다", target.display())
                } else {
                    io_error(&lock_path)(e)
                }
            })?;
        Ok(Self { path: lock_path })
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// 백업 뒤 임시 파일을 원자 교체한다. `original`은 호출자가 읽은 내용이다.
pub fn atomic_write(path: &Path, original: Option<&str>, content: &str) -> Result<(), String> {
    refuse_link(path)?;
    refuse_hardlink_str(path)?;
    let _lock = WriteLock::acquire(path)?;
    if read_original(path)?.as_deref() != original {
        return Err(format!("{}: 읽은 뒤에 파일이 바뀌었다", path.display()));
    }
    if original.is_some() {
        backup(path)?;
    }
    let temp = suffixed(path, &format!(".clew-ui-tmp.{}", std::process::id()));
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(content.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| match fs::metadata(path) {
            Ok(meta) => fs::set_permissions(&temp, meta.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| replace_file(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    } else if original.is_some() {
        let _ = fs::remove_file(suffixed(path, ".clew-ui-bak"));
    }
    written.map_err(io_error(path))
}

// --- Python `clew/core/atomic.py` 대응 바이트 원자 쓰기 ---

fn hidden_name(path: &Path, suffix: &str) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{file_name}{suffix}"))
}

pub fn clew_backup_path(path: &Path) -> PathBuf {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    hidden_name(&real, ".clew-bak")
}

/// 하드링크(`nlink > 1`) 및 읽기 전용 파일을 거부한다. 없는 파일은 통과한다.
pub fn check_writable(path: &Path) -> io::Result<()> {
    if is_link(path) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("링크 파일은 직접 쓰지 않는다: {}", path.display()),
        ));
    }
    match fs::metadata(path) {
        Ok(meta) => {
            if path_link_count(path)? > 1 {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    format!("하드링크가 있는 파일은 쓰지 않는다: {}", path.display()),
                ));
            }
            if meta.permissions().readonly() {
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    format!("읽기 전용 파일이다: {}", path.display()),
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn replace_bytes_raw(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = hidden_name(path, &format!(".{}.clew-tmp", std::process::id()));
    let res = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        })
        .and_then(|()| match fs::metadata(path) {
            Ok(meta) => fs::set_permissions(&temp, meta.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| replace_file(&temp, path));
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

/// `keep_initial_backup`이 `true`면 최초 1회 `.<이름>.clew-bak`을 남긴 뒤 원자 교체한다.
pub fn write_atomic_bytes(path: &Path, data: &[u8], keep_initial_backup: bool) -> io::Result<()> {
    check_writable(path)?;
    if let Some(parent) = path.parent() {
        if is_link(parent) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("부모 폴더가 링크·정션이다: {}", parent.display()),
            ));
        }
        fs::create_dir_all(parent)?;
    }
    let saved = hidden_name(path, ".clew-bak");
    if keep_initial_backup && path.is_file() && !saved.exists() {
        let existing = fs::read(path)?;
        replace_bytes_raw(&saved, &existing)?;
    }
    replace_bytes_raw(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_cas_and_hardlink_rejection() {
        let dir = std::env::temp_dir().join(format!("clew-kern-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("cfg.json");
        atomic_write(&target, None, "\u{feff}{\r\n  \"a\": 1\r\n}").unwrap();
        let orig = read_original(&target).unwrap().unwrap();
        assert_eq!(strip_bom(&orig), "{\r\n  \"a\": 1\r\n}");

        // CAS 불일치 시 거부
        assert!(atomic_write(&target, Some("wrong"), "{}").is_err());

        // 인코딩 복원 + 정상 갱신
        let next = restore_encoding("{\n  \"a\": 2\n}".to_string(), &orig);
        assert!(next.starts_with(BOM) && next.contains("\r\n"));
        atomic_write(&target, Some(&orig), &next).unwrap();

        // 하드링크 거부
        let hard = dir.join("cfg_hard.json");
        fs::hard_link(&target, &hard).unwrap();
        assert!(atomic_write(&target, Some(&next), "{}").is_err());
        assert!(write_atomic_bytes(&target, b"{}", false).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
