//! 에이전트 설정 JSON용 `hook_entry` 생성 및 clew 관리 훅 인식 도우미
//! (`clew/core/settings_edit.py:22-25, 115-145` · `V3-06` 신·구 등록 형태 동시 인식).

use std::fmt;
use std::path::Path;

use clew_contracts::AgentId;
use clew_platform::windows_system_dir;
use serde_json::{json, Value};

pub const CLEW_HOOK_SCOPE: &str = "clew-hook";
pub const HOOKS_SCOPE: &str = "hooks";

const ENTRY_BIN_NAMES: &[&str] = &["clew-hook.py", "clew-hook.exe", "clew-hook"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookEntryError {
    NotClewCommand(String),
    UnsafeWindowsSystemDir(String),
}

impl fmt::Display for HookEntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotClewCommand(cmd) => write!(
                f,
                "command에 clew-hook(.exe/.py) 또는 -m clew.hook이 없다: {cmd}"
            ),
            Self::UnsafeWindowsSystemDir(dir) => {
                write!(f, "Windows 시스템 폴더를 안전하게 확인할 수 없다: {dir:?}")
            }
        }
    }
}

impl std::error::Error for HookEntryError {}

fn is_valid_before_entry(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(c) => c.is_ascii_whitespace() || matches!(c, '\\' | '/' | '"' | '\''),
    }
}

fn is_valid_after_entry(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(c) => !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')),
    }
}

fn find_entry_token_end(command: &str) -> Option<usize> {
    // 1) `clew-hook.py` · `clew-hook.exe` · `clew-hook` (긴 접미어부터 검사)
    for token in ENTRY_BIN_NAMES {
        let mut from = 0usize;
        while let Some(rel) = command[from..].find(token) {
            let start = from + rel;
            let end = start + token.len();
            let prev = command[..start].chars().next_back();
            let next = command[end..].chars().next();
            if is_valid_before_entry(prev) && is_valid_after_entry(next) {
                return Some(end);
            }
            from = start + 1;
        }
    }

    // 2) `(공백)-m(공백+)clew.hook(경계)`
    let bytes = command.as_bytes();
    let mut i = 0usize;
    while i + 2 <= bytes.len() {
        if &bytes[i..i + 2] == b"-m" {
            let prev = command[..i].chars().next_back();
            if prev.is_some_and(|c| c.is_ascii_whitespace()) {
                let after_m = &command[i + 2..];
                let ws_len: usize = after_m
                    .chars()
                    .take_while(|c| c.is_ascii_whitespace())
                    .map(char::len_utf8)
                    .sum();
                if ws_len > 0 {
                    let rest = &after_m[ws_len..];
                    if let Some(after_mod) = rest.strip_prefix("clew.hook") {
                        if is_valid_after_entry(after_mod.chars().next()) {
                            return Some(i + 2 + ws_len + "clew.hook".len());
                        }
                    }
                }
            }
        }
        i += 1;
    }

    None
}

/// 명령 문자열이 clew가 관리하는 훅(`clew-hook.py`, `-m clew.hook`, `clew-hook`, `clew-hook.exe`)인지 판정한다.
/// `my-clew-hooks/run.sh` · `clew-hook-custom` · `clew.hook2` 같은 사용자 훅은 `false`를 반환한다.
pub fn is_clew_hook_command(command: &str) -> bool {
    find_entry_token_end(command).is_some()
}

/// clew 훅 명령에서 두 번째 인자(`<kind>` 또는 `<event>`)를 추출한다 (`settings_edit.py:hook_kind`).
pub fn extract_hook_kind(command: &str) -> Option<String> {
    let end = find_entry_token_end(command)?;
    let mut tail = &command[end..];
    if let Some(stripped) = tail.strip_prefix("\\\"") {
        tail = stripped;
    } else if let Some(stripped) = tail.strip_prefix(['"', '\'']) {
        tail = stripped;
    }
    let mut parts = tail.split_ascii_whitespace();
    let agent_tok = parts.next()?;
    if !agent_tok
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    let kind_raw = parts.next()?;
    let kind = kind_raw
        .trim_end_matches("\\\"")
        .trim_end_matches(['"', '\'']);
    if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Some(kind.to_string())
    } else {
        None
    }
}

/// 고정 진입점 실행 파일(`~/.clew/bin/clew-hook[.exe]`)을 가리키는 기본 명령 문자열을 조립한다.
pub fn format_native_hook_command(bin_path: &Path, agent: AgentId, event_or_kind: &str) -> String {
    format!(
        "\"{}\" {} {}",
        bin_path.display(),
        agent.as_str(),
        event_or_kind
    )
}

fn default_cmd_wrapper_prefix() -> Result<String, HookEntryError> {
    if cfg!(windows) {
        let dir = windows_system_dir()
            .and_then(|p| p.into_os_string().into_string().ok())
            .unwrap_or_default();
        if dir.is_empty() || dir.contains(' ') {
            return Err(HookEntryError::UnsafeWindowsSystemDir(dir));
        }
        Ok(format!(r"{dir}\cmd.exe /d /c"))
    } else {
        Ok("cmd /c".to_string())
    }
}

/// 지정한 `cmd_prefix`로 에이전트별 `(설정 배열 경로, 배열에 넣을 JSON 원소)`를 만든다 (`settings_edit.py:hook_entry`).
pub fn build_hook_entry_with_prefix(
    agent: AgentId,
    event: &str,
    command: &str,
    matcher: Option<&str>,
    timeout: u32,
    cmd_prefix: &str,
) -> Result<(Vec<String>, Value), HookEntryError> {
    if !is_clew_hook_command(command) {
        return Err(HookEntryError::NotClewCommand(command.to_string()));
    }
    let wrapped_cmd = match agent {
        AgentId::Claude => command.to_string(),
        AgentId::Codex | AgentId::Antigravity => format!("{cmd_prefix} \"{command}\""),
    };
    let hook_obj = json!({
        "type": "command",
        "command": wrapped_cmd,
        "timeout": timeout,
    });
    let nested_element = match matcher {
        Some(m) => json!({ "matcher": m, "hooks": [hook_obj.clone()] }),
        None => json!({ "hooks": [hook_obj.clone()] }),
    };

    if agent == AgentId::Antigravity {
        let elem = if matcher.is_none() {
            hook_obj
        } else {
            nested_element
        };
        Ok((vec![CLEW_HOOK_SCOPE.to_string(), event.to_string()], elem))
    } else {
        Ok((
            vec![HOOKS_SCOPE.to_string(), event.to_string()],
            nested_element,
        ))
    }
}

pub fn build_hook_entry(
    agent: AgentId,
    event: &str,
    command: &str,
    matcher: Option<&str>,
    timeout: u32,
) -> Result<(Vec<String>, Value), HookEntryError> {
    let prefix = default_cmd_wrapper_prefix()?;
    build_hook_entry_with_prefix(agent, event, command, matcher, timeout, &prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_legacy_and_native_commands_without_false_positives() {
        let positives = [
            r#""C:\Python312\python.exe" -I -X utf8 "D:\repo\clew-hook.py" claude turn_start"#,
            r#""/usr/bin/python3" -X utf8 -P -m clew.hook codex turn_end"#,
            r#""C:\Users\user\.clew\bin\clew-hook.exe" claude pre_tool"#,
            r#""/home/user/.clew/bin/clew-hook" antigravity turn_start"#,
            r#"C:\Windows\System32\cmd.exe /d /c ""C:\Users\user\.clew\bin\clew-hook.exe" codex pre_tool""#,
        ];
        for cmd in positives {
            assert!(is_clew_hook_command(cmd), "clew 훅이어야 함: {cmd}");
        }

        let negatives = [
            "/usr/local/bin/my-clew-hooks/hook.sh claude turn_start",
            "python -m clew.hook2 claude turn_start",
            "/opt/clew-hook-custom claude pre_tool",
            "echo hello",
        ];
        for cmd in negatives {
            assert!(!is_clew_hook_command(cmd), "사용자 훅이어야 함: {cmd}");
        }

        assert_eq!(
            extract_hook_kind(positives[0]).as_deref(),
            Some("turn_start")
        );
        assert_eq!(extract_hook_kind(positives[1]).as_deref(), Some("turn_end"));
        assert_eq!(extract_hook_kind(positives[4]).as_deref(), Some("pre_tool"));
    }

    #[test]
    fn builds_agent_specific_hook_entry_shapes() {
        let cmd = r#""/home/user/.clew/bin/clew-hook" antigravity pre_tool"#;

        // Antigravity matcher 없음 = 평면 객체
        let (p1, flat) =
            build_hook_entry_with_prefix(AgentId::Antigravity, "Stop", cmd, None, 10, "cmd /c")
                .unwrap();
        assert_eq!(p1, vec!["clew-hook", "Stop"]);
        assert_eq!(flat["type"], "command");
        assert!(flat.get("hooks").is_none());

        // Antigravity matcher 있음 = 중첩 객체
        let (p2, nested) = build_hook_entry_with_prefix(
            AgentId::Antigravity,
            "PreToolUse",
            cmd,
            Some("run_command"),
            10,
            "cmd /c",
        )
        .unwrap();
        assert_eq!(p2, vec!["clew-hook", "PreToolUse"]);
        assert_eq!(nested["matcher"], "run_command");
        assert!(nested["hooks"].is_array());

        // Claude는 cmd 래퍼를 씌우지 않는다.
        let claude_cmd = r#""/home/user/.clew/bin/clew-hook" claude turn_start"#;
        let (p3, claude_el) = build_hook_entry_with_prefix(
            AgentId::Claude,
            "UserPromptSubmit",
            claude_cmd,
            None,
            10,
            "cmd /c",
        )
        .unwrap();
        assert_eq!(p3, vec!["hooks", "UserPromptSubmit"]);
        assert_eq!(claude_el["hooks"][0]["command"], claude_cmd);
    }
}
