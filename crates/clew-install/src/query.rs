//! `install` · `extras` · `shim` 조회 함수 및 `shadowing_clew_command` 이름 충돌 탐지
//! (`clew/core/install.py` · `clew/core/extras.py` · `clew/core/shim.py` · `clew/core/paths.py:extra_claude_settings` 읽기 대응, V4-09).

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_defs_dir_at, agent_event_commands, bin_dir_at, codex_rules_status, codex_rules_target_at,
    global_instruction_file_at, hook_settings_file_at, is_clew_agent_def_file,
    is_clew_hook_command, orca_profile_settings_at, CodexRulesStatus,
};
use clew_contracts::AgentId;
use clew_kernel::atomic::is_link;
use clew_kernel::paths::{home_dir, resolve_existing_or_lexical};
use clew_kernel::profile_repo::read_profile_repo_at;

use crate::agent_defs::agent_def_names;
use crate::shim_write::{is_clew_run_py_text, is_clew_shim_bytes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipCode {
    NoAgent,
    UserFile,
    Language,
    UserHook,
}

/// 설정 폴더가 존재하는 에이전트 목록 (`install.py:detect_agents`).
pub fn detect_agents_at(home: &Path) -> Vec<AgentId> {
    AgentId::ALL
        .into_iter()
        .filter(|&a| {
            global_instruction_file_at(home, a)
                .parent()
                .is_some_and(Path::is_dir)
        })
        .collect()
}

/// `profile.json`의 언어(없거나 읽지 못하면 기본 `"ko"`, `extras.py:profile_language`).
pub fn profile_language_at(home: &Path) -> String {
    read_profile_repo_at(home)
        .map(|p| p.language)
        .unwrap_or_else(|_| "ko".to_string())
}

fn skip_reason_with_code_at(
    home: &Path,
    name: &str,
    agents: &[AgentId],
    language: &str,
) -> Option<(SkipCode, String)> {
    if name == "codex-rules" {
        if !agents.contains(&AgentId::Codex) {
            return Some((SkipCode::NoAgent, "codex가 설치 대상이 아니다".to_string()));
        }
        let target = codex_rules_target_at(home);
        if codex_rules_status(&target) == CodexRulesStatus::User {
            return Some((
                SkipCode::UserFile,
                format!(
                    "clew가 만든 파일이 아닌 같은 이름의 파일이 있다 ({})",
                    target.display()
                ),
            ));
        }
        return None;
    }

    let hook = clew_agents::extra_hook_spec(name)?;
    if !agents.contains(&hook.agent) {
        return Some((
            SkipCode::NoAgent,
            format!("{}가 설치 대상이 아니다", hook.agent.as_str()),
        ));
    }
    if name == "reply-guard" && language != "ko" {
        return Some((
            SkipCode::Language,
            format!("언어 {language}은 지원하지 않는다"),
        ));
    }
    let settings = hook_settings_file_at(home, hook.agent);
    for (_, command) in agent_event_commands(&settings, hook.agent, &[hook.event.as_str()]) {
        if command.contains(&hook.marker) && !is_clew_hook_command(&command) {
            return Some((
                SkipCode::UserHook,
                format!("같은 기능의 사용자 훅이 있다 ({})", hook.event),
            ));
        }
    }
    None
}

/// 선택 기능을 설치하지 않고 건너뛰는 이유 (`extras.py:extra_skip_reason`).
pub fn extra_skip_reason_at(
    home: &Path,
    name: &str,
    agents: &[AgentId],
    language: &str,
) -> Option<String> {
    skip_reason_with_code_at(home, name, agents, language).map(|(_, msg)| msg)
}

pub fn split_extras_at(
    home: &Path,
    extras: &[String],
    agents: &[AgentId],
    language: &str,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut active = Vec::new();
    let mut skipped = Vec::new();
    for name in extras {
        if let Some(reason) = extra_skip_reason_at(home, name, agents, language) {
            skipped.push((name.clone(), reason));
        } else {
            active.push(name.clone());
        }
    }
    (active, skipped)
}

pub fn is_quiet_skip_at(home: &Path, name: &str, agents: &[AgentId], language: &str) -> bool {
    name == "codex-rules"
        && matches!(
            skip_reason_with_code_at(home, name, agents, language),
            Some((SkipCode::NoAgent, _))
        )
}

/// 현재 존재하는 clew 소유 선택 파일(Codex 규칙 · 에이전트 정의) 목록 (`extras.py:clew_files`).
pub fn clew_files_at(home: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let rules_target = codex_rules_target_at(home);
    if codex_rules_status(&rules_target) == CodexRulesStatus::Clew {
        found.push(rules_target);
    }
    for agent in AgentId::ALL {
        let folder = agent_defs_dir_at(home, agent);
        for name in agent_def_names(agent)? {
            let candidate = folder.join(name);
            if is_clew_agent_def_file(&candidate) {
                found.push(candidate);
            }
        }
    }
    Ok(found)
}

pub fn shim_file_at(home: &Path) -> PathBuf {
    let name = if cfg!(windows) { "clew.cmd" } else { "clew" };
    bin_dir_at(home).join(name)
}

pub fn run_file_at(home: &Path) -> PathBuf {
    bin_dir_at(home).join("run.py")
}

/// 현재 또는 이전 판의 clew가 만든 Windows(`clew.cmd`) · POSIX(`clew`) shim인지 판별한다 (`shim.py:is_clew_shim`).
pub fn is_clew_shim(path: &Path) -> bool {
    if is_link(path) || path.parent().is_some_and(is_link) {
        return false;
    }
    fs::read(path).is_ok_and(|raw| is_clew_shim_bytes(&raw))
}

/// 현재 또는 이전 판의 clew가 만든 `run.py`인지 판별한다 (`shim.py:is_clew_run_py`).
pub fn is_clew_run_py(path: &Path) -> bool {
    if is_link(path) || path.parent().is_some_and(is_link) {
        return false;
    }
    fs::read_to_string(path).is_ok_and(|text| is_clew_run_py_text(&text))
}

fn norm_dir_key(dir: &str) -> String {
    let trimmed = dir.trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        trimmed.replace('/', "\\").to_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if cfg!(windows) && chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + rel_end;
                let var_name: String = chars[i + 1..end].iter().collect();
                if !var_name.is_empty() {
                    if let Ok(val) = env::var(&var_name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        } else if chars[i] == '$' && chars.get(i + 1) == Some(&'{') {
            if let Some(rel_end) = chars[i + 2..].iter().position(|&c| c == '}') {
                let end = i + 2 + rel_end;
                let var_name: String = chars[i + 2..end].iter().collect();
                if let Ok(val) = env::var(&var_name) {
                    out.push_str(&val);
                }
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file() && fs::metadata(path).is_ok_and(|m| (m.permissions().mode() & 0o111) != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// `PATH`에서 `~/.clew/bin`보다 앞쪽에 다른 `clew` 실행 파일이 있으면 그 경로를 돌려준다
/// (`clew/core/install.py:shadowing_clew_command`, V4-09).
pub fn shadowing_clew_command_with(
    home: &Path,
    path_env: &str,
    user_path: Option<&str>,
) -> Option<PathBuf> {
    let shim_dir = bin_dir_at(home).to_string_lossy().into_owned();
    let shim_key = norm_dir_key(&shim_dir);
    let sep = if cfg!(windows) { ';' } else { ':' };

    let mut parts: Vec<&str> = path_env.split(sep).filter(|p| !p.is_empty()).collect();
    if let Some(up) = user_path {
        parts.extend(up.split(sep).filter(|p| !p.is_empty()));
    }

    let exts: &[&str] = if cfg!(windows) {
        &[".cmd", ".exe", ".bat", ".com"]
    } else {
        &[""]
    };

    let mut seen = HashSet::new();
    for folder in parts {
        let key = norm_dir_key(folder);
        if key == shim_key {
            break;
        }
        if !seen.insert(key) {
            continue;
        }
        let expanded = expand_env_vars(folder);
        let base = Path::new(&expanded);
        if !base.is_dir() {
            continue;
        }
        for ext in exts {
            let candidate = base.join(format!("clew{ext}"));
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn shadowing_clew_command_at(home: &Path, user_path: Option<&str>) -> Option<PathBuf> {
    let path_env = env::var("PATH").unwrap_or_default();
    shadowing_clew_command_with(home, &path_env, user_path)
}

pub fn shadowing_clew_command(user_path: Option<&str>) -> Option<PathBuf> {
    shadowing_clew_command_at(&home_dir(), user_path)
}

/// 격리된 임시 `home`(`is_temp_home_for`)일 때는 호스트 OS의 기존 설치본이 섞이지 않도록
/// OS 임시 루트 아래 `PATH` 항목만 검사하고, 실환경 `home`에서는 전체 `PATH`를 검사한다 (V4-13).
pub fn isolated_shadowing_clew_command_at(home: &Path, raw_path_env: &str) -> Option<PathBuf> {
    use clew_kernel::atomic::is_inside;
    use clew_kernel::paths::is_temp_home_for;
    if !is_temp_home_for(home, &[home]) {
        return shadowing_clew_command_with(home, raw_path_env, None);
    }
    let scope_root = match home.parent() {
        Some(parent) if is_temp_home_for(parent, &[parent]) => parent,
        _ => home,
    };
    let sep = if cfg!(windows) { ';' } else { ':' };
    let join_sep = if cfg!(windows) { ";" } else { ":" };
    let filtered: Vec<&str> = raw_path_env
        .split(sep)
        .filter(|p| !p.is_empty())
        .filter(|p| {
            let expanded = expand_env_vars(p);
            let dir = Path::new(&expanded);
            is_inside(dir, scope_root)
        })
        .collect();
    shadowing_clew_command_with(home, &filtered.join(join_sep), None)
}

/// `home == home_dir()`일 때는 OS 환경 변수(`APPDATA` · `XDG_CONFIG_HOME`) 기반 `orca_profile_settings_at`을 쓰고,
/// 인프로세스 단위 시험처럼 격리된 임시 `home`이 주어졌을 때는 `home` 내부 하위 경로만 조회해 호스트 `%APPDATA%` 오염을 막는다.
pub fn isolated_orca_profile_settings_at(home: &Path) -> Vec<PathBuf> {
    if home == home_dir() {
        return orca_profile_settings_at(home);
    }
    let root = if cfg!(windows) {
        home.join("AppData")
            .join("Roaming")
            .join("orca")
            .join("claude-profiles")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("orca")
            .join("claude-profiles")
    } else {
        home.join(".config").join("orca").join("claude-profiles")
    };
    if !root.is_dir() || is_link(&root) {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path().join("home").join("settings.json"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found
}

/// Orca 밖 `CLAUDE_CONFIG_DIR`의 `settings.json` 경로 (`paths.py:extra_claude_settings`).
pub fn extra_claude_settings_at(
    home: &Path,
    claude_config_dir_env: Option<&str>,
) -> Option<PathBuf> {
    let folder = claude_config_dir_env.filter(|s| !s.is_empty())?;
    let folder_path = Path::new(folder);
    let candidate = folder_path.join("settings.json");
    if !candidate.is_file() {
        return None;
    }
    let home_claude = home.join(".claude");
    let norm = |p: &Path| -> String {
        let r = resolve_existing_or_lexical(p).unwrap_or_else(|| p.to_path_buf());
        if cfg!(windows) {
            r.to_string_lossy().replace('/', "\\").to_lowercase()
        } else {
            r.to_string_lossy().into_owned()
        }
    };
    if norm(folder_path) == norm(&home_claude) {
        return None;
    }
    let cand_norm = norm(&candidate);
    let known_orca = isolated_orca_profile_settings_at(home);
    if known_orca.iter().any(|p| norm(p) == cand_norm) {
        return None;
    }
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_shadowing_clew_command_before_bin_and_ignores_after_bin() {
        let dir = env::temp_dir().join(format!("clew-inst-shadow-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let early = dir.join("early");
        let late = dir.join("late");
        fs::create_dir_all(bin_dir_at(&home)).unwrap();
        fs::create_dir_all(&early).unwrap();
        fs::create_dir_all(&late).unwrap();

        let rogue = early.join(if cfg!(windows) { "clew.exe" } else { "clew" });
        fs::write(&rogue, b"rogue").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&rogue, fs::Permissions::from_mode(0o755)).unwrap();
        }

        let sep = if cfg!(windows) { ';' } else { ':' };
        let path_shadowed = format!(
            "{}{sep}{}{sep}{}",
            early.display(),
            bin_dir_at(&home).display(),
            late.display()
        );
        assert_eq!(
            shadowing_clew_command_with(&home, &path_shadowed, None),
            Some(rogue.clone())
        );

        let path_clean = format!("{}{sep}{}", bin_dir_at(&home).display(), early.display());
        assert_eq!(shadowing_clew_command_with(&home, &path_clean, None), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
