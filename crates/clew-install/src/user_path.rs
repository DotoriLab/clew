//! 사용자 PATH 읽기 · 쓰기 추상화 트레이트(`UserPathBackend`) 및 문자열 편집 도우미
//! (`clew/core/install.py:path_with` · `path_without` · `posix_path_hint`, V5-05).
//! 단위 · 통합 · 차등 시험은 반드시 `FakeUserPathBackend` 또는 `FileUserPathBackend`를 주입해
//! 실제 Windows `HKCU\Environment\Path` 레지스트리에 절대 접근하지 않는다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::bin_dir_at;
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::paths::{is_temp_home_for, resolve_existing_or_lexical};
use clew_kernel::py_err::format_python_os_error;
use clew_platform::{read_system_user_path, real_account_home, write_system_user_path};
use serde_json::{json, Value};

pub const REG_SZ_KIND: u32 = 1;
pub const REG_EXPAND_SZ_KIND: u32 = 2;
pub const TEST_USER_PATH_FILE_ENV: &str = "CLEW_TEST_USER_PATH_FILE";

/// OS 사용자 PATH 조회 · 저장 백엔드 추상화.
pub trait UserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)>;
    fn write_user_path(&mut self, value: &str, kind: u32) -> io::Result<()>;
}

/// 메모리 안의 격리 사용자 PATH 시험 대역 (`HKCU\Environment\Path` 접근 0건).
#[derive(Debug, Clone)]
pub struct FakeUserPathBackend {
    pub value: String,
    pub kind: u32,
    pub writes: Vec<(String, u32)>,
    pub fail_read: bool,
    pub fail_write: bool,
}

impl FakeUserPathBackend {
    pub fn new(value: impl Into<String>, kind: u32) -> Self {
        Self {
            value: value.into(),
            kind,
            writes: Vec::new(),
            fail_read: false,
            fail_write: false,
        }
    }
}

impl Default for FakeUserPathBackend {
    fn default() -> Self {
        Self::new(
            if cfg!(windows) {
                r"C:\tools;"
            } else {
                "/usr/local/bin"
            },
            if cfg!(windows) { REG_EXPAND_SZ_KIND } else { 0 },
        )
    }
}

impl UserPathBackend for FakeUserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)> {
        if self.fail_read {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "가짜 PATH 읽기 거부",
            ));
        }
        Ok((self.value.clone(), self.kind))
    }

    fn write_user_path(&mut self, value: &str, kind: u32) -> io::Result<()> {
        if self.fail_write {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "가짜 PATH 쓰기 거부",
            ));
        }
        self.value = value.to_string();
        self.kind = kind;
        self.writes.push((value.to_string(), kind));
        Ok(())
    }
}

/// 임시 폴더 JSON 파일에 사용자 PATH 상태를 기록하는 격리 백엔드 (`HKCU` 접근 0건).
#[derive(Debug, Clone)]
pub struct FileUserPathBackend {
    path: PathBuf,
}

impl FileUserPathBackend {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl UserPathBackend for FileUserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)> {
        if is_link(&self.path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "링크된 가짜 PATH 파일",
            ));
        }
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok((
                    String::new(),
                    if cfg!(windows) { REG_EXPAND_SZ_KIND } else { 0 },
                ));
            }
            Err(e) => return Err(e),
        };
        let parsed: Value = serde_json::from_str(strip_bom(&text))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        let val = parsed
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let kind = parsed
            .get("kind")
            .and_then(Value::as_u64)
            .unwrap_or(if cfg!(windows) {
                u64::from(REG_EXPAND_SZ_KIND)
            } else {
                0
            }) as u32;
        Ok((val, kind))
    }

    fn write_user_path(&mut self, value: &str, kind: u32) -> io::Result<()> {
        let mut raw = serde_json::to_vec(&json!({ "value": value, "kind": kind }))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        raw.push(b'\n');
        write_atomic_bytes(&self.path, &raw, false)
    }
}

/// 적합성 · E2E 시험 전용 평문 텍스트 사용자 PATH 대역 (`CLEW_TEST_USER_PATH_FILE`, `clew-cli.py` 호환).
#[derive(Debug, Clone)]
pub struct SandboxTextUserPathBackend {
    path: PathBuf,
}

impl SandboxTextUserPathBackend {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl UserPathBackend for SandboxTextUserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)> {
        let default_kind = if cfg!(windows) { REG_EXPAND_SZ_KIND } else { 0 };
        match fs::symlink_metadata(&self.path) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok((String::new(), default_kind));
            }
            Err(e) => {
                return Err(io::Error::new(
                    e.kind(),
                    format_python_os_error(&e, &self.path),
                ));
            }
        }
        if is_link(&self.path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "링크된 샌드박스 PATH 파일",
            ));
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| io::Error::new(e.kind(), format_python_os_error(&e, &self.path)))?;
        let cleaned = strip_bom(&raw).trim_end_matches(['\r', '\n']).to_string();
        Ok((cleaned, default_kind))
    }

    fn write_user_path(&mut self, value: &str, _kind: u32) -> io::Result<()> {
        if is_link(&self.path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "링크된 샌드박스 PATH 파일",
            ));
        }
        if !value.is_empty() {
            if let Some(parent) = self.path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| io::Error::new(e.kind(), format_python_os_error(&e, parent)))?;
            }
            fs::write(&self.path, format!("{value}\n"))
                .map_err(|e| io::Error::new(e.kind(), format_python_os_error(&e, &self.path)))
        } else {
            match fs::symlink_metadata(&self.path) {
                Ok(_) => fs::remove_file(&self.path)
                    .map_err(|e| io::Error::new(e.kind(), format_python_os_error(&e, &self.path))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(io::Error::new(
                    e.kind(),
                    format_python_os_error(&e, &self.path),
                )),
            }
        }
    }
}

fn is_exact_real_account_home(home: &Path) -> bool {
    if is_temp_home_for(home, &[home]) {
        return false;
    }
    let Some(real) = real_account_home() else {
        return false;
    };
    let a = resolve_existing_or_lexical(home).unwrap_or_else(|| home.to_path_buf());
    let b = resolve_existing_or_lexical(&real).unwrap_or(real);
    if cfg!(windows) {
        a.to_string_lossy()
            .replace('/', "\\")
            .eq_ignore_ascii_case(&b.to_string_lossy().replace('/', "\\"))
    } else {
        a == b
    }
}

/// 실제 OS 계정 HOME에서만 `HKCU\Environment\Path`에 접근하는 실환경 백엔드.
/// 임시 HOME 또는 비실계정 HOME에서는 읽기·쓰기 모두 즉시 거부한다.
#[derive(Debug, Clone)]
pub struct SystemUserPathBackend {
    home: PathBuf,
}

impl SystemUserPathBackend {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }

    fn ensure_real_home(&self) -> io::Result<()> {
        if !is_exact_real_account_home(&self.home) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "임시 HOME에서는 실제 HKCU\\Environment\\Path 접근이 차단된다",
            ));
        }
        Ok(())
    }
}

impl UserPathBackend for SystemUserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)> {
        self.ensure_real_home()?;
        read_system_user_path()
    }

    fn write_user_path(&mut self, value: &str, kind: u32) -> io::Result<()> {
        self.ensure_real_home()?;
        write_system_user_path(value, kind)
    }
}

/// 실행 문맥(`home`, `CLEW_TEST_USER_PATH_FILE`)에 따라 안전한 `UserPathBackend`를 선택한다.
/// - 임시 HOME + 유효한 임시 `CLEW_TEST_USER_PATH_FILE`: `SandboxTextUserPathBackend`
/// - 그 외 임시 HOME / 비실계정 HOME: 메모리 격리 `FakeUserPathBackend` (`HKCU` 접근 0건 보장)
/// - 실제 OS 계정 HOME: `SystemUserPathBackend` (`CLEW_TEST_USER_PATH_FILE` 무시)
pub fn resolve_user_path_backend_for(
    home: &Path,
    env_test_file: Option<&str>,
) -> Box<dyn UserPathBackend> {
    if let Some(raw) = env_test_file.map(str::trim).filter(|s| !s.is_empty()) {
        let path_file = PathBuf::from(raw);
        if is_temp_home_for(home, &[home, path_file.as_path()]) {
            return Box::new(SandboxTextUserPathBackend::new(path_file));
        }
    }
    if !is_exact_real_account_home(home) {
        return Box::new(FakeUserPathBackend::new(
            String::new(),
            if cfg!(windows) { REG_EXPAND_SZ_KIND } else { 0 },
        ));
    }
    Box::new(SystemUserPathBackend::new(home.to_path_buf()))
}

pub(crate) fn same_dir(a: &str, b: &str) -> bool {
    let ta = a.trim_end_matches(['/', '\\']);
    let tb = b.trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        ta.replace('/', "\\")
            .eq_ignore_ascii_case(&tb.replace('/', "\\"))
    } else {
        ta == tb
    }
}

pub(crate) const fn path_sep() -> char {
    if cfg!(windows) {
        ';'
    } else {
        ':'
    }
}

/// `PATH` 문자열 끝에 `directory`를 붙인다. 이미 같은 폴더가 있으면 원본을 그대로 돌려준다 (`install.py:path_with`).
pub fn path_with(value: &str, directory: &str) -> String {
    let sep = path_sep();
    if value.split(sep).any(|part| same_dir(part, directory)) {
        return value.to_string();
    }
    if value.is_empty() {
        directory.to_string()
    } else {
        format!("{value}{sep}{directory}")
    }
}

/// `PATH` 문자열에서 `directory`와 일치하는 항목을 모두 제거한다 (`install.py:path_without`).
pub fn path_without(value: &str, directory: &str) -> String {
    let sep = path_sep();
    let sep_str = if cfg!(windows) { ";" } else { ":" };
    value
        .split(sep)
        .filter(|part| !same_dir(part, directory))
        .collect::<Vec<_>>()
        .join(sep_str)
}

pub fn posix_path_hint_at(home: &Path) -> String {
    format!(
        "안내: {}이 PATH에 없다. 셸 설정(~/.zshrc 또는 ~/.bashrc)에 다음 줄을 추가한다:\n  export PATH=\"$HOME/.clew/bin:$PATH\"",
        bin_dir_at(home).display()
    )
}
