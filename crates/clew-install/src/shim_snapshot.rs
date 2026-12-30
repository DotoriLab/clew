//! PATH · Python shim 스냅샷 저장 · 무결성 검증 · 타 프로그램 보존 부분 병합 복원 및 롤백
//! (`clew/core/shim.py:save_path_shim_snapshot` · `restore_path_shim_snapshot` · `clew/core/install.py:rollback_path_and_shim`, V5-05).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::clew_bin_file_at;
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::lock::acquire;
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use serde_json::{json, Value};

use crate::bin_swap::{
    cleanup_stale_swap_files, ensure_lock_file_at, is_recorded_native_bin_at, retire_binary,
};
use crate::query::{is_clew_run_py, is_clew_shim, run_file_at, shim_file_at};
use crate::shim_write::{is_clew_run_py_text, is_clew_shim_bytes};
use crate::user_path::{path_sep, UserPathBackend};

const SNAPSHOT_MAX_BYTES: usize = 262_144;
const SNAPSHOT_FILENAME: &str = "path_shim_snapshot.json";
const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(B64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if c.len() > 1 {
            B64_TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            B64_TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_val(b: u8) -> Option<u32> {
    B64_TABLE.iter().position(|&x| x == b).map(|i| i as u32)
}

fn base64_decode_strict(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let chunks = bytes.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(chunks.len() * 3);
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        let (v0, v1) = (b64_val(chunk[0])?, b64_val(chunk[1])?);
        match (chunk[2], chunk[3]) {
            (b'=', b'=') if is_last => out.push((((v0 << 18) | (v1 << 12)) >> 16) as u8),
            (_, b'=') if is_last && chunk[2] != b'=' => {
                let n = (v0 << 18) | (v1 << 12) | (b64_val(chunk[2])? << 6);
                out.extend_from_slice(&[((n >> 16) & 0xff) as u8, ((n >> 8) & 0xff) as u8]);
            }
            (c2, c3) if c2 != b'=' && c3 != b'=' => {
                let n = (v0 << 18) | (v1 << 12) | (b64_val(c2)? << 6) | b64_val(c3)?;
                out.extend_from_slice(&[
                    ((n >> 16) & 0xff) as u8,
                    ((n >> 8) & 0xff) as u8,
                    (n & 0xff) as u8,
                ]);
            }
            _ => return None,
        }
    }
    Some(out)
}

pub fn shim_snapshot_file_at(home: &Path) -> PathBuf {
    home.join(".clew")
        .join("backup")
        .join("shim")
        .join(SNAPSHOT_FILENAME)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedShimSnapshot {
    pub user_path: String,
    pub user_path_kind: u32,
    pub path_added: bool,
    pub shim_bytes: Option<Vec<u8>>,
    pub run_py_bytes: Option<Vec<u8>>,
}

fn check_snapshot_links(home: &Path, dest: &Path) -> Result<(), String> {
    let clew_dir = home.join(".clew");
    let backup_dir = clew_dir.join("backup");
    for cand in [
        Some(clew_dir.as_path()),
        Some(backup_dir.as_path()),
        dest.parent(),
        Some(dest),
    ]
    .into_iter()
    .flatten()
    {
        if fs::symlink_metadata(cand).is_ok() && is_link(cand) {
            return Err(format!("스냅샷 경로가 링크 · 정션이다: {}", cand.display()));
        }
    }
    Ok(())
}

fn decode_entry_bytes(entry: &Value, is_shim_entry: bool) -> Option<Option<Vec<u8>>> {
    let obj = entry.as_object()?;
    let exists = obj.get("exists")?.as_bool()?;
    let content = obj.get("content_b64")?;
    if !exists {
        return content.is_null().then_some(None);
    }
    let b64 = content.as_str().filter(|s| !s.is_empty())?;
    let raw = base64_decode_strict(b64)?;
    let ok = if is_shim_entry {
        is_clew_shim_bytes(&raw)
    } else {
        std::str::from_utf8(&raw).is_ok_and(is_clew_run_py_text)
    };
    ok.then_some(Some(raw))
}

pub fn read_path_shim_snapshot_at(
    home: &Path,
    snapshot_path: Option<&Path>,
) -> Option<LoadedShimSnapshot> {
    let default_target = shim_snapshot_file_at(home);
    let target = snapshot_path.unwrap_or(&default_target);
    check_snapshot_links(home, target).ok()?;
    let raw = fs::read(target).ok()?;
    if raw.len() > SNAPSHOT_MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&raw).ok()?;
    let data: Value = serde_json::from_str(text).ok()?;
    let obj = data.as_object()?;
    if obj.get("v")?.as_u64()? != 1 {
        return None;
    }
    let _ = obj.get("os_name")?.as_str()?;
    let user_path = obj.get("user_path")?.as_str()?.to_string();
    let user_path_kind = obj.get("user_path_kind")?.as_u64()? as u32;
    let path_added = obj.get("path_added")?.as_bool()?;
    let shim_bytes = decode_entry_bytes(obj.get("shim")?, true)?;
    let run_py_bytes = decode_entry_bytes(obj.get("run_py")?, false)?;
    Some(LoadedShimSnapshot {
        user_path,
        user_path_kind,
        path_added,
        shim_bytes,
        run_py_bytes,
    })
}

pub fn save_path_shim_snapshot_at(
    home: &Path,
    user_path: (&str, u32),
    path_added: bool,
    overwrite: bool,
    snapshot_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let dest = snapshot_path.map_or_else(|| shim_snapshot_file_at(home), Path::to_path_buf);
    check_snapshot_links(home, &dest)?;
    if !overwrite && dest.is_file() && read_path_shim_snapshot_at(home, Some(&dest)).is_some() {
        return Ok(dest);
    }
    let sfile = shim_file_at(home);
    let rfile = run_file_at(home);
    let bin_folder = sfile.parent().unwrap();
    if fs::symlink_metadata(bin_folder).is_ok() && is_link(bin_folder) {
        return Err(format!(
            "shim 폴더가 링크 · 정션이다: {}",
            bin_folder.display()
        ));
    }
    if fs::symlink_metadata(&sfile).is_ok() && is_link(&sfile) {
        return Err(format!("shim 파일이 링크다: {}", sfile.display()));
    }
    if fs::symlink_metadata(&rfile).is_ok() && is_link(&rfile) {
        return Err(format!("run.py 파일이 링크다: {}", rfile.display()));
    }
    let shim_raw = is_clew_shim(&sfile)
        .then(|| fs::read(&sfile).ok())
        .flatten();
    let run_raw = is_clew_run_py(&rfile)
        .then(|| fs::read(&rfile).ok())
        .flatten();

    let snap = json!({
        "v": 1,
        "os_name": if cfg!(windows) { "nt" } else { "posix" },
        "user_path": user_path.0,
        "user_path_kind": user_path.1,
        "path_added": path_added,
        "shim": {
            "name": sfile.file_name().unwrap().to_string_lossy(),
            "exists": shim_raw.is_some(),
            "content_b64": shim_raw.as_deref().map(base64_encode),
        },
        "run_py": {
            "name": "run.py",
            "exists": run_raw.is_some(),
            "content_b64": run_raw.as_deref().map(base64_encode),
        },
    });
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut payload = serde_json::to_vec_pretty(&snap).map_err(|e| e.to_string())?;
    payload.push(b'\n');
    write_atomic_bytes(&dest, &payload, false).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn check_restore_shim_targets_at(home: &Path, allow_replace_shim: bool) -> Result<(), String> {
    let sfile = shim_file_at(home);
    let rfile = run_file_at(home);
    let bin_folder = sfile.parent().unwrap();
    if fs::symlink_metadata(bin_folder).is_ok() && is_link(bin_folder) {
        return Err(format!(
            "shim 폴더가 링크 · 정션이다: {}",
            bin_folder.display()
        ));
    }
    if fs::symlink_metadata(&sfile).is_ok()
        && (is_link(&sfile) || (!is_clew_shim(&sfile) && !allow_replace_shim))
    {
        return Err(format!(
            "복원 대상 shim 경로에 clew 것이 아닌 파일이나 링크가 있다: {}",
            sfile.display()
        ));
    }
    if fs::symlink_metadata(&rfile).is_ok() && (is_link(&rfile) || !is_clew_run_py(&rfile)) {
        return Err(format!(
            "복원 대상 run.py 경로에 clew 것이 아닌 파일이나 링크가 있다: {}",
            rfile.display()
        ));
    }
    Ok(())
}

fn norm_path_dir(entry: &str) -> String {
    let trimmed = entry.trim().trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        trimmed.replace('/', "\\").to_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn is_clew_bin_entry(entry: &str, bin_folder: &Path) -> bool {
    let stripped = entry.trim();
    !stripped.is_empty() && norm_path_dir(stripped) == norm_path_dir(&bin_folder.to_string_lossy())
}

pub fn merge_restored_user_path(
    current: (&str, u32),
    snap: (&str, u32),
    bin_folder: &Path,
) -> (String, u32) {
    let sep = path_sep();
    let sep_str = if cfg!(windows) { ";" } else { ":" };
    let snap_parts: Vec<&str> = if snap.0.is_empty() {
        Vec::new()
    } else {
        snap.0.split(sep).collect()
    };
    let snap_clew: Vec<&str> = snap_parts
        .iter()
        .copied()
        .filter(|p| is_clew_bin_entry(p, bin_folder))
        .collect();
    let cur_parts: Vec<&str> = if current.0.is_empty() {
        Vec::new()
    } else {
        current.0.split(sep).collect()
    };

    let merged = if snap_clew.is_empty() {
        cur_parts
            .into_iter()
            .filter(|p| !is_clew_bin_entry(p, bin_folder))
            .collect::<Vec<_>>()
            .join(sep_str)
    } else if cur_parts.iter().any(|p| is_clew_bin_entry(p, bin_folder)) {
        let mut out = Vec::new();
        let mut placed = false;
        for part in cur_parts {
            if is_clew_bin_entry(part, bin_folder) {
                if !placed {
                    out.extend_from_slice(&snap_clew);
                    placed = true;
                }
            } else {
                out.push(part);
            }
        }
        out.join(sep_str)
    } else {
        let first_idx = snap_parts
            .iter()
            .position(|p| is_clew_bin_entry(p, bin_folder))
            .unwrap_or(0);
        let prev_neighbors: Vec<String> = snap_parts[..first_idx]
            .iter()
            .filter(|p| !p.trim().is_empty() && !is_clew_bin_entry(p, bin_folder))
            .map(|p| norm_path_dir(p))
            .collect();
        let mut insert_at = prev_neighbors.is_empty().then_some(0usize);
        for prev_norm in prev_neighbors.iter().rev() {
            if let Some(pos) = cur_parts
                .iter()
                .position(|cp| !cp.trim().is_empty() && &norm_path_dir(cp) == prev_norm)
            {
                insert_at = Some(pos + 1);
                break;
            }
        }
        let mut out = Vec::new();
        match insert_at {
            Some(idx) => {
                out.extend_from_slice(&cur_parts[..idx]);
                out.extend_from_slice(&snap_clew);
                out.extend_from_slice(&cur_parts[idx..]);
            }
            None if cur_parts.last() == Some(&"") => {
                out.extend_from_slice(&cur_parts[..cur_parts.len() - 1]);
                out.extend_from_slice(&snap_clew);
                out.push("");
            }
            None => {
                out.extend_from_slice(&cur_parts);
                out.extend_from_slice(&snap_clew);
            }
        }
        out.join(sep_str)
    };

    let restored_kind = if merged == snap.0 {
        snap.1
    } else if current.1 == 2 || (cfg!(windows) && merged.contains('%') && snap.1 != 2) {
        2
    } else if current.1 != 0 {
        current.1
    } else {
        snap.1
    };
    (merged, restored_kind)
}

pub fn restore_path_shim_snapshot_at(
    home: &Path,
    snapshot_path: Option<&Path>,
    backend: &mut dyn UserPathBackend,
    allow_replace_shim: bool,
) -> Result<(String, u32), String> {
    let default_target = shim_snapshot_file_at(home);
    let target = snapshot_path.unwrap_or(&default_target);
    check_snapshot_links(home, target)?;
    let snap = read_path_shim_snapshot_at(home, Some(target))
        .ok_or_else(|| format!("유효한 PATH · shim 스냅샷이 없다: {}", target.display()))?;
    check_restore_shim_targets_at(home, allow_replace_shim)?;
    let cur = backend.read_user_path().map_err(|e| e.to_string())?;

    let sfile = shim_file_at(home);
    let rfile = run_file_at(home);
    let bin_folder = sfile.parent().unwrap();

    if let Some(run_bytes) = &snap.run_py_bytes {
        write_atomic_bytes(&rfile, run_bytes, false).map_err(|e| e.to_string())?;
    } else if fs::symlink_metadata(&rfile).is_ok() && is_clew_run_py(&rfile) {
        fs::remove_file(&rfile).map_err(|e| e.to_string())?;
    }

    if let Some(shim_bytes) = &snap.shim_bytes {
        write_atomic_bytes(&sfile, shim_bytes, false).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&sfile, fs::Permissions::from_mode(0o755));
        }
    } else if fs::symlink_metadata(&sfile).is_ok() && (is_clew_shim(&sfile) || allow_replace_shim) {
        fs::remove_file(&sfile).map_err(|e| e.to_string())?;
    }

    if bin_folder.is_dir()
        && !is_link(bin_folder)
        && fs::read_dir(bin_folder).is_ok_and(|mut it| it.next().is_none())
    {
        let _ = fs::remove_dir(bin_folder);
    }

    let (merged_val, merged_kind) = merge_restored_user_path(
        (&cur.0, cur.1),
        (&snap.user_path, snap.user_path_kind),
        bin_folder,
    );
    backend
        .write_user_path(&merged_val, merged_kind)
        .map_err(|e| e.to_string())?;
    Ok((merged_val, merged_kind))
}

/// 스냅샷으로 사용자 PATH와 Python shim을 되돌리고 설치된 `clew(.exe)`를 정리한다 (`install.py:rollback_path_and_shim`).
pub fn rollback_path_and_shim_at(
    home: &Path,
    snapshot_path: Option<&Path>,
    backend: &mut dyn UserPathBackend,
) -> Result<(String, u32), String> {
    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;
    let default_snap = shim_snapshot_file_at(home);
    let target = snapshot_path.unwrap_or(&default_snap);
    let snap = read_path_shim_snapshot_at(home, Some(target))
        .ok_or_else(|| format!("유효한 PATH · shim 스냅샷이 없다: {}", target.display()))?;

    let clew_dest = clew_bin_file_at(home);
    let sfile = shim_file_at(home);
    let mut allow_replace = false;
    let mut retire_separate_clew = false;
    if fs::symlink_metadata(&clew_dest).is_ok() {
        if is_recorded_native_bin_at(home, "clew", Some(&clew_dest)) {
            if clew_dest == sfile {
                allow_replace = true;
            } else {
                retire_separate_clew = true;
            }
        } else if clew_dest != sfile || !is_clew_shim(&clew_dest) {
            return Err(format!(
                "설치 해시와 일치하지 않는 clew 실행 파일이 있어 되돌리기를 거부한다: {}",
                clew_dest.display()
            ));
        }
    }

    check_restore_shim_targets_at(home, allow_replace)?;
    let _ = backend.read_user_path().map_err(|e| e.to_string())?;

    let mut clew_backup_raw = None;
    if retire_separate_clew {
        clew_backup_raw = Some(fs::read(&clew_dest).map_err(|e| e.to_string())?);
        cleanup_stale_swap_files(&clew_dest);
        retire_binary(&clew_dest).map_err(|e| e.to_string())?;
    }

    let restored = match restore_path_shim_snapshot_at(home, Some(target), backend, allow_replace) {
        Ok(r) => r,
        Err(err) => {
            if let Some(raw) = clew_backup_raw {
                if fs::symlink_metadata(&clew_dest).is_err() {
                    let _ = write_atomic_bytes(&clew_dest, &raw, false);
                }
            }
            return Err(err);
        }
    };

    let rt_path = home.join(".clew").join("runtime.json");
    if rt_path.exists() {
        let mut rt = read_runtime_at(&rt_path);
        rt.path_added = snap.path_added.then_some(true);
        if let Some(mut hashes) = rt.bin_hashes {
            hashes.remove("clew");
            rt.bin_hashes = (!hashes.is_empty()).then_some(hashes);
        }
        save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;
    }
    Ok(restored)
}
