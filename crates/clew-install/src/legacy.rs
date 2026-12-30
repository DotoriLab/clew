//! 옛 이름(`wisp`) 설치 잔재 탐지 (`clew/core/legacy.py` 읽기 대응, V4-09).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_defs_dir_at, agent_event_commands, codex_rules_target_at, dedupe_paths,
    evolve_skill_dir_at, global_instruction_file_at, hook_settings_file_at,
};
use clew_contracts::AgentId;
use clew_kernel::atomic::display_path;
use clew_kernel::paths::home_dir;
use clew_kernel::profile_repo::read_profile_repo_at;

use crate::agent_defs::agent_def_names;

pub const PROFILE_SETTINGS_MAX_BYTES: u64 = 5 * 1024 * 1024;
const LEGACY_BEGIN_MARKER: &[u8] = b"<!-- BEGIN WISP -->";
const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";
const LEGACY_RULES_NAME: &str = "wisp.rules";
const LEGACY_RULES_MARK: &[u8] = b"# wisp-rules";
const LEGACY_SKILL_MARK: &[u8] = b"<!-- wisp-skill -->";
const LEGACY_AGENT_MD_MARK: &[u8] = b"<!-- wisp-agent -->";
const LEGACY_AGENT_TOML_MARK: &[u8] = b"# wisp-agent";

const ALL_HOOK_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "Stop",
    "PreInvocation",
    "SessionStart",
];

pub const INIT_MESSAGE: &str = concat!(
    "옛 이름(wisp) 설치가 남아 있다. 아래 둘 중 하나를 따른다.\n",
    "A. 옛 판을 아직 실행할 수 있으면 `wisp uninstall`을 실행한다.\n",
    "B. 코드가 이미 clew로 바뀌었으면 `git checkout 5727566^`로 옛 판을 되살린다. ",
    "`wisp uninstall`을 실행한다. ",
    "끝나면 `git checkout main`으로 돌아온다.\n",
    "또는 아래 항목을 직접 지운다:\n",
    "- 에이전트 설정의 `wisp-hook.py` 훅 항목\n",
    "- `CLAUDE.md` · `AGENTS.md` · `GEMINI.md`의 `<!-- BEGIN WISP -->`부터 `<!-- END WISP -->`까지\n",
    "- `~/.codex/rules/wisp.rules`\n",
    "- `<!-- wisp-skill -->`가 든 evolve 스킬 폴더\n",
    "- `wisp-agent` 표시가 든 에이전트 정의 파일"
);

pub const DOCTOR_PROBLEM: &str = "옛 이름(wisp) 설치가 남아 있다";
pub const DOCTOR_FIX: &str = "wisp uninstall (옛 판에서), 안 되면 `clew init`의 안내를 따른다";

pub fn format_legacy_error(files: &[PathBuf]) -> String {
    let mut lines: Vec<String> = files
        .iter()
        .map(|p| format!("발견: {}", display_path(p)))
        .collect();
    lines.push(INIT_MESSAGE.to_string());
    lines.join("\n")
}

fn read_bounded_bytes(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    if path.to_string_lossy().contains('\0') {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    fs::read(path).ok()
}

fn is_valid_after_legacy_token(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(c) => !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')),
    }
}

/// `(?<![^\\/\s"'])wisp-hook\.py(?![\w.-])|(?<=\s)-m\s+wisp\.hook(?![\w.-])` 경계 판정.
pub fn has_legacy_hook_in_command(command: &str) -> bool {
    let token = "wisp-hook.py";
    let mut from = 0usize;
    while let Some(rel) = command[from..].find(token) {
        let start = from + rel;
        let end = start + token.len();
        let prev = command[..start].chars().next_back();
        let next = command[end..].chars().next();
        let before_ok = match prev {
            None => true,
            Some(c) => c.is_whitespace() || matches!(c, '\\' | '/' | '"' | '\''),
        };
        if before_ok && is_valid_after_legacy_token(next) {
            return true;
        }
        from = start + 1;
    }

    let bytes = command.as_bytes();
    let mut i = 0usize;
    while i + 2 <= bytes.len() {
        if &bytes[i..i + 2] == b"-m" {
            let prev = command[..i].chars().next_back();
            if prev.is_some_and(char::is_whitespace) {
                let after_m = &command[i + 2..];
                let ws_len: usize = after_m
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .map(char::len_utf8)
                    .sum();
                if ws_len > 0 {
                    let rest = &after_m[ws_len..];
                    if let Some(after_mod) = rest.strip_prefix("wisp.hook") {
                        if is_valid_after_legacy_token(after_mod.chars().next()) {
                            return true;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    false
}

fn has_legacy_hook_in_settings(path: &Path, agent: AgentId, max_bytes: Option<u64>) -> bool {
    if let Some(limit) = max_bytes {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if meta.len() > limit {
            return false;
        }
    }
    agent_event_commands(path, agent, ALL_HOOK_EVENTS)
        .into_iter()
        .any(|(_, cmd)| has_legacy_hook_in_command(&cmd))
}

fn has_standalone_legacy_begin_line(data: &[u8]) -> bool {
    let mut line_start = 0usize;
    while line_start <= data.len() {
        let mut cur = line_start;
        if data[cur..].starts_with(UTF8_BOM) {
            cur += UTF8_BOM.len();
        }
        if data[cur..].starts_with(LEGACY_BEGIN_MARKER) {
            cur += LEGACY_BEGIN_MARKER.len();
            while cur < data.len() && matches!(data[cur], b' ' | b'\t') {
                cur += 1;
            }
            let at_end = cur == data.len()
                || data[cur] == b'\n'
                || (data[cur] == b'\r' && (cur + 1 == data.len() || data[cur + 1] == b'\n'));
            if at_end {
                return true;
            }
        }
        match data[line_start..].iter().position(|&b| b == b'\n') {
            Some(rel) => line_start += rel + 1,
            None => break,
        }
    }
    false
}

fn split_bytes_lines(data: &[u8]) -> Vec<&[u8]> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < data.len() {
        if data[i] == b'\r' {
            lines.push(&data[start..i]);
            if data.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if data[i] == b'\n' {
            lines.push(&data[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < data.len() {
        lines.push(&data[start..]);
    }
    lines
}

fn has_legacy_marker_file(path: &Path) -> bool {
    read_bounded_bytes(path, PROFILE_SETTINGS_MAX_BYTES)
        .is_some_and(|b| has_standalone_legacy_begin_line(&b))
}

fn has_legacy_rules_file(path: &Path) -> bool {
    read_bounded_bytes(path, PROFILE_SETTINGS_MAX_BYTES)
        .is_some_and(|b| split_bytes_lines(&b).first().copied() == Some(LEGACY_RULES_MARK))
}

fn has_legacy_skill_file(path: &Path) -> bool {
    read_bounded_bytes(path, PROFILE_SETTINGS_MAX_BYTES).is_some_and(|b| {
        b.windows(LEGACY_SKILL_MARK.len())
            .any(|w| w == LEGACY_SKILL_MARK)
    })
}

fn has_legacy_agent_def_file(path: &Path) -> bool {
    let Some(data) = read_bounded_bytes(path, PROFILE_SETTINGS_MAX_BYTES) else {
        return false;
    };
    let lines = split_bytes_lines(&data);
    if lines.is_empty() {
        return false;
    }
    let first = lines[0].strip_prefix(UTF8_BOM).unwrap_or(lines[0]);
    first == LEGACY_AGENT_TOML_MARK || lines.last().copied() == Some(LEGACY_AGENT_MD_MARK)
}

fn push_unique_exact(out: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !out.contains(&candidate) {
        out.push(candidate);
    }
}

/// 옛 `wisp` 설치 잔재가 있는 파일 경로 목록을 순서 유지·중복 제거해 돌려준다 (`legacy.py:find_legacy`).
pub fn find_legacy_at(home: &Path, explicit_vault: Option<&Path>) -> Vec<PathBuf> {
    let mut found = Vec::new();

    for agent in AgentId::ALL {
        let settings = hook_settings_file_at(home, agent);
        if has_legacy_hook_in_settings(&settings, agent, None) {
            push_unique_exact(&mut found, settings);
        }
    }
    for orca_path in crate::query::isolated_orca_profile_settings_at(home) {
        if has_legacy_hook_in_settings(
            &orca_path,
            AgentId::Claude,
            Some(PROFILE_SETTINGS_MAX_BYTES),
        ) {
            push_unique_exact(&mut found, orca_path);
        }
    }

    let mut md_targets: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| global_instruction_file_at(home, a))
        .collect();
    if let Some(v) = explicit_vault {
        if !v.to_string_lossy().contains('\0') {
            md_targets.push(v.join("AGENTS.md"));
        }
    }
    if home
        .join(".clew")
        .join("profile")
        .join("profile.json")
        .is_file()
    {
        if let Ok(prof) = read_profile_repo_at(home) {
            if let Some(v_raw) = prof.orca_vault {
                md_targets.push(PathBuf::from(v_raw).join("AGENTS.md"));
            }
        }
    }
    for md in md_targets {
        if has_legacy_marker_file(&md) {
            push_unique_exact(&mut found, md);
        }
    }

    let legacy_rules = codex_rules_target_at(home).with_file_name(LEGACY_RULES_NAME);
    if has_legacy_rules_file(&legacy_rules) {
        push_unique_exact(&mut found, legacy_rules);
    }

    let skill_dirs: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| evolve_skill_dir_at(home, a))
        .collect();
    for folder in dedupe_paths(skill_dirs) {
        let skill_md = folder.join("SKILL.md");
        if has_legacy_skill_file(&skill_md) {
            push_unique_exact(&mut found, skill_md);
        }
    }

    for agent in AgentId::ALL {
        let folder = agent_defs_dir_at(home, agent);
        if let Ok(names) = agent_def_names(agent) {
            for name in names {
                let def_path = folder.join(name);
                if has_legacy_agent_def_file(&def_path) {
                    push_unique_exact(&mut found, def_path);
                }
            }
        }
    }

    found
}

pub fn find_legacy(explicit_vault: Option<&Path>) -> Vec<PathBuf> {
    find_legacy_at(&home_dir(), explicit_vault)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_legacy_wisp_hooks_markers_rules_skills_and_agent_defs() {
        assert!(has_legacy_hook_in_command(
            r#""C:/Python/python.exe" -X utf8 "C:/repo/wisp-hook.py" claude turn_end"#
        ));
        assert!(has_legacy_hook_in_command(
            r#""C:/Python/python.exe" -X utf8 -P -m wisp.hook claude turn_start"#
        ));
        assert!(!has_legacy_hook_in_command(
            "my-wisp-hook.py claude turn_end"
        ));

        let home = std::env::temp_dir().join(format!("clew-inst-leg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".claude").join("agents")).unwrap();
        fs::create_dir_all(home.join(".codex").join("rules")).unwrap();

        let claude_md = home.join(".claude").join("CLAUDE.md");
        fs::write(
            &claude_md,
            "<!-- BEGIN WISP -->\nhello\n<!-- END WISP -->\n",
        )
        .unwrap();
        let wisp_rules = home.join(".codex").join("rules").join("wisp.rules");
        fs::write(&wisp_rules, "# wisp-rules\n").unwrap();
        let sum_md = home.join(".claude").join("agents").join("summarizer.md");
        fs::write(
            &sum_md,
            "---\nname: summarizer\n---\n\nbody\n<!-- wisp-agent -->\n",
        )
        .unwrap();

        let found = find_legacy_at(&home, Some(Path::new("C:/bad\0vault")));
        assert_eq!(found, vec![claude_md, wisp_rules, sum_md]);

        let _ = fs::remove_dir_all(&home);
    }
}
