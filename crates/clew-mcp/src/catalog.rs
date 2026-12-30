//! V6-04 MCP 카탈로그(`.mcp.json`) 오류 타입, 링크 거부 및 스키마 검증 (`clew/core/mcp.py:load_catalog` 대응).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_contracts::ApprovalTier;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::py_err::format_python_json_decode_error;
use serde_json::{Map, Value};

use crate::secret_check::find_secrets;

pub const CLEW_SH_SERVER_NAME: &str = "clew-sh";
pub const APPLY_TIMEOUT: Duration = Duration::from_secs(30);
pub const EXTERNAL_MCP_APPROVAL_TIER: ApprovalTier = ApprovalTier::Tier2;
pub const MCP_REMOVE_APPROVAL_TIER: ApprovalTier = ApprovalTier::Tier1;

/// 카탈로그 평문 비밀 적중 위치 (원문 비밀값은 절대 담지 않는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSecretFinding {
    pub line: usize,
    pub kind: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpError {
    MissingCatalog(PathBuf),
    LinkedPath(PathBuf),
    ReadFailed {
        path: PathBuf,
        detail: String,
    },
    JsonSyntax {
        path: PathBuf,
        line: usize,
        col: usize,
        detail: String,
    },
    Schema(String),
    SecretDetected(Vec<McpSecretFinding>),
    PlaceholderRemaining {
        server: String,
        token: String,
    },
    InvalidCliServerName(String),
    UnsupportedAgent(String),
    InsufficientApproval {
        action: &'static str,
        have: u8,
        need: u8,
        method: &'static str,
    },
    ConfigWrite {
        path: PathBuf,
        detail: String,
    },
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCatalog(p) => write!(f, "카탈로그 파일이 없다: {}", p.display()),
            Self::LinkedPath(p) => {
                write!(
                    f,
                    "심볼릭 링크 · 정션 경로는 허용하지 않는다: {}",
                    p.display()
                )
            }
            Self::ReadFailed { path, detail } => {
                write!(f, "카탈로그를 읽지 못했다 ({}): {detail}", path.display())
            }
            Self::JsonSyntax {
                path,
                line,
                col,
                detail,
            } => {
                write!(
                    f,
                    "JSON 구문 오류 ({}, {line}줄 {col}열): {detail}",
                    path.display()
                )
            }
            Self::Schema(msg) => f.write_str(msg),
            Self::SecretDetected(findings) => {
                let summary = findings
                    .iter()
                    .map(|hit| format!("{}줄({})", hit.line, hit.kind))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    f,
                    "카탈로그에 평문 비밀값이 감지되어 출력을 중단했다: {summary}. 비밀값은 \"${{ENV_VAR}}\" 같은 환경변수 참조로 바꾼다."
                )
            }
            Self::PlaceholderRemaining { server, token } => write!(
                f,
                "서버 '{server}'에 미치환 자리표시자 '{token}'가 남아 있어 적용할 수 없다. 실제 경로·값으로 바꾼 뒤 다시 실행한다."
            ),
            Self::InvalidCliServerName(name) => write!(
                f,
                "서버 이름 '{name}'은 공식 CLI 적용에 허용되지 않는다 (영문자 · 숫자 · 밑줄 · 하이픈만 허용하며 '-'로 시작할 수 없다)."
            ),
            Self::UnsupportedAgent(agent) => {
                write!(
                    f,
                    "지원하지 않는 에이전트다: {agent} (claude, codex, antigravity)"
                )
            }
            Self::InsufficientApproval {
                action,
                have,
                need,
                method,
            } => write!(
                f,
                "외부 MCP {action}에는 등급 {need} 사람 확인 승인이 필수다 (실제 등급: {have}, 수단: {method})."
            ),
            Self::ConfigWrite { path, detail } => {
                write!(f, "MCP 설정 쓰기 실패 ({}): {detail}", path.display())
            }
        }
    }
}

impl std::error::Error for McpError {}

pub(crate) fn unwrap_servers_map(catalog: &Map<String, Value>) -> &Map<String, Value> {
    if let Some(raw) = catalog.get("mcpServers").and_then(Value::as_object) {
        if raw.values().all(Value::is_object) {
            return raw;
        }
    }
    catalog
}

fn validate_str_dict(val: &Value, field: &str, server: &str) -> Result<(), McpError> {
    let ok = val
        .as_object()
        .is_some_and(|m| m.values().all(Value::is_string));
    if ok {
        Ok(())
    } else {
        Err(McpError::Schema(format!(
            "서버 '{server}'의 '{field}'는 문자열 키-값 객체여야 한다."
        )))
    }
}

pub fn validate_server_spec(name: &str, spec_val: &Value) -> Result<Map<String, Value>, McpError> {
    if name.trim().is_empty() {
        return Err(McpError::Schema(
            "서버 이름은 비어 있지 않은 문자열이어야 한다.".to_string(),
        ));
    }
    let Some(spec) = spec_val.as_object() else {
        return Err(McpError::Schema(format!(
            "서버 '{name}'의 정의는 JSON 객체여야 한다."
        )));
    };
    let cmd = spec.get("command");
    let url = spec.get("url");
    if cmd.is_none_or(Value::is_null) && url.is_none_or(Value::is_null) {
        return Err(McpError::Schema(format!(
            "서버 '{name}'에는 'command' 또는 'url' 중 하나가 있어야 한다."
        )));
    }
    for (field, label) in [
        ("command", "command"),
        ("url", "url"),
        ("cwd", "cwd"),
        ("type", "type"),
    ] {
        if let Some(v) = spec.get(field) {
            if !v.is_null() && v.as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err(McpError::Schema(format!(
                    "서버 '{name}'의 '{label}'은 비어 있지 않은 문자열이어야 한다."
                )));
            }
        }
    }
    if let Some(args) = spec.get("args") {
        if !args.is_null()
            && !args
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string))
        {
            return Err(McpError::Schema(format!(
                "서버 '{name}'의 'args'는 문자열 배열이어야 한다."
            )));
        }
    }
    if let Some(env_v) = spec.get("env") {
        validate_str_dict(env_v, "env", name)?;
    }
    if let Some(hdr_v) = spec.get("headers") {
        validate_str_dict(hdr_v, "headers", name)?;
    }
    Ok(spec.clone())
}

/// `.mcp.json` 카탈로그를 읽고 심볼릭 링크 거부 · 스키마 · 평문 비밀 3종을 검사해 서버 맵을 돌려준다 (`mcp.py:load_catalog`).
pub fn load_catalog(path: &Path, check_secrets: bool) -> Result<Map<String, Value>, McpError> {
    if is_link(path) {
        return Err(McpError::LinkedPath(path.to_path_buf()));
    }
    if !path.is_file() {
        return Err(McpError::MissingCatalog(path.to_path_buf()));
    }
    let bytes = fs::read(path).map_err(|e| McpError::ReadFailed {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    let raw_utf8 = std::str::from_utf8(&bytes).map_err(|e| McpError::ReadFailed {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    let raw = strip_bom(raw_utf8);
    let data: Value = serde_json::from_str(raw).map_err(|e| {
        let py_full = format_python_json_decode_error(raw, &e);
        let detail = py_full
            .split_once(": line ")
            .map_or_else(|| py_full.clone(), |(head, _)| head.to_string());
        let line = e.line().max(1);
        let byte_col = e.column().max(1);
        let seg = raw.split('\n').nth(line - 1).unwrap_or("");
        let byte_offset = byte_col.saturating_sub(1).min(seg.len());
        let valid_prefix = match std::str::from_utf8(&seg.as_bytes()[..byte_offset]) {
            Ok(s) => s,
            Err(u) => &seg[..u.valid_up_to()],
        };
        let col = valid_prefix.chars().count() + 1;
        McpError::JsonSyntax {
            path: path.to_path_buf(),
            line,
            col,
            detail,
        }
    })?;

    let Some(root_obj) = data.as_object() else {
        return Err(McpError::Schema(
            "카탈로그 최상위에 'mcpServers' 객체가 있어야 한다.".to_string(),
        ));
    };
    let Some(servers_val) = root_obj.get("mcpServers") else {
        return Err(McpError::Schema(
            "카탈로그 최상위에 'mcpServers' 객체가 있어야 한다.".to_string(),
        ));
    };
    let Some(servers_obj) = servers_val.as_object().filter(|m| !m.is_empty()) else {
        return Err(McpError::Schema(
            "'mcpServers'는 서버가 1개 이상 들어 있는 JSON 객체여야 한다.".to_string(),
        ));
    };

    let mut validated = Map::new();
    for (name, spec_val) in servers_obj {
        let checked = validate_server_spec(name, spec_val)?;
        validated.insert(name.clone(), Value::Object(checked));
    }

    if check_secrets {
        let findings = find_secrets(raw, Some(&data));
        if !findings.is_empty() {
            return Err(McpError::SecretDetected(findings));
        }
    }
    Ok(validated)
}
