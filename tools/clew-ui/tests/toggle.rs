mod common;

use clew_consent::{request_approval_with_options_at, Approval, ConsentAction, ConsentRequest};
use clew_ui::model::{Category, HarnessItem};
use clew_ui::toggler::{apply_toggle_approved, preview_toggle};
use common::*;
use serde_json::Value;
use std::path::Path;

const FIXED_NOW: &str = "2026-12-29T00:00:00Z";

fn tier0_approval(home: &Path) -> Approval {
    let req = ConsentRequest::for_action(&ConsentAction::NoOp, "toggle", "test toggle")
        .with_targets(vec![home.join(".clew")]);
    request_approval_with_options_at(home, &req, true, true, Some(FIXED_NOW)).unwrap()
}

fn toggle_tier0(home: &Path, item: &HarnessItem) -> Result<(), String> {
    let approval = tier0_approval(home);
    apply_toggle_approved(
        home,
        Some(&home.join("local")),
        item,
        &approval,
        Some(FIXED_NOW),
    )
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// 등급 0 가역 항목을 끄고 다시 켠다. 끈 상태가 스캔에 `enabled: false`로 보여야 한다.
fn round_trip(home: &Path, category: Category, name: &str) {
    let on = find(home, category, name);
    assert!(on.enabled);
    assert!(preview_toggle(&on).starts_with("끄기"));
    toggle_tier0(home, &on).unwrap();
    let off = find(home, category, name);
    assert!(!off.enabled);
    assert!(preview_toggle(&off).starts_with("켜기"));
    toggle_tier0(home, &off).unwrap();
    assert!(find(home, category, name).enabled);
}

#[test]
fn user_skill_and_antigravity_plugin_move_and_return() {
    let home = fixture();
    let before = read(home.path(), ".claude/skills/mine/SKILL.md");
    round_trip(home.path(), Category::Skill, "mine");
    assert_eq!(read(home.path(), ".claude/skills/mine/SKILL.md"), before);
    round_trip(home.path(), Category::Plugin, "obsidian");
    assert!(home
        .path()
        .join(".gemini/config/plugins/obsidian/plugin.json")
        .is_file());
}

#[test]
fn folder_conflict_fails_closed() {
    let home = fixture();
    let item = find(home.path(), Category::Skill, "mine");
    write(
        home.path(),
        ".claude/skills/.clew-disabled-skills/mine/keep",
        "k",
    );
    assert!(toggle_tier0(home.path(), &item).is_err());
    assert!(home.path().join(".claude/skills/mine/SKILL.md").is_file());
    assert_eq!(
        read(
            home.path(),
            ".claude/skills/.clew-disabled-skills/mine/keep"
        ),
        "k"
    );
}

#[test]
fn claude_plugin_round_trip_is_byte_identical() {
    let home = fixture();
    let before = read(home.path(), ".claude/settings.json");
    round_trip(home.path(), Category::Plugin, "ponytail@ponytail");
    let once = read(home.path(), ".claude/settings.json");
    assert_eq!(json(&once), json(&before));
    round_trip(home.path(), Category::Plugin, "ponytail@ponytail");
    assert_eq!(read(home.path(), ".claude/settings.json"), once);
    assert!(!home
        .path()
        .join(".claude/settings.json.clew-ui-bak")
        .exists());
}

#[test]
fn apply_toggle_approved_enforces_tier2_for_guards_hooks_and_external_mcp_enable() {
    let home = fixture();

    // 1) 사용자 MCP 끄기는 등급 0으로 허용되지만, 다시 켜기(외부 MCP 등록)는 등급 2 미만 승인을 거부한다.
    let mcp_on = find(home.path(), Category::McpServer, "mine");
    toggle_tier0(home.path(), &mcp_on).unwrap();
    let off_doc = json(&read(home.path(), ".claude.json"));
    assert!(off_doc["mcpServers"].get("mine").is_none());
    let mcp_off = find(home.path(), Category::McpServer, "mine");
    let err_mcp = toggle_tier0(home.path(), &mcp_off).unwrap_err();
    assert!(
        err_mcp.contains("등급 2"),
        "외부 MCP 재활성화는 등급 2 필요: {err_mcp}"
    );

    // 2) 보호 약화(선택 기능 해제 · clew-sh MCP 해제 · 훅 끄기)는 등급 0 승인으로 절대 실행할 수 없다.
    for guarded in [
        find(home.path(), Category::ClewExtra, "verify-gate"),
        find(home.path(), Category::McpServer, "clew-sh"),
        scan(home.path())
            .items
            .into_iter()
            .find(|i| i.category == Category::Hook && i.toggleable && i.enabled)
            .unwrap(),
    ] {
        let err = toggle_tier0(home.path(), &guarded).unwrap_err();
        assert!(
            err.contains("등급 2"),
            "{} 해제는 등급 2 승인이 필수여야 함: {err}",
            guarded.name
        );
    }
}

#[test]
fn broken_files_stay_byte_identical() {
    let home = fixture();
    let cases = [
        (Category::McpServer, "mine", ".claude.json"),
        (Category::McpServer, "tool", ".codex/config.toml"),
        (
            Category::Plugin,
            "ponytail@ponytail",
            ".claude/settings.json",
        ),
    ];
    for (category, name, file) in cases {
        let item = find(home.path(), category, name);
        write(home.path(), file, "{ broken [");
        assert!(toggle_tier0(home.path(), &item).is_err());
        assert_eq!(read(home.path(), file), "{ broken [");
        assert!(!home.path().join(format!("{file}.clew-ui-bak")).exists());
    }
}

#[test]
fn privacy_pause_and_resume_run_in_process_via_approved_api() {
    let home = fixture();
    let priv_on = find(home.path(), Category::Privacy, "수집");
    assert!(priv_on.enabled);
    toggle_tier0(home.path(), &priv_on).unwrap();
    let priv_off = find(home.path(), Category::Privacy, "수집");
    assert!(!priv_off.enabled);
    toggle_tier0(home.path(), &priv_off).unwrap();
    assert!(find(home.path(), Category::Privacy, "수집").enabled);
}

#[test]
fn v0_17_and_v5_09_clew_extra_previews_omit_yes_and_warn_second_confirm() {
    let home = fixture();
    let extras: Vec<HarnessItem> = scan(home.path())
        .items
        .into_iter()
        .filter(|i| i.category == Category::ClewExtra && i.toggleable)
        .collect();
    assert!(
        extras.iter().any(|i| i.enabled) && extras.iter().any(|i| !i.enabled),
        "켜진 선택 기능과 꺼진 선택 기능이 모두 있어야 함"
    );
    for item in &extras {
        let preview = preview_toggle(item);
        assert!(
            !preview.contains("--yes"),
            "V5-09: 선택 기능 미리보기에 --yes가 남아 있으면 안 됨 ({preview})"
        );
        assert!(
            preview.contains("clew 확인 창에서 한 번 더 승인한다"),
            "V0-17/V5-09: 켜기·끄기 모두 확인 창 재승인 안내를 포함해야 함 ({preview})"
        );
    }
}
