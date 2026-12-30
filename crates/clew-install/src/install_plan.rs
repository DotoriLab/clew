//! `clew init` 사전 검증 · 훅/MCP/Orca 계획 도우미 (`clew/core/install.py` 계획 부, V5-05).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    build_hook_entry, build_hook_entry_with_prefix, clew_bin_file_at, extra_hook_spec,
    format_native_hook_command, global_instruction_file_at, is_safe_orca_profile_settings_at,
    pre_tool_matcher,
};
use clew_contracts::AgentId;
use clew_kernel::atomic::{check_writable, is_link, write_atomic_bytes};
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::region::apply_region;
use clew_kernel::settings_edit::{
    plan_json_mcp_command, plan_toml_mcp_command, read_json_mcp_command, read_toml_mcp_command,
};
use clew_rules::{committed_rules_at, dedupe_plans, render_at};
use serde_json::{Map, Value};

use crate::bin_swap::is_recorded_native_bin_at;
use crate::query::{detect_agents_at, is_clew_run_py, is_clew_shim, run_file_at, shim_file_at};

pub const CLEW_SH_SERVER: &str = "clew-sh";

pub fn check_repo_path(repo_root: Option<&Path>, agents: &[AgentId]) -> Result<(), String> {
    let mut bad_chars = "%$\"`!“”„".to_string();
    if cfg!(windows)
        && agents
            .iter()
            .any(|a| matches!(a, AgentId::Antigravity | AgentId::Codex))
    {
        bad_chars.push_str("&();");
    }
    if let Some(root) = repo_root {
        let value = root.to_string_lossy();
        let found: Vec<String> = bad_chars
            .chars()
            .filter(|&c| value.contains(c))
            .map(|c| c.to_string())
            .collect();
        if !found.is_empty() {
            return Err(format!(
                "저장소 경로에 {} 글자가 있다: {value}\n훅 command를 실행하는 셸이 이 글자를 바꾼다. 이 글자가 없는 경로로 옮긴 뒤 다시 실행한다",
                found.join(" ")
            ));
        }
    }
    Ok(())
}

pub fn planned_agents_at(
    home: &Path,
    repo_root: Option<&Path>,
) -> Result<(Vec<AgentId>, Vec<AgentId>), String> {
    check_repo_path(repo_root, &[])?;
    let detected = detect_agents_at(home);
    let profile_path = home.join(".clew").join("profile").join("profile.json");
    if !profile_path.exists() {
        check_repo_path(repo_root, &detected)?;
        return Ok((detected, Vec::new()));
    }
    let profile = read_profile_repo_at(home).map_err(|e| e.to_string())?;
    let mut added = Vec::new();
    for a in detected {
        if !profile.agents.contains(&a) && !profile.removed_agents.contains(&a) {
            added.push(a);
        }
    }
    let mut planned = profile.agents;
    planned.extend_from_slice(&added);
    check_repo_path(repo_root, &planned)?;
    Ok((planned, added))
}

pub(crate) fn check_shim_ownership_at(home: &Path, allow_native_clew: bool) -> Result<(), String> {
    let sfile = shim_file_at(home);
    let rfile = run_file_at(home);
    let bin_parent = sfile.parent().unwrap();
    if is_link(bin_parent) {
        return Err(format!(
            "shim 폴더가 링크 · 정션이다: {}",
            bin_parent.display()
        ));
    }
    if fs::symlink_metadata(&sfile).is_ok() && !is_clew_shim(&sfile) {
        let runtime_missing = !home.join(".clew").join("runtime.json").exists();
        let ok_native = allow_native_clew
            && sfile == clew_bin_file_at(home)
            && !is_link(&sfile)
            && sfile.is_file()
            && (is_recorded_native_bin_at(home, "clew", Some(&sfile)) || runtime_missing);
        if !ok_native {
            return Err(format!(
                "clew가 생성한 내용과 다르거나 링크인 기존 파일이 있다: {}",
                sfile.display()
            ));
        }
    }
    if fs::symlink_metadata(&rfile).is_ok() && !is_clew_run_py(&rfile) {
        return Err(format!(
            "clew가 생성한 내용과 다르거나 링크인 기존 파일이 있다: {}",
            rfile.display()
        ));
    }
    Ok(())
}

pub(crate) fn check_instruction_files_at(home: &Path, agents: &[AgentId]) -> Result<(), String> {
    let profile_file = home.join(".clew").join("profile").join("profile.json");
    let (language, raw_prof) = if profile_file.exists() {
        let p = read_profile_repo_at(home).map_err(|e| e.to_string())?;
        (p.language, p.raw)
    } else {
        ("ko".to_string(), Value::Object(Map::new()))
    };
    let rules = if home.join(".clew").join("profile").join(".git").is_dir() {
        committed_rules_at(&home.join(".clew").join("profile")).map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    let mut planned = Vec::new();
    for &agent in agents {
        let path = global_instruction_file_at(home, agent);
        check_writable(&path).map_err(|e| e.to_string())?;
        let existing = if path.exists() {
            fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?
        } else {
            Vec::new()
        };
        let rendered = render_at(home, agent, &language, Some(&rules), Some(&raw_prof), None)
            .map_err(|e| e.to_string())?;
        let applied =
            apply_region(&existing, &rendered).map_err(|e| format!("{}: {e}", path.display()))?;
        planned.push((path, applied));
    }
    dedupe_plans(planned)?;
    Ok(())
}

pub(crate) fn native_event_kind_map() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (ev, kind) in [
        ("UserPromptSubmit", "turn_start"),
        ("PreInvocation", "turn_start"),
        ("PreToolUse", "pre_tool"),
        ("Stop", "turn_end"),
        ("SessionStart", "session_start"),
    ] {
        m.insert(ev.to_string(), kind.to_string());
    }
    m
}

pub(crate) fn build_hook_command_str(agent: AgentId, kind: &str, hook_bin: &Path) -> String {
    format_native_hook_command(hook_bin, agent, kind)
}

fn default_agent_hooks(agent: AgentId) -> &'static [(&'static str, &'static str)] {
    match agent {
        AgentId::Claude | AgentId::Codex => &[
            ("UserPromptSubmit", "turn_start"),
            ("PreToolUse", "pre_tool"),
            ("Stop", "turn_end"),
        ],
        AgentId::Antigravity => &[
            ("PreInvocation", "turn_start"),
            ("PreToolUse", "pre_tool"),
            ("Stop", "turn_end"),
        ],
    }
}

pub(crate) fn build_agent_hook_entries(
    agent: AgentId,
    extras: &[String],
    hook_bin: &Path,
    cmd_prefix_override: Option<&str>,
) -> Result<Vec<(Vec<String>, Value)>, String> {
    let make_entry = |event: &str, cmd: &str, matcher: Option<&str>, timeout: u32| {
        match cmd_prefix_override {
            Some(pfx) => build_hook_entry_with_prefix(agent, event, cmd, matcher, timeout, pfx),
            None => build_hook_entry(agent, event, cmd, matcher, timeout),
        }
        .map_err(|e| e.to_string())
    };

    let active_extras: Vec<_> = extras
        .iter()
        .filter_map(|n| extra_hook_spec(n))
        .filter(|h| h.agent == agent)
        .collect();

    let mut out = Vec::new();
    let mut base_events = BTreeSet::new();
    for &(host_event, cli_kind) in default_agent_hooks(agent) {
        base_events.insert(host_event.to_string());
        let timeout = active_extras
            .iter()
            .filter(|h| h.event == host_event)
            .map(|h| h.timeout)
            .max()
            .unwrap_or(10)
            .max(10);
        let cmd = format_native_hook_command(hook_bin, agent, cli_kind);
        let matcher = (host_event == "PreToolUse").then(|| pre_tool_matcher(agent));
        out.push(make_entry(host_event, &cmd, matcher, timeout)?);
    }
    let native_map = native_event_kind_map();
    let mut extra_events = Vec::new();
    for h in &active_extras {
        if !base_events.contains(&h.event) && !extra_events.contains(&h.event) {
            extra_events.push(h.event.clone());
        }
    }
    for ev in extra_events {
        let group: Vec<_> = active_extras.iter().filter(|h| h.event == ev).collect();
        let kind = native_map
            .get(&ev)
            .map(String::as_str)
            .unwrap_or(group[0].kind.as_str());
        let matchers: BTreeSet<Option<&str>> = group.iter().map(|h| h.matcher.as_deref()).collect();
        let matcher = (matchers.len() == 1)
            .then(|| *matchers.iter().next().unwrap())
            .flatten();
        let timeout = group.iter().map(|h| h.timeout).max().unwrap_or(10);
        let cmd = format_native_hook_command(hook_bin, agent, kind);
        out.push(make_entry(&ev, &cmd, matcher, timeout)?);
    }
    Ok(out)
}

pub(crate) fn is_safe_orca_profile_settings(home: &Path, path: &Path) -> bool {
    is_safe_orca_profile_settings_at(home, path)
}

pub(crate) fn same_cmd_target(cmd: &str, target: &Path) -> bool {
    let cleaned = cmd.trim().trim_matches('"');
    if cleaned.is_empty() {
        return false;
    }
    if cfg!(windows) {
        cleaned
            .replace('/', "\\")
            .eq_ignore_ascii_case(&target.to_string_lossy().replace('/', "\\"))
    } else {
        cleaned == target.to_string_lossy()
    }
}

pub(crate) fn mcp_target_files_at(home: &Path) -> ([PathBuf; 3], PathBuf) {
    (
        [
            home.join(".gemini").join("config").join("mcp_config.json"),
            home.join(".gemini").join("settings.json"),
            home.join(".claude.json"),
        ],
        home.join(".codex").join("config.toml"),
    )
}

pub(crate) fn rewrite_mcp_clew_sh_paths_at(
    home: &Path,
    clew_sh_path: &Path,
    warnings: &mut Vec<String>,
) -> (Vec<PathBuf>, BTreeMap<String, String>) {
    let target = clew_sh_path.to_string_lossy().into_owned();
    let mut changed = Vec::new();
    let mut prev_commands = BTreeMap::new();
    let (json_targets, toml_path) = mcp_target_files_at(home);

    for path in &json_targets {
        if is_link(path) || !path.is_file() {
            continue;
        }
        let old_cmd = read_json_mcp_command(path, CLEW_SH_SERVER);
        match plan_json_mcp_command(path, CLEW_SH_SERVER, &target) {
            Ok(Some(planned)) => {
                if let Some(old) = old_cmd.filter(|c| !same_cmd_target(c, clew_sh_path)) {
                    prev_commands.insert(path.to_string_lossy().into_owned(), old);
                }
                if write_atomic_bytes(path, &planned, false).is_ok() {
                    changed.push(path.clone());
                }
            }
            Ok(None) => {}
            Err(err) => warnings.push(format!(
                "{}: MCP 경로 전환을 건너뛰었다 ({err})",
                path.display()
            )),
        }
    }

    if !is_link(&toml_path) && toml_path.is_file() {
        let old_cmd = read_toml_mcp_command(&toml_path, CLEW_SH_SERVER);
        match plan_toml_mcp_command(&toml_path, CLEW_SH_SERVER, &target) {
            Ok(Some(planned)) => {
                if let Some(old) = old_cmd.filter(|c| !same_cmd_target(c, clew_sh_path)) {
                    prev_commands.insert(toml_path.to_string_lossy().into_owned(), old);
                }
                if write_atomic_bytes(&toml_path, &planned, false).is_ok() {
                    changed.push(toml_path);
                }
            }
            Ok(None) => {}
            Err(err) => warnings.push(format!(
                "{}: MCP 경로 전환을 건너뛰었다 ({err})",
                toml_path.display()
            )),
        }
    }
    (changed, prev_commands)
}
