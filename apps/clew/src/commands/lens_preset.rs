//! `clew lens` ↔ `mode` 프리셋 통합 조회 · 활성 스킬 스캔 · 공용 풀(`~/.clew/skills/`) 시드 도우미
//! (`PLAN_v2.md` 6장 V5-06 ① · ③, `V5_spec.md` 2.4절).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, skills_dir_at};
use clew_consent::{profile_head_sha_at, ApprovalTier};
use clew_contracts::AgentId;
use clew_install::detect_agents_at;
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::pack_store::{
    copy_skill_tree_with_mark, is_pack, read_mark, unmarked_tree_matches_pack,
};
use clew_kernel::profile_repo::{init_profile_at, read_profile_repo_at, RESERVED_MODE_NAMES};
use clew_packs::DISABLED_SKILLS_DIR;
use clew_rules::{default_modes, PROTECTED_SKILLS};
use serde_json::{Map, Value};

use crate::cli::CliContext;
use crate::commands::consent_flow::audit_new_profile_commits;

pub fn is_valid_preset_name(name: &str) -> bool {
    let len = name.len();
    (1..=40).contains(&len)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn read_legacy_lenses_readonly(home: &Path) -> BTreeMap<String, Vec<String>> {
    let path = home.join(".clew").join("lenses.json");
    if !path.is_file() || is_link(&path) {
        return BTreeMap::new();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(strip_bom(&raw)) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if is_valid_preset_name(&k) && !RESERVED_MODE_NAMES.contains(&k.as_str()) {
            if let Some(arr) = v.as_array() {
                let items: Vec<String> = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "*")
                    .map(str::to_owned)
                    .collect();
                out.insert(k, items);
            }
        }
    }
    out
}

/// 통합 프리셋 목록 `(이름, 사용자 프리셋 여부, 스킬 목록)`을 선언 순서대로 조회한다.
pub fn unified_presets_at(home: &Path) -> Vec<(String, bool, Vec<String>)> {
    let builtins = default_modes();
    let mut custom_map: BTreeMap<String, Vec<String>> = read_legacy_lenses_readonly(home);
    if let Ok(prof) = read_profile_repo_at(home) {
        for (name, skills) in prof.custom_modes {
            custom_map.insert(name, skills);
        }
    }

    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in builtins {
        seen.insert(entry.name.clone());
        if let Some(override_skills) = custom_map.get(&entry.name) {
            rows.push((entry.name, true, override_skills.clone()));
        } else {
            rows.push((entry.name, false, entry.skills));
        }
    }
    rows.push(("all".to_string(), false, vec!["*".to_string()]));
    seen.insert("all".to_string());

    for (name, skills) in custom_map {
        if seen.insert(name.clone()) {
            rows.push((name, true, skills));
        }
    }
    rows
}

fn all_skill_roots_at(home: &Path) -> Vec<PathBuf> {
    let agents = read_profile_repo_at(home)
        .map(|p| p.agents)
        .unwrap_or_else(|_| {
            let detected = detect_agents_at(home);
            if detected.is_empty() {
                AgentId::ALL.to_vec()
            } else {
                detected
            }
        });
    dedupe_paths(agents.into_iter().map(|a| skills_dir_at(home, a)))
}

pub fn scan_active_and_stashed_skills_at(
    home: &Path,
) -> (BTreeSet<String>, Vec<(PathBuf, String, bool)>) {
    let mut active = BTreeSet::new();
    let mut entries = Vec::new();
    for root in dedupe_paths(AgentId::ALL.into_iter().map(|a| skills_dir_at(home, a))) {
        if !root.is_dir() || is_link(&root) {
            continue;
        }
        for (sub, enabled) in [
            (root.clone(), true),
            (root.join(DISABLED_SKILLS_DIR), false),
        ] {
            if !sub.is_dir() || is_link(&sub) {
                continue;
            }
            let Ok(rd) = fs::read_dir(&sub) else {
                continue;
            };
            let mut children: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
            children.sort();
            for child in children {
                let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with('.') || !child.is_dir() || is_link(&child) {
                    continue;
                }
                let skill_md = child.join("SKILL.md");
                if !skill_md.is_file() || is_link(&skill_md) {
                    continue;
                }
                entries.push((root.clone(), name.to_string(), enabled));
                if enabled {
                    active.insert(name.to_string());
                }
            }
        }
    }
    (active, entries)
}

fn is_protected_skill_name(name: &str) -> bool {
    PROTECTED_SKILLS.contains(&name) || name.starts_with("orca-")
}

pub fn plan_preset_transitions_at(
    home: &Path,
    preset_skills: &[String],
) -> Vec<(PathBuf, String, bool)> {
    let keep_all = preset_skills.iter().any(|s| s == "*");
    let keep_set: BTreeSet<&str> = preset_skills.iter().map(String::as_str).collect();
    let (_, entries) = scan_active_and_stashed_skills_at(home);
    let pool_dir = home.join(".clew").join("skills");

    let mut moves = Vec::new();
    let mut seen_pair = BTreeSet::new();
    for (root, name, enabled) in &entries {
        if is_protected_skill_name(name) {
            continue;
        }
        let want = keep_all || keep_set.contains(name.as_str());
        if want != *enabled {
            seen_pair.insert((root.clone(), name.clone()));
            moves.push((root.clone(), name.clone(), want));
        }
    }

    if pool_dir.is_dir() && !is_link(&pool_dir) {
        if let Ok(rd) = fs::read_dir(&pool_dir) {
            let mut pool_entries: Vec<PathBuf> =
                rd.filter_map(Result::ok).map(|e| e.path()).collect();
            pool_entries.sort();
            for pdir in pool_entries {
                let Some(name) = pdir.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with('.')
                    || is_protected_skill_name(name)
                    || !pdir.join("SKILL.md").is_file()
                {
                    continue;
                }
                let want = keep_all || keep_set.contains(name);
                if !want {
                    continue;
                }
                for root in all_skill_roots_at(home) {
                    if !root.join(name).exists()
                        && seen_pair.insert((root.clone(), name.to_string()))
                    {
                        moves.push((root, name.to_string(), true));
                    }
                }
            }
        }
    }
    moves
}

pub fn ensure_profile_initialized_for_modes(ctx: &CliContext) -> Result<(), String> {
    let profile_json = ctx.home.join(".clew").join("profile").join("profile.json");
    if profile_json.is_file() {
        return Ok(());
    }
    let head_before = profile_head_sha_at(&ctx.home);
    let mut agents = detect_agents_at(&ctx.home);
    if agents.is_empty() {
        for a in AgentId::ALL {
            if skills_dir_at(&ctx.home, a).is_dir() && !agents.contains(&a) {
                agents.push(a);
            }
        }
    }
    init_profile_at(&ctx.home, &agents)?;
    audit_new_profile_commits(
        &ctx.home,
        head_before.as_deref(),
        ApprovalTier::Tier1,
        "mode_switch",
        None,
        ctx.test_now.as_deref(),
    )
}

/// 에이전트 스킬 폴더 중 `.clew-pack.json` 표식이 없는 로컬 관리 후보 스킬을 공용 풀로 채우고 표식을 부여해
/// `apply_modes_at`이 `.clew-disabled-skills/` 없이 일관되게 켜고 끌 수 있게 한다.
pub fn seed_agent_skills_into_pool_for_mode_switch(
    home: &Path,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<(), String> {
    let pool_dir = home.join(".clew").join("skills");
    if is_link(&pool_dir) {
        return Err("~/.clew/skills가 심볼릭 링크 · 정션이다".to_string());
    }
    fs::create_dir_all(&pool_dir).map_err(|e| e.to_string())?;

    for root in all_skill_roots_at(home) {
        if !root.is_dir() || is_link(&root) {
            continue;
        }
        let Ok(rd) = fs::read_dir(&root) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        children.sort();
        for child in children {
            let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.')
                || is_protected_skill_name(name)
                || !child.is_dir()
                || is_link(&child)
                || !child.join("SKILL.md").is_file()
            {
                continue;
            }
            let mark = if is_pack(&child) {
                read_mark(&child)
            } else {
                let mut m = Map::new();
                m.insert("v".to_string(), Value::from(1));
                m.insert("name".to_string(), Value::String(name.to_string()));
                m.insert(
                    "source".to_string(),
                    Value::String("local-lens".to_string()),
                );
                m.insert("commit".to_string(), Value::Null);
                m.insert("license".to_string(), Value::String("local".to_string()));
                let stage = pool_dir.join(name);
                if !stage.exists() {
                    copy_skill_tree_with_mark(home, &child, &stage, &m, false, warnings, test_now)?;
                }
                if unmarked_tree_matches_pack(&child, &stage) {
                    let mark_src = stage.join(".clew-pack.json");
                    if mark_src.is_file() && !is_link(&mark_src) {
                        let mark_bytes = fs::read(&mark_src).map_err(|e| e.to_string())?;
                        write_atomic_bytes(&child.join(".clew-pack.json"), &mark_bytes, false)
                            .map_err(|e| e.to_string())?;
                    }
                } else {
                    warnings.push(format!(
                        "{}: 공용 풀의 동명 스킬과 내용이 달라 로컬 원본을 보존하고 건너뛴다",
                        child.display()
                    ));
                }
                continue;
            };
            let pool_dst = pool_dir.join(name);
            if !pool_dst.exists() {
                copy_skill_tree_with_mark(
                    home, &child, &pool_dst, &mark, false, warnings, test_now,
                )?;
            }
        }
    }
    Ok(())
}
