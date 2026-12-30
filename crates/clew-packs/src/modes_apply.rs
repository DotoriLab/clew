//! 공용 스킬 풀(`~/.clew/skills/`) 수집 및 상황별 모드 전환 반영 (`clew/core/modes.py:write_active_modes` · `collect_to_pool` · `apply_modes`, V5-05).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, skills_dir_at};
use clew_contracts::Approval;
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::backup::with_backup_run_at;
use clew_kernel::lock::acquire;
use clew_kernel::pack_store::{
    copy_skill_tree_with_mark, dispose_pack_folder_at, is_pack, is_pristine, read_mark,
};
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_rules::{
    load_modes_at, parse_mode_tokens, pool_skills_at, read_active_modes_at, sync_all_at,
    PROTECTED_SKILLS,
};
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolCollectResult {
    pub collected: Vec<String>,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeApplyResult {
    pub active: Vec<String>,
    pub activated: Vec<String>,
    pub deactivated: Vec<String>,
    pub warnings: Vec<String>,
    pub pool_count: usize,
}

fn skill_roots_for_profile_at(home: &Path) -> Result<Vec<PathBuf>, String> {
    let profile = read_profile_repo_at(home).map_err(|e| e.to_string())?;
    Ok(dedupe_paths(
        profile.agents.into_iter().map(|a| skills_dir_at(home, a)),
    ))
}

fn sorted_dir_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    entries
}

/// `~/.clew/mode.json`에 활성 모드 목록을 Python `json.dumps(..., ensure_ascii=False)` 동일 바이트로 원자 기록한다 (`modes.py:write_active_modes`).
pub fn write_active_modes_at(home: &Path, active: &[String]) -> Result<(), String> {
    let clew_dir = home.join(".clew");
    let state_path = clew_dir.join("mode.json");
    if is_link(&clew_dir) || is_link(&state_path) {
        return Err("~/.clew 또는 mode.json이 심볼릭 링크/정션이라 기록을 거부한다".to_string());
    }
    fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
    let quoted: Result<Vec<String>, _> = active.iter().map(serde_json::to_string).collect();
    let list_str = quoted.map_err(|e| e.to_string())?.join(", ");
    let payload = format!("{{\"v\": 1, \"active\": [{list_str}]}}\n");
    write_atomic_bytes(&state_path, payload.as_bytes(), false).map_err(|e| e.to_string())
}

/// 에이전트 폴더의 clew 관리 팩(및 선택적으로 `synced/<버킷>/`)을 `~/.clew/skills/` 공용 풀로 수집한다 (`modes.py:collect_to_pool`).
pub fn collect_to_pool_at(
    home: &Path,
    include_synced: bool,
    test_now: Option<&str>,
) -> Result<PoolCollectResult, String> {
    with_backup_run_at(home, || {
        collect_to_pool_inner_at(home, include_synced, test_now)
    })
}

fn collect_to_pool_inner_at(
    home: &Path,
    include_synced: bool,
    test_now: Option<&str>,
) -> Result<PoolCollectResult, String> {
    let clew_dir = home.join(".clew");
    let pool = clew_dir.join("skills");
    if is_link(&clew_dir) || is_link(&pool) {
        return Err(
            "공용 스킬 풀 또는 ~/.clew 경로가 심볼릭 링크/정션이라 수집을 거부한다".to_string(),
        );
    }
    fs::create_dir_all(&pool).map_err(|e| e.to_string())?;

    let known_modes = load_modes_at(home);
    let mode_skill_names: BTreeSet<String> = known_modes
        .into_iter()
        .flat_map(|(_, skills)| skills)
        .collect();

    let mut collected = BTreeSet::new();
    let mut skipped = BTreeSet::new();
    let mut warnings = Vec::new();

    let lock_path = clew_dir.join("clew.lock");
    let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;
    let roots = skill_roots_for_profile_at(home)?;

    for root in &roots {
        if !root.is_dir() || is_link(root) {
            continue;
        }
        for entry in sorted_dir_entries(root) {
            let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || PROTECTED_SKILLS.contains(&name) || is_link(&entry) {
                continue;
            }
            let skill_md = entry.join("SKILL.md");
            if !is_pack(&entry) || !skill_md.is_file() || is_link(&skill_md) {
                continue;
            }
            let dest = pool.join(name);
            let mark = read_mark(&entry);
            if dest.exists() && is_pack(&dest) {
                let dest_mark = read_mark(&dest);
                if dest_mark.get("files") == mark.get("files")
                    && dest_mark.get("commit") == mark.get("commit")
                {
                    continue;
                }
            }
            copy_skill_tree_with_mark(home, &entry, &dest, &mark, false, &mut warnings, test_now)?;
            collected.insert(name.to_string());
        }
    }

    if include_synced {
        for root in &roots {
            let synced_root = root.join("synced");
            if !synced_root.is_dir() || is_link(&synced_root) {
                continue;
            }
            for bucket in sorted_dir_entries(&synced_root) {
                let Some(bname) = bucket.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !bucket.is_dir() || is_link(&bucket) || bname.starts_with('.') {
                    continue;
                }
                for skill_dir in sorted_dir_entries(&bucket) {
                    let Some(name) = skill_dir.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if name.starts_with('.')
                        || PROTECTED_SKILLS.contains(&name)
                        || !mode_skill_names.contains(name)
                        || !skill_dir.is_dir()
                        || is_link(&skill_dir)
                    {
                        continue;
                    }
                    let skill_md = skill_dir.join("SKILL.md");
                    if !skill_md.is_file() || is_link(&skill_md) {
                        continue;
                    }
                    let dest = pool.join(name);
                    if dest.exists() {
                        skipped.insert(name.to_string());
                        continue;
                    }
                    let mut mark = Map::new();
                    mark.insert("v".to_string(), Value::from(1));
                    mark.insert("name".to_string(), Value::String(name.to_string()));
                    mark.insert("source".to_string(), Value::String("synced".to_string()));
                    mark.insert("commit".to_string(), Value::Null);
                    mark.insert(
                        "license".to_string(),
                        Value::String("account-synced".to_string()),
                    );
                    copy_skill_tree_with_mark(
                        home,
                        &skill_dir,
                        &dest,
                        &mark,
                        false,
                        &mut warnings,
                        test_now,
                    )?;
                    collected.insert(name.to_string());
                }
            }
        }
    }

    Ok(PoolCollectResult {
        collected: collected.into_iter().collect(),
        skipped: skipped.into_iter().collect(),
        warnings,
    })
}

/// 모드 토큰을 해석해 `~/.clew/skills/` 공용 풀 기준으로 에이전트 스킬을 켜고 끈다 (`modes.py:apply_modes`).
pub fn apply_modes_at(
    home: &Path,
    tokens: &[String],
    approval: Option<&Approval>,
    dev_repo_root: Option<&Path>,
    test_now: Option<&str>,
) -> Result<ModeApplyResult, String> {
    with_backup_run_at(home, || {
        apply_modes_inner_at(home, tokens, approval, dev_repo_root, test_now)
    })
}

fn apply_modes_inner_at(
    home: &Path,
    tokens: &[String],
    approval: Option<&Approval>,
    dev_repo_root: Option<&Path>,
    test_now: Option<&str>,
) -> Result<ModeApplyResult, String> {
    let clew_dir = home.join(".clew");
    let known = load_modes_at(home);
    let current = read_active_modes_at(&clew_dir.join("mode.json"));
    let next_modes = parse_mode_tokens(tokens, &current, &known)?;

    let wanted: Option<BTreeSet<String>> = if next_modes.iter().any(|m| m == "all") {
        None
    } else {
        let mut set = BTreeSet::new();
        for mode_name in &next_modes {
            if let Some((_, skills)) = known.iter().find(|(k, _)| k == mode_name) {
                set.extend(skills.iter().cloned());
            }
        }
        Some(set)
    };

    let mut activated = BTreeSet::new();
    let mut deactivated = BTreeSet::new();
    let mut warnings = Vec::new();
    let pool_count: usize;

    {
        fs::create_dir_all(&clew_dir).map_err(|e| e.to_string())?;
        let lock_path = clew_dir.join("clew.lock");
        let _held = acquire(Some(&lock_path)).map_err(|e| e.to_string())?;
        let pool = pool_skills_at(&clew_dir.join("skills"));
        pool_count = pool.len();
        let roots = skill_roots_for_profile_at(home)?;

        for (name, src) in &pool {
            if PROTECTED_SKILLS.contains(&name.as_str()) {
                continue;
            }
            let should_enable = wanted.as_ref().is_none_or(|w| w.contains(name));
            let mark = if is_pack(src) {
                read_mark(src)
            } else {
                let mut fallback = Map::new();
                fallback.insert("v".to_string(), Value::from(1));
                fallback.insert("name".to_string(), Value::String(name.clone()));
                fallback.insert("source".to_string(), Value::String("local".to_string()));
                fallback.insert("commit".to_string(), Value::Null);
                fallback.insert("license".to_string(), Value::String("MIT".to_string()));
                fallback
            };

            for root in &roots {
                fs::create_dir_all(root).map_err(|e| e.to_string())?;
                let target = root.join(name);
                let target_exists = fs::symlink_metadata(&target).is_ok();
                if should_enable {
                    if target_exists {
                        if !is_pack(&target) {
                            warnings.push(format!(
                                "{}: 비-clew 폴더가 있어 건너뛰었다",
                                target.display()
                            ));
                            continue;
                        }
                        let tmark = read_mark(&target);
                        if is_pristine(&target) && tmark.get("files") == mark.get("files") {
                            continue;
                        }
                    }
                    copy_skill_tree_with_mark(
                        home,
                        src,
                        &target,
                        &mark,
                        false,
                        &mut warnings,
                        test_now,
                    )?;
                    activated.insert(name.clone());
                } else if target_exists {
                    if !is_pack(&target) {
                        warnings.push(format!(
                            "{}: 비-clew 폴더가 있어 끄지 않았다",
                            target.display()
                        ));
                        continue;
                    }
                    dispose_pack_folder_at(home, &target, name, &mut warnings, test_now)
                        .map_err(|e| e.to_string())?;
                    deactivated.insert(name.clone());
                }
            }
        }
        write_active_modes_at(home, &next_modes)?;
    }

    if let Err(err) = sync_all_at(home, dev_repo_root, approval, false) {
        warnings.push(format!("관리 구간 자동 sync 건너뜀: {err}"));
    }

    Ok(ModeApplyResult {
        active: next_modes,
        activated: activated.into_iter().collect(),
        deactivated: deactivated.into_iter().collect(),
        warnings,
        pool_count,
    })
}
