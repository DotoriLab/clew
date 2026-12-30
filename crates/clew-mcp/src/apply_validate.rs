//! V6-04 공식 CLI(`claude` · `codex`) 적용·제거 argv 화이트리스트 검증기 ([중대 2B-1]).

use serde_json::{json, Map, Value};

use crate::catalog::{validate_server_spec, McpError};
use crate::render::is_bare_toml_key;
use crate::secret_check::find_secrets;

pub fn check_cli_server_name(name: &str) -> Result<(), McpError> {
    if !is_bare_toml_key(name) || name.starts_with('-') {
        Err(McpError::InvalidCliServerName(name.to_string()))
    } else {
        Ok(())
    }
}

pub(crate) fn find_unexpanded_placeholder(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' && bytes.get(i + 1).is_some_and(u8::is_ascii_uppercase) {
            let mut j = i + 2;
            while bytes
                .get(j)
                .is_some_and(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
            {
                j += 1;
            }
            if bytes.get(j) == Some(&b'>') {
                return Some(&text[i..=j]);
            }
        }
        i += 1;
    }
    None
}

pub fn check_placeholders(name: &str, spec: &Map<String, Value>) -> Result<(), McpError> {
    for field in ["command", "url", "cwd"] {
        if let Some(val) = spec.get(field).and_then(Value::as_str) {
            if let Some(tok) = find_unexpanded_placeholder(val) {
                return Err(McpError::PlaceholderRemaining {
                    server: name.to_string(),
                    token: tok.to_string(),
                });
            }
        }
    }
    if let Some(args) = spec.get("args").and_then(Value::as_array) {
        for arg in args.iter().filter_map(Value::as_str) {
            if let Some(tok) = find_unexpanded_placeholder(arg) {
                return Err(McpError::PlaceholderRemaining {
                    server: name.to_string(),
                    token: tok.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// [중대 2B-1] `remove_catalog_*`가 등급 1 승인으로 `add-json` / `add` 등 임의 명령을 실행하지 못하도록
/// 공식 `mcp remove` argv 형태(`claude mcp remove --scope user <name>` · `codex mcp remove <name>`)만 허용한다.
pub fn validate_remove_commands(commands: &[Vec<String>]) -> Result<(), McpError> {
    for argv in commands {
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        match refs.as_slice() {
            ["claude", "mcp", "remove", "--scope", "user", name] => check_cli_server_name(name)?,
            ["codex", "mcp", "remove", name] => check_cli_server_name(name)?,
            _ => {
                return Err(McpError::Schema(format!(
                    "MCP 제거 경로에는 공식 `mcp remove` 명령만 허용된다: {argv:?}"
                )))
            }
        }
    }
    Ok(())
}

/// `apply_catalog_*`가 공식 `mcp add-json` / `mcp add` 외의 임의 명령이나 미검증 비밀 페이로드를 실행하지 못하도록 검증한다.
pub fn validate_apply_commands(commands: &[Vec<String>]) -> Result<(), McpError> {
    for argv in commands {
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        match refs.as_slice() {
            ["claude", "mcp", "add-json", "--scope", "user", name, payload] => {
                check_cli_server_name(name)?;
                let parsed: Value = serde_json::from_str(payload).map_err(|e| {
                    McpError::Schema(format!("claude add-json 페이로드 JSON 오류 ({name}): {e}"))
                })?;
                let checked = validate_server_spec(name, &parsed)?;
                check_placeholders(name, &checked)?;
                let wrapped = json!({ "mcpServers": { (*name): parsed } });
                let hits = find_secrets(payload, Some(&wrapped));
                if !hits.is_empty() {
                    return Err(McpError::SecretDetected(hits));
                }
            }
            ["codex", "mcp", "add", name, "--url", url] => {
                check_cli_server_name(name)?;
                if url.trim().is_empty() {
                    return Err(McpError::Schema(format!(
                        "서버 '{name}'의 'url'은 비어 있지 않은 문자열이어야 한다."
                    )));
                }
                if let Some(tok) = find_unexpanded_placeholder(url) {
                    return Err(McpError::PlaceholderRemaining {
                        server: (*name).to_string(),
                        token: tok.to_string(),
                    });
                }
                let synth = json!({ "mcpServers": { (*name): { "url": url } } });
                let raw = serde_json::to_string(&synth).unwrap_or_default();
                let hits = find_secrets(&raw, Some(&synth));
                if !hits.is_empty() {
                    return Err(McpError::SecretDetected(hits));
                }
            }
            ["codex", "mcp", "add", name, "--", cmd, extra @ ..] => {
                check_cli_server_name(name)?;
                if cmd.trim().is_empty() {
                    return Err(McpError::Schema(format!(
                        "서버 '{name}'의 'command'는 비어 있지 않은 문자열이어야 한다."
                    )));
                }
                for item in std::iter::once(cmd).chain(extra.iter()) {
                    if let Some(tok) = find_unexpanded_placeholder(item) {
                        return Err(McpError::PlaceholderRemaining {
                            server: (*name).to_string(),
                            token: tok.to_string(),
                        });
                    }
                }
                let args_val: Vec<Value> = extra
                    .iter()
                    .map(|s| Value::String((*s).to_string()))
                    .collect();
                let synth = json!({
                    "mcpServers": { (*name): { "command": cmd, "args": args_val } }
                });
                let raw = serde_json::to_string(&synth).unwrap_or_default();
                let hits = find_secrets(&raw, Some(&synth));
                if !hits.is_empty() {
                    return Err(McpError::SecretDetected(hits));
                }
            }
            _ => {
                return Err(McpError::Schema(format!(
                    "MCP 적용 경로에는 공식 `mcp add`/`add-json` 명령만 허용된다: {argv:?}"
                )))
            }
        }
    }
    Ok(())
}
