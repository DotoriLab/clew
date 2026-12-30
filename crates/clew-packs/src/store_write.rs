//! 스킬 팩 저장소 쓰기 · 제거 (`clew/core/packs.py:install` · `remove` · `remove_all`, V5-05).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::dedupe_paths;
use clew_kernel::atomic::is_link;
use clew_kernel::backup::with_backup_run_at;
use clew_kernel::lock::acquire;
use clew_kernel::pack_store::{
    copy_skill_tree_with_mark, dispose_pack_folder_at, is_pack, is_pristine, read_mark,
    recover_interrupted_at, sha256_file, MARK,
};
use clew_rules::is_skill_active_in_modes_at;
use serde_json::{Map, Value};

use crate::manifest::PackManifestItem;
use crate::store_read::{
    all_installed_folders_at, installed_folders_at, pack_state_at, pool_folders_for_at,
    targets_for_pack_at, PackInstallState,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInstallResult {
    pub installed: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub up_to_date: Vec<PathBuf>,
}

fn collect_staged_hashes(
    root: &Path,
    cur: &Path,
    out: &mut Map<String, Value>,
) -> Result<(), String> {
    let rd = fs::read_dir(cur).map_err(|e| format!("{}: {e}", cur.display()))?;
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if is_link(&path) {
            return Err(format!(
                "심볼릭 링크 · 정션이 포함된 팩은 설치할 수 없다: {}",
                path.display()
            ));
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == "__pycache__" || name.eq_ignore_ascii_case(".git") || name == MARK {
            continue;
        }
        if path.is_dir() {
            collect_staged_hashes(root, &path, out)?;
        } else if path.is_file() {
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?;
            let posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let digest = sha256_file(&path).map_err(|e| e.to_string())?;
            out.insert(posix, Value::String(digest));
        }
    }
    Ok(())
}

fn build_pack_base_mark(pack: &PackManifestItem) -> Map<String, Value> {
    let mut mark = Map::new();
    mark.insert("v".to_string(), Value::from(1));
    mark.insert("name".to_string(), Value::String(pack.name.clone()));
    mark.insert("source".to_string(), Value::String(pack.source.clone()));
    mark.insert(
        "commit".to_string(),
        pack.commit
            .as_ref()
            .map_or(Value::Null, |c| Value::String(c.clone())),
    );
    mark.insert("license".to_string(), Value::String(pack.license.clone()));
    if let Some(bundle) = &pack.bundle {
        mark.insert("bundle".to_string(), Value::String(bundle.clone()));
        if let Some(bp) = &pack.bundle_path {
            mark.insert("bundle_path".to_string(), Value::String(bp.clone()));
        }
    } else if let Some(sub) = &pack.path {
        mark.insert("path".to_string(), Value::String(sub.clone()));
    }
    mark
}

fn sync_pool_copy_unlocked(
    home: &Path,
    pack: &PackManifestItem,
    staged_dir: &Path,
    new_hashes: &Map<String, Value>,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<(), String> {
    let pool_root = home.join(".clew").join("skills");
    if is_link(&pool_root) {
        return Ok(());
    }
    let pool_target = pool_root.join(&pack.name);
    if fs::symlink_metadata(&pool_target).is_ok() {
        if !is_pack(&pool_target) {
            return Ok(());
        }
        let mark = read_mark(&pool_target);
        let same_name = mark.get("name").and_then(Value::as_str) == Some(pack.name.as_str());
        let same_commit = mark.get("commit").and_then(Value::as_str) == pack.commit.as_deref();
        let same_files = mark.get("files").and_then(Value::as_object) == Some(new_hashes);
        if is_pristine(&pool_target) && same_name && same_commit && same_files {
            return Ok(());
        }
    }
    let base_mark = build_pack_base_mark(pack);
    copy_skill_tree_with_mark(
        home,
        staged_dir,
        &pool_target,
        &base_mark,
        true,
        warnings,
        test_now,
    )
}

/// 다운로드 전에 대상 폴더의 중단 잔여물(`.clew-old`, `.clew-new`)을 잠금 아래에서 먼저 복구·정리한다.
pub fn recover_pack_targets_at(
    home: &Path,
    pack: &PackManifestItem,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<(), String> {
    with_backup_run_at(home, || {
        let clew_dir = home.join(".clew");
        fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
        let lock_path = clew_dir.join("clew.lock");
        let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;
        for target in targets_for_pack_at(home, pack) {
            recover_interrupted_at(home, &target, warnings, test_now)?;
        }
        Ok(())
    })
}

/// 스테이징된 스킬 폴더(`staged_dir`)를 검증된 `pack` 메타데이터로 에이전트 스킬 폴더와 공용 풀에 설치한다 (`packs.py:install`).
pub fn install_staged_pack_at(
    home: &Path,
    pack: &PackManifestItem,
    staged_dir: &Path,
    test_now: Option<&str>,
) -> Result<PackInstallResult, String> {
    let mut warnings = Vec::new();
    let mut res = install_staged_pack_with_warnings_at(
        home,
        pack,
        staged_dir,
        None,
        &mut warnings,
        test_now,
    )?;
    res.warnings = warnings;
    Ok(res)
}

/// 미리보기 시점 해시(`expected_hashes`) 대조 및 호출자 `warnings` 보존을 지원하는 스테이징 설치 진입점.
pub fn install_staged_pack_with_warnings_at(
    home: &Path,
    pack: &PackManifestItem,
    staged_dir: &Path,
    expected_hashes: Option<&Map<String, Value>>,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<PackInstallResult, String> {
    with_backup_run_at(home, || {
        install_staged_pack_inner_at(home, pack, staged_dir, expected_hashes, warnings, test_now)
    })
}

fn install_staged_pack_inner_at(
    home: &Path,
    pack: &PackManifestItem,
    staged_dir: &Path,
    expected_hashes: Option<&Map<String, Value>>,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<PackInstallResult, String> {
    if is_link(staged_dir) {
        return Err(format!(
            "스테이징 폴더가 심볼릭 링크 · 정션이다: {}",
            staged_dir.display()
        ));
    }
    let skill_md = staged_dir.join("SKILL.md");
    if !skill_md.is_file() || is_link(&skill_md) {
        return Err("원본 폴더에 SKILL.md가 없다".to_string());
    }
    let mut new_hashes = Map::new();
    collect_staged_hashes(staged_dir, staged_dir, &mut new_hashes)?;
    if let Some(expected) = expected_hashes {
        if &new_hashes != expected {
            return Err("스테이징 파일의 SHA-256 해시가 검증 시점과 다르다".to_string());
        }
    }

    let clew_dir = home.join(".clew");
    fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
    let lock_path = clew_dir.join("clew.lock");
    let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;

    let mut installed = Vec::new();
    let mut up_to_date = Vec::new();
    let mut usable = Vec::new();

    for target in targets_for_pack_at(home, pack) {
        recover_interrupted_at(home, &target, warnings, test_now)?;
        if pack_state_at(pack, &target) == PackInstallState::NonClewFolder {
            warnings.push(format!(
                "{}: clew 것이 아닌 같은 이름의 폴더가 있어 건너뛰었다",
                target.display()
            ));
        } else {
            usable.push(target);
        }
    }

    if usable.is_empty() {
        if warnings.is_empty() {
            warnings.push(format!("{}: 설치할 에이전트가 profile에 없다", pack.name));
        }
        return Ok(PackInstallResult {
            installed,
            warnings: warnings.clone(),
            up_to_date,
        });
    }

    let base_mark = build_pack_base_mark(pack);
    if is_skill_active_in_modes_at(home, &pack.name) {
        for target in &usable {
            if is_pack(target) && is_pristine(target) {
                let mark = read_mark(target);
                let same_name =
                    mark.get("name").and_then(Value::as_str) == Some(pack.name.as_str());
                let same_commit =
                    mark.get("commit").and_then(Value::as_str) == pack.commit.as_deref();
                let same_files = mark.get("files").and_then(Value::as_object) == Some(&new_hashes);
                if same_name && same_commit && same_files {
                    warnings.push(format!("{}: 이미 최신이라 건너뛰었다", target.display()));
                    up_to_date.push(target.clone());
                    continue;
                }
            }
            copy_skill_tree_with_mark(
                home, staged_dir, target, &base_mark, true, warnings, test_now,
            )?;
            installed.push(target.clone());
        }
        if !installed.is_empty() || !up_to_date.is_empty() {
            sync_pool_copy_unlocked(home, pack, staged_dir, &new_hashes, warnings, test_now)?;
        }
    } else {
        let pool_target = clew_dir.join("skills").join(&pack.name);
        sync_pool_copy_unlocked(home, pack, staged_dir, &new_hashes, warnings, test_now)?;
        installed.push(pool_target);
        warnings.push(format!(
            "{}: 현재 경량 모드 비활성 대상이라 공용 풀에만 반영했다",
            pack.name
        ));
    }

    Ok(PackInstallResult {
        installed,
        warnings: warnings.clone(),
        up_to_date,
    })
}

pub fn removable_folders_at(home: &Path, name: &str) -> Vec<PathBuf> {
    let mut all = installed_folders_at(home, name);
    all.extend(pool_folders_for_at(
        &home.join(".clew").join("skills"),
        name,
    ));
    dedupe_paths(all)
}

/// 단일 팩을 에이전트 스킬 폴더와 공용 풀에서 제거한다 (`packs.py:remove`).
pub fn remove_pack_at(
    home: &Path,
    name: &str,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    with_backup_run_at(home, || {
        remove_pack_inner_at(home, name, warnings, test_now)
    })
}

fn remove_pack_inner_at(
    home: &Path,
    name: &str,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let pool_root = home.join(".clew").join("skills");
    if installed_folders_at(home, name).is_empty()
        && pool_folders_for_at(&pool_root, name).is_empty()
    {
        return Ok(Vec::new());
    }
    let clew_dir = home.join(".clew");
    fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
    let lock_path = clew_dir.join("clew.lock");
    let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;

    let mut removed = Vec::new();
    for folder in installed_folders_at(home, name) {
        let label = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.to_string());
        dispose_pack_folder_at(home, &folder, &label, warnings, test_now)
            .map_err(|e| e.to_string())?;
        removed.push(folder);
    }
    let mut pool_removed = Vec::new();
    for entry in pool_folders_for_at(&pool_root, name) {
        let label = entry
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.to_string());
        dispose_pack_folder_at(home, &entry, &label, warnings, test_now)
            .map_err(|e| e.to_string())?;
        pool_removed.push(entry);
    }
    Ok(if removed.is_empty() {
        pool_removed
    } else {
        removed
    })
}

/// `uninstall`용 전체 clew 팩(에이전트 스킬 폴더 · 공용 풀) 및 `mode.json` 정리 (`packs.py:remove_all`).
pub fn remove_all_packs_at(
    home: &Path,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    with_backup_run_at(home, || remove_all_packs_inner_at(home, warnings, test_now))
}

fn remove_all_packs_inner_at(
    home: &Path,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let (candidates, mut errors) = all_installed_folders_at(home);
    let clew_dir = home.join(".clew");
    let pool_root = clew_dir.join("skills");
    let mut pool_candidates = Vec::new();
    if pool_root.is_dir() && !is_link(&pool_root) {
        match fs::read_dir(&pool_root) {
            Ok(rd) => {
                let mut entries: Vec<PathBuf> =
                    rd.filter_map(Result::ok).map(|e| e.path()).collect();
                entries.sort();
                pool_candidates.extend(entries.into_iter().filter(|p| is_pack(p)));
            }
            Err(err) => errors.push(format!("{}: {err}", pool_root.display())),
        }
    }

    let mut removed = Vec::new();
    let mut pool_removed = Vec::new();
    if !candidates.is_empty() || !pool_candidates.is_empty() {
        fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
        let lock_path = clew_dir.join("clew.lock");
        let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;

        for folder in candidates {
            let label = folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match dispose_pack_folder_at(home, &folder, &label, warnings, test_now) {
                Ok(()) => removed.push(folder),
                Err(err) => errors.push(format!("{}: {err}", folder.display())),
            }
        }
        for folder in pool_candidates {
            let label = folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match dispose_pack_folder_at(home, &folder, &label, warnings, test_now) {
                Ok(()) => pool_removed.push(folder),
                Err(err) => errors.push(format!("{}: {err}", folder.display())),
            }
        }
    }

    let mode_file = clew_dir.join("mode.json");
    if mode_file.is_file() && !is_link(&mode_file) {
        if let Err(err) = fs::remove_file(&mode_file) {
            errors.push(format!("{}: {err}", mode_file.display()));
        }
    }

    if !errors.is_empty() {
        return Err(format!("팩을 지우지 못했다: {}", errors.join(" / ")));
    }
    Ok(if removed.is_empty() {
        pool_removed
    } else {
        removed
    })
}
