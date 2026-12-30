//! JSON 바이트 스팬 파서 · Python `json.dumps(ensure_ascii=False)` 호환 직렬화기 · clew 훅 명령 인식기
//! (`clew/core/settings_edit.py` 하위 파서 대응, V5-04).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_contracts::serde_json::{self, Value};

use crate::atomic::is_link;
use crate::py_err::format_python_json_decode_error;

pub(crate) const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";
pub(crate) const CREATED_JSON: &[u8] = b"{}\n";
pub(crate) const CLEW_HOOK_TOKEN: &str = "clew-hook";

#[derive(Debug)]
pub enum SettingsEditError {
    Linked(PathBuf),
    NonUtf8(PathBuf),
    InvalidJson(String),
    NotObject,
    PathNotObject(String),
    PathNotArray(String),
    ReplacementNotClew(String),
    InvalidToml(String),
    TomlVerifyFailed(PathBuf),
    Io { path: PathBuf, error: io::Error },
}

impl fmt::Display for SettingsEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Linked(p) => {
                write!(
                    f,
                    "설정 파일 경로가 심볼릭 링크 · 정션이다: {}",
                    p.display()
                )
            }
            Self::NonUtf8(p) => write!(f, "UTF-8이 아니다: {}", p.display()),
            Self::InvalidJson(msg) => write!(f, "JSON이 깨졌다: {msg}"),
            Self::NotObject => f.write_str("최상위 값이 객체가 아니다"),
            Self::PathNotObject(p) => write!(f, "객체가 아니다: {p}"),
            Self::PathNotArray(p) => write!(f, "배열이 아니다: {p}"),
            Self::ReplacementNotClew(cmd) => {
                write!(f, "대체 command가 clew 형식이 아니다: {cmd}")
            }
            Self::InvalidToml(msg) => write!(f, "TOML 구문 오류: {msg}"),
            Self::TomlVerifyFailed(p) => {
                write!(f, "{}: TOML command 치환 검증에 실패했다", p.display())
            }
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for SettingsEditError {}

fn is_word_or_dot_hyphen(ch: Option<char>) -> bool {
    ch.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn find_clew_entry_end(command: &str) -> Option<usize> {
    for ext_tok in ["clew-hook.py", "clew-hook.exe"] {
        let mut from = 0usize;
        while let Some(rel) = command[from..].find(ext_tok) {
            let start = from + rel;
            let end = start + ext_tok.len();
            let prev = command[..start].chars().next_back();
            let prev_ok =
                prev.is_none_or(|c| c.is_whitespace() || matches!(c, '\\' | '/' | '"' | '\''));
            let next = command[end..].chars().next();
            if prev_ok && !is_word_or_dot_hyphen(next) {
                return Some(end);
            }
            from = start + 1;
        }
    }
    {
        let mut from = 0usize;
        while let Some(rel) = command[from..].find(CLEW_HOOK_TOKEN) {
            let start = from + rel;
            let end = start + CLEW_HOOK_TOKEN.len();
            let prev = command[..start].chars().next_back();
            let next = command[end..].chars().next();
            if matches!(prev, Some('\\' | '/')) && !is_word_or_dot_hyphen(next) {
                return Some(end);
            }
            from = start + 1;
        }
    }
    {
        let trimmed = command.trim_start_matches(char::is_whitespace);
        let ws_len = command.len() - trimmed.len();
        let (after_q, q_len) = match trimmed.chars().next() {
            Some(q @ ('"' | '\'')) => (&trimmed[q.len_utf8()..], q.len_utf8()),
            _ => (trimmed, 0),
        };
        if let Some(rest) = after_q.strip_prefix(CLEW_HOOK_TOKEN) {
            if !is_word_or_dot_hyphen(rest.chars().next()) {
                return Some(ws_len + q_len + CLEW_HOOK_TOKEN.len());
            }
        }
    }
    {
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
                        if let Some(rest) = after_m[ws_len..].strip_prefix("clew.hook") {
                            if !is_word_or_dot_hyphen(rest.chars().next()) {
                                return Some(i + 2 + ws_len + "clew.hook".len());
                            }
                        }
                    }
                }
            }
            i += 1;
        }
    }
    None
}

pub fn is_clew_command(command: &str) -> bool {
    find_clew_entry_end(command).is_some()
}

pub fn hook_command_kind(command: &str) -> Option<String> {
    let end = find_clew_entry_end(command)?;
    let mut tail = &command[end..];
    if let Some(s) = tail.strip_prefix("\\\"") {
        tail = s;
    } else if let Some(s) = tail.strip_prefix(['"', '\'']) {
        tail = s;
    }
    let ws1: usize = tail
        .chars()
        .take_while(|c| c.is_whitespace())
        .map(char::len_utf8)
        .sum();
    if ws1 == 0 {
        return None;
    }
    let after_ws1 = &tail[ws1..];
    let agent_len = after_ws1
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if agent_len == 0 {
        return None;
    }
    let after_agent = &after_ws1[agent_len..];
    let ws2: usize = after_agent
        .chars()
        .take_while(|c| c.is_whitespace())
        .map(char::len_utf8)
        .sum();
    if ws2 == 0 {
        return None;
    }
    let after_ws2 = &after_agent[ws2..];
    let kind_len = after_ws2
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if kind_len == 0 {
        return None;
    }
    Some(after_ws2[..kind_len].to_string())
}

pub fn py_json_dumps_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn py_json_dumps(val: &Value) -> String {
    match val {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => py_json_dumps_str(s),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(py_json_dumps).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Object(map) => {
            let ordered_keys: Vec<&str> = if map.len() == 3
                && map.contains_key("type")
                && map.contains_key("command")
                && map.contains_key("timeout")
            {
                vec!["type", "command", "timeout"]
            } else if map.len() == 2 && map.contains_key("matcher") && map.contains_key("hooks") {
                vec!["matcher", "hooks"]
            } else {
                map.keys().map(String::as_str).collect()
            };
            let parts: Vec<String> = ordered_keys
                .into_iter()
                .filter_map(|k| {
                    map.get(k)
                        .map(|v| format!("{}: {}", py_json_dumps_str(k), py_json_dumps(v)))
                })
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SpanNode {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) value: Value,
    pub(crate) items: Vec<SpanItem>,
}

#[derive(Debug, Clone)]
pub(crate) struct SpanItem {
    pub(crate) start: usize,
    pub(crate) key: Option<String>,
    pub(crate) node: SpanNode,
}

impl SpanItem {
    pub(crate) const fn end(&self) -> usize {
        self.node.end
    }
}

fn skip_json_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn scan_json_string_end(bytes: &[u8], quote_idx: usize) -> Result<usize, SettingsEditError> {
    let mut i = quote_idx + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Ok(i + 1),
            _ => i += 1,
        }
    }
    Err(SettingsEditError::InvalidJson(
        "닫히지 않은 문자열".to_string(),
    ))
}

fn scan_json_primitive_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len()
        && !matches!(
            bytes[i],
            b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']' | b':'
        )
    {
        i += 1;
    }
    i
}

fn parse_span_node(text: &str, idx: usize) -> Result<SpanNode, SettingsEditError> {
    let bytes = text.as_bytes();
    let start = skip_json_ws(bytes, idx);
    let Some(&head) = bytes.get(start) else {
        return Err(SettingsEditError::InvalidJson("예기치 않은 끝".to_string()));
    };
    if head != b'{' && head != b'[' {
        let end = if head == b'"' {
            scan_json_string_end(bytes, start)?
        } else {
            scan_json_primitive_end(bytes, start)
        };
        let val: Value = serde_json::from_str(&text[start..end])
            .map_err(|e| SettingsEditError::InvalidJson(e.to_string()))?;
        return Ok(SpanNode {
            start,
            end,
            value: val,
            items: Vec::new(),
        });
    }

    let is_object = head == b'{';
    let close_byte = if is_object { b'}' } else { b']' };
    let mut items = Vec::new();
    let mut i = skip_json_ws(bytes, start + 1);
    while bytes.get(i).copied() != Some(close_byte) {
        if i >= bytes.len() {
            return Err(SettingsEditError::InvalidJson(
                "닫히지 않은 컨테이너".to_string(),
            ));
        }
        let item_start = i;
        let key = if is_object {
            let key_end = scan_json_string_end(bytes, i)?;
            let parsed_key: String = serde_json::from_str(&text[i..key_end])
                .map_err(|e| SettingsEditError::InvalidJson(e.to_string()))?;
            let colon_idx = skip_json_ws(bytes, key_end);
            i = colon_idx + 1;
            Some(parsed_key)
        } else {
            None
        };
        let child = parse_span_node(text, i)?;
        i = skip_json_ws(bytes, child.end);
        if bytes.get(i) == Some(&b',') {
            i = skip_json_ws(bytes, i + 1);
        }
        items.push(SpanItem {
            start: item_start,
            key,
            node: child,
        });
    }
    let end = i + 1;
    let value = if is_object {
        let mut map = serde_json::Map::new();
        for it in &items {
            if let Some(k) = &it.key {
                map.insert(k.clone(), it.node.value.clone());
            }
        }
        Value::Object(map)
    } else {
        Value::Array(items.iter().map(|it| it.node.value.clone()).collect())
    };
    Ok(SpanNode {
        start,
        end,
        value,
        items,
    })
}

pub(crate) fn load_root_object(text: &str) -> Result<SpanNode, SettingsEditError> {
    let val: Value = serde_json::from_str(text)
        .map_err(|e| SettingsEditError::InvalidJson(format_python_json_decode_error(text, &e)))?;
    if !val.is_object() {
        return Err(SettingsEditError::NotObject);
    }
    parse_span_node(text, 0)
}

pub(crate) fn insert_into_node(text: &str, node: &SpanNode, snippet: &str) -> String {
    if node.items.is_empty() {
        let at = node.start + 1;
        return format!("{} {snippet} {}", &text[..at], &text[at..]);
    }
    let last = &node.items[node.items.len() - 1];
    let before = &text[..last.start];
    let trimmed = before.trim_end_matches([' ', '\t', '\r', '\n']);
    let gap = if trimmed.len() == before.len() {
        " "
    } else {
        &before[trimmed.len()..]
    };
    format!(
        "{},{gap}{snippet}{}",
        &text[..last.end()],
        &text[last.end()..]
    )
}

pub(crate) fn delete_from_node(text: &str, node: &SpanNode, index: usize) -> String {
    let items = &node.items;
    let mut start = items[index].start;
    let mut end = items[index].end();
    if items.len() == 1 {
        if text.get(node.start + 1..start) == Some(" ") && text.get(end..end + 1) == Some(" ") {
            start -= 1;
            end += 1;
        }
    } else if index + 1 < items.len() {
        end = items[index + 1].start;
    } else {
        start = items[index - 1].end();
    }
    format!("{}{}", &text[..start], &text[end..])
}

pub(crate) fn read_bom_and_utf8(path: &Path) -> Result<(bool, String), SettingsEditError> {
    if is_link(path) || path.parent().is_some_and(is_link) {
        return Err(SettingsEditError::Linked(path.to_path_buf()));
    }
    let raw = fs::read(path).map_err(|e| SettingsEditError::Io {
        path: path.to_path_buf(),
        error: e,
    })?;
    let (has_bom, slice) = match raw.strip_prefix(UTF8_BOM) {
        Some(rest) => (true, rest),
        None => (false, raw.as_slice()),
    };
    let text = String::from_utf8(slice.to_vec())
        .map_err(|_| SettingsEditError::NonUtf8(path.to_path_buf()))?;
    Ok((has_bom, text))
}

pub(crate) fn encode_checked_json(has_bom: bool, text: &str) -> Result<Vec<u8>, SettingsEditError> {
    load_root_object(text)?;
    let mut out = Vec::with_capacity(text.len() + if has_bom { 3 } else { 0 });
    if has_bom {
        out.extend_from_slice(UTF8_BOM);
    }
    out.extend_from_slice(text.as_bytes());
    Ok(out)
}
