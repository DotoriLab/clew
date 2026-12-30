//! `~/.clew/profile/` 로컬 git 초기화 및 `profile.json` 안전 커밋 쓰기 (`clew/core/profile_repo.py` 쓰기 대응, V5-04 · V5-05).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use clew_contracts::serde_json::{self, Map, Value};
use clew_contracts::{
    AgentId, Approval, ApprovalTier, Policy, SafetyMode, DEFAULT_EXTRAS, EXTRA_NAMES, ORCA_ROLES,
};

use crate::atomic::{is_link, strip_bom, write_atomic_bytes};
use crate::lock;
use crate::profile::{parse_mode_str, split_known_extras};
use crate::profile_git::{git_at_raw, run_profile_git_at, PROFILE_GIT_TIMEOUT};
use crate::profile_repo::{parse_profile_repo_json, vault_conflict_at};

pub const RESERVED_MODE_NAMES: &[&str] = &["all", "safety", "collect"];

const LOCAL_GIT_CONFIG: &[(&str, &str)] = &[
    ("user.name", "clew"),
    ("user.email", "clew@localhost"),
    ("core.autocrlf", "false"),
    ("commit.gpgsign", "false"),
    ("revert.reference", "false"),
    ("core.hooksPath", ".git/clew-no-hooks"),
];

pub fn encode_profile_json(val: &Value) -> Result<Vec<u8>, String> {
    let mut s = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    s.push('\n');
    Ok(s.into_bytes())
}

/// `~/.clew/profile/` 저장소와 초기 `profile.json` 커밋을 멱등적으로 보장한다 (`profile_repo.py:init_profile`).
pub fn init_profile_at(home: &Path, agents: &[AgentId]) -> Result<(), String> {
    let root = home.join(".clew").join("profile");
    if is_link(&home.join(".clew")) || is_link(&root) {
        return Err(format!(
            "profile 폴더가 심볼릭 링크 · 정션이다: {}",
            root.display()
        ));
    }
    fs::create_dir_all(root.join("rules")).map_err(|e| format!("{}: {e}", root.display()))?;
    let settings = root.join("profile.json");
    if !settings.exists() {
        let mut map = Map::new();
        map.insert("language".to_string(), Value::String("ko".to_string()));
        map.insert(
            "agents".to_string(),
            Value::Array(
                agents
                    .iter()
                    .map(|a| Value::String(a.as_str().to_string()))
                    .collect(),
            ),
        );
        let bytes = encode_profile_json(&Value::Object(map))?;
        write_atomic_bytes(&settings, &bytes, false)
            .map_err(|e| format!("{}: {e}", settings.display()))?;
    }
    if !root.join(".git").is_dir() {
        git_at_raw(&root, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).map_err(|e| e.to_string())?;
    }
    for &(key, val) in LOCAL_GIT_CONFIG {
        run_profile_git_at(&root, &["config", "--local", key, val], None)
            .map_err(|e| e.to_string())?;
    }
    if run_profile_git_at(&root, &["rev-parse", "--verify", "-q", "HEAD"], None).is_err() {
        run_profile_git_at(&root, &["add", "-f", "--", "profile.json"], None)
            .map_err(|e| e.to_string())?;
        run_profile_git_at(
            &root,
            &["commit", "-q", "-m", "clew init", "--", "profile.json"],
            None,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn dirty_profile_error(profile_root: &Path) -> String {
    format!(
        "profile.json에 커밋되지 않은 변경이 있다. 내용은 `git -C \"{}\" diff HEAD -- profile.json`로 본다. 남기려면 `git -C \"{}\" commit -q -m \"profile.json fix\" -- profile.json`, 버리려면 `git -C \"{}\" checkout HEAD -- profile.json`을 실행한 뒤 다시 실행한다.",
        profile_root.display(),
        profile_root.display(),
        profile_root.display()
    )
}

fn commit_profile_json_at(profile_root: &Path, message: &str) -> Result<(), String> {
    run_profile_git_at(profile_root, &["add", "-f", "--", "profile.json"], None)
        .map_err(|e| e.to_string())?;
    run_profile_git_at(
        profile_root,
        &["commit", "-q", "-m", message, "--", "profile.json"],
        None,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// `profile.json`을 검증·갱신하고 로컬 git에 커밋한다 (`profile_repo.py:_update_profile`).
pub fn update_profile_at<F>(home: &Path, mut change: F) -> Result<bool, String>
where
    F: FnMut(&mut Map<String, Value>) -> Result<Option<String>, String>,
{
    let root = home.join(".clew").join("profile");
    let path = root.join("profile.json");
    let status = run_profile_git_at(
        &root,
        &["status", "--porcelain", "--", "profile.json"],
        None,
    )
    .map_err(|e| e.to_string())?;
    let uncommitted = !status.stdout_utf8_lossy().trim().is_empty();

    if uncommitted {
        let head_out = run_profile_git_at(&root, &["show", "HEAD:profile.json"], None)
            .map_err(|e| e.to_string())?;
        let head_text = String::from_utf8(head_out.stdout).map_err(|e| e.to_string())?;
        let loaded = parse_profile_repo_json(home, strip_bom(&head_text))?;
        let Value::Object(mut map) = loaded.raw else {
            return Err("profile.json의 최상위는 객체여야 한다.".to_string());
        };
        let Some(message) = change(&mut map)? else {
            return Ok(false);
        };
        let expected_bytes = encode_profile_json(&Value::Object(map))?;
        let _ = parse_profile_repo_json(
            home,
            std::str::from_utf8(&expected_bytes).map_err(|e| e.to_string())?,
        )?;
        let actual_bytes = fs::read(&path).unwrap_or_default();
        if !path.is_file() || actual_bytes != expected_bytes {
            return Err(dirty_profile_error(&root));
        }
        commit_profile_json_at(&root, &message)?;
        return Ok(true);
    }

    let previous = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let prev_text = String::from_utf8(previous.clone()).map_err(|e| e.to_string())?;
    let loaded = parse_profile_repo_json(home, &prev_text)?;
    let Value::Object(mut map) = loaded.raw else {
        return Err("profile.json의 최상위는 객체여야 한다.".to_string());
    };
    let Some(message) = change(&mut map)? else {
        return Ok(false);
    };
    let next_bytes = encode_profile_json(&Value::Object(map))?;
    let _ = parse_profile_repo_json(
        home,
        std::str::from_utf8(&next_bytes).map_err(|e| e.to_string())?,
    )?;
    write_atomic_bytes(&path, &next_bytes, false)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if let Err(err) = commit_profile_json_at(&root, &message) {
        let _ = write_atomic_bytes(&path, &previous, false);
        let _ = run_profile_git_at(&root, &["reset", "-q", "--", "profile.json"], None);
        return Err(err);
    }
    Ok(true)
}

/// 새 에이전트를 `agents` 끝에 추가하고(`removed_agents` 제외) 커밋한다 (`profile_repo.py:merge_agents`).
pub fn merge_agents_at(home: &Path, found: &[AgentId]) -> Result<Vec<AgentId>, String> {
    let mut added = Vec::new();
    update_profile_at(home, |map| {
        let current: Vec<AgentId> = map
            .get("agents")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().and_then(AgentId::parse))
            .collect();
        let removed: BTreeSet<AgentId> = map
            .get("removed_agents")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().and_then(AgentId::parse))
            .collect();
        added.clear();
        for &a in found {
            if !current.contains(&a) && !removed.contains(&a) && !added.contains(&a) {
                added.push(a);
            }
        }
        if added.is_empty() {
            return Ok(None);
        }
        let mut merged = current;
        merged.extend_from_slice(&added);
        map.insert(
            "agents".to_string(),
            Value::Array(
                merged
                    .iter()
                    .map(|a| Value::String(a.as_str().to_string()))
                    .collect(),
            ),
        );
        let names: Vec<&str> = added.iter().map(|a| a.as_str()).collect();
        Ok(Some(format!("clew init: agents 추가 {}", names.join(", "))))
    })?;
    Ok(added)
}

/// `orca` 키를 켜고 선택적으로 `vault`를 기록해 커밋한다 (`profile_repo.py:set_orca`).
pub fn set_orca_at(home: &Path, vault: Option<&str>) -> Result<bool, String> {
    if let Some(v) = vault {
        let v_path = Path::new(v);
        if !v_path.is_absolute() {
            return Err(format!("볼트 경로는 절대 경로여야 한다: {v}"));
        }
        if let Some(conflict) = vault_conflict_at(home, v_path) {
            return Err(conflict);
        }
    }
    update_profile_at(home, |map| {
        let mut orca = map
            .get("orca")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(v) = vault {
            orca.insert("vault".to_string(), Value::String(v.to_string()));
        }
        if map.get("orca").and_then(Value::as_object) == Some(&orca) {
            return Ok(None);
        }
        map.insert("orca".to_string(), Value::Object(orca));
        Ok(Some("clew init: orca 설정".to_string()))
    })
}

pub fn set_orca_roles_at(home: &Path, roles: &BTreeMap<String, String>) -> Result<bool, String> {
    for key in roles.keys() {
        if !ORCA_ROLES.contains(&key.as_str()) {
            return Err(format!("알 수 없는 orca 역할: {key}"));
        }
    }
    update_profile_at(home, |map| {
        let mut orca = map
            .get("orca")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if roles.is_empty() {
            orca.remove("roles");
        } else {
            let mut r_obj = Map::new();
            for &rk in ORCA_ROLES {
                if let Some(val) = roles.get(rk) {
                    r_obj.insert(rk.to_string(), Value::String(val.clone()));
                }
            }
            orca.insert("roles".to_string(), Value::Object(r_obj));
        }
        if map.get("orca").and_then(Value::as_object) == Some(&orca) {
            return Ok(None);
        }
        map.insert("orca".to_string(), Value::Object(orca));
        Ok(Some("clew init: orca 역할 설정".to_string()))
    })
}

pub fn check_extra_names(names: &[String]) -> Result<(), String> {
    let unknown: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !EXTRA_NAMES.contains(n))
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "알 수 없는 선택 기능: {} (가능: {})",
            unknown.join(", "),
            EXTRA_NAMES.join(", ")
        ))
    }
}

pub fn compute_next_extras(current: &[String], add: &[String], drop: &[String]) -> Vec<String> {
    let mut out: Vec<String> = current
        .iter()
        .filter(|x| !drop.contains(x))
        .cloned()
        .collect();
    for a in add {
        if !drop.contains(a) && !out.contains(a) {
            out.push(a.clone());
        }
    }
    out
}

pub fn set_extras_at(home: &Path, add: &[String], drop: &[String]) -> Result<bool, String> {
    check_extra_names(add)?;
    check_extra_names(drop)?;
    update_profile_at(home, |map| {
        let raw_list: Vec<String> = match map.get("extras") {
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            Some(_) => Vec::new(),
            None => DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect(),
        };
        let (known, unknown) = split_known_extras(&raw_list);
        let mut next = compute_next_extras(&known, add, drop);
        if next == known {
            return Ok(None);
        }
        let msg_list = if next.is_empty() {
            "없음".to_string()
        } else {
            next.join(", ")
        };
        if map.get("extras").is_some_and(Value::is_array) {
            next.extend(unknown);
        }
        map.insert(
            "extras".to_string(),
            Value::Array(next.into_iter().map(Value::String).collect()),
        );
        Ok(Some(format!("clew init: extras {msg_list}")))
    })
}

fn safety_rank(mode: SafetyMode) -> u8 {
    match mode {
        SafetyMode::Off => 0,
        SafetyMode::Warn => 1,
        SafetyMode::Deny => 2,
    }
}

/// `safety_gate_mode`를 잠금 안에서 재검증(하향 시 등급 2 `Approval` 필수)한 뒤 `profile.json`에 커밋한다 (V5-17).
pub fn set_safety_gate_mode_at(
    home: &Path,
    mode: SafetyMode,
    approval: &Approval,
) -> Result<bool, String> {
    let _held =
        lock::acquire(Some(&home.join(".clew").join("clew.lock"))).map_err(|e| e.to_string())?;
    let default_mode = Policy::from_embedded()
        .map(|p| p.safety.default_mode)
        .unwrap_or(SafetyMode::Deny);
    let mode_str = match mode {
        SafetyMode::Off => "off",
        SafetyMode::Warn => "warn",
        SafetyMode::Deny => "deny",
    };
    update_profile_at(home, |map| {
        let current = map
            .get("safety_gate_mode")
            .and_then(Value::as_str)
            .and_then(parse_mode_str)
            .unwrap_or(default_mode);
        if safety_rank(mode) < safety_rank(current) && approval.tier() < ApprovalTier::Tier2 {
            return Err(format!(
                "safety_gate_mode 하향({mode_str})에는 등급 2 승인이 필요하다 (받은 등급: {})",
                approval.tier().as_u8()
            ));
        }
        if map.get("safety_gate_mode").and_then(Value::as_str) == Some(mode_str) {
            return Ok(None);
        }
        map.insert(
            "safety_gate_mode".to_string(),
            Value::String(mode_str.to_string()),
        );
        Ok(Some(format!("clew mode safety: {mode_str}")))
    })
}

/// 사용자 프리셋(`modes.<name>`)을 `profile.json`에 기록해 커밋한다 (`clew lens save` · `mode` 통합, V5-06 ①).
pub fn set_custom_mode_at(home: &Path, name: &str, skills: &[String]) -> Result<bool, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || RESERVED_MODE_NAMES.contains(&trimmed) {
        return Err(format!("유효하지 않은 모드 프리셋 이름: {name}"));
    }
    update_profile_at(home, |map| {
        let mut modes_obj = map
            .get("modes")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let next_arr = Value::Array(
            skills
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .map(Value::String)
                .collect(),
        );
        if modes_obj.get(trimmed) == Some(&next_arr) {
            return Ok(None);
        }
        modes_obj.insert(trimmed.to_string(), next_arr);
        map.insert("modes".to_string(), Value::Object(modes_obj));
        Ok(Some(format!("clew mode: 프리셋 저장 {trimmed}")))
    })
}
