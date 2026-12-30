//! Claude `enabledPlugins`와 Codex · Antigravity 플러그인 폴더 (`clew-kernel::pack_store`).

use super::{origin, ScanContext};
use crate::model::*;
use clew_kernel::pack_store::is_pack;
use serde_json::Value;

pub(super) fn scan(context: &mut ScanContext) {
    scan_claude(context);
    scan_codex(context);
    scan_antigravity(context);
}

fn scan_claude(context: &mut ScanContext) {
    let path = context.home.join(".claude/settings.json");
    let Some(settings) = context.read_json(&path) else {
        return;
    };
    let Some(plugins) = settings.get("enabledPlugins").and_then(Value::as_object) else {
        return;
    };
    for (id, value) in plugins {
        let managed = id.starts_with("clew-");
        context.report.items.push(HarnessItem {
            id: format!("plugin:Claude:{id}"),
            name: id.clone(),
            agent: Agent::Claude,
            origin: origin(managed),
            category: Category::Plugin,
            external: !managed,
            enabled: value.as_bool() != Some(false),
            toggleable: value.is_boolean(),
            source_path: path.clone(),
            summary: "Claude 플러그인".into(),
            detail: String::new(),
            tokens: 0,
            action: ToggleAction::ClaudePlugin { id: id.clone() },
        });
    }
}

fn scan_codex(context: &mut ScanContext) {
    let root = context.home.join(".codex/plugins");
    scan_plugin_dir(context, Agent::Codex, root.clone(), "Codex 플러그인");
    // `.codex/plugins/cache/<source>/<plugin>` 구조는 개별 내장/캐시 플러그인으로 펼쳐 읽기 전용 표시한다.
    let cache = root.join("cache");
    if cache.is_dir() {
        for source in context.child_dirs(&cache) {
            for plugin in context.child_dirs(&source.path) {
                let label = format!("{}@{}", plugin.name, source.name);
                context.report.items.push(HarnessItem {
                    id: format!("plugin:Codex:cache:{label}"),
                    name: label,
                    agent: Agent::Codex,
                    origin: Origin::UserAdded,
                    category: Category::Plugin,
                    external: true,
                    enabled: true,
                    toggleable: false,
                    source_path: plugin.path,
                    summary: "Codex 내장·캐시 플러그인 (읽기 전용)".into(),
                    detail: format!("Codex 플러그인 캐시 출처: {}", source.name),
                    tokens: 0,
                    action: ToggleAction::None,
                });
            }
        }
    }
}

fn scan_antigravity(context: &mut ScanContext) {
    scan_plugin_dir(
        context,
        Agent::Antigravity,
        context.home.join(".gemini/config/plugins"),
        "Antigravity 플러그인",
    );
}

fn scan_plugin_dir(
    context: &mut ScanContext,
    agent: Agent,
    root: std::path::PathBuf,
    summary: &str,
) {
    for (dir, enabled) in [(root.clone(), true), (root.join(DISABLED_PLUGINS), false)] {
        for child in context.child_dirs(&dir) {
            if agent == Agent::Codex && child.name == "cache" {
                continue;
            }
            let managed = is_pack(&child.path) || child.name.starts_with("clew-");
            context.report.items.push(HarnessItem {
                id: format!("plugin:{agent:?}:{}", child.name),
                name: child.name.clone(),
                agent,
                origin: origin(managed),
                category: Category::Plugin,
                external: !managed,
                enabled,
                toggleable: !managed,
                source_path: child.path,
                summary: summary.into(),
                detail: String::new(),
                tokens: 0,
                action: ToggleAction::Folder {
                    parent: root.clone(),
                    name: child.name,
                    stash: DISABLED_PLUGINS,
                },
            });
        }
    }
}
