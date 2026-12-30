//! `~/.clew/backup/` 스냅샷 백업 생성 · 소유자 전용 ACL · 최근 10개 상한 정리 (`V5-11`, `PLAN_v2.md` 4.7절).
//!
//! - 정리 범위는 오직 `<home>/.clew/backup/` 아래 회전 백업(`files/`, `packs/`, `lens/`, `snapshots/` 및
//!   고정 하위 폴더 밖의 최상위 스냅샷 항목)으로 한정한다.
//! - 에이전트 설정 폴더 등에 흩어진 옛 백업(`*.bak*`, `.<name>.clew-bak`)은 절대 건드리지 않는다(별도 `결재:` 대상).
//! - `~/.clew/backup/shim/path_shim_snapshot.json`(V4-06 PATH·shim 복원 기준선 1개)은 회전 정리에서 영구 제외한다.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use clew_platform::restrict_to_owner;

use crate::atomic::{is_link, write_atomic_bytes};
use crate::clock::{from_unix_timestamp, resolve_now_for};
use crate::pack_store_write::remove_tree;

pub const MAX_BACKUPS: usize = 10;

const ROTATING_SUBDIRS: &[&str] = &["files", "packs", "lens", "snapshots"];
const PINNED_SUBDIRS: &[&str] = &["shim"];

pub fn backup_root_at(home: &Path) -> PathBuf {
    home.join(".clew").join("backup")
}

fn reject_if_linked(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok() && is_link(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("심볼릭 링크·정션 백업 경로는 거부한다: {}", path.display()),
        ));
    }
    Ok(())
}

/// `<home>/.clew/backup`(및 선택적 하위 폴더 `sub`)을 생성하고 소유자 전용 ACL을 설정한다.
pub fn ensure_backup_dir_at(home: &Path, sub: Option<&str>) -> io::Result<PathBuf> {
    reject_if_linked(home)?;
    let clew_dir = home.join(".clew");
    reject_if_linked(&clew_dir)?;
    let root = backup_root_at(home);
    reject_if_linked(&root)?;
    if !root.exists() {
        fs::create_dir_all(&root)?;
    }
    restrict_to_owner(&root)
        .map_err(|e| io::Error::other(format!("백업 루트 ACL 설정 실패: {e}")))?;

    if let Some(sub_name) = sub {
        let sub_dir = root.join(sub_name);
        reject_if_linked(&sub_dir)?;
        if !sub_dir.exists() {
            fs::create_dir_all(&sub_dir)?;
        }
        restrict_to_owner(&sub_dir)
            .map_err(|e| io::Error::other(format!("백업 하위 폴더 ACL 설정 실패: {e}")))?;
        Ok(sub_dir)
    } else {
        Ok(root)
    }
}

fn is_compact_utc_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 16
        && b[0..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z'
}

/// 파일·폴더 이름에서 `(16자 UTC 스탬프, 동일 초 순번)`을 추출한다.
/// 예: `20261228T000000Z` -> `("20261228T000000Z", 0)`,
///     `lenses-20261228T000000Z-12.json` -> `("20261228T000000Z", 12)`.
pub fn parse_backup_stamp_and_seq(name: &str) -> Option<(String, u64)> {
    let core = match name.rsplit_once('.') {
        Some((base, ext))
            if !base.is_empty()
                && !ext.is_empty()
                && ext.bytes().all(|b| b.is_ascii_alphabetic()) =>
        {
            base
        }
        _ => name,
    };
    let bytes = core.as_bytes();
    if bytes.len() < 16 {
        return None;
    }
    for start in (0..=bytes.len() - 16).rev() {
        if start > 0 && bytes[start - 1] != b'-' && bytes[start - 1] != b'_' {
            continue;
        }
        let Some(candidate) = core.get(start..start + 16) else {
            continue;
        };
        if !is_compact_utc_stamp(candidate) {
            continue;
        }
        let tail = &core[start + 16..];
        if tail.is_empty() {
            return Some((candidate.to_string(), 0));
        }
        if let Some(seq_str) = tail.strip_prefix('-') {
            if !seq_str.is_empty() && seq_str.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(seq) = seq_str.parse::<u64>() {
                    return Some((candidate.to_string(), seq));
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct BackupSortKey {
    effective_stamp: String,
    seq: u64,
    mtime_nanos: u128,
    path: PathBuf,
}

fn system_time_to_stamp_and_nanos(mtime: Option<SystemTime>) -> (String, u128) {
    match mtime.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
        Some(dur) => {
            let secs = i64::try_from(dur.as_secs()).unwrap_or(0);
            (
                from_unix_timestamp(secs, 0).format_compact_utc(),
                dur.as_nanos(),
            )
        }
        None => ("00000000T000000Z".to_string(), 0),
    }
}

fn make_backup_sort_key(path: PathBuf) -> Option<BackupSortKey> {
    if is_link(&path) {
        return None;
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    let fname = path.file_name()?.to_str()?;
    if fname.starts_with('.') {
        return None;
    }
    let (mtime_stamp, mtime_nanos) = system_time_to_stamp_and_nanos(meta.modified().ok());
    let (effective_stamp, seq) = match parse_backup_stamp_and_seq(fname) {
        Some((stamp, seq)) => (stamp, seq),
        None => (mtime_stamp, 0),
    };
    Some(BackupSortKey {
        effective_stamp,
        seq,
        mtime_nanos,
        path,
    })
}

fn collect_rotating_backups_at(home: &Path) -> io::Result<Vec<BackupSortKey>> {
    reject_if_linked(home)?;
    let clew_dir = home.join(".clew");
    reject_if_linked(&clew_dir)?;
    let root = backup_root_at(home);
    if fs::symlink_metadata(&root).is_err() {
        return Ok(Vec::new());
    }
    reject_if_linked(&root)?;

    let mut items = Vec::new();
    for &sub in ROTATING_SUBDIRS {
        let sub_dir = root.join(sub);
        if fs::symlink_metadata(&sub_dir).is_err() {
            continue;
        }
        reject_if_linked(&sub_dir)?;
        if !sub_dir.is_dir() {
            continue;
        }
        for entry_res in fs::read_dir(&sub_dir)? {
            let entry = entry_res?;
            if let Some(item) = make_backup_sort_key(entry.path()) {
                items.push(item);
            }
        }
    }

    for entry_res in fs::read_dir(&root)? {
        let entry = entry_res?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if ROTATING_SUBDIRS.contains(&name) || PINNED_SUBDIRS.contains(&name) {
            continue;
        }
        if let Some(item) = make_backup_sort_key(path) {
            items.push(item);
        }
    }

    items.sort();
    Ok(items)
}

struct ActiveBackupRun {
    home: PathBuf,
    created: Vec<PathBuf>,
}

thread_local! {
    static ACTIVE_BACKUP_RUNS: RefCell<Vec<ActiveBackupRun>> = const { RefCell::new(Vec::new()) };
}

fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn paths_same_dir(a: &Path, b: &Path) -> bool {
    normalize_path_key(a) == normalize_path_key(b)
}

fn is_protected_backup_entry(entry_path: &Path, excluded: &[PathBuf]) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let entry_key = normalize_path_key(entry_path);
    let entry_prefix = format!("{entry_key}/");
    excluded.iter().any(|ex| {
        let ex_key = normalize_path_key(ex);
        ex_key == entry_key || ex_key.starts_with(&entry_prefix)
    })
}

/// 활성 실행 배치(`with_backup_run_at`)가 있으면 이번 실행에서 만든 백업 경로로 등록하고 `true`를 돌려준다.
pub fn note_backup_in_active_run_at(home: &Path, backup_path: &Path) -> bool {
    ACTIVE_BACKUP_RUNS.with(|cell| {
        let mut stack = cell.borrow_mut();
        let Some(run) = stack.iter_mut().find(|r| paths_same_dir(&r.home, home)) else {
            return false;
        };
        if !run.created.iter().any(|p| paths_same_dir(p, backup_path)) {
            run.created.push(backup_path.to_path_buf());
        }
        true
    })
}

/// 교체 실패로 백업을 원래 자리에 되돌렸을 때 활성 실행 배치의 보호 목록에서 제거한다.
pub fn unnote_backup_in_active_run_at(home: &Path, backup_path: &Path) {
    ACTIVE_BACKUP_RUNS.with(|cell| {
        let mut stack = cell.borrow_mut();
        if let Some(run) = stack.iter_mut().find(|r| paths_same_dir(&r.home, home)) {
            run.created.retain(|p| !paths_same_dir(p, backup_path));
        }
    });
}

/// 단일 교체가 성공한 뒤 호출한다. 바깥 `with_backup_run_at` 배치가 있으면 실행 끝까지 정리를 미루고,
/// 단독 호출이면 방금 만든 `backup_path`를 제외하고 1회 정리한다.
pub fn finish_backup_after_replace_at(home: &Path, backup_path: &Path) {
    if !note_backup_in_active_run_at(home, backup_path) {
        let excluded = [backup_path.to_path_buf()];
        let _ = prune_backups_excluding_at(home, MAX_BACKUPS, &excluded);
    }
}

/// 여러 팩·파일을 교체하는 한 번의 실행 단위를 감싸, 이번 실행에서 만든 모든 백업을 보호하고
/// 모든 교체가 성공(`Ok`)한 뒤 실행 끝에 단 1회만 `MAX_BACKUPS` 정리를 수행한다 (`V5-11` 중대 A-1).
pub fn with_backup_run_at<T, E, F>(home: &Path, f: F) -> Result<T, E>
where
    F: FnOnce() -> Result<T, E>,
{
    let already_active =
        ACTIVE_BACKUP_RUNS.with(|cell| cell.borrow().iter().any(|r| paths_same_dir(&r.home, home)));
    if already_active {
        return f();
    }

    struct PopGuard {
        armed: bool,
    }
    impl Drop for PopGuard {
        fn drop(&mut self) {
            if self.armed {
                ACTIVE_BACKUP_RUNS.with(|cell| {
                    cell.borrow_mut().pop();
                });
            }
        }
    }

    ACTIVE_BACKUP_RUNS.with(|cell| {
        cell.borrow_mut().push(ActiveBackupRun {
            home: home.to_path_buf(),
            created: Vec::new(),
        });
    });
    let mut guard = PopGuard { armed: true };
    let result = f();
    guard.armed = false;
    let created = ACTIVE_BACKUP_RUNS.with(|cell| {
        cell.borrow_mut()
            .pop()
            .map(|r| r.created)
            .unwrap_or_default()
    });
    if result.is_ok() && !created.is_empty() {
        let _ = prune_backups_excluding_at(home, MAX_BACKUPS, &created);
    }
    result
}

/// `<home>/.clew/backup/` 아래 회전 백업 목록을 조회한다(오래된 순 → 최신 순).
pub fn list_rotating_backups_at(home: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(collect_rotating_backups_at(home)?
        .into_iter()
        .map(|k| k.path)
        .collect())
}

/// `excluded`에 속한(이번 실행에서 방금 생성된) 백업 항목은 절대 삭제하지 않고 보호하면서,
/// 이전 실행의 오래된 회전 백업만 정리해 전체 상한(`max_keep`)을 맞춘다 (`V5-11` 중대 A-1).
pub fn prune_backups_excluding_at(
    home: &Path,
    max_keep: usize,
    excluded: &[PathBuf],
) -> io::Result<Vec<PathBuf>> {
    let items = collect_rotating_backups_at(home)?;
    let root = backup_root_at(home);
    if root.is_dir() && !is_link(&root) {
        let _ = restrict_to_owner(&root);
    }
    let mut protected_count = 0usize;
    let mut unprotected = Vec::with_capacity(items.len());
    for item in items {
        if is_protected_backup_entry(&item.path, excluded) {
            protected_count += 1;
        } else {
            unprotected.push(item);
        }
    }
    let keep_unprotected = max_keep.saturating_sub(protected_count);
    if unprotected.len() <= keep_unprotected {
        return Ok(Vec::new());
    }
    let prune_count = unprotected.len() - keep_unprotected;
    let mut removed = Vec::with_capacity(prune_count);
    for old in unprotected.into_iter().take(prune_count) {
        if is_link(&old.path) {
            continue;
        }
        remove_tree(&old.path)?;
        removed.push(old.path);
    }
    Ok(removed)
}

/// `<home>/.clew/backup/` 아래 회전 백업을 최신 `max_keep`개(기본 `MAX_BACKUPS = 10`)만 남기고
/// 오래된 것부터 안전하게 삭제해 삭제된 경로 목록을 돌려준다 (`V5-11`).
pub fn prune_backups_at(home: &Path, max_keep: usize) -> io::Result<Vec<PathBuf>> {
    prune_backups_excluding_at(home, max_keep, &[])
}

/// `<home>/.clew/backup/snapshots/` 아래에 소유자 전용 ACL 스냅샷 백업 파일을 원자적으로 기록하고
/// 활성 실행 배치가 없으면 최근 `MAX_BACKUPS`(10개) 상한을 적용한다 (`V5-11`).
pub fn create_backup_snapshot_at(
    home: &Path,
    label: &str,
    data: &[u8],
    test_now: Option<&str>,
) -> io::Result<PathBuf> {
    let clean_label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let prefix = if clean_label.trim_matches('_').is_empty() {
        "snapshot"
    } else {
        clean_label.trim_matches('_')
    };
    let dir = ensure_backup_dir_at(home, Some("snapshots"))?;
    let stamp = resolve_now_for(home, test_now).format_compact_utc();
    let base = format!("{prefix}-{stamp}");
    let mut dest = dir.join(format!("{base}.bak"));
    let mut seq = 1u64;
    while fs::symlink_metadata(&dest).is_ok() {
        dest = dir.join(format!("{base}-{seq}.bak"));
        seq += 1;
    }
    write_atomic_bytes(&dest, data, false)?;
    restrict_to_owner(&dest)
        .map_err(|e| io::Error::other(format!("백업 파일 ACL 설정 실패: {e}")))?;
    if !note_backup_in_active_run_at(home, &dest) {
        let excluded = [dest.clone()];
        prune_backups_excluding_at(home, MAX_BACKUPS, &excluded)?;
    }
    Ok(dest)
}
