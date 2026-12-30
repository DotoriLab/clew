//! 내장 `evolve` 스킬 · `clew.rules` · 에이전트 정의 파일 쓰기/제거 및 사용자 수정본 사본 보존
//! (`clew/core/extras.py` · `clew/core/adapters.py:skill_desired` · `remove_skill` · `clew/core/atomic.py:keep_copy`, V5-05).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_defs_dir_at, codex_rules_status, codex_rules_target_at, evolve_skill_dir_at,
    is_clew_agent_def_file, is_clew_skill, CodexRulesStatus,
};
use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::clock::now_compact_stamp;
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};

use crate::agent_defs::{agent_def_names, render_all_agent_defs};
use crate::query::profile_language_at;

pub const CODEX_CLEW_RULES_BYTES: &[u8] =
    include_bytes!("../../clew-agents/templates/codex/clew.rules");
const CLAUDE_EVOLVE_SKILL_BYTES: &[u8] =
    include_bytes!("../../clew-agents/templates/claude/evolve/SKILL.md");
const AGY_EVOLVE_SKILL_BYTES: &[u8] =
    include_bytes!("../../clew-agents/templates/antigravity/evolve/SKILL.md");
const CODEX_EVOLVE_SKILL_BYTES: &[u8] =
    include_bytes!("../../clew-agents/templates/codex/evolve/SKILL.md");
const CODEX_EVOLVE_OPENAI_YAML_BYTES: &[u8] =
    include_bytes!("../../clew-agents/templates/codex/evolve/agents/openai.yaml");

pub type PlannedAgentDefs = Vec<(PathBuf, Vec<(String, String)>)>;
pub type PlannedSkillFiles = Vec<(PathBuf, Vec<u8>)>;

#[derive(Debug, Clone)]
pub struct PlannedExtraFiles {
    pub rules: Option<(PathBuf, Vec<u8>)>,
    pub defs: PlannedAgentDefs,
}

fn evolve_skill_assets(agent: AgentId) -> Vec<(&'static str, &'static [u8])> {
    match agent {
        AgentId::Claude => vec![("SKILL.md", CLAUDE_EVOLVE_SKILL_BYTES)],
        AgentId::Antigravity => vec![("SKILL.md", AGY_EVOLVE_SKILL_BYTES)],
        AgentId::Codex => vec![
            ("SKILL.md", CODEX_EVOLVE_SKILL_BYTES),
            ("agents/openai.yaml", CODEX_EVOLVE_OPENAI_YAML_BYTES),
        ],
    }
}

/// 기존 파일이 있고 내용이 `expected`와 다르면 덮거나 지우기 전에 `~/.clew/backup/files/<시각>/<상대경로>`에 사본을 남긴다
/// (`atomic.py:keep_copy` + `extras.py:_keep_user_copy`).
pub fn keep_user_copy_at(
    home: &Path,
    path: &Path,
    expected: &[u8],
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> io::Result<Option<PathBuf>> {
    let data = match fs::read(path) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if data == expected {
        return Ok(None);
    }
    let rel = path
        .strip_prefix(home)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| PathBuf::from(path.file_name().unwrap_or_default()));
    let root = clew_kernel::backup::ensure_backup_dir_at(home, Some("files"))?;
    let stamp = match test_now {
        Some(raw) if raw.len() >= 19 => format!(
            "{}{}{}{}{}Z",
            &raw[0..4],
            &raw[5..7],
            &raw[8..10],
            "T",
            raw[11..19].replace(':', "")
        ),
        _ => now_compact_stamp(),
    };
    let mut dest = root.join(&stamp).join(&rel);
    let mut seq = 1u32;
    while fs::symlink_metadata(&dest).is_ok() {
        dest = root.join(format!("{stamp}-{seq}")).join(&rel);
        seq += 1;
    }
    write_atomic_bytes(&dest, &data, false)?;
    clew_kernel::backup::finish_backup_after_replace_at(home, &dest);
    warnings.push(format!(
        "{}: clew가 쓸 내용과 달라 덮거나 지우기 전에 사본을 남겼다: {}",
        path.display(),
        dest.display()
    ));
    Ok(Some(dest))
}

pub fn evolve_skill_desired_at(folder: &Path, agent: AgentId) -> Option<Vec<(PathBuf, Vec<u8>)>> {
    if folder.exists() && !is_clew_skill(folder) {
        return None;
    }
    Some(
        evolve_skill_assets(agent)
            .into_iter()
            .map(|(rel, bytes)| (folder.join(rel), bytes.to_vec()))
            .collect(),
    )
}

pub fn plan_evolve_skills_at(
    home: &Path,
    agents: &[AgentId],
) -> Result<(PlannedSkillFiles, Vec<String>), String> {
    let mut desired = Vec::new();
    let mut warnings = Vec::new();
    for &agent in agents {
        let folder = evolve_skill_dir_at(home, agent);
        match evolve_skill_desired_at(&folder, agent) {
            None => warnings.push(format!(
                "{}: clew 것이 아닌 같은 이름의 스킬 폴더가 있어 건너뛰었다",
                folder.display()
            )),
            Some(items) => desired.extend(items),
        }
    }
    let unique = clew_rules::dedupe_plans(desired)?;
    let plans = unique
        .into_iter()
        .filter(|(target, data)| {
            !target.is_file() || fs::read(target).ok().as_deref() != Some(data.as_slice())
        })
        .collect();
    Ok((plans, warnings))
}

pub fn remove_evolve_skill_at(
    home: &Path,
    folder: &Path,
    agent: AgentId,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> io::Result<bool> {
    if !is_clew_skill(folder) {
        return Ok(false);
    }
    if let Some(items) = evolve_skill_desired_at(folder, agent) {
        for (path, expected) in &items {
            keep_user_copy_at(home, path, expected, warnings, test_now)?;
        }
    }
    let assets = evolve_skill_assets(agent);
    let mut dirs_to_prune = vec![folder.to_path_buf()];
    for (rel, _) in assets.iter().rev() {
        let target = folder.join(rel);
        if let Some(p) = target.parent() {
            if !dirs_to_prune.contains(&p.to_path_buf()) {
                dirs_to_prune.push(p.to_path_buf());
            }
        }
        match fs::remove_file(&target) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    dirs_to_prune.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for dir in dirs_to_prune {
        if dir.is_dir()
            && !is_link(&dir)
            && fs::read_dir(&dir).is_ok_and(|mut it| it.next().is_none())
        {
            let _ = fs::remove_dir(&dir);
        }
    }
    Ok(true)
}

pub fn plan_extra_files_at(
    home: &Path,
    agents: &[AgentId],
    installed_extras: &[String],
    language: &str,
) -> Result<PlannedExtraFiles, String> {
    let rules = if installed_extras.iter().any(|s| s == "codex-rules") {
        let target = codex_rules_target_at(home);
        let status = codex_rules_status(&target);
        if status == CodexRulesStatus::User
            || (target.is_file()
                && fs::read(&target).ok().as_deref() == Some(CODEX_CLEW_RULES_BYTES))
        {
            None
        } else {
            Some((target, CODEX_CLEW_RULES_BYTES.to_vec()))
        }
    } else {
        None
    };

    let defs = if installed_extras.iter().any(|s| s == "agents") {
        let mut list = Vec::new();
        for &agent in agents {
            list.push((
                agent_defs_dir_at(home, agent),
                render_all_agent_defs(agent, language)?,
            ));
        }
        list
    } else {
        Vec::new()
    };

    Ok(PlannedExtraFiles { rules, defs })
}

fn record_new_dirs_unlocked_at(home: &Path, folders: &[PathBuf]) -> Result<(), String> {
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    let mut made = rt.made_dirs.unwrap_or_default();
    let mut added = false;
    for folder in folders {
        let s = folder.to_string_lossy().into_owned();
        if !folder.exists() && !made.contains(&s) {
            made.push(s);
            added = true;
        }
    }
    if added {
        rt.made_dirs = Some(made);
        save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn prune_made_dirs_unlocked_at(home: &Path) -> Result<(), String> {
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    let Some(made) = rt.made_dirs.clone() else {
        return Ok(());
    };
    let mut allowed = BTreeSet::new();
    if let Some(p) = codex_rules_target_at(home).parent() {
        allowed.insert(p.to_path_buf());
    }
    for agent in AgentId::ALL {
        allowed.insert(agent_defs_dir_at(home, agent));
    }

    let mut kept = Vec::new();
    for item in &made {
        let folder = PathBuf::from(item);
        if !allowed.contains(&folder) || !folder.is_dir() {
            continue;
        }
        match fs::read_dir(&folder) {
            Ok(mut it) => {
                if it.next().is_some() || fs::remove_dir(&folder).is_err() {
                    kept.push(item.clone());
                }
            }
            Err(_) => kept.push(item.clone()),
        }
    }
    if kept != made {
        rt.made_dirs = (!kept.is_empty()).then_some(kept);
        save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn remove_rules_file_at(
    home: &Path,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> io::Result<Vec<PathBuf>> {
    let target = codex_rules_target_at(home);
    if codex_rules_status(&target) != CodexRulesStatus::Clew {
        return Ok(Vec::new());
    }
    keep_user_copy_at(home, &target, CODEX_CLEW_RULES_BYTES, warnings, test_now)?;
    fs::remove_file(&target)?;
    Ok(vec![target])
}

fn remove_agent_def_folder_at(
    home: &Path,
    agent: AgentId,
    language: &str,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let folder = agent_defs_dir_at(home, agent);
    let rendered = render_all_agent_defs(agent, language)?;
    for (name, text) in &rendered {
        let p = folder.join(name);
        if is_clew_agent_def_file(&p) {
            keep_user_copy_at(home, &p, text.as_bytes(), warnings, test_now)
                .map_err(|e| e.to_string())?;
        }
    }
    let mut removed = Vec::new();
    for name in agent_def_names(agent)? {
        let p = folder.join(&name);
        if is_clew_agent_def_file(&p) {
            fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            removed.push(p);
        }
    }
    Ok(removed)
}

pub fn write_extra_files_unlocked_at(
    home: &Path,
    planned: &PlannedExtraFiles,
    wanted_extras: &[String],
    language: &str,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let mut candidate_dirs = Vec::new();
    if let Some((rpath, _)) = &planned.rules {
        if let Some(p) = rpath.parent() {
            candidate_dirs.push(p.to_path_buf());
        }
    }
    for (folder, files) in &planned.defs {
        if !files.is_empty() {
            candidate_dirs.push(folder.clone());
        }
    }
    record_new_dirs_unlocked_at(home, &candidate_dirs)?;

    let mut changed = Vec::new();
    if let Some((rpath, rbytes)) = &planned.rules {
        keep_user_copy_at(home, rpath, rbytes, warnings, test_now).map_err(|e| e.to_string())?;
        write_atomic_bytes(rpath, rbytes, false).map_err(|e| e.to_string())?;
        changed.push(rpath.clone());
    }

    for (folder, files) in &planned.defs {
        for (name, text) in files {
            let target = folder.join(name);
            if target.exists() && !is_clew_agent_def_file(&target) {
                warnings.push(format!(
                    "{}: clew가 만든 파일이 아니라 건너뛴다. 지우고 다시 설치하면 clew 정의로 바뀐다.",
                    target.display()
                ));
                continue;
            }
            if is_clew_agent_def_file(&target) {
                keep_user_copy_at(home, &target, text.as_bytes(), warnings, test_now)
                    .map_err(|e| e.to_string())?;
            }
            if !target.is_file() || fs::read(&target).ok().as_deref() != Some(text.as_bytes()) {
                write_atomic_bytes(&target, text.as_bytes(), false).map_err(|e| e.to_string())?;
                changed.push(target);
            }
        }
    }

    if !wanted_extras.iter().any(|w| w == "codex-rules") {
        changed.extend(remove_rules_file_at(home, warnings, test_now).map_err(|e| e.to_string())?);
    }
    if !wanted_extras.iter().any(|w| w == "agents") {
        for agent in AgentId::ALL {
            changed.extend(remove_agent_def_folder_at(
                home, agent, language, warnings, test_now,
            )?);
        }
    }
    prune_made_dirs_unlocked_at(home)?;
    Ok(changed)
}

pub fn remove_all_extra_files_at(
    home: &Path,
    warnings: &mut Vec<String>,
    errors: &mut Vec<String>,
    test_now: Option<&str>,
) -> Vec<PathBuf> {
    let mut changed = Vec::new();
    match remove_rules_file_at(home, warnings, test_now) {
        Ok(paths) => changed.extend(paths),
        Err(err) => errors.push(format!("{}: {err}", codex_rules_target_at(home).display())),
    }
    let language = profile_language_at(home);
    for agent in AgentId::ALL {
        let folder = agent_defs_dir_at(home, agent);
        match remove_agent_def_folder_at(home, agent, &language, warnings, test_now) {
            Ok(paths) => changed.extend(paths),
            Err(err) => errors.push(format!("{}: {err}", folder.display())),
        }
    }
    if let Err(err) = prune_made_dirs_unlocked_at(home) {
        errors.push(err);
    }
    changed
}
