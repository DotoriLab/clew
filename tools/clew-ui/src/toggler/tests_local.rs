//! 로컬 파일 가역 편집기(`json_toggle`, `toml_toggle`, `hook_toggle`, CLI 인자 위임) 내부 단위 시험.
//! 공개 API에서는 승인 없는 `apply_toggle`을 제거하고 `#[cfg(test)]` 내부에서만 편집기 바이트 왕복을 검증한다.

use super::{apply_toggle, preview_toggle, CliRunner};
use crate::model::{Category, HarnessItem, ScanReport};
use crate::scanner::scan_home;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

#[derive(Default)]
struct MockCli(RefCell<Vec<String>>);

impl CliRunner for MockCli {
    fn run(&self, args: &[&str]) -> Result<(), String> {
        self.0.borrow_mut().push(args.join(" "));
        Ok(())
    }
}

fn write(home: &Path, relative: &str, content: &str) {
    let path = home.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(home: &Path, relative: &str) -> String {
    fs::read_to_string(home.join(relative)).unwrap()
}

fn scan(home: &Path) -> ScanReport {
    scan_home(home, Some(&home.join("local")))
}

fn find(home: &Path, category: Category, name: &str) -> HarnessItem {
    scan(home)
        .items
        .into_iter()
        .find(|i| i.category == category && i.name == name)
        .unwrap_or_else(|| panic!("{category:?} {name} 없음"))
}

fn toggle(home: &Path, item: &HarnessItem) -> Result<(), String> {
    apply_toggle(home, item, &MockCli::default())
}

fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    write(
        home,
        ".claude.json",
        r#"{
  "numStartups": 3,
  "mcpServers": {
    "clew-sh": { "command": "clew-sh.exe" },
    "mine": { "command": "npx.cmd", "args": ["--flag"] }
  },
  "ratio": 0.30000000000000004
}
"#,
    );
    write(
        home,
        ".codex/config.toml",
        "# 맨 위 주석\nmodel = \"gpt\"  # 줄 끝 주석\n\n[mcp_servers.tool]\ncommand = \"tool.exe\"\n\n# env 앞 주석\n[mcp_servers.tool.env]\nMODE = \"1\"\n\n[profiles.x]\na = 1\n",
    );
    write(
        home,
        ".claude/settings.json",
        r#"{
  "model": "sonnet",
  "enabledPlugins": { "ponytail@ponytail": true },
  "hooks": {
    "Stop": [
      { "hooks": [{"type": "command", "command": "python C:/x/clew-hook.py claude turn_end"}] },
      { "hooks": [{"type": "command", "command": "node my-hook.js"}] }
    ]
  }
}
"#,
    );
    write(
        home,
        ".gemini/config/hooks.json",
        r#"{
  "my-group": {
    "PreInvocation": [
      {"type": "command", "command": "py -m clew.hook antigravity turn_start"},
      {"type": "command", "command": "bash user.sh"}
    ]
  }
}"#,
    );
    write(
        home,
        ".agents/skills/packed/SKILL.md",
        "---\ndescription: \"팩\"\n---\n",
    );
    write(home, ".agents/skills/packed/.clew-pack.json", "{}");
    write(
        home,
        ".clew/profile/profile.json",
        r#"{"extras": ["verify-gate"]}"#,
    );
    write(
        home,
        "local/clew/state.json",
        r#"{"pause": false, "consent": {"value": "yes", "at": "2026-01-01T00:00:00Z"}}"#,
    );
    dir
}

#[test]
fn json_and_toml_mcp_round_trip_preserve_structure_and_comments() {
    let home = fixture();
    let before = read(home.path(), ".claude.json");
    let item = find(home.path(), Category::McpServer, "mine");
    toggle(home.path(), &item).unwrap();
    let off = parse_json(&read(home.path(), ".claude.json"));
    assert!(off["mcpServers"].get("mine").is_none());
    toggle(home.path(), &find(home.path(), Category::McpServer, "mine")).unwrap();
    let after = read(home.path(), ".claude.json");
    assert_eq!(parse_json(&after), parse_json(&before));
    assert!(after.contains("0.30000000000000004"));

    for newline in ["\n", "\r\n"] {
        let toml_before = read(home.path(), ".codex/config.toml")
            .replace("\r\n", "\n")
            .replace('\n', newline);
        write(home.path(), ".codex/config.toml", &toml_before);
        toggle(home.path(), &find(home.path(), Category::McpServer, "tool")).unwrap();
        let toml_off = read(home.path(), ".codex/config.toml");
        assert!(toml_off.contains("enabled = false"));
        for kept in [
            "# 맨 위 주석",
            "# 줄 끝 주석",
            "# env 앞 주석",
            "[profiles.x]",
        ] {
            assert!(toml_off.contains(kept));
        }
        toggle(home.path(), &find(home.path(), Category::McpServer, "tool")).unwrap();
        assert_eq!(read(home.path(), ".codex/config.toml"), toml_before);
    }
}

#[test]
fn user_hook_round_trip_and_identical_hooks_toggle_independently() {
    let home = fixture();
    for (file, name) in [
        (".claude/settings.json", "Stop"),
        (".gemini/config/hooks.json", "my-group · PreInvocation"),
    ] {
        let before = parse_json(&read(home.path(), file));
        let user_hook = |enabled: bool| {
            scan(home.path())
                .items
                .into_iter()
                .find(|i| i.name == name && i.toggleable && i.enabled == enabled)
                .unwrap()
        };
        toggle(home.path(), &user_hook(true)).unwrap();
        assert_ne!(parse_json(&read(home.path(), file)), before);
        toggle(home.path(), &user_hook(false)).unwrap();
        assert_eq!(parse_json(&read(home.path(), file)), before);
    }

    let dup_file = ".codex/hooks.json";
    write(
        home.path(),
        dup_file,
        r#"{"hooks": {"Stop": [{"command": "bash a.sh"}, {"command": "bash a.sh"}]}}"#,
    );
    let before_dup = parse_json(&read(home.path(), dup_file));
    let copies = || -> Vec<HarnessItem> {
        scan(home.path())
            .items
            .into_iter()
            .filter(|i| i.source_path.ends_with(dup_file))
            .collect()
    };
    let items = copies();
    let ids: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids.len(), 2);
    toggle(home.path(), &copies()[1]).unwrap();
    assert_eq!(
        copies().iter().map(|i| i.enabled).collect::<Vec<_>>(),
        vec![true, false]
    );
    toggle(home.path(), &copies()[1]).unwrap();
    assert_eq!(parse_json(&read(home.path(), dup_file)), before_dup);
}

#[test]
fn clew_extra_and_privacy_delegate_without_yes_flag() {
    let home = fixture();
    let cli = MockCli::default();
    let run = |category, name| apply_toggle(home.path(), &find(home.path(), category, name), &cli);
    run(Category::ClewExtra, "verify-gate").unwrap();
    run(Category::ClewExtra, "reply-guard").unwrap();
    run(Category::Privacy, "수집").unwrap();
    write(
        home.path(),
        "local/clew/state.json",
        r#"{"pause": true, "consent": {"value": "yes"}}"#,
    );
    run(Category::Privacy, "수집").unwrap();
    assert!(run(Category::Skill, "packed").is_err());
    assert_eq!(
        *cli.0.borrow(),
        [
            "init --without verify-gate",
            "init --with reply-guard",
            "privacy pause",
            "privacy resume",
        ]
    );
    for item in scan(home.path())
        .items
        .into_iter()
        .filter(|i| i.category == Category::ClewExtra && i.toggleable)
    {
        let preview = preview_toggle(&item);
        assert!(!preview.contains("--yes"));
        assert!(preview.contains("clew 확인 창에서 한 번 더 승인한다"));
    }
}
