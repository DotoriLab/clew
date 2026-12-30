//! 옛 `lenses.json` 및 에이전트 스킬 루트의 `.clew-disabled-skills/` 백업 후 통합 모드 모델 이관 도우미
//! (`clew/commands/lens.py` · `PLAN_v2.md` 4.7 C3 M-03, V5-05).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, skills_dir_at};
use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::clock::resolve_now_for;
use clew_kernel::pack_store::{
    copy_skill_tree_with_mark, is_pack, read_mark, remove_tree, rename_into_at, rename_retry,
};
use clew_kernel::profile_repo::{update_profile_at, RESERVED_MODE_NAMES};
use serde_json::Value;

pub const DISABLED_SKILLS_DIR: &str = ".clew-disabled-skills";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LensMigrationReport {
    pub migrated_lenses: Vec<String>,
    pub restored_skills: Vec<PathBuf>,
    pub backed_up: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

fn copy_plain_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?;
    for entry_res in rd {
        let entry = entry_res.map_err(|e| e.to_string())?;
        let sp = entry.path();
        if is_link(&sp) {
            continue;
        }
        let dp = dst.join(entry.file_name());
        if sp.is_dir() {
            copy_plain_dir_recursive(&sp, &dp)?;
        } else if sp.is_file() {
            fs::copy(&sp, &dp).map_err(|e| format!("{}: {e}", dp.display()))?;
        }
    }
    Ok(())
}

fn unique_lenses_backup_path(home: &Path, backup_root: &Path, test_now: Option<&str>) -> PathBuf {
    let stamp = resolve_now_for(home, test_now).format_compact_utc();
    let base = format!("lenses-{stamp}");
    let mut dest = backup_root.join(format!("{base}.json"));
    let mut seq = 1usize;
    while fs::symlink_metadata(&dest).is_ok() {
        dest = backup_root.join(format!("{base}-{seq}.json"));
        seq += 1;
    }
    dest
}

/// 옛 `lenses.json`과 각 에이전트 스킬 루트의 `.clew-disabled-skills/`를 먼저 `~/.clew/backup/lens/`에 백업한 뒤
/// `profile.json`의 `modes` 및 에이전트 스킬 루트(또는 공용 풀)로 안전 이관한다 (`PLAN_v2.md` 4.7 C3 M-03 · V5-05).
pub fn migrate_legacy_lenses_and_disabled_skills_at(
    home: &Path,
    test_now: Option<&str>,
) -> Result<LensMigrationReport, String> {
    clew_kernel::backup::with_backup_run_at(home, || migrate_legacy_lenses_inner_at(home, test_now))
}

fn migrate_legacy_lenses_inner_at(
    home: &Path,
    test_now: Option<&str>,
) -> Result<LensMigrationReport, String> {
    let clew_dir = home.join(".clew");
    if fs::symlink_metadata(&clew_dir).is_ok() && is_link(&clew_dir) {
        return Err("~/.clew가 링크 · 정션이라 이관을 거부한다".to_string());
    }
    let backup_root = clew_dir.join("backup").join("lens");
    if fs::symlink_metadata(&backup_root).is_ok() && is_link(&backup_root) {
        return Err("백업 폴더가 링크 · 정션이라 이관을 거부한다".to_string());
    }

    let mut report = LensMigrationReport::default();

    let lenses_path = clew_dir.join("lenses.json");
    if lenses_path.is_file() && !is_link(&lenses_path) {
        let raw = fs::read(&lenses_path).map_err(|e| e.to_string())?;
        clew_kernel::backup::ensure_backup_dir_at(home, Some("lens")).map_err(|e| e.to_string())?;
        let bak_file = unique_lenses_backup_path(home, &backup_root, test_now);
        write_atomic_bytes(&bak_file, &raw, false).map_err(|e| e.to_string())?;
        clew_kernel::backup::finish_backup_after_replace_at(home, &bak_file);
        report.backed_up.push(bak_file);

        let decoded_obj = std::str::from_utf8(&raw)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(strip_bom(t)).ok())
            .and_then(|v| v.as_object().cloned());
        let profile_path = clew_dir.join("profile").join("profile.json");

        match decoded_obj {
            None => {
                report.warnings.push(format!(
                    "{}: 손상된 JSON이거나 최상위가 객체가 아니라 원본을 삭제하지 않고 남겼다",
                    lenses_path.display()
                ));
            }
            Some(_) if !profile_path.is_file() || is_link(&profile_path) => {
                report.warnings.push(format!(
                    "{}: profile.json이 없어 프리셋을 이관하지 않고 원본을 남겼다",
                    lenses_path.display()
                ));
            }
            Some(obj) => {
                let mut parsed: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for (k, val) in obj {
                    if k.is_empty() {
                        report
                            .warnings
                            .push("빈 이름 프리셋은 이관하지 못했다".to_string());
                        continue;
                    }
                    if k == "all" {
                        let is_default_wildcard = val
                            .as_array()
                            .is_some_and(|a| a.iter().all(|x| x.as_str() == Some("*")));
                        if !is_default_wildcard {
                            report.warnings.push(
                                "프리셋 'all'은 예약된 전체 모드 이름이라 이관하지 못했다"
                                    .to_string(),
                            );
                        }
                        continue;
                    }
                    if RESERVED_MODE_NAMES.contains(&k.as_str()) {
                        report.warnings.push(format!(
                            "프리셋 '{k}'는 예약된 모드 하위 명령 이름이라 이관하지 못했다"
                        ));
                        continue;
                    }
                    let Some(arr) = val.as_array() else {
                        report
                            .warnings
                            .push(format!("프리셋 '{k}'의 값이 배열이 아니라 이관하지 못했다"));
                        continue;
                    };
                    if !arr.iter().all(Value::is_string) {
                        report.warnings.push(format!(
                            "프리셋 '{k}'에 문자열이 아닌 항목이 있어 이관하지 못했다"
                        ));
                        continue;
                    }
                    let skills: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty() && *s != "*")
                        .map(str::to_owned)
                        .collect();
                    parsed.insert(k, skills);
                }

                let mut migrated_names = BTreeSet::new();
                let mut collided_names = BTreeSet::new();
                if !parsed.is_empty() {
                    update_profile_at(home, |map| {
                        migrated_names.clear();
                        collided_names.clear();
                        let mut modes_obj = map
                            .get("modes")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        for (name, skills) in &parsed {
                            if modes_obj.contains_key(name) {
                                collided_names.insert(name.clone());
                            } else {
                                let arr = skills.iter().cloned().map(Value::String).collect();
                                modes_obj.insert(name.clone(), Value::Array(arr));
                                migrated_names.insert(name.clone());
                            }
                        }
                        if !modes_obj.is_empty() {
                            map.insert("modes".to_string(), Value::Object(modes_obj));
                        }
                        if migrated_names.is_empty() {
                            Ok(None)
                        } else {
                            Ok(Some("clew mode: lenses.json 프리셋 이관".to_string()))
                        }
                    })?;
                }
                for skipped in collided_names {
                    report.warnings.push(format!(
                        "프리셋 '{skipped}'은 profile.json의 modes에 이미 있어 덮어쓰지 않고 건너뛰었다"
                    ));
                }
                report.migrated_lenses = migrated_names.into_iter().collect();
                fs::remove_file(&lenses_path).map_err(|e| e.to_string())?;
            }
        }
    }

    let roots = dedupe_paths(AgentId::ALL.into_iter().map(|a| skills_dir_at(home, a)));
    let pool_dir = clew_dir.join("skills");
    for (idx, root) in roots.iter().enumerate() {
        let stash = root.join(DISABLED_SKILLS_DIR);
        if !stash.is_dir() || is_link(&stash) {
            continue;
        }
        let stage_bak = backup_root.join(format!(".disabled-stage-{idx}"));
        let _ = remove_tree(&stage_bak);
        copy_plain_dir_recursive(&stash, &stage_bak)?;
        let final_bak = rename_into_at(
            home,
            &stage_bak,
            &backup_root,
            &format!("disabled-skills-{idx}"),
            test_now,
        )
        .map_err(|e| e.to_string())?;
        clew_kernel::backup::finish_backup_after_replace_at(home, &final_bak);
        report.backed_up.push(final_bak);

        let rd = fs::read_dir(&stash).map_err(|e| e.to_string())?;
        let mut children: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        children.sort();

        for child in children {
            let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !child.is_dir() || is_link(&child) {
                continue;
            }
            if is_pack(&child) && !is_link(&pool_dir) {
                let pool_dst = pool_dir.join(name);
                if !pool_dst.exists() {
                    let mark = read_mark(&child);
                    let _ = copy_skill_tree_with_mark(
                        home,
                        &child,
                        &pool_dst,
                        &mark,
                        false,
                        &mut report.warnings,
                        test_now,
                    );
                }
            }
            let active_dst = root.join(name);
            if fs::symlink_metadata(&active_dst).is_err() {
                rename_retry(&child, &active_dst).map_err(|e| e.to_string())?;
                report.restored_skills.push(active_dst);
            } else {
                remove_tree(&child).map_err(|e| e.to_string())?;
                report.warnings.push(format!(
                    "{}: 활성 스킬 폴더가 이미 있어 백업 후 보관본을 정리했다",
                    active_dst.display()
                ));
            }
        }
        if fs::read_dir(&stash).is_ok_and(|mut it| it.next().is_none()) {
            let _ = fs::remove_dir(&stash);
        }
    }

    Ok(report)
}
