//! V6-04 MCP 카탈로그 평문 비밀 3종(`토큰` · `개인키` · `비밀 대입`) 및 인증 헤더 형태 검사
//! (`clew/core/mcp.py:find_secrets` · `_plain_secret_values` 대응).

use clew_contracts::ValueKind;
use clew_security::scan_secrets;
use serde_json::{Map, Value};

use crate::catalog::{unwrap_servers_map, McpSecretFinding};

pub fn contains_brace_env_ref(s: &str) -> bool {
    let mut rest = s;
    while let Some(pos) = rest.find("${") {
        let after = &rest[pos + 2..];
        if let Some(end) = after.find('}') {
            if end > 0 {
                return true;
            }
        }
        rest = after;
    }
    false
}

pub(crate) fn names_secret(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let segs: Vec<&str> = lower.split(['_', '-']).collect();
    let has_secret_kw = segs.iter().any(|&s| {
        matches!(
            s,
            "apikey"
                | "key"
                | "secret"
                | "token"
                | "password"
                | "passwd"
                | "pwd"
                | "credential"
                | "credentials"
                | "authorization"
                | "cookie"
        )
    }) || segs.windows(2).any(|w| w == ["api", "key"]);

    let has_non_secret_suffix = segs.len() >= 2
        && matches!(
            *segs.last().unwrap(),
            "file"
                | "path"
                | "dir"
                | "url"
                | "uri"
                | "env"
                | "var"
                | "name"
                | "id"
                | "type"
                | "mode"
        );
    has_secret_kw && !has_non_secret_suffix
}

fn is_literal_secret_value(value: &str) -> bool {
    value.chars().count() >= 8
        && !value.starts_with(['$', '%', '-'])
        && !contains_brace_env_ref(value)
}

fn parse_cli_flag(arg: &str) -> Option<(&str, Option<&str>)> {
    let body = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-'))?;
    let (name, val) = match body.split_once('=') {
        Some((n, v)) => (n, Some(v)),
        None => (body, None),
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some((name, val))
}

fn plain_secret_values(spec: &Map<String, Value>) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(args) = spec.get("args").and_then(Value::as_array) {
        for (idx, item) in args.iter().enumerate() {
            let Some(arg_str) = item.as_str() else {
                continue;
            };
            let Some((flag_name, inline_val)) = parse_cli_flag(arg_str) else {
                continue;
            };
            if !names_secret(flag_name) {
                continue;
            }
            let val = match inline_val {
                Some(v) => v,
                None => args.get(idx + 1).and_then(Value::as_str).unwrap_or(""),
            };
            if is_literal_secret_value(val) {
                found.push(val.to_string());
            }
        }
    }
    for field in ["env", "headers"] {
        if let Some(mapping) = spec.get(field).and_then(Value::as_object) {
            for (key, val_item) in mapping {
                if let Some(val) = val_item.as_str() {
                    if names_secret(key) && is_literal_secret_value(val) {
                        found.push(val.to_string());
                    }
                }
            }
        }
    }
    found
}

fn push_ascii_escaped_json(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) <= 0x7E => out.push(c),
            c if (c as u32) <= 0xFFFF => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => {
                let mut utf16 = [0u16; 2];
                for u in c.encode_utf16(&mut utf16) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
}

fn line_of(text: &str, value: &str) -> usize {
    let utf8_json = serde_json::to_string(value).unwrap_or_default();
    let utf8_needle = utf8_json
        .get(1..utf8_json.len().saturating_sub(1))
        .unwrap_or(value);
    if !utf8_needle.is_empty() {
        if let Some(idx) = text.find(utf8_needle) {
            return text[..idx].bytes().filter(|&b| b == b'\n').count() + 1;
        }
    }
    let mut ascii_needle = String::new();
    push_ascii_escaped_json(&mut ascii_needle, value);
    if !ascii_needle.is_empty() {
        if let Some(idx) = text.find(&ascii_needle) {
            return text[..idx].bytes().filter(|&b| b == b'\n').count() + 1;
        }
    }
    1
}

fn mcp_secret_kind(kind: ValueKind) -> Option<&'static str> {
    match kind {
        ValueKind::Token => Some("토큰"),
        ValueKind::PrivateKey => Some("개인키"),
        ValueKind::SecretAssign => Some("비밀 대입"),
        _ => None,
    }
}

fn push_unique_finding(out: &mut Vec<McpSecretFinding>, item: McpSecretFinding) {
    if !out.contains(&item) {
        out.push(item);
    }
}

/// 카탈로그 원문 및 정규화 JSON에서 비밀 3종(`토큰` · `개인키` · `비밀 대입`)과 플래그/env/headers 평문 비밀을 찾는다 (`mcp.py:find_secrets`).
pub fn find_secrets(text: &str, data: Option<&Value>) -> Vec<McpSecretFinding> {
    let mut findings = Vec::new();
    for hit in scan_secrets(text, &[]) {
        if let Some(label) = mcp_secret_kind(hit.kind) {
            push_unique_finding(
                &mut findings,
                McpSecretFinding {
                    line: hit.line,
                    kind: label,
                },
            );
        }
    }
    if let Some(val) = data {
        if let Ok(normalized) = serde_json::to_string_pretty(val) {
            for hit in scan_secrets(&normalized, &[]) {
                if let Some(label) = mcp_secret_kind(hit.kind) {
                    push_unique_finding(
                        &mut findings,
                        McpSecretFinding {
                            line: hit.line,
                            kind: label,
                        },
                    );
                }
            }
        }
        if let Some(obj) = val.as_object() {
            for spec_val in unwrap_servers_map(obj).values() {
                if let Some(spec) = spec_val.as_object() {
                    for plain in plain_secret_values(spec) {
                        push_unique_finding(
                            &mut findings,
                            McpSecretFinding {
                                line: line_of(text, &plain),
                                kind: "비밀 대입",
                            },
                        );
                    }
                }
            }
        }
    }
    findings
}

pub(crate) fn is_auth_header_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "auth",
        "token",
        "api-key",
        "apikey",
        "api_key",
        "secret",
        "bearer",
        "credential",
        "cookie",
        "password",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
        || names_secret(key)
}

fn is_valid_env_ident(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() >= 2
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

pub fn is_env_reference_shape(raw_val: &str) -> bool {
    let check_tok = |tok: &str| -> bool {
        if let Some(inner) = tok.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
            return is_valid_env_ident(inner.strip_prefix("env:").unwrap_or(inner));
        }
        if let Some(var) = tok.strip_prefix('$') {
            return is_valid_env_ident(var);
        }
        if let Some(var) = tok.strip_prefix('%').and_then(|s| s.strip_suffix('%')) {
            return is_valid_env_ident(var);
        }
        false
    };
    let trimmed = raw_val.trim();
    if trimmed.is_empty() || trimmed == "***" || check_tok(trimmed) {
        return true;
    }
    if let Some(prefix) = trimmed.get(..6) {
        if prefix.eq_ignore_ascii_case("bearer")
            && trimmed
                .as_bytes()
                .get(6)
                .is_some_and(u8::is_ascii_whitespace)
        {
            if let Some(rest) = trimmed.get(7..) {
                return check_tok(rest.trim_start());
            }
        }
    }
    false
}

/// 카탈로그 서버들의 인증 헤더 형태만 검사해 환경변수 참조(`${VAR}`)가 아닌 헤더 경고 목록을 돌려준다 (값 비노출).
pub fn inspect_plaintext_header_warnings(servers: &Map<String, Value>) -> Vec<String> {
    let mut warnings = Vec::new();
    for (srv_name, spec_val) in unwrap_servers_map(servers) {
        let Some(spec) = spec_val.as_object() else {
            continue;
        };
        for field in ["headers", "http_headers"] {
            let Some(hdrs) = spec.get(field).and_then(Value::as_object) else {
                continue;
            };
            for (hkey, hval) in hdrs {
                if is_auth_header_name(hkey)
                    && hval.as_str().is_some_and(|s| !is_env_reference_shape(s))
                {
                    warnings.push(format!(
                        "{srv_name}.{hkey}: 인증 헤더 값이 환경변수 참조(${{ENV_VAR}}) 형태가 아니다"
                    ));
                }
            }
        }
    }
    warnings
}
