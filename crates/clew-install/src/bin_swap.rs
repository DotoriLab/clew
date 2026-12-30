//! `~/.clew/bin/` 실행 파일 안전 복사 · 원자 교체 · 실행 중 `.old` 퇴거 및 PATH 항목 등록/제거 (V5-05 · V7-02).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::{bin_dir_at, clew_bin_file_at, clew_sh_bin_file_at, exe_name, hook_bin_file_at};
use clew_contracts::{sha256_hex, InstallMode};
use clew_kernel::atomic::is_link;
use clew_kernel::lock::acquire;
use clew_kernel::pack_store::sha256_file;
use clew_kernel::paths::resolve_existing_or_lexical;
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use clew_platform::{real_account_home, replace_file, restrict_to_owner};
use serde_json::Value;

use crate::query::{is_clew_run_py, is_clew_shim, run_file_at, shim_file_at};
use crate::shim_snapshot::save_path_shim_snapshot_at;
use crate::shim_write::restore_shim_files;
use crate::user_path::{path_with, path_without, UserPathBackend};

pub const MANAGED_BIN_STEMS: [&str; 4] = ["clew-hook", "clew-sh", "clew", "clew-ui"];
pub const MCP_PREV_KEY: &str = "mcp_prev_commands";

pub fn bin_dest_at(home: &Path, stem: &str) -> PathBuf {
    match stem {
        "clew-hook" => hook_bin_file_at(home),
        "clew-sh" => clew_sh_bin_file_at(home),
        "clew" => clew_bin_file_at(home),
        other => bin_dir_at(home).join(exe_name(other)),
    }
}

pub fn has_usable_native_bin_at(home: &Path, stem: &str) -> bool {
    let dest = bin_dest_at(home, stem);
    if dest.parent().is_some_and(is_link) || is_link(&dest) || !dest.is_file() {
        return false;
    }
    !(stem == "clew" && is_clew_shim(&dest))
}

pub fn is_recorded_native_bin_at(home: &Path, stem: &str, path: Option<&Path>) -> bool {
    let default_target = bin_dest_at(home, stem);
    let target = path.unwrap_or(&default_target);
    if target.parent().is_some_and(is_link) || is_link(target) || !target.is_file() {
        return false;
    }
    let rt = read_runtime_at(&home.join(".clew").join("runtime.json"));
    let slot_hashes = if rt.install_mode == Some(InstallMode::Slot) {
        crate::slot_doctor::slot_recorded_bin_hashes_at(home)
    } else {
        None
    };
    let Some(expected) = slot_hashes
        .as_ref()
        .and_then(|m| m.get(stem))
        .or_else(|| rt.bin_hashes.as_ref().and_then(|m| m.get(stem)))
    else {
        return false;
    };
    !expected.is_empty() && sha256_file(target).ok().as_ref() == Some(expected)
}

fn is_real_account_home_path(home: &Path) -> bool {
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

/// `~/.clew/bin/`에 복사할 원본 바이너리(`clew-hook`, `clew-sh`, `clew`) 경로를 찾는다 (`install.py:resolve_bin_sources`).
pub fn resolve_bin_sources_at(
    home: &Path,
    explicit_src_dir: Option<&Path>,
    env_bin_src_dir: Option<&str>,
    cargo_target_dir: Option<&Path>,
    repo_root: Option<&Path>,
) -> BTreeMap<String, PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = explicit_src_dir {
        candidates.push(dir.to_path_buf());
    } else if let Some(raw_env) = env_bin_src_dir {
        let trimmed = raw_env.trim();
        if trimmed.is_empty() {
            return BTreeMap::new();
        }
        candidates.push(PathBuf::from(trimmed));
    } else if is_real_account_home_path(home)
        && crate::doctor_runtime::runtime_install_mode_at(home) != Some(InstallMode::Slot)
    {
        if let Some(tdir) = cargo_target_dir {
            candidates.push(tdir.join("release"));
        }
        if let Some(root) = repo_root {
            candidates.push(root.join("target").join("release"));
            candidates.push(
                root.join("tools")
                    .join("clew-sh")
                    .join("target")
                    .join("release"),
            );
        }
    } else {
        return BTreeMap::new();
    }

    let mut found = BTreeMap::new();
    for stem in MANAGED_BIN_STEMS {
        let fname = exe_name(stem);
        for folder in &candidates {
            let src = folder.join(&fname);
            if !is_link(folder) && !is_link(&src) && src.is_file() {
                found.insert(stem.to_string(), src);
                break;
            }
        }
    }
    found
}

pub fn cleanup_stale_swap_files(dest: &Path) {
    let Some(parent) = dest.parent() else {
        return;
    };
    if !parent.is_dir() || is_link(parent) {
        return;
    }
    let prefix = format!(
        "{}.",
        dest.file_name().unwrap_or_default().to_string_lossy()
    );
    let Ok(rd) = fs::read_dir(parent) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name.ends_with(".old") && !is_link(&p) {
            let _ = fs::remove_file(&p);
        }
    }
}

/// 실행 파일을 제거하되, Windows에서 실행 중이라 `PermissionDenied`가 나면 `<name>.<pid>.old`로 퇴거시킨다 (`install.py:_retire_binary`).
pub fn retire_binary(dest: &Path) -> io::Result<Option<PathBuf>> {
    match fs::remove_file(dest) {
        Ok(()) => return Ok(None),
        Err(err) if cfg!(windows) && err.kind() == io::ErrorKind::PermissionDenied => {}
        Err(err) => return Err(err),
    }
    if dest.parent().is_some_and(is_link) || is_link(dest) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("링크 경로는 이름 변경으로 치울 수 없다: {}", dest.display()),
        ));
    }
    let base_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let pid = std::process::id();
    let mut old_path = None;
    for attempt in 0..16u32 {
        let suffix = if attempt == 0 {
            format!("{pid}.old")
        } else {
            format!("{pid}.{attempt}.old")
        };
        let cand = dest.with_file_name(format!("{base_name}.{suffix}"));
        if fs::symlink_metadata(&cand).is_ok()
            && (is_link(&cand) || fs::remove_file(&cand).is_err())
        {
            continue;
        }
        old_path = Some(cand);
        break;
    }
    let Some(chosen) = old_path else {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "실행 중인 파일을 치울 임시 .old 경로를 확보하지 못했다: {}",
                dest.display()
            ),
        ));
    };
    replace_file(dest, &chosen)?;
    if fs::remove_file(&chosen).is_ok() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

pub fn swap_binary(dest: &Path, raw: &[u8]) -> Result<(), String> {
    let parent = dest
        .parent()
        .ok_or_else(|| format!("부모 폴더가 없다: {}", dest.display()))?;
    if is_link(parent) {
        return Err(format!("bin 폴더가 링크 · 정션이다: {}", parent.display()));
    }
    if fs::symlink_metadata(dest).is_ok() && is_link(dest) {
        return Err(format!("실행 파일 경로가 링크다: {}", dest.display()));
    }
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let _ = restrict_to_owner(parent);
    cleanup_stale_swap_files(dest);

    let dname = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let new_path = dest.with_file_name(format!("{dname}.new"));
    if fs::symlink_metadata(&new_path).is_ok() && is_link(&new_path) {
        return Err(format!("임시 실행 파일이 링크다: {}", new_path.display()));
    }
    fs::write(&new_path, raw).map_err(|e| format!("{}: {e}", new_path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&new_path, fs::Permissions::from_mode(0o755));
        return replace_file(&new_path, dest).map_err(|e| format!("{}: {e}", dest.display()));
    }

    #[cfg(not(unix))]
    {
        if !dest.exists() {
            return replace_file(&new_path, dest).map_err(|e| format!("{}: {e}", dest.display()));
        }
        let old_path = dest.with_file_name(format!("{dname}.{}.old", std::process::id()));
        if fs::symlink_metadata(&old_path).is_ok() {
            let _ = fs::remove_file(&old_path);
        }
        replace_file(dest, &old_path).map_err(|e| format!("{}: {e}", dest.display()))?;
        if let Err(err) = replace_file(&new_path, dest) {
            if !dest.exists() && old_path.exists() {
                let _ = replace_file(&old_path, dest);
            }
            return Err(format!("{}: {err}", dest.display()));
        }
        let _ = fs::remove_file(&old_path);
        Ok(())
    }
}

/// `PLAN.md` 4.7 순서(`clew-hook` 우선)대로 `~/.clew/bin/`에 실행 파일을 안전 복사·교체하고 SHA-256 해시를 돌려준다.
pub fn install_binaries_at(
    home: &Path,
    sources: &BTreeMap<String, PathBuf>,
) -> Result<(Vec<PathBuf>, BTreeMap<String, String>), String> {
    let mut written = Vec::new();
    let mut hashes = BTreeMap::new();
    for stem in MANAGED_BIN_STEMS {
        let Some(src) = sources.get(stem) else {
            continue;
        };
        if is_link(src) {
            return Err(format!("원본 실행 파일이 링크다: {}", src.display()));
        }
        let raw = fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
        let digest = sha256_hex(&raw);
        let dest = bin_dest_at(home, stem);
        if fs::symlink_metadata(&dest).is_ok() && is_link(&dest) {
            return Err(format!("설치 대상 실행 파일이 링크다: {}", dest.display()));
        }
        if dest.is_file() && fs::read(&dest).ok().as_deref() == Some(raw.as_slice()) {
            cleanup_stale_swap_files(&dest);
            hashes.insert(stem.to_string(), digest);
            continue;
        }
        swap_binary(&dest, &raw)?;
        written.push(dest);
        hashes.insert(stem.to_string(), digest);
    }
    Ok((written, hashes))
}

pub fn remove_installed_binaries_at(
    home: &Path,
    recorded_hashes: &BTreeMap<String, String>,
    keep_stems: &BTreeSet<String>,
    warnings: &mut Vec<String>,
) -> io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let folder = bin_dir_at(home);
    if is_link(&folder) || !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut removed = Vec::new();
    for stem in MANAGED_BIN_STEMS {
        let dest = bin_dest_at(home, stem);
        cleanup_stale_swap_files(&dest);
        if keep_stems.contains(stem) || fs::symlink_metadata(&dest).is_err() {
            continue;
        }
        let Some(expected) = recorded_hashes.get(stem).filter(|s| !s.is_empty()) else {
            warnings.push(format!(
                "{}: clew 설치 해시 기록이 없거나 링크라 남겼다",
                dest.display()
            ));
            continue;
        };
        if is_link(&dest) {
            warnings.push(format!(
                "{}: clew 설치 해시 기록이 없거나 링크라 남겼다",
                dest.display()
            ));
            continue;
        }
        let actual = match sha256_file(&dest) {
            Ok(h) => h,
            Err(err) => {
                let _ = restore_shim_files(&removed);
                return Err(err);
            }
        };
        if &actual != expected {
            warnings.push(format!("{}: 기록된 해시와 달라 남겼다", dest.display()));
            continue;
        }
        let raw = match fs::read(&dest) {
            Ok(r) => r,
            Err(err) => {
                let _ = restore_shim_files(&removed);
                return Err(err);
            }
        };
        if let Err(err) = retire_binary(&dest) {
            let _ = restore_shim_files(&removed);
            return Err(err);
        }
        removed.push((dest, raw));
    }
    Ok(removed)
}

pub fn write_runtime_install_unlocked_at(
    home: &Path,
    dev_repo_root: Option<&Path>,
    bin_hashes: Option<&BTreeMap<String, String>>,
    mcp_prev_commands: Option<&BTreeMap<String, String>>,
) -> Result<(), String> {
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    rt.extra.remove("python");
    if rt.install_mode == Some(InstallMode::Slot) {
        rt.dev_repo_root = None;
    } else if let Some(repo) = dev_repo_root {
        rt.dev_repo_root = Some(repo.to_string_lossy().into_owned());
    }
    if let Some(new_hashes) = bin_hashes {
        let mut merged = rt.bin_hashes.unwrap_or_default();
        for (k, v) in new_hashes {
            merged.insert(k.clone(), v.clone());
        }
        rt.bin_hashes = (!merged.is_empty()).then_some(merged);
    }
    if let Some(prev) = mcp_prev_commands.filter(|m| !m.is_empty()) {
        let mut obj = rt
            .extra
            .get(MCP_PREV_KEY)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (k, v) in prev {
            obj.insert(k.clone(), Value::String(v.clone()));
        }
        if !obj.is_empty() {
            rt.extra
                .insert(MCP_PREV_KEY.to_string(), Value::Object(obj));
        }
    }
    save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())
}

pub(crate) fn ensure_lock_file_at(home: &Path) -> Result<PathBuf, String> {
    let clew_dir = home.join(".clew");
    if is_link(&clew_dir) {
        return Err(format!(
            "clew 폴더가 링크 · 정션이다: {}\n실제 폴더로 바꾼 뒤 다시 실행한다.",
            clew_dir.display()
        ));
    }
    fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
    Ok(clew_dir.join("clew.lock"))
}

/// 주입된 `UserPathBackend`로 `~/.clew/bin`을 사용자 PATH에 추가하고 첫 기준선 스냅샷을 남긴다 (`install.py:add_to_path`).
pub fn add_to_path_at(home: &Path, backend: &mut dyn UserPathBackend) -> Result<bool, String> {
    if !cfg!(windows) {
        return Ok(false);
    }
    let lpath = ensure_lock_file_at(home)?;
    let _held = acquire(Some(&lpath)).map_err(|e| e.to_string())?;
    let (val, kind) = backend.read_user_path().map_err(|e| e.to_string())?;
    let bin_dir = bin_dir_at(home).to_string_lossy().into_owned();
    let new_val = path_with(&val, &bin_dir);
    if new_val == val {
        return Ok(false);
    }
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    let was_added = rt.path_added.unwrap_or(false);
    save_path_shim_snapshot_at(home, (&val, kind), was_added, false, None)?;
    backend
        .write_user_path(&new_val, kind)
        .map_err(|e| e.to_string())?;
    rt.path_added = Some(true);
    save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn remove_from_path_unlocked_at(
    home: &Path,
    backend: &mut dyn UserPathBackend,
) -> io::Result<bool> {
    if !cfg!(windows) {
        return Ok(false);
    }
    let rt = read_runtime_at(&home.join(".clew").join("runtime.json"));
    if !rt.path_added.unwrap_or(false) {
        return Ok(false);
    }
    let (val, kind) = backend.read_user_path()?;
    let bin_dir = bin_dir_at(home).to_string_lossy().into_owned();
    let next = path_without(&val, &bin_dir);
    if next == val {
        return Ok(false);
    }
    backend.write_user_path(&next, kind)?;
    Ok(true)
}

pub(crate) fn remove_obsolete_python_shim_at(home: &Path) {
    let rfile = run_file_at(home);
    if fs::symlink_metadata(&rfile).is_ok() && is_clew_run_py(&rfile) {
        let _ = fs::remove_file(&rfile);
    }
    let sfile = shim_file_at(home);
    if fs::symlink_metadata(&sfile).is_ok() && is_clew_shim(&sfile) {
        let _ = fs::remove_file(&sfile);
    }
}
