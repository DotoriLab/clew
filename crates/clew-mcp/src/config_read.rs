//! V6-04 3대 에이전트 MCP 설정 경로 · `clew-sh` 카탈로그 치환 · 등록 서버 목록/평문 인증 헤더 조회
//! (`clew/core/mcp.py` 경로 및 조회 도메인).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::clew_sh_bin_file_at;
use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::settings_edit::{
    read_ordered_json_object, visit_toml_mcp_auth_fields, MCP_SCOPES,
};
use serde_json::{json, Map, Value};
use toml_edit::DocumentMut;

use crate::catalog::{unwrap_servers_map, McpError, CLEW_SH_SERVER_NAME};
use crate::secret_check::{is_auth_header_name, is_env_reference_shape};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredMcpServer {
    pub agent: AgentId,
    pub name: String,
    pub enabled: bool,
    pub command: Option<String>,
    pub url: Option<String>,
    pub config_path: PathBuf,
    pub plaintext_auth_headers: Vec<String>,
}

pub fn claude_mcp_config_file_at(home: &Path) -> PathBuf {
    home.join(".claude.json")
}

pub fn codex_mcp_config_file_at(home: &Path) -> PathBuf {
    home.join(".codex").join("config.toml")
}

pub fn antigravity_mcp_config_file_at(home: &Path) -> PathBuf {
    home.join(".gemini").join("config").join("mcp_config.json")
}

pub fn antigravity_settings_file_at(home: &Path) -> PathBuf {
    home.join(".gemini").join("settings.json")
}

pub fn mcp_config_file_at(home: &Path, agent: AgentId) -> PathBuf {
    match agent {
        AgentId::Claude => claude_mcp_config_file_at(home),
        AgentId::Codex => codex_mcp_config_file_at(home),
        AgentId::Antigravity => antigravity_mcp_config_file_at(home),
    }
}

pub fn clew_sh_bin_path_at(home: &Path) -> PathBuf {
    clew_sh_bin_file_at(home)
}

pub fn clew_sh_catalog_at(home: &Path, bin_override: Option<&Path>) -> Map<String, Value> {
    let target = bin_override
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| clew_sh_bin_path_at(home).to_string_lossy().into_owned());
    let val = json!({
        "mcpServers": {
            CLEW_SH_SERVER_NAME: {
                "command": target,
                "args": ["mcp"]
            }
        }
    });
    val.as_object().cloned().unwrap_or_default()
}

pub fn resolve_clew_sh_catalog_at(
    home: &Path,
    catalog: &Map<String, Value>,
    bin_override: Option<&Path>,
) -> Map<String, Value> {
    let target = bin_override
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| clew_sh_bin_path_at(home).to_string_lossy().into_owned());
    let mut resolved = Map::new();
    for (name, spec_val) in unwrap_servers_map(catalog) {
        let Some(spec) = spec_val.as_object() else {
            continue;
        };
        let mut item = spec.clone();
        if name == CLEW_SH_SERVER_NAME
            && item.get("command").and_then(Value::as_str) == Some("<CLEW_SH_EXE>")
        {
            item.insert("command".to_string(), Value::String(target.clone()));
        }
        resolved.insert(name.clone(), Value::Object(item));
    }
    resolved
}

pub(crate) fn ensure_config_path_not_linked(home: &Path, path: &Path) -> Result<(), McpError> {
    if is_link(home) || is_link(path) {
        return Err(McpError::LinkedPath(path.to_path_buf()));
    }
    let mut cur = path.parent();
    while let Some(p) = cur {
        if is_link(p) {
            return Err(McpError::LinkedPath(p.to_path_buf()));
        }
        if p == home {
            break;
        }
        cur = p.parent();
    }
    Ok(())
}

fn collect_json_servers_at(
    home: &Path,
    agent: AgentId,
    path: &Path,
    out: &mut Vec<RegisteredMcpServer>,
) -> Result<(), McpError> {
    ensure_config_path_not_linked(home, path)?;
    if !path.exists() {
        return Ok(());
    }
    let (_, root) = read_ordered_json_object(path).map_err(|e| McpError::ConfigWrite {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    for &scope in MCP_SCOPES {
        let enabled = scope == "mcpServers";
        let Some(servers) = root.get(scope).and_then(Value::as_object) else {
            continue;
        };
        for (name, srv_val) in servers {
            let Some(srv) = srv_val.as_object() else {
                continue;
            };
            let mut plain_headers = Vec::new();
            for hfield in ["headers", "http_headers"] {
                if let Some(hdrs) = srv.get(hfield).and_then(Value::as_object) {
                    for (hk, hv) in hdrs {
                        if is_auth_header_name(hk)
                            && hv.as_str().is_some_and(|s| !is_env_reference_shape(s))
                        {
                            plain_headers.push(hk.clone());
                        }
                    }
                }
            }
            out.push(RegisteredMcpServer {
                agent,
                name: name.clone(),
                enabled,
                command: srv
                    .get("command")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                url: srv.get("url").and_then(Value::as_str).map(str::to_owned),
                config_path: path.to_path_buf(),
                plaintext_auth_headers: plain_headers,
            });
        }
    }
    Ok(())
}

fn collect_toml_servers_at(
    home: &Path,
    path: &Path,
    out: &mut Vec<RegisteredMcpServer>,
) -> Result<(), McpError> {
    ensure_config_path_not_linked(home, path)?;
    if !path.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(path).map_err(|e| McpError::ConfigWrite {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    let doc: DocumentMut =
        strip_bom(&raw)
            .parse()
            .map_err(|e: toml_edit::TomlError| McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: e.to_string(),
            })?;
    let mut auth_hits: Vec<(String, String)> = Vec::new();
    visit_toml_mcp_auth_fields(path, |srv, hk, hv| {
        if (hk == "bearer_token" || is_auth_header_name(hk)) && !is_env_reference_shape(hv) {
            auth_hits.push((srv.to_string(), hk.to_string()));
        }
    });

    for (scope, enabled) in [
        ("mcp_servers", true),
        ("_clew_disabled_mcp_servers", false),
        ("_clew_disabled_mcp", false),
    ] {
        let Some(servers) = doc.get(scope).and_then(|v| v.as_table_like()) else {
            continue;
        };
        for (name, item) in servers.iter() {
            let Some(tbl) = item.as_table_like() else {
                continue;
            };
            let plain: Vec<String> = auth_hits
                .iter()
                .filter(|(s, _)| s == name)
                .map(|(_, k)| k.clone())
                .collect();
            out.push(RegisteredMcpServer {
                agent: AgentId::Codex,
                name: name.to_string(),
                enabled,
                command: tbl
                    .get("command")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                url: tbl.get("url").and_then(|v| v.as_str()).map(str::to_owned),
                config_path: path.to_path_buf(),
                plaintext_auth_headers: plain,
            });
        }
    }
    Ok(())
}

/// 3대 에이전트 설정에 등록된 MCP 서버 목록과 평문 인증 헤더 경고를 조회한다 (링크 설정 파일은 즉시 거부).
pub fn list_registered_mcp_servers_at(
    home: &Path,
    agent_filter: Option<AgentId>,
) -> Result<Vec<RegisteredMcpServer>, McpError> {
    let mut list = Vec::new();
    for &agent in AgentId::ALL.iter() {
        if agent_filter.is_some_and(|wanted| wanted != agent) {
            continue;
        }
        match agent {
            AgentId::Claude => {
                collect_json_servers_at(home, agent, &claude_mcp_config_file_at(home), &mut list)?;
            }
            AgentId::Codex => {
                collect_toml_servers_at(home, &codex_mcp_config_file_at(home), &mut list)?;
            }
            AgentId::Antigravity => {
                collect_json_servers_at(
                    home,
                    agent,
                    &antigravity_mcp_config_file_at(home),
                    &mut list,
                )?;
                collect_json_servers_at(
                    home,
                    agent,
                    &antigravity_settings_file_at(home),
                    &mut list,
                )?;
            }
        }
    }
    Ok(list)
}
