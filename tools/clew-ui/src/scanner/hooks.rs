//! 세 에이전트의 훅과 보관(비활성) 훅 (`clew-agents::is_clew_hook_command` · `clew-kernel::settings_edit`).

use super::{origin, ScanContext, SUMMARY_CHARS};
use crate::mask;
use crate::model::*;
use clew_kernel::settings_edit::collect_commands_in_value;
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn scan(context: &mut ScanContext) {
    // 켜진 훅과 보관 훅이 함께 쓴다: 내용이 같은 훅이 양쪽에 있어도 id가 겹치지 않는다.
    let mut seen = HashMap::new();
    scan_active(context, &mut seen);
    scan_stashed(context, &mut seen);
}

/// 내용까지 같은 훅을 구분하는 순번.
#[derive(Default)]
struct Copies {
    /// 켜진 · 보관을 합친 순번 (id용).
    total: usize,
    /// 그중 보관 훅의 수 (보관 쪽 토글 대상 지정용).
    stashed: usize,
}

type Seen = HashMap<String, Copies>;

/// 훅 1개가 있는 자리.
struct Place<'a> {
    file: &'a HookFile,
    group: Option<&'a str>,
    event: &'a str,
}

fn scan_active(context: &mut ScanContext, seen: &mut Seen) {
    for file in hook_files(context.home) {
        let Some(root) = context.read_json(&file.path) else {
            continue;
        };
        let groups: Vec<(Option<&str>, &Value)> = if file.grouped {
            root.as_object()
                .into_iter()
                .flatten()
                .map(|(name, events)| (Some(name.as_str()), events))
                .collect()
        } else {
            root.get("hooks").map(|h| (None, h)).into_iter().collect()
        };
        for (group, events) in groups {
            for (event, entries) in events.as_object().into_iter().flatten() {
                let place = Place {
                    file: &file,
                    group,
                    event,
                };
                for entry in entries.as_array().into_iter().flatten() {
                    context
                        .report
                        .items
                        .push(hook_item(&place, entry, true, seen));
                }
            }
        }
    }
}

fn scan_stashed(context: &mut ScanContext, seen: &mut Seen) {
    let path = hook_stash_path(context.home);
    if !path.exists() {
        return;
    }
    let Some(value) = context.read_json(&path) else {
        return;
    };
    let Ok(stash) = serde_json::from_value::<HookStash>(value) else {
        context.warn(&path, "스태시 형식이 틀렸다");
        return;
    };
    let files = hook_files(context.home);
    for hook in stash.hooks {
        let Some(file) = files.iter().find(|f| f.path == hook.file) else {
            context.warn(&path, "스태시에 알 수 없는 훅 파일이 있다");
            continue;
        };
        let place = Place {
            file,
            group: hook.group.as_deref(),
            event: &hook.event,
        };
        context
            .report
            .items
            .push(hook_item(&place, &hook.entry, false, seen));
    }
}

fn bare_clew_hook_in_exec_position(command: &str) -> bool {
    let mut from = 0usize;
    while let Some(rel) = command[from..].find("clew-hook") {
        let start = from + rel;
        let end = start + "clew-hook".len();
        let prev = command[..start].chars().next_back();
        let next = command[end..].chars().next();
        let after_ok = next
            .map(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
            .unwrap_or(true);
        let before_ok = matches!(prev, Some('\\' | '/'))
            || command[..start]
                .trim_start()
                .trim_start_matches(['"', '\''])
                .is_empty();
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

pub(crate) fn is_clew_hook_command(command: &str) -> bool {
    if !clew_agents::is_clew_hook_command(command) {
        return false;
    }
    if command.contains("clew-hook.py")
        || command.contains("clew-hook.exe")
        || command.contains("clew.hook")
    {
        return true;
    }
    bare_clew_hook_in_exec_position(command)
}

fn hook_item(place: &Place, entry: &Value, enabled: bool, seen: &mut Seen) -> HarnessItem {
    let &Place { file, group, event } = place;
    let mut commands = Vec::new();
    collect_commands_in_value(entry, &mut commands);
    let managed = commands.iter().any(|c| is_clew_hook_command(c));
    let labels: Vec<String> = commands.iter().map(|c| mask::command_label(c)).collect();
    let summary = if labels.is_empty() {
        "command 없는 훅".into()
    } else {
        labels.join(" · ")
    };
    let detail = if managed {
        Some("clew 선택 기능 탭에서 제어한다".into())
    } else {
        entry
            .get("matcher")
            .and_then(Value::as_str)
            .map(|m| format!("matcher: {}", mask::text(m)))
    };
    let fingerprint = fingerprint(entry);
    let base = format!(
        "hook:{:?}:{}:{event}:{fingerprint}",
        file.agent,
        group.unwrap_or("")
    );
    let copies = seen.entry(base.clone()).or_default();
    let occurrence = if enabled {
        copies.total
    } else {
        copies.stashed
    };
    let id = format!("{base}#{}", copies.total);
    copies.total += 1;
    copies.stashed += usize::from(!enabled);
    HarnessItem {
        id,
        name: group.map_or_else(|| event.to_string(), |g| format!("{g} · {event}")),
        agent: file.agent,
        origin: origin(managed),
        category: Category::Hook,
        external: false,
        enabled,
        toggleable: !managed,
        source_path: file.path.clone(),
        summary: summary.chars().take(SUMMARY_CHARS).collect(),
        detail: detail.unwrap_or_default(),
        tokens: 0,
        action: ToggleAction::Hook {
            group: group.map(str::to_string),
            event: event.into(),
            fingerprint,
            occurrence,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::is_clew_hook_command;

    #[test]
    fn recognizes_legacy_and_native_clew_hooks_only() {
        let managed = [
            r#""C:\Python312\python.exe" -I -X utf8 "D:\repo\clew-hook.py" claude turn_start"#,
            r#""/usr/bin/python3" -X utf8 -P -m clew.hook codex turn_end"#,
            r#""C:\clew-home\.clew\bin\clew-hook.exe" claude pre_tool"#,
            r#""/opt/clew-home/.clew/bin/clew-hook" antigravity turn_start"#,
            r#"C:\Windows\System32\cmd.exe /d /c ""C:\clew-home\.clew\bin\clew-hook.exe" codex pre_tool""#,
            "clew-hook claude turn_end",
        ];
        for cmd in managed {
            assert!(is_clew_hook_command(cmd), "clew 훅으로 인식해야 함: {cmd}");
        }

        let user_hooks = [
            "pwsh C:/tools/my-clew-hooks/log.ps1",
            "grep -v clew-hook log",
            "python -m clew.hook2 claude turn_start",
            "/opt/clew-hook-custom claude pre_tool",
            "type clew-hook.py.bak",
            "node my-hook.js",
        ];
        for cmd in user_hooks {
            assert!(
                !is_clew_hook_command(cmd),
                "사용자 훅으로 유지해야 함: {cmd}"
            );
        }
    }
}
