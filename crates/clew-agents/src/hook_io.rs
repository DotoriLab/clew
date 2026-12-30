//! 에이전트 3종(Claude · Codex · Antigravity) 공통 훅 stdin JSON 파서(`cwd`, `source`, 도구·신호 필드 포함).
//! 이벤트별 stdout JSON 응답 직렬화는 `hook_output` 모듈에서 재노출한다.

use clew_contracts::{AgentId, Shell};
use serde_json::Value;

pub use crate::hook_output::{
    render_pre_tool_output, render_session_start_context, render_stop_output, PreToolDecision,
    StopDecision,
};

#[cfg(test)]
#[path = "hook_io_tests.rs"]
mod tests;

pub const MAX_STDIN_BYTES: usize = 1024 * 1024;
const SPAWN_TOOLS: &[&str] = &["Agent", "Task", "spawn_agent"];

pub fn is_shell_tool_name(agent: AgentId, name: &str) -> bool {
    if agent == AgentId::Antigravity {
        name == "run_command"
    } else {
        matches!(
            name,
            "Bash"
                | "PowerShell"
                | "shell"
                | "shell_command"
                | "exec_command"
                | "local_shell"
                | "container.exec"
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinErrorKind {
    Empty,
    InvalidUtf8,
    InvalidJson,
    RecursionLimit,
    OversizedUnknownTool,
}

impl StdinErrorKind {
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Empty => "empty stdin",
            Self::InvalidUtf8 => "invalid utf-8",
            Self::InvalidJson => "invalid json",
            Self::RecursionLimit => "json recursion limit",
            Self::OversizedUnknownTool => "oversized unknown tool",
        }
    }

    /// `hook_errors.<agent>.jsonl`에 기록할 Python 호환 예외 분류명.
    pub const fn python_error_name(self) -> &'static str {
        match self {
            Self::Empty | Self::InvalidJson => "JSONDecodeError",
            Self::InvalidUtf8 => "UnicodeDecodeError",
            Self::RecursionLimit => "RecursionError",
            Self::OversizedUnknownTool => "ValueError",
        }
    }
}

/// 훅 핸들러 9종이 공유하는 단일 해석 입력.
#[derive(Debug, Clone, PartialEq)]
pub struct HookInput {
    pub agent: AgentId,
    pub is_object: bool,
    pub hook_event_name: Option<String>,
    pub cwd: Option<String>,
    pub source: Option<String>,
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub stop_hook_active: bool,
    pub permission_mode: Option<String>,
    pub termination_reason: Option<String>,
    pub execution_num: Option<u32>,
    pub error_text: Option<String>,
    pub tool_name: Option<String>,
    pub shell: Shell,
    pub command: Option<String>,
    pub model: Option<String>,
    pub background: bool,
    pub pre_tool_input_error: Option<&'static str>,
    pub raw_json: Value,
}

impl HookInput {
    /// Claude `SessionStart`에서 `source == "compact"`인지 판정한다 (`V3-03`).
    pub fn is_compact_source(&self) -> bool {
        self.source.as_deref() == Some("compact")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HookStdinOutcome {
    Parsed(Box<HookInput>),
    OversizedShell,
    OversizedNonShell,
    Malformed(StdinErrorKind),
}

pub fn parse_hook_stdin(agent: AgentId, raw: &[u8]) -> HookStdinOutcome {
    if raw.len() > MAX_STDIN_BYTES {
        let head = &raw[..MAX_STDIN_BYTES];
        let Some(prefix) = valid_utf8_prefix(head) else {
            return HookStdinOutcome::Malformed(StdinErrorKind::InvalidUtf8);
        };
        return match detect_oversized_shell_tool(agent, prefix) {
            Some(true) => HookStdinOutcome::OversizedShell,
            Some(false) => HookStdinOutcome::OversizedNonShell,
            None => HookStdinOutcome::Malformed(StdinErrorKind::OversizedUnknownTool),
        };
    }

    let Ok(text) = std::str::from_utf8(raw) else {
        return HookStdinOutcome::Malformed(StdinErrorKind::InvalidUtf8);
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return HookStdinOutcome::Malformed(StdinErrorKind::Empty);
    }
    let value = match serde_json::from_str::<Value>(text) {
        Ok(val) => val,
        Err(err) => {
            let kind = if err.to_string().contains("recursion limit exceeded") {
                StdinErrorKind::RecursionLimit
            } else {
                StdinErrorKind::InvalidJson
            };
            return HookStdinOutcome::Malformed(kind);
        }
    };
    HookStdinOutcome::Parsed(Box::new(parse_hook_value(agent, value)))
}

fn non_empty_str_field(obj: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_truthy_error_str(val: &Value) -> Option<String> {
    match val {
        Value::Null | Value::Bool(false) => None,
        Value::Bool(true) => Some("True".to_string()),
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => {
            if n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64() == Some(0.0) {
                None
            } else {
                Some(n.to_string())
            }
        }
        Value::Array(arr) if arr.is_empty() => None,
        Value::Object(map) if map.is_empty() => None,
        other => serde_json::to_string(other).ok(),
    }
}

pub fn parse_hook_value(agent: AgentId, value: Value) -> HookInput {
    let Some(obj) = value.as_object() else {
        return HookInput {
            agent,
            is_object: false,
            hook_event_name: None,
            cwd: None,
            source: None,
            session_id: None,
            transcript_path: None,
            stop_hook_active: false,
            permission_mode: None,
            termination_reason: None,
            execution_num: None,
            error_text: None,
            tool_name: None,
            shell: Shell::Unknown,
            command: None,
            model: None,
            background: false,
            pre_tool_input_error: Some("ValueError"),
            raw_json: value,
        };
    };

    let hook_event_name = non_empty_str_field(obj, "hook_event_name");
    let cwd = non_empty_str_field(obj, "cwd");
    let source = non_empty_str_field(obj, "source");
    let session_id = non_empty_str_field(obj, "session_id");
    let transcript_path = non_empty_str_field(obj, "transcript_path");
    let stop_hook_active = obj.get("stop_hook_active").and_then(Value::as_bool) == Some(true);
    let permission_mode = non_empty_str_field(obj, "permission_mode");
    let termination_reason = non_empty_str_field(obj, "terminationReason");
    let execution_num = obj
        .get("executionNum")
        .and_then(Value::as_u64)
        .filter(|&n| n <= 1_000_000)
        .map(|n| n as u32);
    let error_text = obj.get("error").and_then(extract_truthy_error_str);

    let (tool_name, shell, command, model, background, pre_tool_input_error) = if agent
        == AgentId::Antigravity
    {
        match obj.get("toolCall").and_then(Value::as_object) {
            None => (None, Shell::Unknown, None, None, false, Some("ValueError")),
            Some(call) => match non_empty_str_field(call, "name") {
                None => (None, Shell::Unknown, None, None, false, Some("ValueError")),
                Some(name) if is_shell_tool_name(agent, &name) => {
                    let cmd = call
                        .get("args")
                        .and_then(Value::as_object)
                        .and_then(|args| args.get("CommandLine"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let err = cmd.is_none().then_some("ValueError");
                    (Some(name), Shell::Unknown, cmd, None, false, err)
                }
                Some(name) => (Some(name), Shell::Unknown, None, None, false, None),
            },
        }
    } else {
        let name = non_empty_str_field(obj, "tool_name");
        let sh = match name.as_deref() {
            Some(
                "Bash" | "shell" | "shell_command" | "exec_command" | "local_shell"
                | "container.exec",
            ) => Shell::Posix,
            Some("PowerShell") => Shell::PowerShell,
            _ => Shell::Unknown,
        };
        match (&name, obj.get("tool_input")) {
            (None, _) => (None, sh, None, None, false, Some("ValueError")),
            (Some(_), Some(v)) if !v.is_object() => {
                (name, sh, None, None, false, Some("ValueError"))
            }
            (Some(n), Some(Value::Object(ti))) => {
                let cmd = ti.get("command").and_then(Value::as_str).map(str::to_owned);
                let mdl = if SPAWN_TOOLS.contains(&n.as_str()) {
                    ti.get("model").and_then(Value::as_str).map(str::to_owned)
                } else {
                    None
                };
                let bg = ti.get("run_in_background").and_then(Value::as_bool) == Some(true);
                let err = (is_shell_tool_name(agent, n) && cmd.is_none()).then_some("ValueError");
                (name, sh, cmd, mdl, bg, err)
            }
            (Some(n), None) => {
                let err = is_shell_tool_name(agent, n).then_some("ValueError");
                (name, sh, None, None, false, err)
            }
            (Some(_), Some(_)) => unreachable!(),
        }
    };

    HookInput {
        agent,
        is_object: true,
        hook_event_name,
        cwd,
        source,
        session_id,
        transcript_path,
        stop_hook_active,
        permission_mode,
        termination_reason,
        execution_num,
        error_text,
        tool_name,
        shell,
        command,
        model,
        background,
        pre_tool_input_error,
        raw_json: value,
    }
}

fn valid_utf8_prefix(bytes: &[u8]) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s),
        Err(e) => {
            let valid_up_to = e.valid_up_to();
            if e.error_len().is_none() && bytes.len().saturating_sub(valid_up_to) <= 3 {
                std::str::from_utf8(&bytes[..valid_up_to]).ok()
            } else {
                None
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanScope {
    TopObj,
    ToolCallObj,
    ToolInputObj,
    OtherObj,
    Array,
}

fn detect_oversized_shell_tool(agent: AgentId, prefix: &str) -> Option<bool> {
    let s = prefix.strip_prefix('\u{feff}').unwrap_or(prefix);
    let bytes = s.as_bytes();
    let mut i = skip_json_ws(bytes, 0);
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;

    let mut stack = vec![(ScanScope::TopObj, true)];
    let mut pending_key: Option<String> = None;
    let mut found_tool_name: Option<String> = None;
    let mut saw_command_key = false;
    let mut saw_args_cmd_key = false;

    while let Some(&(scope, expect_key)) = stack.last() {
        i = skip_json_ws(bytes, i);
        let Some(&b) = bytes.get(i) else { break };

        if matches!(b, b'}' | b']') {
            if (b == b']') != (scope == ScanScope::Array) {
                return None;
            }
            stack.pop();
            pending_key = None;
            i += 1;
            continue;
        }
        if b == b',' {
            if expect_key && scope != ScanScope::Array {
                return None;
            }
            pending_key = None;
            if let Some(top) = stack.last_mut() {
                if top.0 != ScanScope::Array {
                    top.1 = true;
                }
            }
            i += 1;
            continue;
        }
        if expect_key && scope != ScanScope::Array {
            if b != b'"' {
                return None;
            }
            let Some((key, next_i)) = read_json_string(s, i) else {
                break;
            };
            i = skip_json_ws(bytes, next_i);
            let Some(&colon) = bytes.get(i) else { break };
            if colon != b':' {
                return None;
            }
            i += 1;
            if let Some(top) = stack.last_mut() {
                top.1 = false;
            }
            if scope == ScanScope::ToolInputObj && key == "command" && agent != AgentId::Antigravity
            {
                saw_command_key = true;
            }
            if scope == ScanScope::OtherObj && key == "CommandLine" && agent == AgentId::Antigravity
            {
                saw_args_cmd_key = true;
            }
            pending_key = matches!(
                scope,
                ScanScope::TopObj | ScanScope::ToolCallObj | ScanScope::ToolInputObj
            )
            .then_some(key);
            continue;
        }

        match b {
            b'"' => {
                let Some((val, next_i)) = read_json_string(s, i) else {
                    break;
                };
                i = next_i;
                if scope == ScanScope::TopObj
                    && pending_key.as_deref() == Some("tool_name")
                    && agent != AgentId::Antigravity
                {
                    if is_shell_tool_name(agent, val.as_str()) {
                        return Some(true);
                    }
                    found_tool_name = Some(val);
                } else if scope == ScanScope::ToolCallObj
                    && pending_key.as_deref() == Some("name")
                    && agent == AgentId::Antigravity
                {
                    return Some(is_shell_tool_name(agent, val.as_str()));
                }
                pending_key = None;
            }
            b'{' => {
                let child = match (scope, pending_key.as_deref()) {
                    (ScanScope::TopObj, Some("toolCall")) => ScanScope::ToolCallObj,
                    (ScanScope::TopObj, Some("tool_input")) => ScanScope::ToolInputObj,
                    _ => ScanScope::OtherObj,
                };
                pending_key = None;
                stack.push((child, true));
                i += 1;
            }
            b'[' => {
                pending_key = None;
                stack.push((ScanScope::Array, false));
                i += 1;
            }
            b't' | b'f' | b'n' | b'-' | b'0'..=b'9' => {
                pending_key = None;
                i += 1;
                while bytes
                    .get(i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(*c, b'.' | b'+' | b'-'))
                {
                    i += 1;
                }
            }
            _ => return None,
        }
    }

    if agent == AgentId::Antigravity {
        return saw_args_cmd_key.then_some(true);
    }
    if saw_command_key {
        Some(true)
    } else if found_tool_name.is_some() {
        Some(false)
    } else {
        None
    }
}

fn skip_json_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes
        .get(i)
        .is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        i += 1;
    }
    i
}

fn read_json_string(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => {
                let end = i + 1;
                let decoded = serde_json::from_str::<String>(&s[start..end]).ok()?;
                return Some((decoded, end));
            }
            _ => i += 1,
        }
    }
    None
}
