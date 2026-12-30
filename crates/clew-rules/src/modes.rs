//! 공용 스킬 풀(`~/.clew/skills/`) 조회 · 모드 정의 · 온디맨드 배정표 렌더링 (`clew/core/modes.py` 읽기 대응).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::skills_dir_at;
pub use clew_contracts::ModeEntry;
use clew_contracts::{default_modes_spec, AgentId};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::paths::{home_dir, mode_state_file, skills_pool_dir};
use clew_kernel::profile_repo::read_profile_repo_at;
use serde_json::Value;

pub const PROTECTED_SKILLS: &[&str] = &[
    "evolve",
    "orca-cli",
    "orchestration",
    "orca-computer-use",
    "synced",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeStatus {
    pub active: Vec<String>,
    pub modes: Vec<(String, usize)>,
    pub pool_count: usize,
    pub per_agent: Vec<(AgentId, usize)>,
}

pub fn default_modes() -> Vec<ModeEntry> {
    default_modes_spec()
        .expect("내장 modes.json 형식 유효")
        .modes
}

fn default_mode_label_map(defaults: &[ModeEntry]) -> BTreeMap<String, String> {
    defaults
        .iter()
        .map(|m| (m.name.clone(), m.label.clone()))
        .collect()
}

/// 기본 모드(선언 순서 유지)와 `profile.json`의 사용자 정의 `modes`를 합쳐 돌려준다 (`modes.py:load_modes`).
pub fn load_modes_at(home: &Path) -> Vec<(String, Vec<String>)> {
    let mut merged: Vec<(String, Vec<String>)> = default_modes()
        .into_iter()
        .map(|m| (m.name, m.skills))
        .collect();

    if let Ok(profile) = read_profile_repo_at(home) {
        for (name, items) in profile.custom_modes {
            if let Some(existing) = merged.iter_mut().find(|(k, _)| k == &name) {
                existing.1 = items;
            } else {
                merged.push((name, items));
            }
        }
    }
    merged
}

pub fn load_modes() -> Vec<(String, Vec<String>)> {
    load_modes_at(&home_dir())
}

/// 현재 활성 모드 목록. 파일이 없거나 링크이거나 손상되었으면 `["all"]` (`modes.py:read_active_modes`).
pub fn read_active_modes_at(state_path: &Path) -> Vec<String> {
    if !state_path.is_file() || is_link(state_path) {
        return vec!["all".to_string()];
    }
    let Ok(bytes) = fs::read(state_path) else {
        return vec!["all".to_string()];
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return vec!["all".to_string()];
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(strip_bom(text)) else {
        return vec!["all".to_string()];
    };
    let Some(arr) = map.get("active").and_then(Value::as_array) else {
        return vec!["all".to_string()];
    };
    if arr.is_empty() {
        return vec!["all".to_string()];
    }
    let mut active = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str().filter(|s| !s.is_empty()) else {
            return vec!["all".to_string()];
        };
        active.push(s.to_string());
    }
    active
}

pub fn read_active_modes() -> Vec<String> {
    read_active_modes_at(&mode_state_file())
}

/// `core`, `core +ui`, `+ui`, `-ui`, `all` 모드 토큰을 해석한다 (`modes.py:parse_mode_tokens`).
pub fn parse_mode_tokens(
    tokens: &[String],
    current: &[String],
    known: &[(String, Vec<String>)],
) -> Result<Vec<String>, String> {
    if tokens.is_empty() {
        return Err("모드 이름을 지정한다".to_string());
    }
    if tokens.len() == 1 && tokens[0] == "all" {
        return Ok(vec!["all".to_string()]);
    }
    let known_names: Vec<&str> = known.iter().map(|(k, _)| k.as_str()).collect();
    let unknown_err = |bad: &str| {
        format!(
            "알 수 없는 모드: {bad} (가능: {}, all)",
            known_names.join(", ")
        )
    };

    let first = tokens[0].as_str();
    let (mut result, rest) = if first.starts_with('+') || first.starts_with('-') {
        let init = if current == ["all"] && first.starts_with('-') {
            known.iter().map(|(k, _)| k.clone()).collect()
        } else if current == ["all"] {
            vec!["core".to_string()]
        } else {
            current.to_vec()
        };
        (init, tokens)
    } else {
        if !known_names.contains(&first) {
            return Err(unknown_err(first));
        }
        (vec![first.to_string()], &tokens[1..])
    };

    for tok in rest {
        if tok == "all" {
            return Ok(vec!["all".to_string()]);
        }
        if let Some(name) = tok.strip_prefix('+') {
            if !known_names.contains(&name) {
                return Err(unknown_err(name));
            }
            if !result.iter().any(|m| m == name) {
                result.push(name.to_string());
            }
        } else if let Some(name) = tok.strip_prefix('-') {
            if !known_names.contains(&name) {
                return Err(unknown_err(name));
            }
            result.retain(|m| m != name);
        } else {
            if !known_names.contains(&tok.as_str()) {
                return Err(unknown_err(tok));
            }
            if !result.iter().any(|m| m == tok) {
                result.push(tok.clone());
            }
        }
    }

    if result.is_empty() {
        Ok(vec!["core".to_string()])
    } else {
        Ok(result)
    }
}

/// `~/.clew/skills/` 공용 풀에 있는 유효한 스킬 폴더 목록(이름 오름차순)을 읽는다 (`modes.py:pool_skills`).
pub fn pool_skills_at(pool_dir: &Path) -> BTreeMap<String, PathBuf> {
    if !pool_dir.is_dir() || is_link(pool_dir) {
        return BTreeMap::new();
    }
    let Ok(rd) = fs::read_dir(pool_dir) else {
        return BTreeMap::new();
    };
    let mut found = BTreeMap::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || !path.is_dir() || is_link(&path) {
            continue;
        }
        let skill_md = path.join("SKILL.md");
        if skill_md.is_file() && !is_link(&skill_md) {
            found.insert(name.to_string(), path);
        }
    }
    found
}

pub fn pool_skills() -> BTreeMap<String, PathBuf> {
    pool_skills_at(&skills_pool_dir())
}

/// Python `sorted(pool.iterdir())`와 동일하게 스킬 이름을 정렬한다 (Windows는 `WindowsPath` 대소문자 무시 정렬).
pub fn pool_skill_names_sorted_at(pool_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = pool_skills_at(pool_dir).into_keys().collect();
    #[cfg(windows)]
    names.sort_by(|a, b| (a.to_lowercase(), a).cmp(&(b.to_lowercase(), b)));
    #[cfg(not(windows))]
    names.sort();
    names
}

pub fn is_skill_active_in_modes_at(home: &Path, skill_name: &str) -> bool {
    let active = read_active_modes_at(&home.join(".clew").join("mode.json"));
    if active.iter().any(|m| m == "all") {
        return true;
    }
    let known = load_modes_at(home);
    for mode_name in &active {
        if let Some((_, skills)) = known.iter().find(|(k, _)| k == mode_name) {
            if skills.iter().any(|s| s == skill_name) {
                return true;
            }
        }
    }
    false
}

pub fn is_skill_active_in_modes(skill_name: &str) -> bool {
    is_skill_active_in_modes_at(&home_dir(), skill_name)
}

/// 경량 모드일 때 꺼져 있는 도메인의 온디맨드 참조 배정표를 만든다 (`modes.py:render_routing_table`).
pub fn render_routing_table_at(home: &Path, compact: bool) -> String {
    let active = read_active_modes_at(&home.join(".clew").join("mode.json"));
    if active.iter().any(|m| m == "all") {
        return String::new();
    }
    let pool = pool_skills_at(&home.join(".clew").join("skills"));
    if pool.is_empty() {
        return String::new();
    }
    let defaults = default_modes();
    let labels = default_mode_label_map(&defaults);
    let known = load_modes_at(home);
    let active_set: BTreeSet<&str> = active.iter().map(String::as_str).collect();

    let mut chunks = Vec::new();
    for (name, skills) in &known {
        if name == "core" || active_set.contains(name.as_str()) {
            continue;
        }
        let present: Vec<&str> = skills
            .iter()
            .filter(|s| pool.contains_key(s.as_str()))
            .map(String::as_str)
            .collect();
        if present.is_empty() {
            continue;
        }
        let sample = present[..present.len().min(2)].join(",");
        let suffix = if present.len() > 2 {
            format!("({})", present.len())
        } else {
            String::new()
        };
        if compact {
            chunks.push(format!("`{name}`:{sample}{suffix}"));
        } else {
            let label = labels.get(name).map_or(name.as_str(), String::as_str);
            chunks.push(format!("{label}[`{name}`:`{sample}`{suffix}]"));
        }
    }
    if chunks.is_empty() {
        return String::new();
    }
    if compact {
        let lines: Vec<String> = chunks
            .chunks(4)
            .map(|group| format!("- {}", group.join(" | ")))
            .collect();
        let header = "## On-Demand Skills (`~/.clew/skills/`)\n- For matching domains, slice via `clew skill <name> --toc` then `--section <n>` (fallback: `SKILL.md` or `clew mode +<mode>`).";
        format!("{header}\n{}", lines.join("\n"))
    } else {
        let lines: Vec<String> = chunks
            .chunks(3)
            .map(|group| format!("- {}", group.join(" · ")))
            .collect();
        let header = "## 온디맨드 스킬 (`~/.clew/skills/`)\n- 해당 도메인 작업 시 `clew skill <이름> --toc` 후 `--section <번호>`로 필요한 절만 읽는다(차단 시 `clew mode +<모드>`).";
        format!("{header}\n{}", lines.join("\n"))
    }
}

pub fn render_routing_table(compact: bool) -> String {
    render_routing_table_at(&home_dir(), compact)
}

pub fn mode_status_at(home: &Path) -> Result<ModeStatus, String> {
    let known = load_modes_at(home);
    let active = read_active_modes_at(&home.join(".clew").join("mode.json"));
    let pool = pool_skills_at(&home.join(".clew").join("skills"));
    let profile = read_profile_repo_at(home).map_err(|e| e.to_string())?;
    let mut per_agent = Vec::new();
    for agent in profile.agents {
        let root = skills_dir_at(home, agent);
        let count = pool_skills_at(&root).len();
        per_agent.push((agent, count));
    }
    Ok(ModeStatus {
        active,
        modes: known.into_iter().map(|(k, v)| (k, v.len())).collect(),
        pool_count: pool.len(),
        per_agent,
    })
}

pub fn mode_status() -> Result<ModeStatus, String> {
    mode_status_at(&home_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_routing_table_in_declaration_order_for_inactive_domains() {
        let home = std::env::temp_dir().join(format!("clew-rules-modes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let pool = home.join(".clew").join("skills");
        for name in ["spec", "frontend-design", "hwpx-core", "sec-audit"] {
            let dir = pool.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").unwrap();
        }
        fs::write(
            home.join(".clew").join("mode.json"),
            r#"{"v":1,"active":["core"]}"#,
        )
        .unwrap();

        let ko = render_routing_table_at(&home, false);
        assert!(ko.contains("## 온디맨드 스킬"));
        assert!(ko.contains("UI·화면[`ui`:`frontend-design`]"));
        assert!(ko.contains("한글·HWPX[`hwpx`:`hwpx-core`]"));
        assert!(!ko.contains("`spec`"));

        let compact = render_routing_table_at(&home, true);
        assert!(compact.contains("## On-Demand Skills"));
        assert!(compact.contains("`ui`:frontend-design | `hwpx`:hwpx-core"));

        for mixed in ["Alpha", "beta", "_under"] {
            let d = pool.join(mixed);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("SKILL.md"), "---\nname: m\n---\n").unwrap();
        }
        let sorted_names = pool_skill_names_sorted_at(&pool);
        #[cfg(windows)]
        assert_eq!(
            sorted_names,
            vec![
                "_under",
                "Alpha",
                "beta",
                "frontend-design",
                "hwpx-core",
                "sec-audit",
                "spec",
            ]
        );
        #[cfg(not(windows))]
        assert_eq!(
            sorted_names,
            vec![
                "Alpha",
                "_under",
                "beta",
                "frontend-design",
                "hwpx-core",
                "sec-audit",
                "spec",
            ]
        );

        let _ = fs::remove_dir_all(&home);
    }
}
