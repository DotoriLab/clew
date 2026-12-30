//! `~/.clew/clew.lock` 및 에이전트 신호 잠금 (`clew/core/lock.py` 동일 의미).
//! 비블로킹 배타 잠금, 링크·정션·하드링크 거부, 해제 시 파일 미삭제.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use clew_platform::{file_link_count, try_lock_exclusive, unlock_file, LockError};

use crate::atomic::is_link;
use crate::paths::lock_file;

#[derive(Debug)]
pub enum KernelLockError {
    /// 다른 프로세스가 잠금을 보유 중이다 (`Io`와 분리하여 일반 IO 실패로 삼켜지지 않게 한다).
    Busy,
    /// 잠금 파일 또는 부모 폴더가 심볼릭 링크 · 정션 · 하드링크다.
    Linked(PathBuf),
    /// 부모 폴더 미존재(`NotFound`) 등 기타 OS I/O 오류.
    Io(io::Error),
}

impl fmt::Display for KernelLockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str(
                "다른 clew 명령(approve · reject · edit · rollback · later · packs)이 진행 중이다.",
            ),
            Self::Linked(p) => write!(f, "잠금 경로가 링크·정션·하드링크다: {}", p.display()),
            Self::Io(err) => write!(f, "잠금 파일 열기/조작 실패: {err}"),
        }
    }
}

impl std::error::Error for KernelLockError {}

pub struct HeldLock {
    file: File,
    path: PathBuf,
}

impl HeldLock {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for HeldLock {
    fn drop(&mut self) {
        let _ = unlock_file(&self.file);
    }
}

/// 지정한 경로(없으면 `~/.clew/clew.lock`)에 비블로킹 배타 잠금을 건다.
/// 부모 폴더가 없으면 만들지 않고 `KernelLockError::Io(NotFound)`를 반환한다.
pub fn acquire(path: Option<&Path>) -> Result<HeldLock, KernelLockError> {
    let target = path.map_or_else(lock_file, Path::to_path_buf);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() && is_link(parent) {
            return Err(KernelLockError::Linked(parent.to_path_buf()));
        }
    }
    if is_link(&target) {
        return Err(KernelLockError::Linked(target));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&target)
        .map_err(KernelLockError::Io)?;

    let nlink = file_link_count(&file).map_err(KernelLockError::Io)?;
    if nlink > 1 {
        return Err(KernelLockError::Linked(target));
    }

    match try_lock_exclusive(&file) {
        Ok(()) => Ok(HeldLock { file, path: target }),
        Err(LockError::Busy) => Err(KernelLockError::Busy),
        Err(LockError::Io(err)) => Err(KernelLockError::Io(err)),
    }
}

/// 기존 잠금 파일이 이미 존재할 때만 새 파일을 만들지 않고 비블로킹 배타 잠금을 시도한다.
/// 잠금 파일이 아직 없으면 `Ok(None)`을 반환한다.
pub fn try_acquire_existing(path: &Path) -> Result<Option<HeldLock>, KernelLockError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && is_link(parent) {
            return Err(KernelLockError::Linked(parent.to_path_buf()));
        }
    }
    if is_link(path) {
        return Err(KernelLockError::Linked(path.to_path_buf()));
    }
    let file = match OpenOptions::new().read(true).write(true).open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(KernelLockError::Io(err)),
    };
    let nlink = file_link_count(&file).map_err(KernelLockError::Io)?;
    if nlink > 1 {
        return Err(KernelLockError::Linked(path.to_path_buf()));
    }
    match try_lock_exclusive(&file) {
        Ok(()) => Ok(Some(HeldLock {
            file,
            path: path.to_path_buf(),
        })),
        Err(LockError::Busy) => Err(KernelLockError::Busy),
        Err(LockError::Io(err)) => Err(KernelLockError::Io(err)),
    }
}
