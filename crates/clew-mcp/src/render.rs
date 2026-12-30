//! V6-04 3대 에이전트(`claude` · `codex` · `antigravity`) MCP 설정 조각 렌더러 및 명령줄 인용 포매터
//! (`clew/core/mcp.py:render_*` · `format_command` 대응).

use clew_contracts::AgentId;
use serde_json::{json, Map, Value};

use crate::catalog::{unwrap_servers_map, McpError};
use crate::secret_check::contains_brace_env_ref;

pub fn is_bare_toml_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn toml_basic_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\x08' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\x0c' => out.push_str("\\f"),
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

pub fn toml_key(key: &str) -> String {
    if is_bare_toml_key(key) {
        key.to_string()
    } else {
        toml_basic_string(key)
    }
}

fn has_env_ref_in_servers(servers: &Map<String, Value>) -> bool {
    for spec_val in servers.values() {
        let Some(spec) = spec_val.as_object() else {
            continue;
        };
        for field in ["env", "headers"] {
            if let Some(mapping) = spec.get(field).and_then(Value::as_object) {
                if mapping
                    .values()
                    .filter_map(Value::as_str)
                    .any(contains_brace_env_ref)
                {
                    return true;
                }
            }
        }
    }
    false
}

pub fn render_claude(servers: &Map<String, Value>) -> String {
    let unwrapped = unwrap_servers_map(servers);
    let body =
        serde_json::to_string_pretty(&json!({ "mcpServers": unwrapped })).unwrap_or_default();
    format!(
        "=== Claude Code (.mcp.json) ===\n\
         # 프로젝트 루트의 .mcp.json에 그대로 둘 수 있으며 ${{ENV_VAR}} 참조를 지원한다.\n\
         {body}"
    )
}

pub fn render_codex_toml(servers: &Map<String, Value>) -> String {
    let unwrapped = unwrap_servers_map(servers);
    let mut lines = vec![
        "# 주의: Codex config.toml의 env 값은 평문으로 저장될 수 있으므로 비밀값 직접 기입을 피한다."
            .to_string(),
    ];
    if has_env_ref_in_servers(unwrapped) {
        lines.push(
            "# 주의: Codex는 ${VAR}를 자동 치환하지 않고 리터럴로 전달할 수 있으므로 필요 시 env_vars · bearer_token_env_var · env_http_headers 등 공식 환경변수 참조 키를 사용한다."
                .to_string(),
        );
    }

    for (name, spec_val) in unwrapped {
        let Some(spec) = spec_val.as_object() else {
            continue;
        };
        let key = toml_key(name);
        lines.push(format!("[mcp_servers.{key}]"));
        if let Some(cmd) = spec.get("command").and_then(Value::as_str) {
            lines.push(format!("command = {}", toml_basic_string(cmd)));
        }
        if let Some(args) = spec.get("args").and_then(Value::as_array) {
            let formatted = args
                .iter()
                .filter_map(Value::as_str)
                .map(toml_basic_string)
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("args = [{formatted}]"));
        }
        if let Some(cwd) = spec.get("cwd").and_then(Value::as_str) {
            lines.push(format!("cwd = {}", toml_basic_string(cwd)));
        }
        if let Some(url) = spec.get("url").and_then(Value::as_str) {
            lines.push(format!("url = {}", toml_basic_string(url)));
        }
        if let Some(env_map) = spec
            .get("env")
            .and_then(Value::as_object)
            .filter(|m| !m.is_empty())
        {
            lines.push(String::new());
            lines.push(format!("[mcp_servers.{key}.env]"));
            for (ek, ev) in env_map {
                if let Some(evs) = ev.as_str() {
                    lines.push(format!("{} = {}", toml_key(ek), toml_basic_string(evs)));
                }
            }
        }
        if let Some(hdr_map) = spec
            .get("headers")
            .and_then(Value::as_object)
            .filter(|m| !m.is_empty())
        {
            lines.push(String::new());
            lines.push(format!("[mcp_servers.{key}.http_headers]"));
            for (hk, hv) in hdr_map {
                if let Some(hvs) = hv.as_str() {
                    lines.push(format!("{} = {}", toml_key(hk), toml_basic_string(hvs)));
                }
            }
        }
        lines.push(String::new());
    }
    lines.join("\n").trim_end().to_string()
}

pub fn render_codex(servers: &Map<String, Value>) -> String {
    format!(
        "=== Codex (config.toml) ===\n{}",
        render_codex_toml(servers)
    )
}

pub fn render_antigravity(servers: &Map<String, Value>) -> String {
    let unwrapped = unwrap_servers_map(servers);
    let body =
        serde_json::to_string_pretty(&json!({ "mcpServers": unwrapped })).unwrap_or_default();
    format!(
        "=== Antigravity (mcp_config.json) ===\n\
         # 주의: 환경변수 참조 치환 여부는 버전에 따라 다를 수 있으며 평문 비밀값 저장에 주의한다.\n\
         {body}"
    )
}

pub fn render_for_agent(servers: &Map<String, Value>, agent: AgentId) -> String {
    match agent {
        AgentId::Claude => render_claude(servers),
        AgentId::Codex => render_codex(servers),
        AgentId::Antigravity => render_antigravity(servers),
    }
}

pub fn render_catalog(servers: &Map<String, Value>, agent: Option<AgentId>) -> String {
    match agent {
        Some(target) => render_for_agent(servers, target),
        None => AgentId::ALL
            .iter()
            .map(|&a| render_for_agent(servers, a))
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

pub fn render_catalog_by_name(
    servers: &Map<String, Value>,
    agent: Option<&str>,
) -> Result<String, McpError> {
    let parsed = match agent {
        None => None,
        Some(raw) => {
            Some(AgentId::parse(raw).ok_or_else(|| McpError::UnsupportedAgent(raw.to_string()))?)
        }
    };
    Ok(render_catalog(servers, parsed))
}

/// Python `subprocess.list2cmdline(argv)`와 바이트 단위로 동일한 Windows 명령줄 인용.
pub fn format_command_windows(argv: &[String]) -> String {
    let mut result = String::new();
    for (idx, arg) in argv.iter().enumerate() {
        if idx > 0 {
            result.push(' ');
        }
        let needquote = arg.is_empty() || arg.contains([' ', '\t']);
        if needquote {
            result.push('"');
        }
        let mut bs_count = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                bs_count += 1;
            } else if ch == '"' {
                for _ in 0..(bs_count * 2) {
                    result.push('\\');
                }
                bs_count = 0;
                result.push_str("\\\"");
            } else {
                for _ in 0..bs_count {
                    result.push('\\');
                }
                bs_count = 0;
                result.push(ch);
            }
        }
        if needquote {
            for _ in 0..(bs_count * 2) {
                result.push('\\');
            }
            result.push('"');
        } else {
            for _ in 0..bs_count {
                result.push('\\');
            }
        }
    }
    result
}

/// Python `shlex.join(argv)`와 바이트 단위로 동일한 POSIX 명령줄 인용.
pub fn format_command_posix(argv: &[String]) -> String {
    let quote_one = |s: &str| -> String {
        if s.is_empty() {
            return "''".to_string();
        }
        let all_safe = s.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
        });
        if all_safe {
            s.to_string()
        } else {
            format!("'{}'", s.replace('\'', "'\"'\"'"))
        }
    };
    argv.iter()
        .map(|a| quote_one(a))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn format_command(argv: &[String]) -> String {
    if cfg!(windows) {
        format_command_windows(argv)
    } else {
        format_command_posix(argv)
    }
}
