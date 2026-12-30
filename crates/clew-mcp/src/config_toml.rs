//! V6-04 Codex `config.toml` `toml_edit` 표 병합·제거 계획기 (인라인 표 `mcp_servers = {...}` · 점 표기 지원, [중대 2B-3]).

use std::path::Path;

use clew_kernel::atomic::{check_writable, restore_encoding, strip_bom};
use serde_json::{Map, Value};
use toml_edit::{Array, DocumentMut, Item, Table, Value as TomlValue};

use crate::catalog::McpError;
use crate::config_store::{read_optional_bytes, PlannedConfigWrite};
use crate::render::render_codex_toml;

fn build_toml_server_table(spec: &Map<String, Value>) -> Table {
    let mut tbl = Table::new();
    tbl.set_implicit(false);
    if let Some(cmd) = spec.get("command").and_then(Value::as_str) {
        tbl.insert("command", toml_edit::value(cmd));
    }
    if let Some(args) = spec.get("args").and_then(Value::as_array) {
        let mut arr = Array::new();
        for a in args.iter().filter_map(Value::as_str) {
            arr.push(a);
        }
        tbl.insert("args", toml_edit::value(arr));
    }
    if let Some(cwd) = spec.get("cwd").and_then(Value::as_str) {
        tbl.insert("cwd", toml_edit::value(cwd));
    }
    if let Some(url) = spec.get("url").and_then(Value::as_str) {
        tbl.insert("url", toml_edit::value(url));
    }
    if let Some(env_map) = spec
        .get("env")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty())
    {
        let mut env_tbl = Table::new();
        env_tbl.set_implicit(false);
        for (ek, ev) in env_map {
            if let Some(evs) = ev.as_str() {
                env_tbl.insert(ek, toml_edit::value(evs));
            }
        }
        tbl.insert("env", Item::Table(env_tbl));
    }
    if let Some(hdr_map) = spec
        .get("headers")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty())
    {
        let mut hdr_tbl = Table::new();
        hdr_tbl.set_implicit(false);
        for (hk, hv) in hdr_map {
            if let Some(hvs) = hv.as_str() {
                hdr_tbl.insert(hk, toml_edit::value(hvs));
            }
        }
        tbl.insert("http_headers", Item::Table(hdr_tbl));
    }
    tbl
}

fn ensure_mutable_mcp_servers_table<'a>(
    doc: &'a mut DocumentMut,
    path: &Path,
) -> Result<&'a mut Table, McpError> {
    if !doc.contains_key("mcp_servers") {
        let mut fresh = Table::new();
        fresh.set_implicit(true);
        doc.insert("mcp_servers", Item::Table(fresh));
    }
    let converted = match doc.get("mcp_servers") {
        Some(Item::Value(TomlValue::InlineTable(inline))) => {
            let src_tbl = inline.clone().into_table();
            let mut clean = Table::new();
            let mut has_direct_value = false;
            for (k, v) in src_tbl.iter() {
                if let Some(sub_in) = v.as_inline_table() {
                    let mut sub_tbl = sub_in.clone().into_table();
                    sub_tbl.set_implicit(false);
                    clean.insert(k, Item::Table(sub_tbl));
                } else {
                    if v.is_value() {
                        has_direct_value = true;
                    }
                    clean.insert(k, v.clone());
                }
            }
            clean.set_implicit(!has_direct_value);
            Some(clean)
        }
        Some(Item::Table(_)) => None,
        _ => {
            return Err(McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: "'mcp_servers' 필드가 TOML 테이블이 아니다".to_string(),
            })
        }
    };
    if let Some(clean_tbl) = converted {
        doc.insert("mcp_servers", Item::Table(clean_tbl));
    }
    let Some(Item::Table(tbl)) = doc.get_mut("mcp_servers") else {
        unreachable!("ensured Item::Table");
    };
    tbl.set_dotted(false);
    let mut promote: Vec<(String, Table)> = Vec::new();
    for (k, v) in tbl.iter_mut() {
        if let Item::Table(sub) = v {
            sub.set_dotted(false);
        } else if let Some(sub_in) = v.as_inline_table() {
            let mut sub_tbl = sub_in.clone().into_table();
            sub_tbl.set_implicit(false);
            promote.push((k.to_string(), sub_tbl));
        }
    }
    for (k, sub_tbl) in promote {
        tbl.insert(&k, Item::Table(sub_tbl));
    }
    let has_direct_val = tbl.iter().any(|(_, v)| v.is_value());
    tbl.set_implicit(!has_direct_val);
    Ok(tbl)
}

pub(crate) fn plan_upsert_codex_toml(
    path: &Path,
    servers: &Map<String, Value>,
) -> Result<PlannedConfigWrite, McpError> {
    check_writable(path).map_err(|e| McpError::ConfigWrite {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    let original = read_optional_bytes(path)?;
    let existing = match &original {
        Some(bytes) => std::str::from_utf8(bytes)
            .map_err(|e| McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: e.to_string(),
            })?
            .to_string(),
        None => String::new(),
    };

    let base_body = strip_bom(&existing).replace("\r\n", "\n");
    let merged = if base_body.trim().is_empty() {
        format!("{}\n", render_codex_toml(servers))
    } else {
        let mut doc: DocumentMut =
            base_body
                .parse()
                .map_err(|e: toml_edit::TomlError| McpError::ConfigWrite {
                    path: path.to_path_buf(),
                    detail: e.to_string(),
                })?;
        let mcp_tbl = ensure_mutable_mcp_servers_table(&mut doc, path)?;
        for (name, spec_val) in servers {
            if let Some(spec) = spec_val.as_object() {
                mcp_tbl.insert(name, Item::Table(build_toml_server_table(spec)));
            }
        }
        let mut out = doc.to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    };

    let verified: DocumentMut =
        merged
            .parse()
            .map_err(|e: toml_edit::TomlError| McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: e.to_string(),
            })?;
    for name in servers.keys() {
        let present = verified
            .get("mcp_servers")
            .and_then(|v| v.as_table_like())
            .is_some_and(|t| t.contains_key(name));
        if !present {
            return Err(McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: format!("TOML 병합 검증 실패: mcp_servers.{name} 누락"),
            });
        }
    }
    let encoded = if existing.is_empty() {
        merged
    } else {
        restore_encoding(merged, &existing)
    };
    Ok(PlannedConfigWrite {
        path: path.to_path_buf(),
        original,
        planned: encoded.into_bytes(),
    })
}

pub(crate) fn plan_remove_codex_toml_servers(
    cfg: &Path,
    original: Vec<u8>,
    server_names: &[String],
) -> Result<Option<PlannedConfigWrite>, McpError> {
    let raw_str = std::str::from_utf8(&original).map_err(|e| McpError::ConfigWrite {
        path: cfg.to_path_buf(),
        detail: e.to_string(),
    })?;
    let mut doc: DocumentMut = strip_bom(raw_str)
        .parse()
        .map_err(|e: toml_edit::TomlError| McpError::ConfigWrite {
            path: cfg.to_path_buf(),
            detail: e.to_string(),
        })?;
    let mut changed = false;
    if let Some(tbl) = doc
        .get_mut("mcp_servers")
        .and_then(|v| v.as_table_like_mut())
    {
        for name in server_names {
            if tbl.remove(name).is_some() {
                changed = true;
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    let planned = restore_encoding(doc.to_string(), raw_str).into_bytes();
    Ok(Some(PlannedConfigWrite {
        path: cfg.to_path_buf(),
        original: Some(original),
        planned,
    }))
}
