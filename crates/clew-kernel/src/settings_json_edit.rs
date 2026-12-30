//! 바이트 보존 JSON 설정 편집기 (`clew/core/settings_edit.py` JSON 쓰기 대응, V5-04).
//! 에이전트별 훅 모양 조립은 `clew-agents::hook_entry`에 두고, 이 모듈은 에이전트를 모르는
//! 바이트 보존 JSON 삽입·제거·원자 쓰기 커널로 유지한다 (`PLAN_v2.md` 4.1절 ADR-31).

use std::fs;
use std::path::Path;

use clew_contracts::serde_json::{self, Value};

use crate::atomic::{check_writable, clew_backup_path, is_link, write_atomic_bytes};
use crate::settings_edit::{HOOK_SCOPES, MCP_SCOPES};
use crate::settings_json_span::{
    delete_from_node, insert_into_node, load_root_object, SpanItem, SpanNode, CLEW_HOOK_TOKEN,
    CREATED_JSON,
};
pub(crate) use crate::settings_json_span::{encode_checked_json, read_bom_and_utf8};
pub use crate::settings_json_span::{
    hook_command_kind, is_clew_command, py_json_dumps, py_json_dumps_str, SettingsEditError,
};

/// 지정한 `path`(예: `["hooks", "PreToolUse"]`) 배열 끝에 `element`를 바이트 보존으로 추가한다 (`settings_edit.py:add_hook`).
pub fn add_hook_entry(
    text: &str,
    path: &[&str],
    element: &Value,
) -> Result<String, SettingsEditError> {
    let root = load_root_object(text)?;
    let mut cur = &root;
    for (depth, &key) in path.iter().enumerate() {
        if !cur.value.is_object() {
            return Err(SettingsEditError::PathNotObject(path[..depth].join(".")));
        }
        let found = cur.items.iter().rfind(|it| it.key.as_deref() == Some(key));
        let Some(matched) = found else {
            let mut nested = Value::Array(vec![element.clone()]);
            for &inner in path[depth + 1..].iter().rev() {
                let mut m = serde_json::Map::new();
                m.insert(inner.to_string(), nested);
                nested = Value::Object(m);
            }
            let snippet = format!("{}: {}", py_json_dumps_str(key), py_json_dumps(&nested));
            return Ok(insert_into_node(text, cur, &snippet));
        };
        cur = &matched.node;
    }
    let Some(arr) = cur.value.as_array() else {
        return Err(SettingsEditError::PathNotArray(path.join(".")));
    };
    if arr.contains(element) {
        Ok(text.to_string())
    } else {
        Ok(insert_into_node(text, cur, &py_json_dumps(element)))
    }
}

fn is_only_clew_value(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            if let Some(cmd) = map.get("command").and_then(Value::as_str) {
                return is_clew_command(cmd);
            }
            if let Some(hooks_arr) = map.get("hooks").and_then(Value::as_array) {
                return !hooks_arr.is_empty() && hooks_arr.iter().all(is_only_clew_value);
            }
            !map.is_empty() && map.values().all(is_only_clew_value)
        }
        Value::Array(arr) => !arr.is_empty() && arr.iter().all(is_only_clew_value),
        _ => false,
    }
}

fn find_removable_in<'a>(
    text: &str,
    node: &'a SpanNode,
    items: &'a [SpanItem],
) -> Option<(&'a SpanNode, usize)> {
    for item in items {
        let exact_created = match &item.key {
            None => true,
            Some(k) => {
                text.get(item.start..item.end())
                    == Some(
                        format!(
                            "{}: {}",
                            py_json_dumps_str(k),
                            py_json_dumps(&item.node.value)
                        )
                        .as_str(),
                    )
            }
        };
        if is_only_clew_value(&item.node.value) && exact_created {
            let idx = node
                .items
                .iter()
                .position(|cand| cand.start == item.start && cand.end() == item.end())?;
            return Some((node, idx));
        }
        if let Some(found) = find_removable_in(text, &item.node, &item.node.items) {
            return Some(found);
        }
    }
    None
}

fn find_hollow_clew_hook(root: &SpanNode) -> Option<(&SpanNode, usize)> {
    for (idx, item) in root.items.iter().enumerate() {
        if item.key.as_deref() == Some(CLEW_HOOK_TOKEN) {
            if let Some(map) = item.node.value.as_object() {
                if !map.is_empty()
                    && map
                        .values()
                        .all(|v| v.as_array().is_some_and(Vec::is_empty))
                {
                    return Some((root, idx));
                }
            }
        }
    }
    None
}

/// JSON 텍스트에서 clew 소유 훅 항목만 바이트 보존으로 제거하고 `(새 텍스트, 경고 목록)`을 돌려준다 (`settings_edit.py:remove_hooks`).
pub fn remove_hooks_text(text: &str) -> Result<(String, Vec<String>), SettingsEditError> {
    let mut current = text.to_string();
    let mut warnings = Vec::new();
    loop {
        let root = load_root_object(&current)?;
        let scoped: Vec<SpanItem> = root
            .items
            .iter()
            .filter(|it| it.key.as_deref().is_some_and(|k| HOOK_SCOPES.contains(&k)))
            .cloned()
            .collect();
        let found =
            find_removable_in(&current, &root, &scoped).or_else(|| find_hollow_clew_hook(&root));
        let Some((node, idx)) = found else {
            return Ok((current, warnings));
        };
        let item = &node.items[idx];
        if item.key.is_none()
            && !node.items[idx + 1..]
                .iter()
                .all(|rest| is_only_clew_value(&rest.node.value))
        {
            warnings.push("clew 항목 뒤에 다른 항목이 있다. clew 항목만 제거했다".to_string());
        }
        current = delete_from_node(&current, node, idx);
    }
}

fn count_clew_commands_in_scopes(text: &str) -> Result<usize, SettingsEditError> {
    let val: Value =
        serde_json::from_str(text).map_err(|e| SettingsEditError::InvalidJson(e.to_string()))?;
    let Some(obj) = val.as_object() else {
        return Err(SettingsEditError::NotObject);
    };
    let mut cmds = Vec::new();
    for &scope in HOOK_SCOPES {
        if let Some(sub) = obj.get(scope) {
            crate::settings_edit::collect_commands_in_value(sub, &mut cmds);
        }
    }
    Ok(cmds.iter().filter(|c| is_clew_command(c)).count())
}

/// `(배열 경로, JSON 원소)` 목록으로 훅 설정 파일의 목표 바이트를 계산한다 (`settings_edit.py:plan_install`).
pub fn plan_install_entries(
    path: &Path,
    entries: &[(Vec<String>, Value)],
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if is_link(path) || path.parent().is_some_and(is_link) {
        return Err(SettingsEditError::Linked(path.to_path_buf()));
    }
    let mut wanted: Vec<&(Vec<String>, Value)> = Vec::new();
    for item in entries {
        if !wanted.contains(&item) {
            wanted.push(item);
        }
    }
    let add_all = |start_text: &str| -> Result<String, SettingsEditError> {
        let mut acc = start_text.to_string();
        for (p, elem) in &wanted {
            let refs: Vec<&str> = p.iter().map(String::as_str).collect();
            acc = add_hook_entry(&acc, &refs, elem)?;
        }
        Ok(acc)
    };

    let (has_bom, text) = if path.exists() {
        read_bom_and_utf8(path)?
    } else {
        (false, String::from_utf8_lossy(CREATED_JSON).into_owned())
    };
    let added = add_all(&text)?;
    if added == text && count_clew_commands_in_scopes(&text)? == wanted.len() {
        return Ok(None);
    }
    let (stripped, _) = remove_hooks_text(&text)?;
    let rebuilt = add_all(&stripped)?;
    encode_checked_json(has_bom, &rebuilt).map(Some)
}

pub fn install_hook_entries_file(
    path: &Path,
    entries: &[(Vec<String>, Value)],
    keep_initial_backup: bool,
) -> Result<bool, SettingsEditError> {
    let Some(bytes) = plan_install_entries(path, entries)? else {
        return Ok(false);
    };
    write_atomic_bytes(path, &bytes, keep_initial_backup).map_err(|e| SettingsEditError::Io {
        path: path.to_path_buf(),
        error: e,
    })?;
    Ok(true)
}

fn made_by_clew(path: &Path) -> bool {
    if is_link(path) {
        return false;
    }
    let bak = clew_backup_path(path);
    !(bak.exists() && fs::read(&bak).is_ok_and(|b| b == CREATED_JSON))
}

/// 파일에서 clew 훅 항목만 원자적으로 제거한다 (`settings_edit.py:uninstall_hooks`).
pub fn uninstall_hooks_file(
    path: &Path,
    keep_backup: bool,
) -> Result<(bool, Vec<String>), SettingsEditError> {
    if is_link(path) || path.parent().is_some_and(is_link) {
        return Err(SettingsEditError::Linked(path.to_path_buf()));
    }
    if !path.exists() {
        return Ok((false, Vec::new()));
    }
    let (has_bom, text) = read_bom_and_utf8(path)?;
    let (new_text, warnings) = remove_hooks_text(&text)?;
    if new_text == text {
        return Ok((false, warnings));
    }
    let data = encode_checked_json(has_bom, &new_text)?;
    if data == CREATED_JSON && keep_backup && made_by_clew(path) {
        check_writable(path).map_err(|e| SettingsEditError::Io {
            path: path.to_path_buf(),
            error: e,
        })?;
        fs::remove_file(path).map_err(|e| SettingsEditError::Io {
            path: path.to_path_buf(),
            error: e,
        })?;
    } else {
        write_atomic_bytes(path, &data, keep_backup).map_err(|e| SettingsEditError::Io {
            path: path.to_path_buf(),
            error: e,
        })?;
    }
    Ok((true, warnings))
}

/// JSON MCP 설정(`mcp_config.json` · `.claude.json`)에서 `server_name`의 `command`만 바이트 보존으로 교체한 바이트를 계산한다.
pub fn plan_json_mcp_command(
    path: &Path,
    server_name: &str,
    new_command: &str,
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, text) = read_bom_and_utf8(path)?;
    let root = load_root_object(&text)?;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for top_item in &root.items {
        if !top_item
            .key
            .as_deref()
            .is_some_and(|k| MCP_SCOPES.contains(&k))
            || !top_item.node.value.is_object()
        {
            continue;
        }
        for srv_item in &top_item.node.items {
            if srv_item.key.as_deref() != Some(server_name) || !srv_item.node.value.is_object() {
                continue;
            }
            for field_item in &srv_item.node.items {
                if field_item.key.as_deref() == Some("command") {
                    if let Some(cur_cmd) = field_item.node.value.as_str() {
                        if cur_cmd != new_command {
                            edits.push((
                                field_item.node.start,
                                field_item.node.end,
                                py_json_dumps_str(new_command),
                            ));
                        }
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut updated = text;
    for (s, e, rep) in edits {
        updated.replace_range(s..e, &rep);
    }
    encode_checked_json(has_bom, &updated).map(Some)
}

/// JSON MCP 설정에서 `server_name` 서버 엔트리만 바이트 보존으로 제거한 바이트를 계산한다.
pub fn plan_remove_json_mcp_server(
    path: &Path,
    server_name: &str,
) -> Result<Option<Vec<u8>>, SettingsEditError> {
    if !path.is_file() || is_link(path) {
        return Ok(None);
    }
    let (has_bom, original) = read_bom_and_utf8(path)?;
    let _ = load_root_object(&original)?;
    let mut text = original.clone();
    loop {
        let root = load_root_object(&text)?;
        let mut target: Option<(&SpanNode, usize)> = None;
        for top_item in &root.items {
            if !top_item
                .key
                .as_deref()
                .is_some_and(|k| MCP_SCOPES.contains(&k))
                || !top_item.node.value.is_object()
            {
                continue;
            }
            if let Some(idx) = top_item
                .node
                .items
                .iter()
                .position(|it| it.key.as_deref() == Some(server_name))
            {
                target = Some((&top_item.node, idx));
                break;
            }
        }
        let Some((parent_node, idx)) = target else {
            break;
        };
        text = delete_from_node(&text, parent_node, idx);
    }
    if text == original {
        return Ok(None);
    }
    encode_checked_json(has_bom, &text).map(Some)
}

/// 한 이벤트 안에 clew 훅이 2개 이상 있을 때 첫 번째만 남기고 두 번째부터의 clew 항목만 제자리에서 지운다
/// (`settings_edit.py:_remove_duplicate_event_clew_hooks`). 같은 그룹의 사용자 훅은 그대로 보존한다.
pub(crate) fn remove_duplicate_event_clew_hooks(
    text: &str,
    scope: &str,
    event: &str,
) -> Result<String, SettingsEditError> {
    let mut current = text.to_string();
    loop {
        let root = load_root_object(&current)?;
        let Some(scope_item) = root
            .items
            .iter()
            .rfind(|x| x.key.as_deref() == Some(scope) && x.node.value.is_object())
        else {
            return Ok(current);
        };
        let Some(event_item) = scope_item
            .node
            .items
            .iter()
            .rfind(|x| x.key.as_deref() == Some(event) && x.node.value.is_array())
        else {
            return Ok(current);
        };
        let ev_node = &event_item.node;
        let mut seen_first = false;
        let mut removed_one = false;

        for (idx, entry_item) in ev_node.items.iter().enumerate() {
            let val = &entry_item.node.value;
            if is_only_clew_value(val) {
                if !seen_first {
                    seen_first = true;
                } else {
                    current = delete_from_node(&current, ev_node, idx);
                    removed_one = true;
                    break;
                }
            } else if val
                .as_object()
                .and_then(|m| m.get("hooks"))
                .is_some_and(Value::is_array)
            {
                if let Some(h_item) = entry_item
                    .node
                    .items
                    .iter()
                    .rfind(|x| x.key.as_deref() == Some("hooks") && x.node.value.is_array())
                {
                    let h_node = &h_item.node;
                    for (h_idx, sub_item) in h_node.items.iter().enumerate() {
                        if is_only_clew_value(&sub_item.node.value) {
                            if !seen_first {
                                seen_first = true;
                            } else {
                                current = delete_from_node(&current, h_node, h_idx);
                                removed_one = true;
                                break;
                            }
                        }
                    }
                }
                if removed_one {
                    break;
                }
            }
        }
        if !removed_one {
            return Ok(current);
        }
    }
}
