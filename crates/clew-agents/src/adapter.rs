//! 에이전트별 경로 · 소유 표시 판별 · 어댑터 마크다운 템플릿 조회 (`clew/core/adapters.py` ·
//! `clew/core/extras.py` · `clew/core/agent_defs.py` · `clew/core/paths.py` 읽기 대응, V4-04).

#[cfg(not(target_os = "macos"))]
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::AgentId;
use clew_kernel::atomic::is_link;
use clew_kernel::paths::{home_dir, resolve_existing_or_lexical};
use clew_kernel::settings_edit::read_hook_event_commands;

const SKILL_OWNER_MARK: &[u8] = b"<!-- clew-skill -->";
const CODEX_RULES_MARK: &[u8] = b"# clew-rules";
const AGENT_DEF_MARK_MD: &str = "<!-- clew-agent -->";
const AGENT_DEF_MARK_TOML: &str = "# clew-agent";
const ORCA_PROFILES_FOLDER: &str = "claude-profiles";

const CLAUDE_ADAPTER_MD: &str = include_str!("../templates/claude/10_claude.md");
const CODEX_ADAPTER_MD: &str = include_str!("../templates/codex/10_codex.md");
const ANTIGRAVITY_ADAPTER_MD: &str = include_str!("../templates/antigravity/10_antigravity.md");
const ORCA_ADAPTER_MD: &str = include_str!("../templates/orca/10_orca.md");
const ORCA_VAULT_ADAPTER_MD: &str = include_str!("../templates/orca/vault/10_vault.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexRulesStatus {
    Missing,
    Clew,
    User,
}

impl CodexRulesStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Clew => "clew",
            Self::User => "user",
        }
    }
}

pub const fn verification_status(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude => "검증됨",
        AgentId::Codex => "미검증",
        AgentId::Antigravity => "검증됨",
    }
}

pub fn adapter_fragments(agent: AgentId) -> &'static [&'static str] {
    match agent {
        AgentId::Claude => &[CLAUDE_ADAPTER_MD],
        AgentId::Codex => &[CODEX_ADAPTER_MD],
        AgentId::Antigravity => &[ANTIGRAVITY_ADAPTER_MD],
    }
}

pub fn orca_fragments() -> &'static [&'static str] {
    &[ORCA_ADAPTER_MD]
}

pub fn orca_vault_fragments() -> &'static [&'static str] {
    &[ORCA_VAULT_ADAPTER_MD]
}

pub fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

pub fn bin_dir_at(home: &Path) -> PathBuf {
    home.join(".clew").join("bin")
}

pub fn clew_bin_file_at(home: &Path) -> PathBuf {
    bin_dir_at(home).join(exe_name("clew"))
}

pub fn hook_bin_file_at(home: &Path) -> PathBuf {
    bin_dir_at(home).join(exe_name("clew-hook"))
}

pub fn clew_sh_bin_file_at(home: &Path) -> PathBuf {
    bin_dir_at(home).join(exe_name("clew-sh"))
}

pub fn global_instruction_file_at(home: &Path, agent: AgentId) -> PathBuf {
    match agent {
        AgentId::Claude => home.join(".claude").join("CLAUDE.md"),
        AgentId::Codex => home.join(".codex").join("AGENTS.md"),
        AgentId::Antigravity => home.join(".gemini").join("config").join("GEMINI.md"),
    }
}

pub fn hook_settings_file_at(home: &Path, agent: AgentId) -> PathBuf {
    let file_name = match agent {
        AgentId::Claude => "settings.json",
        AgentId::Codex | AgentId::Antigravity => "hooks.json",
    };
    global_instruction_file_at(home, agent).with_file_name(file_name)
}

pub fn skills_dir_at(home: &Path, agent: AgentId) -> PathBuf {
    match agent {
        AgentId::Claude => home.join(".claude").join("skills"),
        AgentId::Codex => home.join(".agents").join("skills"),
        AgentId::Antigravity => home.join(".gemini").join("config").join("skills"),
    }
}

pub fn evolve_skill_dir_at(home: &Path, agent: AgentId) -> PathBuf {
    skills_dir_at(home, agent).join("evolve")
}

pub fn agent_defs_dir_at(home: &Path, agent: AgentId) -> PathBuf {
    match agent {
        AgentId::Claude => home.join(".claude").join("agents"),
        AgentId::Codex => home.join(".codex").join("agents"),
        AgentId::Antigravity => home.join(".gemini").join("config").join("agents"),
    }
}

pub fn agent_def_extension(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude | AgentId::Antigravity => "md",
        AgentId::Codex => "toml",
    }
}

pub fn codex_rules_target_at(home: &Path) -> PathBuf {
    home.join(".codex").join("rules").join("clew.rules")
}

/// 에이전트별 훅 설정 구조(`hooks` vs 최상위 묶음)에 맞춰 이벤트별 `(이벤트, command)`를 읽는다.
pub fn agent_event_commands(
    settings_path: &Path,
    agent: AgentId,
    events: &[&str],
) -> Vec<(String, String)> {
    let top_scope = match agent {
        AgentId::Antigravity => None,
        AgentId::Claude | AgentId::Codex => Some("hooks"),
    };
    read_hook_event_commands(settings_path, top_scope, events)
}

pub fn is_clew_skill(folder: &Path) -> bool {
    let Ok(bytes) = fs::read(folder.join("SKILL.md")) else {
        return false;
    };
    bytes
        .windows(SKILL_OWNER_MARK.len())
        .any(|w| w == SKILL_OWNER_MARK)
}

pub fn codex_rules_status(target: &Path) -> CodexRulesStatus {
    match fs::read(target) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => CodexRulesStatus::Missing,
        Err(_) => CodexRulesStatus::User,
        Ok(data) => {
            let first_line = data
                .split(|&b| b == b'\n')
                .next()
                .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
            if first_line == Some(CODEX_RULES_MARK) {
                CodexRulesStatus::Clew
            } else {
                CodexRulesStatus::User
            }
        }
    }
}

pub fn is_clew_agent_def_file(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let lines: Vec<&str> = text.lines().collect();
    !lines.is_empty()
        && (lines[0] == AGENT_DEF_MARK_TOML || lines.last() == Some(&AGENT_DEF_MARK_MD))
}

fn normalized_identity_key(path: &Path) -> String {
    let resolved = resolve_existing_or_lexical(path).unwrap_or_else(|| path.to_path_buf());
    let s = resolved.to_string_lossy();
    if cfg!(windows) {
        s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
    } else {
        s.trim_end_matches('/').to_string()
    }
}

/// 심볼릭 링크 · 정션 · Windows 대소문자 차이를 풀어 같은 실제 경로는 첫 항목만 남긴다 (`atomic.py:dedupe_paths`).
pub fn dedupe_paths<I>(paths: I) -> Vec<PathBuf>
where
    I: IntoIterator<Item = PathBuf>,
{
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for p in paths {
        let key = normalized_identity_key(&p);
        if !seen.contains(&key) {
            seen.push(key);
            out.push(p);
        }
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn is_process_home(home: &Path) -> bool {
    normalized_identity_key(home) == normalized_identity_key(&home_dir())
}

pub fn orca_profiles_root_at(home: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let roaming = if is_process_home(home) {
            env::var_os("APPDATA")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData").join("Roaming"))
        } else {
            home.join("AppData").join("Roaming")
        };
        Some(roaming.join("orca").join(ORCA_PROFILES_FOLDER))
    }
    #[cfg(target_os = "macos")]
    {
        Some(
            home.join("Library")
                .join("Application Support")
                .join("orca")
                .join(ORCA_PROFILES_FOLDER),
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = if is_process_home(home) {
            env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"))
        } else if home.join("orca").join(ORCA_PROFILES_FOLDER).exists() {
            home.to_path_buf()
        } else {
            home.join(".config")
        };
        Some(base.join("orca").join(ORCA_PROFILES_FOLDER))
    }
}

/// Orca 프로필 `settings.json`이 링크(부모 3단계 포함)가 아니고 `~/.claude/settings.json`과 동일 파일이 아닌지 확인한다.
pub fn is_safe_orca_profile_settings_at(home: &Path, path: &Path) -> bool {
    if is_link(path) || !path.is_file() {
        return false;
    }
    for anc in path.ancestors().take(4) {
        if is_link(anc) {
            return false;
        }
    }
    let claude_main = hook_settings_file_at(home, AgentId::Claude);
    normalized_identity_key(path) != normalized_identity_key(&claude_main)
}

/// `orca/claude-profiles/<id>` 하위 `home` 폴더의 `settings.json` 후보를 `(안전한 동기화 대상, 건너뛴 링크·중복 경로)`로 분류해 정렬 반환한다 (`V5-10`).
pub fn orca_profile_targets_at(home: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Some(root) = orca_profiles_root_at(home) else {
        return (Vec::new(), Vec::new());
    };
    if !root.is_dir() || is_link(&root) {
        return (Vec::new(), Vec::new());
    }
    let Ok(rd) = fs::read_dir(&root) else {
        return (Vec::new(), Vec::new());
    };
    let mut safe = Vec::new();
    let mut skipped = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let entry_path = entry.path();
        let candidate = entry_path.join("home").join("settings.json");
        if is_link(&entry_path) || is_link(&entry_path.join("home")) {
            skipped.push(candidate);
            continue;
        }
        if fs::symlink_metadata(&candidate).is_err() {
            continue;
        }
        if is_safe_orca_profile_settings_at(home, &candidate) {
            safe.push(candidate);
        } else {
            skipped.push(candidate);
        }
    }
    safe.sort();
    skipped.sort();
    (safe, skipped)
}

/// `orca/claude-profiles/<id>` 하위 `home` 폴더의 `settings.json` 중 존재하는 파일 목록을 정렬해 돌려준다 (`paths.py:orca_profile_settings`).
pub fn orca_profile_settings_at(home: &Path) -> Vec<PathBuf> {
    let Some(root) = orca_profiles_root_at(home) else {
        return Vec::new();
    };
    if !root.is_dir() || is_link(&root) {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let candidate = entry.path().join("home").join("settings.json");
        if candidate.is_file() {
            found.push(candidate);
        }
    }
    found.sort();
    found
}

pub fn orca_profile_settings() -> Vec<PathBuf> {
    orca_profile_settings_at(&home_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_agent_paths_owner_markers_and_dedupes_paths() {
        let dir = std::env::temp_dir().join(format!("clew-agents-adp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert!(global_instruction_file_at(&dir, AgentId::Claude).ends_with("CLAUDE.md"));
        assert!(hook_settings_file_at(&dir, AgentId::Codex).ends_with("hooks.json"));
        assert!(skills_dir_at(&dir, AgentId::Codex).ends_with(".agents/skills"));
        assert!(agent_defs_dir_at(&dir, AgentId::Antigravity).ends_with("agents"));

        let rules_file = codex_rules_target_at(&dir);
        assert_eq!(codex_rules_status(&rules_file), CodexRulesStatus::Missing);
        fs::create_dir_all(rules_file.parent().unwrap()).unwrap();
        fs::write(&rules_file, "# clew-rules\nallow = []\n").unwrap();
        assert_eq!(codex_rules_status(&rules_file), CodexRulesStatus::Clew);
        fs::write(&rules_file, "# custom\n").unwrap();
        assert_eq!(codex_rules_status(&rules_file), CodexRulesStatus::User);

        let p1 = dir.join("sub");
        fs::create_dir_all(&p1).unwrap();
        let deduped = dedupe_paths(vec![p1.clone(), p1.clone()]);
        assert_eq!(deduped.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
