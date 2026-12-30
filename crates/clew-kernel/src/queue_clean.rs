//! `clew.lock` 배타 잠금 안의 대기열(`pending/` · `pending/inbox/`) 임시·노후 파일 정리 도우미 (V4-08).

use std::fs;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::atomic::is_link;
use crate::lock::{acquire, try_acquire_existing, HeldLock, KernelLockError};

/// 파일의 수정 시각(`st_mtime`)이 `now_secs` 기준 `max_age_secs`초를 초과했는지 판정한다 (`pending.py:_is_stale`).
pub fn is_file_older_than_secs(path: &Path, now_secs: i64, max_age_secs: i64) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let mtime_f64 = match modified.duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs_f64(),
        Err(before_epoch) => -(before_epoch.duration().as_secs_f64()),
    };
    (now_secs as f64) - mtime_f64 > (max_age_secs as f64)
}

/// 심볼릭 링크가 아닌 일반 파일을 삭제한다. 이미 없거나 잠겨 있으면 `false`를 돌려준다 (`pending.py:_remove`).
pub fn remove_unlinked_file(path: &Path) -> bool {
    if is_link(path) {
        return false;
    }
    fs::remove_file(path).is_ok()
}

/// `*.json.*.tmp` 패턴 판별 (`pending.py:pending_dir().glob("*.json.*.tmp")`).
pub fn is_pending_tmp_name(file_name: &str) -> bool {
    file_name
        .strip_suffix(".tmp")
        .is_some_and(|stem| stem.contains(".json."))
}

/// 지정한 폴더 바로 아래에서 조건과 경과 시간을 만족하는 비-링크 파일을 정리하고 삭제 건수를 돌려준다.
pub fn clean_stale_files_in_dir<F>(
    dir: &Path,
    now_secs: i64,
    max_age_secs: i64,
    match_name: F,
) -> io::Result<usize>
where
    F: Fn(&str) -> bool,
{
    if is_link(dir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("대기열 폴더가 링크·정션이다: {}", dir.display()),
        ));
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err),
    };
    let mut removed = 0usize;
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if is_link(&path) || !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if match_name(fname)
            && is_file_older_than_secs(&path, now_secs, max_age_secs)
            && remove_unlinked_file(&path)
        {
            removed += 1;
        }
    }
    Ok(removed)
}

/// `pending_dir`의 노후 `*.json.*.tmp`와 `inbox_dir`의 노후 `*.json`을 정리해 `(tmp_removed, inbox_removed)`를 돌려준다.
pub fn clean_stale_pending_artifacts_unlocked(
    pending_dir: &Path,
    inbox_dir: &Path,
    now_secs: i64,
    tmp_stale_secs: i64,
    inbox_stale_secs: i64,
) -> io::Result<(usize, usize)> {
    let tmp = clean_stale_files_in_dir(pending_dir, now_secs, tmp_stale_secs, is_pending_tmp_name)?;
    let inbox = clean_stale_files_in_dir(inbox_dir, now_secs, inbox_stale_secs, |name| {
        Path::new(name).extension().and_then(|e| e.to_str()) == Some("json")
    })?;
    Ok((tmp, inbox))
}

/// 이미 획득한 `clew.lock`(`HeldLock`) 안에서 대기열 임시·수신함 노후 파일을 정리한다.
pub fn clean_stale_pending_artifacts_under_lock(
    _held: &HeldLock,
    pending_dir: &Path,
    inbox_dir: &Path,
    now_secs: i64,
    tmp_stale_secs: i64,
    inbox_stale_secs: i64,
) -> io::Result<(usize, usize)> {
    clean_stale_pending_artifacts_unlocked(
        pending_dir,
        inbox_dir,
        now_secs,
        tmp_stale_secs,
        inbox_stale_secs,
    )
}

/// `clew.lock` 배타 잠금을 획득(필요 시 생성)한 뒤 잠금 안에서 정리 클로저를 실행한다.
pub fn run_under_clew_lock<T, F>(lock_path: &Path, action: F) -> Result<T, KernelLockError>
where
    F: FnOnce(&HeldLock) -> T,
{
    let held = acquire(Some(lock_path))?;
    Ok(action(&held))
}

/// 기존 `clew.lock` 파일이 있으면 배타 잠금 안에서 실행하고, 다른 프로세스가 보유 중(`Busy`)이면 `Ok(None)`을,
/// 잠금 파일이 아직 없으면 새 파일을 만들지 않고 `fallback`을 실행한다.
pub fn run_under_existing_lock_or_if_absent<T, F, G>(
    lock_path: &Path,
    locked_action: F,
    absent_action: G,
) -> Result<Option<T>, KernelLockError>
where
    F: FnOnce(&HeldLock) -> T,
    G: FnOnce() -> T,
{
    match try_acquire_existing(lock_path) {
        Ok(Some(held)) => Ok(Some(locked_action(&held))),
        Ok(None) => Ok(Some(absent_action())),
        Err(KernelLockError::Busy) => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_stale_tmp_and_inbox_under_clew_lock_and_respects_busy() {
        let dir = std::env::temp_dir().join(format!("clew-kern-qclean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pending = dir.join("pending");
        let inbox = pending.join("inbox");
        fs::create_dir_all(&inbox).unwrap();
        let lock_path = dir.join("clew.lock");

        let stale_tmp = pending.join("a.json.1.tmp");
        let fresh_tmp = pending.join("b.json.1.tmp");
        let non_matching_tmp = pending.join("c.json.tmp");
        let stale_inbox = inbox.join("old.json");
        for p in [&stale_tmp, &fresh_tmp, &non_matching_tmp, &stale_inbox] {
            fs::write(p, b"x").unwrap();
        }

        // 파일 생성 직후 mtime 대비 미래 시각(+90_000초)으로 stale_tmp / stale_inbox 정리를 검증한다.
        let now_now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let counts = run_under_clew_lock(&lock_path, |held| {
            clean_stale_pending_artifacts_under_lock(
                held,
                &pending,
                &inbox,
                now_now + 400,
                300,
                86_400,
            )
            .unwrap()
        })
        .unwrap();
        assert_eq!(counts, (2, 0));
        assert!(!stale_tmp.exists() && !fresh_tmp.exists());
        assert!(non_matching_tmp.exists());
        assert!(stale_inbox.exists());

        // 다른 핸들이 잠금을 잡고 있으면 run_under_clew_lock은 Busy를 반환하고,
        // run_under_existing_lock_or_if_absent는 Ok(None)으로 안전하게 건너뛴다.
        let held = acquire(Some(&lock_path)).unwrap();
        assert!(matches!(
            run_under_clew_lock(&lock_path, |_| ()),
            Err(KernelLockError::Busy)
        ));
        assert_eq!(
            run_under_existing_lock_or_if_absent(&lock_path, |_| 1, || 2).unwrap(),
            None
        );
        drop(held);

        let counts2 = run_under_clew_lock(&lock_path, |held| {
            clean_stale_pending_artifacts_under_lock(
                held,
                &pending,
                &inbox,
                now_now + 90_000,
                300,
                86_400,
            )
            .unwrap()
        })
        .unwrap();
        assert_eq!(counts2, (0, 1));
        assert!(!stale_inbox.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
