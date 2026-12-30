//! 스킬 팩 로컬 저장소 쓰기: 폴더 원자 교체, 순정 삭제(`.clew-pack.json` 최후 삭제), 수정본 통째 백업
//! (`clew/core/pack_store.py` 쓰기 대응, ADR-31 · V5-04 · V5-05).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use clew_contracts::serde_json::{self, Map, Value};

use crate::atomic::is_link;
use crate::clock::resolve_now_for;
use crate::pack_store::{is_pack, is_pristine, sha256_file, MARK, MAX_BYTES, MAX_FILES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackWriteMeta {
    pub name: String,
    pub source: String,
    pub commit: Option<String>,
    pub license: String,
    pub path: Option<String>,
    pub bundle: Option<String>,
    pub bundle_path: Option<String>,
}

fn clear_readonly_if_needed(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

pub fn unlink_writable(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(_) => {
            clear_readonly_if_needed(path);
            fs::remove_file(path)
        }
    }
}

/// 읽기 전용 파일이 섞여 있어도 재귀적으로 폴더를 지운다 (`pack_store.py:remove_tree`).
pub fn remove_tree(folder: &Path) -> io::Result<()> {
    if is_link(folder) {
        #[cfg(windows)]
        {
            if fs::remove_dir(folder).is_ok() {
                return Ok(());
            }
        }
        return unlink_writable(folder);
    }
    let meta = match fs::symlink_metadata(folder) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !meta.is_dir() {
        return unlink_writable(folder);
    }
    for entry_res in fs::read_dir(folder)? {
        let entry = entry_res?;
        let path = entry.path();
        if is_link(&path) || entry.file_type()?.is_dir() {
            remove_tree(&path)?;
        } else {
            unlink_writable(&path)?;
        }
    }
    clear_readonly_if_needed(folder);
    fs::remove_dir(folder)
}

/// 표식(`.clew-pack.json`)을 맨 마지막에 지워 중단 시 재실행이 잔여 폴더를 찾게 한다 (`pack_store.py:remove_pristine_tree`).
pub fn remove_pristine_tree(folder: &Path) -> io::Result<()> {
    let mark = folder.join(MARK);
    let mut entries: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry == mark {
            continue;
        }
        remove_tree(&entry)?;
    }
    if fs::symlink_metadata(&mark).is_ok() {
        unlink_writable(&mark)?;
    }
    clear_readonly_if_needed(folder);
    fs::remove_dir(folder)
}

/// Windows에서 방금 만든 폴더를 즉시 `rename`할 때 생기는 일시적 `PermissionDenied`를 짧게 재시도한다 (`pack_store.py:rename_retry`).
pub fn rename_retry(src: &Path, dst: &Path) -> io::Result<()> {
    for attempt in 0..6u64 {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(err)
                if cfg!(windows)
                    && err.kind() == io::ErrorKind::PermissionDenied
                    && attempt < 5 =>
            {
                thread::sleep(Duration::from_millis(30 * (attempt + 1)));
            }
            Err(err) => return Err(err),
        }
    }
    unreachable!()
}

/// 폴더를 `root` 아래 겹치지 않는 시각 스탬프 이름으로 `rename`한다 (`pack_store.py:rename_into`).
pub fn rename_into_at(
    home: &Path,
    folder: &Path,
    root: &Path,
    label: &str,
    test_now: Option<&str>,
) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let stamp = resolve_now_for(home, test_now).format_compact_utc();
    let base = format!("{label}-{stamp}");
    let mut dest = root.join(&base);
    let mut seq = 1usize;
    while fs::symlink_metadata(&dest).is_ok() {
        dest = root.join(format!("{base}-{seq}"));
        seq += 1;
    }
    rename_retry(folder, &dest)?;
    Ok(dest)
}

/// 폴더를 통째 `~/.clew/backup/packs/`(다른 드라이브면 인접 `clew-pack-backup`)로 이동한다 (`pack_store.py:backup_folder`, `V5-11`).
/// 방금 이동한 백업이 같은 실행 안에서 정리되거나 교체 완료 전에 삭제되지 않도록 이곳에서는 `prune`을 호출하지 않는다.
pub fn backup_folder_at(
    home: &Path,
    folder: &Path,
    label: &str,
    test_now: Option<&str>,
) -> io::Result<PathBuf> {
    let primary_root = crate::backup::ensure_backup_dir_at(home, Some("packs"))?;
    match rename_into_at(home, folder, &primary_root, label, test_now) {
        Ok(dest) => {
            let _ = crate::backup::note_backup_in_active_run_at(home, &dest);
            Ok(dest)
        }
        Err(err) => {
            let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            if let Some(alt_base) = real.parent().and_then(Path::parent) {
                let alt_root = alt_base.join("clew-pack-backup");
                if let Ok(dest) = rename_into_at(home, folder, &alt_root, label, test_now) {
                    return Ok(dest);
                }
            }
            Err(err)
        }
    }
}

/// 설치한 그대로(`is_pristine`)이면 삭제하고, 사용자 수정이 있으면 백업 폴더로 옮기고 경고를 남긴다 (`pack_store.py:dispose_pack_folder`).
pub fn dispose_pack_folder_at(
    home: &Path,
    folder: &Path,
    label: &str,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> io::Result<()> {
    if is_pristine(folder) {
        let parent = folder
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "부모 폴더 없음"))?;
        let fname = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| label.to_string());
        let staging = rename_into_at(home, folder, parent, &format!(".{fname}.clew-rm"), test_now)?;
        return remove_pristine_tree(&staging);
    }
    let dest = backup_folder_at(home, folder, label, test_now)?;
    crate::backup::finish_backup_after_replace_at(home, &dest);
    warnings.push(format!(
        "{}: 사용자가 추가 · 수정했거나 판정할 수 없는 파일이 있어 백업으로 옮겼다: {}",
        folder.display(),
        dest.display()
    ));
    Ok(())
}

/// 중단된 교체 잔여 폴더(`.clew-old`, `.clew-new`)를 복구·정리한다 (`pack_store.py:recover_interrupted`).
pub fn recover_interrupted_at(
    home: &Path,
    target: &Path,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<(), String> {
    let tname = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let old = target.with_file_name(format!("{tname}.clew-old"));
    let new = target.with_file_name(format!("{tname}.clew-new"));

    if fs::symlink_metadata(&old).is_ok() {
        if is_link(&old) {
            return Err(format!("링크인 잔여 폴더가 있다: {}", old.display()));
        }
        if fs::symlink_metadata(target).is_err() {
            rename_retry(&old, target).map_err(|e| format!("{}: {e}", old.display()))?;
        } else {
            dispose_pack_folder_at(home, &old, &format!("{tname}-old"), warnings, test_now)
                .map_err(|e| format!("{}: {e}", old.display()))?;
        }
    }
    if fs::symlink_metadata(&new).is_ok() {
        if is_link(&new) {
            return Err(format!("링크인 잔여 폴더가 있다: {}", new.display()));
        }
        dispose_pack_folder_at(home, &new, &format!("{tname}-new"), warnings, test_now)
            .map_err(|e| format!("{}: {e}", new.display()))?;
    }
    Ok(())
}

fn collect_skill_rel_files(
    root: &Path,
    cur: &Path,
    files: &mut Vec<PathBuf>,
    total_bytes: &mut usize,
) -> Result<(), String> {
    let rd = fs::read_dir(cur).map_err(|e| format!("{}: {e}", cur.display()))?;
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if is_link(&path) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case(".git") || name == "__pycache__" || name == MARK {
            continue;
        }
        if path.is_dir() {
            collect_skill_rel_files(root, &path, files, total_bytes)?;
        } else if path.is_file() {
            let len = fs::metadata(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .len() as usize;
            *total_bytes += len;
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_path_buf();
            files.push(rel);
            if files.len() > MAX_FILES || *total_bytes > MAX_BYTES {
                return Err(format!("팩이 너무 크다 (파일 {MAX_FILES}개 · 5MB까지)"));
            }
        }
    }
    Ok(())
}

fn rel_posix_key(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// 스킬 트리를 스테이징 폴더 경유로 `dst`에 복사하고 `.clew-pack.json` 표식을 기록한다 (`modes.py:_copy_skill_tree` · `pack_store.py:replace_folder`).
pub fn copy_skill_tree_with_mark(
    home: &Path,
    src: &Path,
    dst: &Path,
    base_mark: &Map<String, Value>,
    allow_backup_modified: bool,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<(), String> {
    let mut rel_files = Vec::new();
    let mut total_bytes = 0usize;
    collect_skill_rel_files(src, src, &mut rel_files, &mut total_bytes)?;

    let mut hashes = BTreeMap::new();
    for rel in &rel_files {
        let h = sha256_file(&src.join(rel)).map_err(|e| e.to_string())?;
        hashes.insert(rel_posix_key(rel), Value::String(h));
    }
    let mut new_mark = base_mark.clone();
    new_mark.insert("v".to_string(), Value::from(1));
    new_mark.insert(
        "files".to_string(),
        Value::Object(hashes.into_iter().collect()),
    );

    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let dname = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "skill".to_string());
    let staging = dst.with_file_name(format!(".{dname}.clew-mode-new"));
    if fs::symlink_metadata(&staging).is_ok() {
        let _ = remove_tree(&staging);
    }

    let result = (|| -> Result<(), String> {
        fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
        let mut mark_bytes =
            serde_json::to_vec(&Value::Object(new_mark)).map_err(|e| e.to_string())?;
        mark_bytes.push(b'\n');
        fs::write(staging.join(MARK), &mark_bytes)
            .map_err(|e| format!("{}: {e}", staging.join(MARK).display()))?;

        for rel in &rel_files {
            let dst_file = staging.join(rel);
            if let Some(p) = dst_file.parent() {
                fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            fs::copy(src.join(rel), &dst_file)
                .map_err(|e| format!("{}: {e}", dst_file.display()))?;
        }

        if fs::symlink_metadata(dst).is_err() {
            return rename_retry(&staging, dst).map_err(|e| format!("{}: {e}", dst.display()));
        }

        if !allow_backup_modified {
            if !is_pack(dst) {
                return Err(format!(
                    "{}: clew 것이 아닌 폴더가 있어 덮어쓰지 않았다",
                    dst.display()
                ));
            }
            let old = dst.with_file_name(format!(".{dname}.clew-mode-old"));
            if fs::symlink_metadata(&old).is_ok() {
                let _ = remove_tree(&old);
            }
            rename_retry(dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            if let Err(err) = rename_retry(&staging, dst) {
                let _ = rename_retry(&old, dst);
                return Err(format!("{}: {err}", dst.display()));
            }
            let _ = remove_tree(&old);
            return Ok(());
        }

        if is_pristine(dst) {
            let old = dst.with_file_name(format!("{dname}.clew-old"));
            if fs::symlink_metadata(&old).is_ok() {
                let _ = remove_tree(&old);
            }
            rename_retry(dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            if let Err(err) = rename_retry(&staging, dst) {
                let _ = rename_retry(&old, dst);
                return Err(format!("{}: {err}", dst.display()));
            }
            if let Err(err) = remove_tree(&old) {
                warnings.push(format!("{}: 옛 폴더를 지우지 못했다: {err}", old.display()));
            }
            return Ok(());
        }

        let dest = backup_folder_at(home, dst, &dname, test_now)
            .map_err(|e| format!("{}: {e}", dst.display()))?;
        if let Err(err) = rename_retry(&staging, dst) {
            crate::backup::unnote_backup_in_active_run_at(home, &dest);
            let _ = rename_retry(&dest, dst);
            return Err(format!("{}: {err}", dst.display()));
        }
        crate::backup::finish_backup_after_replace_at(home, &dest);
        warnings.push(format!(
            "{}: 사용자가 추가 · 수정했거나 판정할 수 없는 파일이 있어 백업으로 옮겼다: {}",
            dst.display(),
            dest.display()
        ));
        Ok(())
    })();

    if fs::symlink_metadata(&staging).is_ok() {
        let _ = remove_tree(&staging);
    }
    result
}
