//! 에이전트 설정 파일(JSON · TOML) 읽기 전용 조회 (`clew/core/settings_edit.py` 읽기 대응, V4-03).
//! 에이전트별 스코프 분기는 L2 `clew-agents`가 담당하며, 이 모듈은 형식 기반 조회만 수행한다.

use std::fmt;
use std::fs;
use std::path::Path;

use clew_contracts::serde_json::{self, Value};
use toml_edit::DocumentMut;

use crate::atomic::{is_link, strip_bom};
use crate::py_err::format_python_json_decode_error;
pub use crate::settings_json_edit::{
    add_hook_entry, hook_command_kind, install_hook_entries_file, is_clew_command,
    plan_install_entries, plan_json_mcp_command, plan_remove_json_mcp_server, py_json_dumps,
    py_json_dumps_str, remove_hooks_text, uninstall_hooks_file, SettingsEditError,
};
pub use crate::settings_mcp_args::{
    plan_json_mcp_allow_write, plan_toml_mcp_allow_write, read_json_mcp_args, read_toml_mcp_args,
};
pub use crate::settings_toml_edit::{
    plan_remove_toml_mcp_server, plan_rewrite_hook_commands, plan_toml_mcp_command,
    write_planned_settings_bytes,
};

pub const HOOK_SCOPES: &[&str] = &["hooks", "clew-hook"];
pub const MCP_SCOPES: &[&str] = &["mcpServers", "_clew_disabled_mcpServers"];
const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";
const MAX_SETTINGS_READ_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug)]
pub enum SettingsReadError {
    Missing,
    Linked,
    TooLarge,
    Io(std::io::Error),
    NonUtf8,
    InvalidJson(String),
    NotObject,
    InvalidToml(String),
}

impl fmt::Display for SettingsReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("설정 파일이 없다"),
            Self::Linked => f.write_str("설정 파일이 심볼릭 링크 · 정션이다"),
            Self::TooLarge => f.write_str("설정 파일이 크기 상한(5MB)을 넘는다"),
            Self::Io(e) => write!(f, "설정 파일 I/O 실패: {e}"),
            Self::NonUtf8 => f.write_str("UTF-8이 아니다"),
            Self::InvalidJson(msg) => write!(f, "JSON이 깨졌다: {msg}"),
            Self::NotObject => f.write_str("최상위 값이 객체가 아니다"),
            Self::InvalidToml(msg) => write!(f, "TOML 구문 오류: {msg}"),
        }
    }
}

impl std::error::Error for SettingsReadError {}

/// 링크 · 크기 상한 · UTF-8 BOM을 처리해 설정 텍스트(`(has_bom, body)`)를 읽는다.
pub fn read_utf8_settings(path: &Path) -> Result<(bool, String), SettingsReadError> {
    if is_link(path) {
        return Err(SettingsReadError::Linked);
    }
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(SettingsReadError::Missing)
        }
        Err(err) => return Err(SettingsReadError::Io(err)),
    };
    if !meta.is_file() {
        return Err(SettingsReadError::Missing);
    }
    if meta.len() > MAX_SETTINGS_READ_BYTES as u64 {
        return Err(SettingsReadError::TooLarge);
    }
    let raw = fs::read(path).map_err(SettingsReadError::Io)?;
    let (has_bom, body_bytes) = match raw.strip_prefix(UTF8_BOM) {
        Some(rest) => (true, rest),
        None => (false, raw.as_slice()),
    };
    let text = String::from_utf8(body_bytes.to_vec()).map_err(|_| SettingsReadError::NonUtf8)?;
    Ok((has_bom, text))
}

/// 이미 유효성이 검증된 JSON 객체 문자열에서 최상위 키들을 파일 기재 순서대로 추출한다.
/// (`serde_json`의 `preserve_order` 피처 유무와 무관하게 Python `dict` 순서를 보장한다.)
pub fn extract_ordered_top_keys(json_text: &str) -> Vec<String> {
    let bytes = json_text.as_bytes();
    let mut keys = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                let end = i;
                if depth == 1 {
                    let mut j = end;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if bytes.get(j) == Some(&b':') {
                        if let Ok(decoded) = serde_json::from_str::<String>(&json_text[start..end])
                        {
                            if !keys.contains(&decoded) {
                                keys.push(decoded);
                            }
                        }
                    }
                }
            }
            _ => i += 1,
        }
    }
    keys
}

/// JSON 설정 파일을 읽어 `(파일 기재 순서의 최상위 키 목록, 최상위 객체 맵)`을 돌려준다.
pub fn read_ordered_json_object(
    path: &Path,
) -> Result<(Vec<String>, serde_json::Map<String, Value>), SettingsReadError> {
    let (_, text) = read_utf8_settings(path)?;
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| SettingsReadError::InvalidJson(format_python_json_decode_error(&text, &e)))?;
    match val {
        Value::Object(map) => Ok((extract_ordered_top_keys(&text), map)),
        _ => Err(SettingsReadError::NotObject),
    }
}

/// JSON 설정 파일을 읽어 최상위 객체 `Value`를 돌려준다.
pub fn read_json_object(path: &Path) -> Result<serde_json::Map<String, Value>, SettingsReadError> {
    read_ordered_json_object(path).map(|(_, map)| map)
}

/// 임의 JSON 값 내부에서 `"command": "<str>"` 항목들을 깊이 우선 순서로 추출한다 (`settings_edit.py:_commands`).
pub fn collect_commands_in_value(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(cmd) = map.get("command").and_then(Value::as_str) {
                out.push(cmd.to_string());
            }
            for child in map.values() {
                collect_commands_in_value(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_commands_in_value(item, out);
            }
        }
        _ => {}
    }
}

/// JSON 훅 설정에서 지정한 `events`에 등록된 `(이벤트명, command)` 목록을 조회한다 (`settings_edit.py:event_commands`).
/// - `top_scope == Some("hooks")`: 최상위 `"hooks"` 객체 하나만 본다 (Claude · Codex).
/// - `top_scope == None`: 최상위의 모든 객체 그룹 값들을 순서대로 본다 (Antigravity).
///
/// 파일을 읽지 못하거나 깨진 JSON이면 빈 목록을 돌려준다.
pub fn read_hook_event_commands(
    path: &Path,
    top_scope: Option<&str>,
    events: &[&str],
) -> Vec<(String, String)> {
    let Ok((top_keys, root)) = read_ordered_json_object(path) else {
        return Vec::new();
    };
    let groups: Vec<&serde_json::Map<String, Value>> = match top_scope {
        Some(scope_key) => root
            .get(scope_key)
            .and_then(Value::as_object)
            .into_iter()
            .collect(),
        None => top_keys
            .iter()
            .filter_map(|k| root.get(k).and_then(Value::as_object))
            .collect(),
    };

    let mut rows = Vec::new();
    for group in groups {
        for &event in events {
            if let Some(ev_val) = group.get(event) {
                let mut cmds = Vec::new();
                collect_commands_in_value(ev_val, &mut cmds);
                for cmd in cmds {
                    rows.push((event.to_string(), cmd));
                }
            }
        }
    }
    rows
}

/// JSON MCP 설정(`mcp_config.json` · `.claude.json`)에서 `server_name`의 `command`를 읽는다 (`settings_edit.py:read_json_mcp_command`).
pub fn read_json_mcp_command(path: &Path, server_name: &str) -> Option<String> {
    let root = read_json_object(path).ok()?;
    for &scope in MCP_SCOPES {
        if let Some(cmd) = root
            .get(scope)
            .and_then(Value::as_object)
            .and_then(|servers| servers.get(server_name))
            .and_then(Value::as_object)
            .and_then(|srv| srv.get("command"))
            .and_then(Value::as_str)
        {
            return Some(cmd.to_string());
        }
    }
    None
}

/// JSON MCP 설정에 등록된 서버 이름 목록(`mcpServers` · `_clew_disabled_mcpServers`)을 순서대로 읽는다.
pub fn read_json_mcp_server_names(path: &Path) -> Vec<String> {
    let Ok(root) = read_json_object(path) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for &scope in MCP_SCOPES {
        if let Some(servers) = root.get(scope).and_then(Value::as_object) {
            for key in servers.keys() {
                if !names.contains(key) {
                    names.push(key.clone());
                }
            }
        }
    }
    names
}

/// TOML 설정(`config.toml`)에서 `[mcp_servers.<server_name>]`의 `command`를 읽는다 (`settings_edit.py:read_toml_mcp_command`).
pub fn read_toml_mcp_command(path: &Path, server_name: &str) -> Option<String> {
    let (_, text) = read_utf8_settings(path).ok()?;
    let doc: DocumentMut = strip_bom(&text).parse().ok()?;
    doc.get("mcp_servers")?
        .as_table_like()?
        .get(server_name)?
        .as_table_like()?
        .get("command")?
        .as_str()
        .map(str::to_owned)
}

/// TOML 설정(`config.toml`)에서 `[mcp_servers]` 아래 서버 이름 목록을 읽는다.
pub fn read_toml_mcp_server_names(path: &Path) -> Vec<String> {
    let Ok((_, text)) = read_utf8_settings(path) else {
        return Vec::new();
    };
    let Ok(doc) = strip_bom(&text).parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(servers) = doc.get("mcp_servers").and_then(|v| v.as_table_like()) else {
        return Vec::new();
    };
    servers.iter().map(|(k, _)| k.to_string()).collect()
}

fn collect_matched_commands_in_value(
    value: &Value,
    inherited_matcher: Option<&str>,
    out: &mut Vec<(Option<String>, String)>,
) {
    match value {
        Value::Object(map) => {
            let cur_matcher = map
                .get("matcher")
                .and_then(Value::as_str)
                .or(inherited_matcher);
            if let Some(cmd) = map.get("command").and_then(Value::as_str) {
                out.push((cur_matcher.map(str::to_owned), cmd.to_string()));
            }
            for (k, child) in map {
                if k != "command" && k != "matcher" {
                    collect_matched_commands_in_value(child, cur_matcher, out);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_matched_commands_in_value(item, inherited_matcher, out);
            }
        }
        _ => {}
    }
}

/// JSON 훅 설정에서 단일 `event`에 등록된 `(matcher, command)` 쌍 목록을 순서대로 조회한다.
pub fn read_hook_event_matched_commands(
    path: &Path,
    top_scope: Option<&str>,
    event: &str,
) -> Vec<(Option<String>, String)> {
    let Ok((top_keys, root)) = read_ordered_json_object(path) else {
        return Vec::new();
    };
    let groups: Vec<&serde_json::Map<String, Value>> = match top_scope {
        Some(scope_key) => root
            .get(scope_key)
            .and_then(Value::as_object)
            .into_iter()
            .collect(),
        None => top_keys
            .iter()
            .filter_map(|k| root.get(k).and_then(Value::as_object))
            .collect(),
    };
    let mut rows = Vec::new();
    for group in groups {
        if let Some(ev_val) = group.get(event) {
            collect_matched_commands_in_value(ev_val, None, &mut rows);
        }
    }
    rows
}

/// TOML 설정(`config.toml`)의 `[mcp_servers]`(및 비활성 스코프) 아래 인증 후보 필드를 방문한다.
/// 인라인 표(`http_headers = { Authorization = "..." }`)와 섹션 줄 끝 주석(`# ...`)을 모두 지원한다.
pub fn visit_toml_mcp_auth_fields<F>(path: &Path, mut visitor: F)
where
    F: FnMut(&str, &str, &str),
{
    let Ok((_, text)) = read_utf8_settings(path) else {
        return;
    };
    let Ok(doc) = strip_bom(&text).parse::<DocumentMut>() else {
        return;
    };
    for container_key in [
        "mcp_servers",
        "_clew_disabled_mcp_servers",
        "_clew_disabled_mcp",
    ] {
        let Some(servers) = doc.get(container_key).and_then(|v| v.as_table_like()) else {
            continue;
        };
        for (srv_name, srv_item) in servers.iter() {
            let Some(srv_tbl) = srv_item.as_table_like() else {
                continue;
            };
            if let Some(bt) = srv_tbl.get("bearer_token").and_then(|v| v.as_str()) {
                visitor(srv_name, "bearer_token", bt);
            }
            for hdr_field in ["headers", "http_headers"] {
                let Some(hdr_tbl) = srv_tbl.get(hdr_field).and_then(|v| v.as_table_like()) else {
                    continue;
                };
                for (hkey, hitem) in hdr_tbl.iter() {
                    if let Some(hval) = hitem.as_str() {
                        visitor(srv_name, hkey, hval);
                    }
                }
            }
        }
    }
}

/// TOML 텍스트에서 최상위 문자열 키(예: `description`)를 추출한다 (`cost.py:_extract_toml_description` 대응).
pub fn extract_toml_top_string(text: &str, key: &str) -> Option<String> {
    let doc: DocumentMut = strip_bom(text).parse().ok()?;
    doc.get(key)?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_hooks_and_json_or_toml_mcp_commands() {
        let dir = std::env::temp_dir().join(format!("clew-kern-se-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let claude_cfg = dir.join("settings.json");
        fs::write(
            &claude_cfg,
            "\u{feff}{\"hooks\":{\"PreToolUse\":[{\"matcher\":\"Bash\",\"hooks\":[{\"command\":\"cmd1\"}]}],\"Stop\":[{\"command\":\"cmd2\"}]}}",
        )
        .unwrap();
        let rows = read_hook_event_commands(&claude_cfg, Some("hooks"), &["PreToolUse", "Stop"]);
        assert_eq!(
            rows,
            vec![
                ("PreToolUse".to_string(), "cmd1".to_string()),
                ("Stop".to_string(), "cmd2".to_string()),
            ]
        );

        let agy_cfg = dir.join("agy_hooks.json");
        fs::write(
            &agy_cfg,
            r#"{"orca":{"PreToolUse":[{"hooks":[{"command":"orca-cmd"}]}]},"clew-hook":{"PreToolUse":[{"hooks":[{"command":"clew-cmd"}]}]}}"#,
        )
        .unwrap();
        let agy_rows = read_hook_event_commands(&agy_cfg, None, &["PreToolUse"]);
        assert_eq!(
            agy_rows,
            vec![
                ("PreToolUse".to_string(), "orca-cmd".to_string()),
                ("PreToolUse".to_string(), "clew-cmd".to_string()),
            ]
        );

        let mcp_json = dir.join("mcp.json");
        fs::write(
            &mcp_json,
            r#"{"_clew_disabled_mcpServers":{"clew-sh":{"command":"/bin/clew-sh"}}}"#,
        )
        .unwrap();
        assert_eq!(
            read_json_mcp_command(&mcp_json, "clew-sh").as_deref(),
            Some("/bin/clew-sh")
        );
        assert_eq!(read_json_mcp_server_names(&mcp_json), vec!["clew-sh"]);

        let codex_toml = dir.join("config.toml");
        fs::write(
            &codex_toml,
            "model = \"gpt-5\"\n\n[mcp_servers.clew-sh]\ncommand = \"C:\\\\bin\\\\clew-sh.exe\"\n",
        )
        .unwrap();
        assert_eq!(
            read_toml_mcp_command(&codex_toml, "clew-sh").as_deref(),
            Some(r"C:\bin\clew-sh.exe")
        );
        assert_eq!(read_toml_mcp_server_names(&codex_toml), vec!["clew-sh"]);

        assert_eq!(
            extract_toml_top_string("# clew-agent\ndescription = \"구현 전담\"\n", "description")
                .as_deref(),
            Some("구현 전담")
        );
        assert_eq!(
            extract_toml_top_string("description = 123\n", "description"),
            None
        );
        assert_eq!(
            extract_toml_top_string("description = [broken\n", "description"),
            None
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
