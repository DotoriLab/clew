//! 경로 규칙 및 임시 HOME 판정 (`clew/core/paths.py` · `clew/core/temp_home.py` 대응).

use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

use clew_contracts::AgentId;
use clew_platform::{os_temp_candidates, real_account_home};

pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let vars = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let vars = ["HOME"];

    for key in vars {
        if let Some(val) = env::var_os(key) {
            if !val.is_empty() {
                return PathBuf::from(val);
            }
        }
    }
    real_account_home().unwrap_or_else(|| PathBuf::from("."))
}

pub fn clew_dir() -> PathBuf {
    home_dir().join(".clew")
}

pub fn profile_dir() -> PathBuf {
    clew_dir().join("profile")
}

pub fn profile_file() -> PathBuf {
    profile_dir().join("profile.json")
}

pub fn pending_dir() -> PathBuf {
    clew_dir().join("pending")
}

pub fn inbox_dir() -> PathBuf {
    pending_dir().join("inbox")
}

pub fn lock_file() -> PathBuf {
    clew_dir().join("clew.lock")
}

pub fn runtime_file() -> PathBuf {
    clew_dir().join("runtime.json")
}

pub fn allow_once_file() -> PathBuf {
    clew_dir().join("allow_once.json")
}

pub fn skills_pool_dir() -> PathBuf {
    clew_dir().join("skills")
}

pub fn mode_state_file() -> PathBuf {
    clew_dir().join("mode.json")
}

pub fn pack_backup_dir() -> PathBuf {
    clew_dir().join("backup").join("packs")
}

pub fn file_backup_dir() -> PathBuf {
    clew_dir().join("backup").join("files")
}

pub fn agent_global_file(agent: AgentId) -> PathBuf {
    let home = home_dir();
    match agent {
        AgentId::Claude => home.join(".claude").join("CLAUDE.md"),
        AgentId::Codex => home.join(".codex").join("AGENTS.md"),
        AgentId::Antigravity => home.join(".gemini").join("config").join("GEMINI.md"),
    }
}

pub fn local_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"));
        base.join("clew")
    }
    #[cfg(target_os = "macos")]
    {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("clew")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("share"));
        base.join("clew")
    }
}

pub fn signals_dir() -> PathBuf {
    local_dir().join("signals")
}

pub fn signal_file(agent: AgentId) -> PathBuf {
    signals_dir().join(format!("signals.{}.jsonl", agent.as_str()))
}

pub fn signal_lock_file(agent: AgentId) -> PathBuf {
    local_dir().join(format!("signals.{}.lock", agent.as_str()))
}

pub fn state_file() -> PathBuf {
    local_dir().join("state.json")
}

pub fn notified_file(agent: AgentId) -> PathBuf {
    local_dir().join(format!("notified.{}.json", agent.as_str()))
}

pub fn stats_file() -> PathBuf {
    local_dir().join("stats.json")
}

pub fn rule_use_file() -> PathBuf {
    local_dir().join("rule_use.json")
}

pub fn hook_error_file(agent: Option<AgentId>) -> PathBuf {
    let name = agent.map_or("unknown", AgentId::as_str);
    local_dir().join(format!("hook_errors.{name}.jsonl"))
}

pub fn safety_warn_file(agent: AgentId) -> PathBuf {
    local_dir().join(format!("safety_warns.{}.jsonl", agent.as_str()))
}

pub fn run_dir() -> PathBuf {
    local_dir().join("run")
}

pub fn projects_dir() -> PathBuf {
    local_dir().join("projects")
}

pub fn resolve_existing_or_lexical(path: &Path) -> Option<PathBuf> {
    if let Ok(canon) = fs::canonicalize(path) {
        return Some(canon);
    }
    let mut cur = path;
    let mut tail = Vec::new();
    while let Some(name) = cur.file_name() {
        let Some(parent) = cur.parent() else {
            break;
        };
        tail.push(name.to_os_string());
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            let mut rebuilt = canon_parent;
            for seg in tail.into_iter().rev() {
                rebuilt.push(seg);
            }
            return Some(rebuilt);
        }
        cur = parent;
    }
    None
}

fn norm_parts(path: &Path) -> Vec<String> {
    path.components()
        .map(|comp| {
            let s = comp.as_os_str().to_string_lossy();
            if cfg!(windows) {
                s.to_lowercase()
            } else {
                s.into_owned()
            }
        })
        .collect()
}

fn is_strictly_under(child: &[String], root: &[String]) -> bool {
    child.len() > root.len() && child[..root.len()] == *root
}

fn is_same_or_under(child: &[String], root: &[String]) -> bool {
    child.len() >= root.len() && child[..root.len()] == *root
}

fn is_drive_or_fs_root(path: &Path) -> bool {
    let normal_count = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    normal_count == 0 || path.parent().is_none()
}

fn valid_temp_roots(real_home: &Path, real_home_parts: &[String]) -> Vec<Vec<String>> {
    let mut roots: Vec<Vec<String>> = Vec::new();
    for cand in os_temp_candidates(real_home) {
        let Ok(rp) = fs::canonicalize(&cand) else {
            continue;
        };
        if is_drive_or_fs_root(&rp) {
            continue;
        }
        let parts = norm_parts(&rp);
        if is_same_or_under(real_home_parts, &parts) {
            continue;
        }
        if !roots.iter().any(|existing| existing == &parts) {
            roots.push(parts);
        }
    }
    roots
}

/// 지정한 `candidate_home`과 모든 `targets`가 OS 임시 루트 아래이고 실제 계정 홈이 아닐 때만 `true`.
pub fn is_temp_home_for(candidate_home: &Path, targets: &[&Path]) -> bool {
    if targets.is_empty() {
        return false;
    }
    let Some(real_home) = real_account_home() else {
        return false;
    };
    let Some(real_home_canon) = resolve_existing_or_lexical(&real_home) else {
        return false;
    };
    let Some(home_canon) = resolve_existing_or_lexical(candidate_home) else {
        return false;
    };
    let real_parts = norm_parts(&real_home_canon);
    let home_parts = norm_parts(&home_canon);
    if home_parts == real_parts {
        return false;
    }
    let roots = valid_temp_roots(&real_home, &real_parts);
    if roots.is_empty() || !roots.iter().any(|r| is_strictly_under(&home_parts, r)) {
        return false;
    }
    for target in targets {
        let Some(rt) = resolve_existing_or_lexical(target) else {
            return false;
        };
        let t_parts = norm_parts(&rt);
        if !roots.iter().any(|r| is_strictly_under(&t_parts, r)) {
            return false;
        }
    }
    true
}

pub fn is_temp_home(targets: &[&Path]) -> bool {
    let home = home_dir();
    is_temp_home_for(&home, targets)
}

pub fn is_current_home_temp() -> bool {
    let home = home_dir();
    is_temp_home_for(&home, &[home.as_path()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_home_rejects_real_account_home_and_accepts_os_temp_subdir() {
        let real = real_account_home().expect("실제 계정 홈");
        assert!(!is_temp_home_for(&real, &[real.as_path()]));

        // OS 임시 폴더 후보 첫 번째(존재하는 폴더) 아래에 만든 하위 폴더는 임시 HOME으로 인정되어야 한다.
        let base_temp = os_temp_candidates(&real)
            .into_iter()
            .find(|p| p.is_dir())
            .expect("존재하는 OS 임시 루트");
        let sub = base_temp.join(format!("clew-kernel-th-{}", std::process::id()));
        fs::create_dir_all(&sub).unwrap();
        assert!(is_temp_home_for(&sub, &[sub.as_path()]));
        // 대상 중 하나라도 임시 루트 밖(실제 홈)이면 거부해야 한다.
        assert!(!is_temp_home_for(&sub, &[real.as_path()]));
        let _ = fs::remove_dir_all(&sub);
    }
}
