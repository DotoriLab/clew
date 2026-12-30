//! 다중 파일 원자 쓰기 트랜잭션 (`clew/core/txn.py:FileTransaction` 대응, V4-08).
//! 변경 전 바이트 스냅샷을 기록하고, `commit()` 전에 실패하거나 드롭되면 역순으로 자동 복원한다.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::atomic::{check_writable, is_link, write_atomic_bytes};
use crate::paths::resolve_existing_or_lexical;

/// 트랜잭션 본체 실패 원인과 역순 롤백 중 실패한 경로 목록을 함께 보존하는 오류 (`txn.py:__exit__` `add_note` 대응).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxnError<E> {
    pub cause: E,
    pub rollback_failures: Vec<String>,
}

impl<E: fmt::Display> fmt::Display for TxnError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.rollback_failures.is_empty() {
            write!(f, "{}", self.cause)
        } else {
            write!(
                f,
                "{}\nFileTransaction 롤백 실패: {}",
                self.cause,
                self.rollback_failures.join("; ")
            )
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for TxnError<E> {}

fn normalized_snapshot_key(path: &Path) -> String {
    let resolved = resolve_existing_or_lexical(path).unwrap_or_else(|| path.to_path_buf());
    let text = resolved.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.into_owned()
    }
}

/// 여러 파일을 원자적으로 갱신하고 중간 실패 시 이전 상태로 역순 복원하는 트랜잭션.
pub struct FileTransaction {
    snapshots: Vec<(PathBuf, Option<Vec<u8>>)>,
    seen: HashSet<String>,
    committed: bool,
}

impl Default for FileTransaction {
    fn default() -> Self {
        Self::new()
    }
}

impl FileTransaction {
    pub fn new() -> Self {
        Self {
            snapshots: Vec::new(),
            seen: HashSet::new(),
            committed: false,
        }
    }

    /// 대상 경로의 최초 바이트 상태를 1회만 기록한다 (`txn.py:snapshot`).
    pub fn snapshot(&mut self, path: &Path) -> io::Result<()> {
        check_writable(path)?;
        let key = normalized_snapshot_key(path);
        if self.seen.contains(&key) {
            return Ok(());
        }
        let original = if !is_link(path) && path.is_file() {
            Some(fs::read(path)?)
        } else {
            None
        };
        self.seen.insert(key);
        self.snapshots.push((path.to_path_buf(), original));
        self.committed = false;
        Ok(())
    }

    /// 최초 상태를 스냅샷한 뒤 원자적으로 바이트를 쓴다 (`txn.py:write`).
    pub fn write(&mut self, path: &Path, data: &[u8], keep_initial_backup: bool) -> io::Result<()> {
        self.snapshot(path)?;
        write_atomic_bytes(path, data, keep_initial_backup)
    }

    /// 기록된 스냅샷을 역순으로 되돌리고 실패한 항목(`"<경로>: <오류>"`) 목록을 돌려준다 (`txn.py:rollback`).
    pub fn rollback(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        while let Some((path, original)) = self.snapshots.pop() {
            let res = match original {
                None => match fs::remove_file(&path) {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                    Err(err) => Err(err),
                },
                Some(bytes) => write_atomic_bytes(&path, &bytes, false),
            };
            if let Err(err) = res {
                errors.push(format!("{}: {err}", path.display()));
            }
        }
        self.seen.clear();
        self.committed = true;
        errors
    }

    /// 역순 롤백을 수행하고 하나라도 실패하면 실패 경로들을 담은 오류 문자열을 돌려준다.
    pub fn try_rollback(&mut self) -> Result<(), String> {
        let errors = self.rollback();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("FileTransaction 롤백 실패: {}", errors.join("; ")))
        }
    }

    /// 트랜잭션을 확정해 드롭 시 롤백되지 않게 한다.
    pub fn commit(&mut self) {
        self.snapshots.clear();
        self.seen.clear();
        self.committed = true;
    }
}

impl Drop for FileTransaction {
    fn drop(&mut self) {
        if !self.committed && !self.snapshots.is_empty() {
            let errors = self.rollback();
            debug_assert!(
                errors.is_empty(),
                "FileTransaction 드롭 중 롤백 실패: {}",
                errors.join("; ")
            );
        }
    }
}

/// 클로저가 `Ok`로 끝나면 `commit()`하고, `Err`로 끝나면 역순 롤백을 수행해 실패 경로까지 `TxnError`에 담아 돌려준다.
pub fn with_transaction<T, E, F>(f: F) -> Result<T, TxnError<E>>
where
    F: FnOnce(&mut FileTransaction) -> Result<T, E>,
{
    let mut tx = FileTransaction::new();
    match f(&mut tx) {
        Ok(val) => {
            tx.commit();
            Ok(val)
        }
        Err(cause) => {
            let rollback_failures = tx.rollback();
            Err(TxnError {
                cause,
                rollback_failures,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_restores_existing_removes_created_and_reports_rollback_failure_paths() {
        let dir = std::env::temp_dir().join(format!("clew-kern-txn-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let existing = dir.join("a.md");
        let created = dir.join("b.md");
        fs::write(&existing, b"original-a").unwrap();

        let err = with_transaction::<(), _, _>(|tx| {
            tx.write(&existing, b"mutated-a-1", false).unwrap();
            tx.write(&existing, b"mutated-a-2", false).unwrap();
            tx.write(&created, b"new-b", false).unwrap();
            Err("simulated crash")
        })
        .unwrap_err();
        assert_eq!(err.cause, "simulated crash");
        assert!(err.rollback_failures.is_empty());
        assert_eq!(fs::read(&existing).unwrap(), b"original-a");
        assert!(!created.exists());

        // 롤백 중 삭제 대상 파일 경로가 비어 있지 않은 폴더로 바뀌어 삭제가 실패하면 실패 경로가 오류 메시지에 포함된다.
        let blocked = dir.join("blocked.md");
        let rb_err = with_transaction::<(), _, _>(|tx| {
            tx.write(&blocked, b"temp-file", false).unwrap();
            fs::remove_file(&blocked).unwrap();
            fs::create_dir_all(blocked.join("nested")).unwrap();
            Err("write failed after dir obstacle")
        })
        .unwrap_err();
        assert_eq!(rb_err.rollback_failures.len(), 1);
        let formatted = rb_err.to_string();
        assert!(formatted.contains("FileTransaction 롤백 실패:"));
        assert!(formatted.contains("blocked.md"));
        let _ = fs::remove_dir_all(&blocked);

        // commit 시 변경 내용이 유지된다.
        with_transaction::<_, io::Error, _>(|tx| {
            tx.write(&existing, b"committed-a", false)?;
            tx.write(&created, b"committed-b", false)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"committed-a");
        assert_eq!(fs::read(&created).unwrap(), b"committed-b");

        let _ = fs::remove_dir_all(&dir);
    }
}
