//! MCP 서버(`clew-sh`)의 `args`(`--allow-write <DIR>`) 바이트 보존 조회 · 갱신 편집기 (V5-06 · V5-12).

use std::path::Path;

use clew_contracts::serde_json::Value;
use toml_edit::DocumentMut;

use crate::atomic::{is_link, strip_bom};
use crate::settings_edit::{read_json_object, read_utf8_settings, MCP_SCOPES};
use crate::settings_json_span::{
    encode_checked_json, insert_into_node, load_root_object, py_json_dumps, py_json_dumps_str,
    read_bom_and_utf8, SettingsEditError,
};

fn same_allow_write_dir(a: &str, b: &str) -> bool {
    let ta = a.trim().trim_end_matches(['/', '\\']);
    let tb = b.trim().trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        ta.replace('/', "\\")
            .eq_ignore_ascii_case(&tb.replace('/', "\\"))
    } else {
        ta == tb
    }
}

fn collect_existing_allow_writes(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--allow-write" {
            if let Some(val) = args.get(i + 1) {
                out.push(val.clone());
                i += 2;
                continue;
            }
        } else if let Some(val) = args[i].strip_prefix("--allow-write=") {
            out.push(val.to_string());
        }
        i += 1;
    }
    out
}

fn compute_merged_mcp_args(
    existing: Option<&[String]>,
    new_dirs: &[String],
) -> Option<Vec<String>> {
    if new_dirs.is_empty() {
        return None;
    }
    let mut args: Vec<String> = match existing {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ => vec!["mcp".to_string()],
    };
    let mut known = collect_existing_allow_writes(&args);
    let mut changed = false;
    for dir in new_dirs {
        let trimmed = dir.trim();
        if trimmed.is_empty() || known.iter().any(|k| same_allow_write_dir(k, trimmed)) {
            continue;
        }
        args.push("--allow-write".to_string());
        args.push(trimmed.to_string());
        known.push(trimmed.to_string());
        changed = true;
    }
    changed.then_some(args)
}

/// JSON MCP 설정(`mcp_config.json` · `settings.json` · `.claude.json`)에서 `server_name`의 `args` 배열을 읽는다.
pub fn read_json_mcp_args(path: &Path, server_name: &str) -> Option<Vec<String>> {
    let root = read_json_object(path).ok()?;
    for &scope in MCP_SCOPES {
        if let Some(arr) = root
            .get(scope)
            .and_then(Value::as_object)
            .and_then(|servers| servers.get(server_name))
            .and_then(Value::as_object)
            .and_then(|srv| srv.get("args"))
            .and_then(Value::as_array)
        {
            let items: Option<Vec<String>> =
                arr.iter().map(|v| v.as_str().map(str::to_owned)).collect();
            return items;
        }
    }
    None
}

/// JSON MCP 설정에서 `server_name`의 `args`에 `--allow-write <DIR>`를 바이트 보존으로 병합한 바이트를 계산한다.
pub fn plan_json_mcp_allow_write(
    path: &Path,
    server_name: &str,
    dirs: &[String],
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if dirs.is_empty() || !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, original) = read_bom_and_utf8(path)?;
    let _ = load_root_object(&original)?;
    let mut text = original.clone();

    for &scope in MCP_SCOPES {
        let root = load_root_object(&text)?;
        let Some(top_item) = root
            .items
            .iter()
            .rfind(|it| it.key.as_deref() == Some(scope) && it.node.value.is_object())
        else {
            continue;
        };
        let Some(srv_item) = top_item
            .node
            .items
            .iter()
            .rfind(|it| it.key.as_deref() == Some(server_name) && it.node.value.is_object())
        else {
            continue;
        };
        let args_item = srv_item
            .node
            .items
            .iter()
            .rfind(|it| it.key.as_deref() == Some("args"));
        let existing_args: Option<Vec<String>> = match args_item {
            Some(ai) => {
                let Some(arr) = ai.node.value.as_array() else {
                    return Err(SettingsEditError::PathNotArray(format!(
                        "{scope}.{server_name}.args"
                    )));
                };
                let mut vec = Vec::with_capacity(arr.len());
                for elem in arr {
                    let Some(s) = elem.as_str() else {
                        return Err(SettingsEditError::PathNotArray(format!(
                            "{scope}.{server_name}.args"
                        )));
                    };
                    vec.push(s.to_string());
                }
                Some(vec)
            }
            None => None,
        };
        let Some(next_args) = compute_merged_mcp_args(existing_args.as_deref(), dirs) else {
            continue;
        };
        let next_val = Value::Array(next_args.into_iter().map(Value::String).collect());
        if let Some(ai) = args_item {
            let start = ai.node.start;
            let end = ai.node.end;
            text.replace_range(start..end, &py_json_dumps(&next_val));
        } else {
            let snippet = format!(
                "{}: {}",
                py_json_dumps_str("args"),
                py_json_dumps(&next_val)
            );
            text = insert_into_node(&text, &srv_item.node, &snippet);
        }
    }

    if text == original {
        return Ok(None);
    }
    encode_checked_json(has_bom, &text).map(Some)
}

/// TOML 설정(`config.toml`)에서 `[mcp_servers.<server_name>]`의 `args` 문자열 배열을 읽는다.
pub fn read_toml_mcp_args(path: &Path, server_name: &str) -> Option<Vec<String>> {
    let (_, text) = read_utf8_settings(path).ok()?;
    let doc: DocumentMut = strip_bom(&text).parse().ok()?;
    let arr = doc
        .get("mcp_servers")?
        .as_table_like()?
        .get(server_name)?
        .as_table_like()?
        .get("args")?
        .as_array()?;
    arr.iter().map(|v| v.as_str().map(str::to_owned)).collect()
}

/// Codex `config.toml`의 `[mcp_servers.<server_name>]`에 `--allow-write <DIR>`를 병합한다.
pub fn plan_toml_mcp_allow_write(
    path: &Path,
    server_name: &str,
    dirs: &[String],
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if dirs.is_empty() || !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, text) = read_bom_and_utf8(path)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(|v| v.as_table_like_mut())
    else {
        return Ok(None);
    };
    let Some(srv) = servers
        .get_mut(server_name)
        .and_then(|v| v.as_table_like_mut())
    else {
        return Ok(None);
    };
    let existing: Option<Vec<String>> = match srv.get("args") {
        Some(item) => {
            let Some(arr) = item.as_array() else {
                return Err(SettingsEditError::PathNotArray(format!(
                    "mcp_servers.{server_name}.args"
                )));
            };
            let mut list = Vec::with_capacity(arr.len());
            for elem in arr.iter() {
                let Some(s) = elem.as_str() else {
                    return Err(SettingsEditError::PathNotArray(format!(
                        "mcp_servers.{server_name}.args"
                    )));
                };
                list.push(s.to_string());
            }
            Some(list)
        }
        None => None,
    };
    let Some(next_args) = compute_merged_mcp_args(existing.as_deref(), dirs) else {
        return Ok(None);
    };

    let mut toml_arr = toml_edit::Array::new();
    for a in &next_args {
        toml_arr.push(a.as_str());
    }
    srv.insert("args", toml_edit::value(toml_arr));

    let out = doc.to_string();
    let verify: DocumentMut = out
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingsEditError::InvalidToml(e.to_string()))?;
    let verified_args: Option<Vec<String>> = verify
        .get("mcp_servers")
        .and_then(|v| v.as_table_like())
        .and_then(|t| t.get(server_name))
        .and_then(|v| v.as_table_like())
        .and_then(|t| t.get("args"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_owned)).collect());
    if verified_args.as_deref() != Some(next_args.as_slice()) {
        return Err(SettingsEditError::TomlVerifyFailed(path.to_path_buf()));
    }

    let mut bytes = Vec::with_capacity(out.len() + 3);
    if has_bom {
        bytes.extend_from_slice(b"\xef\xbb\xbf");
    }
    bytes.extend_from_slice(out.as_bytes());
    Ok(Some(bytes))
}
