//! `~/.clew/profile/profile.json` 읽기 · 검증 및 git 배치 읽기 재수출 (`clew/core/profile_repo.py` 대응, V4-03).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_contracts::serde_json::{self, Value};
use clew_contracts::{AgentId, SafetyMode, DEFAULT_EXTRAS, ORCA_ROLES};

use crate::atomic::{is_link, strip_bom};
use crate::paths::{home_dir, resolve_existing_or_lexical};
use crate::profile::{parse_mode_str, split_known_extras};
use crate::py_err::format_python_json_decode_error;
use crate::region::has_marker;

pub use crate::profile_git::{
    git_at_raw, list_head_tree_names_at, parse_cat_file_batch_output, read_head_blobs_batch_at,
    run_profile_git_at, GitError, HeadBlobError, PROFILE_GIT_TIMEOUT,
};
pub use crate::profile_repo_write::{
    check_extra_names, compute_next_extras, encode_profile_json, init_profile_at, merge_agents_at,
    set_custom_mode_at, set_extras_at, set_orca_at, set_orca_roles_at, set_safety_gate_mode_at,
    update_profile_at, RESERVED_MODE_NAMES,
};

const VAULT_MAX_CHARS: usize = 500;
const ROLE_MAX_CHARS: usize = 80;

#[derive(Debug)]
pub enum ProfileRepoError {
    MissingFile(PathBuf),
    Io { path: PathBuf, error: io::Error },
    Invalid(String),
}

impl fmt::Display for ProfileRepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFile(p) => write!(f, "파일이 없다 ({})", p.display()),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Invalid(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ProfileRepoError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedProfile {
    pub agents: Vec<AgentId>,
    pub removed_agents: Vec<AgentId>,
    pub language: String,
    pub compact: bool,
    pub safety_gate_mode: Option<SafetyMode>,
    pub extras: Option<Vec<String>>,
    pub orca_present: bool,
    pub orca_vault: Option<String>,
    pub orca_roles: BTreeMap<String, String>,
    /// `profile.json`의 사용자 정의 `modes` (선언 순서 유지).
    pub custom_modes: Vec<(String, Vec<String>)>,
    pub raw: Value,
}

impl LoadedProfile {
    pub fn known_extras(&self) -> Vec<String> {
        match &self.extras {
            Some(items) => split_known_extras(items).0,
            None => DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    pub fn has_clew_sh_extra(&self) -> bool {
        self.extras
            .as_ref()
            .is_some_and(|items| items.iter().any(|x| x == "clew-sh"))
    }
}

fn is_python_printable(text: &str) -> bool {
    text.chars().all(|ch| {
        !ch.is_control()
            && !matches!(
                ch,
                '\u{2028}'
                    | '\u{2029}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            )
    })
}

fn check_printable_field(
    name: &str,
    val: Option<&Value>,
    max_len: usize,
) -> Result<String, String> {
    let Some(s) = val.and_then(Value::as_str) else {
        return Err(format!(
            "profile.json의 {name}은 출력 가능한 글자 1 ~ {max_len}자 문자열이어야 한다."
        ));
    };
    let len = s.chars().count();
    if !(1..=max_len).contains(&len) || !is_python_printable(s) {
        return Err(format!(
            "profile.json의 {name}은 출력 가능한 글자 1 ~ {max_len}자 문자열이어야 한다."
        ));
    }
    if has_marker(s) {
        return Err(format!(
            "profile.json의 {name}에 관리 구간 마커 문자열이 있다."
        ));
    }
    Ok(s.to_string())
}

fn same_path_ci(a: &Path, b: &Path) -> bool {
    let ca = resolve_existing_or_lexical(a).unwrap_or_else(|| a.to_path_buf());
    let cb = resolve_existing_or_lexical(b).unwrap_or_else(|| b.to_path_buf());
    if cfg!(windows) {
        ca.to_string_lossy()
            .replace('/', "\\")
            .eq_ignore_ascii_case(&cb.to_string_lossy().replace('/', "\\"))
    } else {
        ca == cb
    }
}

pub fn vault_conflict_at(home: &Path, vault: &Path) -> Option<String> {
    if same_path_ci(vault, home) {
        return Some("HOME 폴더는 볼트가 될 수 없다".to_string());
    }
    let vault_agents_md = vault.join("AGENTS.md");
    for agent in AgentId::ALL {
        let global = match agent {
            AgentId::Claude => home.join(".claude").join("CLAUDE.md"),
            AgentId::Codex => home.join(".codex").join("AGENTS.md"),
            AgentId::Antigravity => home.join(".gemini").join("config").join("GEMINI.md"),
        };
        if same_path_ci(&vault_agents_md, &global) {
            return Some(format!(
                "{}는 {} 전역 파일과 같은 파일이다",
                vault_agents_md.display(),
                agent.as_str()
            ));
        }
    }
    None
}

fn parse_agent_list(val: Option<&Value>, field: &str) -> Result<Vec<AgentId>, String> {
    let err_msg = || {
        format!("profile.json의 {field}는 ['claude', 'codex', 'antigravity']의 목록이어야 한다.")
    };
    let Some(arr) = val.and_then(Value::as_array) else {
        return Err(err_msg());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(agent) = item.as_str().and_then(AgentId::parse) else {
            return Err(err_msg());
        };
        out.push(agent);
    }
    Ok(out)
}

/// `clew/core/profile_repo.py:_parse_profile`과 동일한 검증 규칙으로 `profile.json`을 해석한다.
pub fn parse_profile_repo_json(home: &Path, raw_text: &str) -> Result<LoadedProfile, String> {
    let stripped = strip_bom(raw_text);
    let val: Value = serde_json::from_str(stripped)
        .map_err(|e| format_python_json_decode_error(stripped, &e))?;
    let Some(obj) = val.as_object() else {
        return Err("profile.json의 최상위는 객체여야 한다.".to_string());
    };

    let agents = parse_agent_list(obj.get("agents"), "agents")?;
    let removed_agents = match obj.get("removed_agents") {
        Some(v) => parse_agent_list(Some(v), "removed_agents")?,
        None => Vec::new(),
    };

    let language = match obj.get("language") {
        None => "ko".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err("profile.json의 language는 문자열이어야 한다.".to_string()),
    };

    let compact = match obj.get("compact") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("profile.json의 compact는 불리언이어야 한다.".to_string()),
    };

    let safety_gate_mode = match obj.get("safety_gate_mode") {
        None => None,
        Some(Value::String(s)) if matches!(s.as_str(), "warn" | "deny" | "off") => {
            parse_mode_str(s)
        }
        Some(_) => {
            return Err(
                "profile.json의 safety_gate_mode는 warn | deny | off 중 하나여야 한다.".to_string(),
            )
        }
    };

    let mut orca_present = false;
    let mut orca_vault = None;
    let mut orca_roles = BTreeMap::new();
    if let Some(orca_val) = obj.get("orca") {
        orca_present = true;
        let Some(orca_obj) = orca_val.as_object() else {
            return Err("profile.json의 orca는 vault · roles만 가진 객체여야 한다.".to_string());
        };
        if orca_obj.keys().any(|k| k != "vault" && k != "roles") {
            return Err("profile.json의 orca는 vault · roles만 가진 객체여야 한다.".to_string());
        }
        if let Some(v_val) = orca_obj.get("vault") {
            let v_str = check_printable_field("orca.vault", Some(v_val), VAULT_MAX_CHARS)?;
            let v_path = Path::new(&v_str);
            if !v_path.is_absolute() {
                return Err("profile.json의 orca.vault는 절대 경로여야 한다.".to_string());
            }
            if let Some(conflict) = vault_conflict_at(home, v_path) {
                return Err(format!("profile.json의 orca.vault: {conflict}"));
            }
            orca_vault = Some(v_str);
        }
        if let Some(r_val) = orca_obj.get("roles") {
            let Some(r_obj) = r_val.as_object() else {
                return Err(
                    "profile.json의 orca.roles의 역할은 ['총괄', '설계 · 조사', '구현', '리뷰 · 통합 검증', '화면 검증'] 중 하나여야 한다."
                        .to_string(),
                );
            };
            for (role_key, role_target) in r_obj {
                if !ORCA_ROLES.contains(&role_key.as_str()) {
                    return Err(
                        "profile.json의 orca.roles의 역할은 ['총괄', '설계 · 조사', '구현', '리뷰 · 통합 검증', '화면 검증'] 중 하나여야 한다."
                            .to_string(),
                    );
                }
                let checked = check_printable_field(
                    &format!("orca.roles.{role_key}"),
                    Some(role_target),
                    ROLE_MAX_CHARS,
                )?;
                orca_roles.insert(role_key.clone(), checked);
            }
        }
    }

    let extras = obj.get("extras").map(|v| {
        v.as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    });

    let mut custom_modes = Vec::new();
    if let Some(modes_obj) = obj.get("modes").and_then(Value::as_object) {
        for (m_name, m_items) in modes_obj {
            if !m_name.is_empty() && m_name != "all" {
                if let Some(arr) = m_items.as_array() {
                    let clean: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    custom_modes.push((m_name.clone(), clean));
                }
            }
        }
    }

    Ok(LoadedProfile {
        agents,
        removed_agents,
        language,
        compact,
        safety_gate_mode,
        extras,
        orca_present,
        orca_vault,
        orca_roles,
        custom_modes,
        raw: val,
    })
}

pub fn read_profile_repo_at(home: &Path) -> Result<LoadedProfile, ProfileRepoError> {
    let path = home.join(".clew").join("profile").join("profile.json");
    if is_link(&path) {
        return Err(ProfileRepoError::Io {
            path: path.clone(),
            error: io::Error::new(io::ErrorKind::InvalidInput, "profile.json이 링크다"),
        });
    }
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(ProfileRepoError::MissingFile(path))
        }
        Err(err) => return Err(ProfileRepoError::Io { path, error: err }),
    };
    let text = String::from_utf8(bytes)
        .map_err(|e| ProfileRepoError::Invalid(format!("UTF-8 디코딩 오류: {e}")))?;
    parse_profile_repo_json(home, &text).map_err(ProfileRepoError::Invalid)
}

pub fn read_profile_repo() -> Result<LoadedProfile, ProfileRepoError> {
    read_profile_repo_at(&home_dir())
}

fn agent_label(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude => "Claude",
        AgentId::Codex => "Codex",
        AgentId::Antigravity => "Antigravity",
    }
}

/// 메인 에이전트 기준 5개 역할 배정표를 생성한다 (`profile_repo.py:build_roles_for_main`).
pub fn build_roles_for_main(
    main_agent: AgentId,
    available_agents: &[AgentId],
) -> BTreeMap<String, String> {
    let mut present: BTreeSet<AgentId> = available_agents.iter().copied().collect();
    present.insert(main_agent);
    let main_lbl = agent_label(main_agent);
    let chain = |order: &[AgentId]| -> String {
        order
            .iter()
            .filter(|a| present.contains(a))
            .map(|&a| agent_label(a))
            .collect::<Vec<_>>()
            .join(" → ")
    };
    let first_in = |order: &[AgentId]| -> Option<&'static str> {
        order
            .iter()
            .find(|a| present.contains(a))
            .map(|&a| agent_label(a))
    };

    let (design, impl_role, review_others, screen) = match main_agent {
        AgentId::Claude => {
            let dh = first_in(&[AgentId::Antigravity, AgentId::Codex]);
            let d = dh.map_or_else(|| main_lbl.to_string(), |h| format!("{main_lbl} → {h}"));
            let ih = first_in(&[AgentId::Codex, AgentId::Antigravity]);
            let im = ih.map_or_else(|| main_lbl.to_string(), |h| format!("{main_lbl} → {h}"));
            let ro: Vec<&str> = [AgentId::Antigravity, AgentId::Codex]
                .into_iter()
                .filter(|a| present.contains(a))
                .map(agent_label)
                .collect();
            let sc = first_in(&[AgentId::Antigravity, AgentId::Codex, AgentId::Claude])
                .unwrap_or(main_lbl)
                .to_string();
            (d, im, ro, sc)
        }
        AgentId::Antigravity => {
            let dh = first_in(&[AgentId::Claude, AgentId::Codex]);
            let d = dh.map_or_else(|| main_lbl.to_string(), |h| format!("{main_lbl} → {h}"));
            let im = chain(&[AgentId::Antigravity, AgentId::Codex, AgentId::Claude]);
            let ro: Vec<&str> = [AgentId::Claude, AgentId::Codex]
                .into_iter()
                .filter(|a| present.contains(a))
                .map(agent_label)
                .collect();
            let sc = chain(&[AgentId::Antigravity, AgentId::Codex]);
            (d, im, ro, sc)
        }
        AgentId::Codex => {
            let dh = first_in(&[AgentId::Claude, AgentId::Antigravity]);
            let d = dh.map_or_else(|| main_lbl.to_string(), |h| format!("{main_lbl} → {h}"));
            let ih = first_in(&[AgentId::Claude, AgentId::Antigravity]);
            let im = ih.map_or_else(|| main_lbl.to_string(), |h| format!("{main_lbl} → {h}"));
            let ro: Vec<&str> = [AgentId::Claude, AgentId::Antigravity]
                .into_iter()
                .filter(|a| present.contains(a))
                .map(agent_label)
                .collect();
            let sc = chain(&[AgentId::Antigravity, AgentId::Codex]);
            (d, im, ro, sc)
        }
    };
    let review = match review_others.as_slice() {
        [] => main_lbl.to_string(),
        [only] => format!("{only} (구현자 외)"),
        _ => format!("{} (구현자 외)", review_others.join(" 또는 ")),
    };
    let mut roles = BTreeMap::new();
    roles.insert("총괄".to_string(), main_lbl.to_string());
    roles.insert("설계 · 조사".to_string(), design);
    roles.insert("구현".to_string(), impl_role);
    roles.insert("리뷰 · 통합 검증".to_string(), review);
    roles.insert("화면 검증".to_string(), screen);
    roles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_profile_json_and_rejects_home_vault_conflict() {
        let home = std::env::temp_dir().join(format!("clew-kern-pjson-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();

        let ok = parse_profile_repo_json(
            &home,
            r#"{"agents":["claude","codex"],"language":"ko","compact":true,"modes":{"my":["spec"]}}"#,
        )
        .unwrap();
        assert_eq!(ok.agents, vec![AgentId::Claude, AgentId::Codex]);
        assert!(ok.compact);
        assert_eq!(
            ok.custom_modes,
            vec![("my".to_string(), vec!["spec".to_string()])]
        );

        let bad_vault = format!(
            r#"{{"agents":["claude"],"orca":{{"vault":{:?}}}}}"#,
            home.to_string_lossy()
        );
        assert!(parse_profile_repo_json(&home, &bad_vault).is_err());

        let _ = fs::remove_dir_all(&home);
    }
}
