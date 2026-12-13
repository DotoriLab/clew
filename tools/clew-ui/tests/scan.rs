mod common;

use clew_ui::model::{Agent, Category, Origin, DISABLED_MCP_KEY, DISABLED_SKILLS};
use common::*;

#[test]
fn secrets_never_reach_the_report() {
    let home = fixture();
    let json = serde_json::to_string(&scan(home.path())).unwrap();
    for secret in SECRETS {
        assert!(!json.contains(secret), "{secret} 노출");
    }
    assert!(
        !json.contains("0123456789abcdef0123456789abcdef"),
        "salt 노출"
    );
    assert!(json.contains("API_KEY=***"));
    assert!(json.contains("Authorization=***"));
    assert!(json.contains("https://example.com"));
    assert!(json.contains("node my-hook.js"));
}

#[test]
fn a_broken_file_is_isolated_as_a_warning() {
    let home = fixture();
    let fake_sk = SECRETS[0];
    write(
        home.path(),
        ".claude.json",
        &format!("{{\"mcpServers\": {fake_sk}"),
    );
    write(
        home.path(),
        ".codex/config.toml",
        &format!("key = {fake_sk}"),
    );
    let report = scan(home.path());
    for file in [".claude.json", "config.toml"] {
        assert!(report
            .warnings
            .iter()
            .any(|w| w.source_path.ends_with(file) && w.message.contains("파싱 실패")));
    }
    assert!(report.items.iter().any(|i| i.category == Category::Skill));
    assert!(report.items.iter().any(|i| i.category == Category::Hook));
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains(fake_sk));
}

#[test]
fn empty_home_only_warns() {
    let home = tempfile::TempDir::new().unwrap();
    let report = scan(home.path());
    assert!(!report.warnings.is_empty());
    assert!(report
        .items
        .iter()
        .all(|i| i.category == Category::ClewExtra && !i.enabled && !i.toggleable));
}

#[test]
fn origin_is_classified() {
    let home = fixture();
    let report = scan(home.path());
    let origin = |category, name: &str| {
        let item = find(home.path(), category, name);
        (item.origin, item.toggleable, item.enabled)
    };
    use Origin::{ClewManaged, UserAdded};
    assert_eq!(origin(Category::Skill, "mine"), (UserAdded, true, true));
    assert_eq!(origin(Category::Skill, "off"), (UserAdded, true, false));
    assert_eq!(
        origin(Category::Skill, "packed"),
        (ClewManaged, false, true)
    );
    assert_eq!(
        origin(Category::Skill, "evolve"),
        (ClewManaged, false, true)
    );
    assert_eq!(
        origin(Category::McpServer, "clew-sh"),
        (ClewManaged, true, true)
    );
    assert_eq!(origin(Category::McpServer, "mine"), (UserAdded, true, true));
    assert_eq!(
        origin(Category::McpServer, "other"),
        (UserAdded, true, false)
    );
    assert!(
        !report.items.iter().any(|i| i.name == "old"),
        ".trash 스캔됨"
    );

    let hooks: Vec<_> = report
        .items
        .iter()
        .filter(|i| i.category == Category::Hook)
        .map(|i| (i.origin, i.toggleable))
        .collect();
    assert_eq!(hooks.len(), 4);
    assert_eq!(
        hooks.iter().filter(|h| **h == (ClewManaged, false)).count(),
        2
    );
    assert_eq!(hooks.iter().filter(|h| **h == (UserAdded, true)).count(), 2);

    assert!(find(home.path(), Category::ClewExtra, "verify-gate").enabled);
    assert!(!find(home.path(), Category::ClewExtra, "codex-rules").enabled);
    assert!(find(home.path(), Category::Privacy, "수집").enabled);
    assert_eq!(find(home.path(), Category::Skill, "packed").summary, "팩");
    assert!(find(home.path(), Category::Skill, "mine")
        .summary
        .starts_with("내 스킬 설명"));
}

#[test]
fn duplicate_on_and_off_names_keep_distinct_ids() {
    let home = fixture();
    write(
        home.path(),
        &format!(".claude/skills/{DISABLED_SKILLS}/mine/SKILL.md"),
        "---\ndescription: \"비활성 사본\"\n---\n",
    );
    write(
        home.path(),
        ".claude.json",
        &format!(
            r#"{{"mcpServers":{{"dup":{{"command":"a"}}}},"{DISABLED_MCP_KEY}":{{"dup":{{"command":"b"}}}}}}"#
        ),
    );
    let report = scan(home.path());
    let skill_ids: Vec<_> = report
        .items
        .iter()
        .filter(|i| i.category == Category::Skill && i.agent == Agent::Claude && i.name == "mine")
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(skill_ids.len(), 2);
    assert_ne!(skill_ids[0], skill_ids[1]);

    let mcp_ids: Vec<_> = report
        .items
        .iter()
        .filter(|i| {
            i.category == Category::McpServer && i.agent == Agent::Claude && i.name == "dup"
        })
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(mcp_ids.len(), 2);
    assert_ne!(mcp_ids[0], mcp_ids[1]);
}

#[test]
fn shared_local_and_external_packs_are_classified_and_deduped() {
    let home = fixture();
    // 직접 만든 로컬 팩: 3개 에이전트에 공통 설치 -> Shared 행성 1개로 통합, external = false
    for root in [".claude/skills", ".agents/skills", ".gemini/config/skills"] {
        write(
            home.path(),
            &format!("{root}/my-local/SKILL.md"),
            "---\ndescription: \"자체 공유 스킬\"\n---\n",
        );
        write(
            home.path(),
            &format!("{root}/my-local/.clew-pack.json"),
            r#"{"v":1,"name":"my-local","source":"local","commit":null,"license":"MIT","files":{}}"#,
        );
    }
    // 외부 오픈소스 번들 팩: 하위 스킬 여러 개 + 3개 에이전트 -> 번들명 Shared 1개로 통합, external = true
    for root in [".claude/skills", ".agents/skills", ".gemini/config/skills"] {
        for sub in ["ponytail", "ponytail-review"] {
            write(
                home.path(),
                &format!("{root}/{sub}/SKILL.md"),
                "---\ndescription: \"외부 오픈소스 스킬\"\n---\n",
            );
            write(
                home.path(),
                &format!("{root}/{sub}/.clew-pack.json"),
                &format!(
                    r#"{{"v":1,"name":"{sub}","bundle":"ponytail","source":"https://github.com/DietrichGebert/ponytail.git","commit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","license":"MIT","files":{{}}}}"#
                ),
            );
        }
    }
    // Codex 플러그인 폴더 스캔
    write(home.path(), ".codex/plugins/ext-codex/plugin.json", "{}");

    let report = scan(home.path());

    let locals: Vec<_> = report
        .items
        .iter()
        .filter(|i| i.category == Category::Skill && i.name == "my-local")
        .collect();
    assert_eq!(
        locals.len(),
        1,
        "자체 공유 로컬 팩은 Shared 1개로 묶여야 한다"
    );
    assert_eq!(locals[0].agent, Agent::Shared);
    assert_eq!(locals[0].origin, Origin::ClewManaged);
    assert!(!locals[0].external);

    let externals: Vec<_> = report
        .items
        .iter()
        .filter(|i| i.category == Category::Skill && i.name == "ponytail")
        .collect();
    assert_eq!(
        externals.len(),
        1,
        "외부 공유 팩은 Shared 1개로 묶여야 한다"
    );
    assert_eq!(externals[0].agent, Agent::Shared);
    assert_eq!(externals[0].origin, Origin::ClewManaged);
    assert!(externals[0].external);

    // 토큰 비용은 에이전트별로 누락 없이 계산되어야 한다
    for agent in [Agent::Claude, Agent::Codex, Agent::Antigravity] {
        let cost = report
            .token_costs
            .iter()
            .find(|c| c.agent == agent)
            .expect("에이전트 토큰 비용 누락");
        assert!(
            cost.skill_tokens >= locals[0].tokens + externals[0].tokens,
            "{agent:?} 스킬 토큰 비용에 공유 팩이 반영되어야 한다"
        );
    }

    // Codex 플러그인 스캔 확인
    let codex_plugin = report
        .items
        .iter()
        .find(|i| {
            i.category == Category::Plugin && i.agent == Agent::Codex && i.name == "ext-codex"
        })
        .expect("Codex 플러그인 누락");
    assert!(codex_plugin.external);
    assert!(codex_plugin.enabled);
}
