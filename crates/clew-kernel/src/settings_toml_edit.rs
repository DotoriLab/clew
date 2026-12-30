//! Orca 프로필 제자리 `command` 치환 및 Codex `config.toml` MCP 바이트 보존 편집기
//! (`clew/core/settings_edit.py` `plan_rewrite_hook_commands` · `plan_toml_mcp_*` 대응, V5-04).

use std::collections::BTreeMap;
use std::path::Path;

use clew_contracts::serde_json::{self, Value};
use toml_edit::DocumentMut;

use crate::atomic::{is_link, write_atomic_bytes};
use crate::settings_edit::HOOK_SCOPES;
use crate::settings_json_edit::{
    encode_checked_json, hook_command_kind, is_clew_command, py_json_dumps_str, read_bom_and_utf8,
    SettingsEditError,
};

fn split_keepends(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        if ch == '\n' {
            out.push(&text[start..idx + 1]);
            start = idx + 1;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn toml_basic_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_target_toml_mcp_header(line: &str, server_name: &str) -> bool {
    let stripped = line.trim();
    if !stripped.starts_with('[') || stripped.starts_with("[[") {
        return false;
    }
    let Ok(doc) = format!("{stripped}\n__probe = 1\n").parse::<DocumentMut>() else {
        return false;
    };
    if doc.len() != 1 {
        return false;
    }
    let Some(servers) = doc.get("mcp_servers").and_then(|v| v.as_table_like()) else {
        return false;
    };
    if servers.len() != 1 {
        return false;
    }
    let Some(target) = servers.get(server_name).and_then(|v| v.as_table_like()) else {
        return false;
    };
    target.len() == 1 && target.contains_key("__probe")
}

fn is_target_toml_mcp_subtree(line: &str, server_name: &str) -> bool {
    let stripped = line.trim();
    if !stripped.starts_with('[') {
        return false;
    }
    let Ok(doc) = format!("{stripped}\n__probe = 1\n").parse::<DocumentMut>() else {
        return false;
    };
    if doc.len() != 1 {
        return false;
    }
    let Some(servers) = doc.get("mcp_servers").and_then(|v| v.as_table_like()) else {
        return false;
    };
    servers.len() == 1 && servers.contains_key(server_name)
}

/// `^(?P<prefix>\s*command\s*=\s*)(?P<val>"(?:\\.|[^"\\])*"|'[^']*')(?P<suffix>\s*(?:#[^\r\n]*)?\r?\n?)$` 매칭.
fn split_toml_command_line(line: &str) -> Option<(&str, &str)> {
    let ws1 = line.len() - line.trim_start_matches([' ', '\t']).len();
    let after_ws1 = &line[ws1..];
    let after_key = after_ws1.strip_prefix("command")?;
    let ws2 = after_key.len() - after_key.trim_start_matches([' ', '\t']).len();
    let after_ws2 = &after_key[ws2..];
    let after_eq = after_ws2.strip_prefix('=')?;
    let ws3 = after_eq.len() - after_eq.trim_start_matches([' ', '\t']).len();
    let prefix_len = ws1 + "command".len() + ws2 + 1 + ws3;
    let prefix = &line[..prefix_len];
    let rest = &line[prefix_len..];

    let bytes = rest.as_bytes();
    let val_len = match bytes.first().copied()? {
        b'"' => {
            let mut i = 1usize;
            loop {
                let b = *bytes.get(i)?;
                if b == b'\\' {
                    i += 2;
                } else if b == b'"' {
                    break i + 1;
                } else if b == b'\n' || b == b'\r' {
                    return None;
                } else {
                    i += 1;
                }
            }
        }
        b'\'' => {
            let close = rest[1..].find('\'')?;
            if rest[1..1 + close].contains(['\r', '\n']) {
                return None;
            }
            1 + close + 1
        }
        _ => return None,
    };

    let suffix = &rest[val_len..];
    let body_without_nl = suffix
        .strip_suffix("\r\n")
        .or_else(|| suffix.strip_suffix('\n'))
        .unwrap_or(suffix);
    let trimmed_comment = body_without_nl.trim_start_matches([' ', '\t']);
    if !trimmed_comment.is_empty() && !trimmed_comment.starts_with('#') {
        return None;
    }
    Some((prefix, suffix))
}

fn parsed_toml_mcp_command(doc: &DocumentMut, server_name: &str) -> Option<String> {
    doc.get("mcp_servers")?
        .as_table_like()?
        .get(server_name)?
        .as_table_like()?
        .get("command")?
        .as_str()
        .map(str::to_owned)
}

/// Codex `config.toml`에서 `[mcp_servers.<server_name>]`의 `command`만 바이트 보존으로 교체한다 (`settings_edit.py:plan_toml_mcp_command`).
pub fn plan_toml_mcp_command(
    path: &Path,
    server_name: &str,
    new_command: &str,
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, text) = read_bom_and_utf8(path)?;
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    let Some(cur_cmd) = parsed_toml_mcp_command(&doc, server_name) else {
        return Ok(None);
    };
    if cur_cmd == new_command {
        return Ok(None);
    }

    let mut out = String::with_capacity(text.len() + 32);
    let mut in_target = false;
    let mut replaced = false;
    for line in split_keepends(&text) {
        if line.trim_start().starts_with('[') {
            in_target = is_target_toml_mcp_header(line, server_name);
            out.push_str(line);
            continue;
        }
        if in_target && !replaced {
            if let Some((prefix, suffix)) = split_toml_command_line(line) {
                out.push_str(prefix);
                out.push_str(&toml_basic_string(new_command));
                out.push_str(suffix);
                replaced = true;
                continue;
            }
        }
        out.push_str(line);
    }
    if !replaced {
        return Ok(None);
    }
    let after: DocumentMut = out
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    if parsed_toml_mcp_command(&after, server_name).as_deref() != Some(new_command) {
        return Err(SettingsEditError::TomlVerifyFailed(path.to_path_buf()));
    }
    let mut bytes = Vec::with_capacity(out.len() + 3);
    if has_bom {
        bytes.extend_from_slice(b"\xef\xbb\xbf");
    }
    bytes.extend_from_slice(out.as_bytes());
    Ok(Some(bytes))
}

/// Codex `config.toml`에서 `[mcp_servers.<server_name>]` 및 하위 테이블만 바이트 보존으로 제거한다 (`settings_edit.py:plan_remove_toml_mcp_server`).
pub fn plan_remove_toml_mcp_server(
    path: &Path,
    server_name: &str,
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, text) = read_bom_and_utf8(path)?;
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    let has_server = doc
        .get("mcp_servers")
        .and_then(|v| v.as_table_like())
        .is_some_and(|t| t.contains_key(server_name));
    if !has_server {
        return Ok(None);
    }

    let mut out = String::with_capacity(text.len());
    let mut skipping = false;
    let mut removed_any = false;
    for line in split_keepends(&text) {
        if line.trim_start().starts_with('[') {
            if is_target_toml_mcp_subtree(line, server_name) {
                skipping = true;
                removed_any = true;
                continue;
            }
            skipping = false;
        }
        if !skipping {
            out.push_str(line);
        }
    }
    if !removed_any {
        return Ok(None);
    }
    let after: DocumentMut = out
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    let still_exists = after
        .get("mcp_servers")
        .and_then(|v| v.as_table_like())
        .is_some_and(|t| t.contains_key(server_name));
    if still_exists {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(out.len() + 3);
    if has_bom {
        bytes.extend_from_slice(b"\xef\xbb\xbf");
    }
    bytes.extend_from_slice(out.as_bytes());
    Ok(Some(bytes))
}

/// Orca 프로필 `settings.json`에 이미 등록된 clew 훅 `command`만 제자리 교체한다 (`settings_edit.py:plan_rewrite_hook_commands`).
pub fn plan_rewrite_hook_commands<F>(
    path: &Path,
    mut command_for_kind: F,
    native_event_kinds: Option<&BTreeMap<String, String>>,
) -> Result<Option<Vec<u8>>, SettingsEditError>
where
    F: FnMut(&str) -> String,
{
    if !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, original_text) = read_bom_and_utf8(path)?;
    let root_val: Value = serde_json::from_str(&original_text)
        .map_err(|e| SettingsEditError::InvalidJson(e.to_string()))?;
    if !root_val.is_object() {
        return Err(SettingsEditError::NotObject);
    }

    // JSON 문자열 토큰 스캔으로 HOOK_SCOPES 내부 `"command": "<clew-cmd>"` 스팬만 정확히 치환한다.
    let updated = rewrite_clew_commands_in_json_text(
        &original_text,
        &mut command_for_kind,
        native_event_kinds,
    )?;
    if updated == original_text {
        return Ok(None);
    }
    encode_checked_json(has_bom, &updated).map(Some)
}

fn rewrite_clew_commands_in_json_text<F>(
    original_text: &str,
    command_for_kind: &mut F,
    native_event_kinds: Option<&BTreeMap<String, String>>,
) -> Result<String, SettingsEditError>
where
    F: FnMut(&str) -> String,
{
    // 중복 선택 훅이 같은 이벤트 안에 있고 native_event_kinds가 주어졌을 때는 첫 번째 clew 항목만 남기고 치환한다.
    let mut text = original_text.to_string();
    if let Some(kind_map) = native_event_kinds {
        text = dedupe_native_event_clew_hooks(&text, kind_map)?;
    }

    let bytes = text.as_bytes();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut key_stack: Vec<Option<String>> = Vec::new();
    let mut pending_key: Option<String> = None;
    let mut expecting_key_in_obj: Vec<bool> = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                key_stack.push(pending_key.take());
                expecting_key_in_obj.push(true);
                i += 1;
            }
            b'[' => {
                key_stack.push(pending_key.take());
                expecting_key_in_obj.push(false);
                i += 1;
            }
            b'}' | b']' => {
                key_stack.pop();
                expecting_key_in_obj.pop();
                pending_key = None;
                i += 1;
            }
            b',' => {
                if let Some(top_is_obj) = expecting_key_in_obj.last_mut() {
                    if !key_stack.is_empty() {
                        // 객체 안의 쉼표면 다음 문자열은 키다.
                        // 컨테이너 종류를 구분하기 위해 key_stack과 병렬로 본다.
                    }
                    let _ = top_is_obj;
                }
                pending_key = None;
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
                let mut j = end;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let decoded: String = serde_json::from_str(&text[start..end])
                    .map_err(|e| SettingsEditError::InvalidJson(e.to_string()))?;
                if bytes.get(j) == Some(&b':') {
                    pending_key = Some(decoded);
                    i = j + 1;
                } else if pending_key.as_deref() == Some("command") {
                    let in_hook_scope = key_stack
                        .get(1)
                        .and_then(|k| k.as_deref())
                        .is_some_and(|s| HOOK_SCOPES.contains(&s));
                    if in_hook_scope && is_clew_command(&decoded) {
                        let ev_name = key_stack.get(2).and_then(|k| k.as_deref()).unwrap_or("");
                        let target_kind = native_event_kinds
                            .and_then(|m| m.get(ev_name).cloned())
                            .or_else(|| hook_command_kind(&decoded));
                        if let Some(k) = target_kind {
                            let new_cmd = command_for_kind(&k);
                            if !is_clew_command(&new_cmd) {
                                return Err(SettingsEditError::ReplacementNotClew(new_cmd));
                            }
                            if new_cmd != decoded {
                                edits.push((start, end, py_json_dumps_str(&new_cmd)));
                            }
                        }
                    }
                    pending_key = None;
                }
            }
            _ => i += 1,
        }
    }

    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (s, e, rep) in edits {
        text.replace_range(s..e, &rep);
    }
    Ok(text)
}

fn dedupe_native_event_clew_hooks(
    text: &str,
    _kind_map: &BTreeMap<String, String>,
) -> Result<String, SettingsEditError> {
    let root0 = crate::settings_json_span::load_root_object(text)?;
    let mut events_to_dedupe: Vec<(String, String)> = Vec::new();
    for scope_item in &root0.items {
        let Some(scope_name) = scope_item.key.as_deref() else {
            continue;
        };
        if !HOOK_SCOPES.contains(&scope_name) || !scope_item.node.value.is_object() {
            continue;
        }
        for ev_item in &scope_item.node.items {
            let Some(ev_name) = ev_item.key.as_deref().filter(|k| !k.is_empty()) else {
                continue;
            };
            let mut cmds = Vec::new();
            crate::settings_edit::collect_commands_in_value(&ev_item.node.value, &mut cmds);
            if cmds.iter().filter(|c| is_clew_command(c)).count() > 1 {
                events_to_dedupe.push((scope_name.to_string(), ev_name.to_string()));
            }
        }
    }
    let mut cleaned = text.to_string();
    for (scope_name, ev_name) in events_to_dedupe {
        cleaned = crate::settings_json_edit::remove_duplicate_event_clew_hooks(
            &cleaned,
            &scope_name,
            &ev_name,
        )?;
    }
    Ok(cleaned)
}

pub fn write_planned_settings_bytes(
    path: &Path,
    planned: Option<&[u8]>,
    keep_initial_backup: bool,
) -> Result<bool, SettingsEditError> {
    let Some(bytes) = planned else {
        return Ok(false);
    };
    write_atomic_bytes(path, bytes, keep_initial_backup).map_err(|e| SettingsEditError::Io {
        path: path.to_path_buf(),
        error: e,
    })?;
    Ok(true)
}
