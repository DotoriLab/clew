//! `apps/clew` V4a 6개 순수 조회 명령(`status`, `cost`, `report`, `rules`, `skill`, `title`)
//! 순수 Rust 자기완결 회귀 시험 (V7-02).

use std::fs;
use std::path::PathBuf;

use clew_contracts::sha256_hex;
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

use crate::cli::{dispatch_cli, CliContext};
use crate::tests::make_os_temp_sandbox;

struct QueryFixture {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    project_cwd: PathBuf,
}

impl QueryFixture {
    fn setup() -> Self {
        let base = make_os_temp_sandbox("parity6");
        let home = base.join("home");
        let local_parent = base.join("appdata_local");
        let local = local_parent.join("clew");
        let project_cwd = base.join("clew-demo-proj");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(local.join("signals")).unwrap();
        fs::create_dir_all(project_cwd.join(".git")).unwrap();

        let prof_dir = home.join(".clew").join("profile");
        fs::create_dir_all(prof_dir.join("rules")).unwrap();
        fs::write(
            prof_dir.join("profile.json"),
            r#"{"language":"ko","agents":["claude","codex","antigravity"],"extras":["clew-sh"]}"#,
        )
        .unwrap();
        let r1 = "rules/20261204T010000Z-aaaaaa.md";
        let r2 = "rules/20261204T020000Z-bbbbbb.md";
        fs::write(
            prof_dir.join(r1),
            "agents: all\n\n- 수정 전에 관련 테스트를 먼저 읽는다\n",
        )
        .unwrap();
        fs::write(
            prof_dir.join(r2),
            "agents: claude\n\n- 수정 전에 관련 테스트를 먼저 읽는다\n- 결론부터 짧게 쓴다\n",
        )
        .unwrap();

        git_at_raw(&prof_dir, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &prof_dir,
            &["config", "--local", "user.name", "clew"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &prof_dir,
            &["config", "--local", "user.email", "clew@localhost"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &prof_dir,
            &["add", "-f", "--", "profile.json", r1, r2],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &prof_dir,
            &["commit", "-q", "-m", "seed"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        fs::create_dir_all(home.join(".claude").join("skills").join("my-skill")).unwrap();
        fs::create_dir_all(home.join(".claude").join("agents")).unwrap();
        fs::create_dir_all(home.join(".codex").join("agents")).unwrap();
        fs::create_dir_all(home.join(".gemini").join("config")).unwrap();

        fs::write(
            home.join(".claude").join("CLAUDE.md"),
            "<!-- BEGIN CLEW -->\n- 수정 전에 관련 테스트를 먼저 읽는다\n<!-- END CLEW -->\n",
        )
        .unwrap();
        fs::write(home.join(".codex").join("AGENTS.md"), "# 사용자 메모\n").unwrap();

        fs::write(
            home.join(".claude")
                .join("skills")
                .join("my-skill")
                .join("SKILL.md"),
            "---\nname: my-skill\ndescription: |\n  테스트 스킬 설명\n  둘째 줄\n---\n# 본문\n",
        )
        .unwrap();
        fs::write(
            home.join(".claude").join("agents").join("reviewer.md"),
            "---\nname: reviewer\ndescription: 검토 전용 에이전트\n---\n본문\n",
        )
        .unwrap();
        fs::write(
            home.join(".codex").join("agents").join("builder.toml"),
            "# clew-agent\nname = \"builder\"\ndescription = \"구현 전담\"\n",
        )
        .unwrap();

        let proj_rules_dir =
            clew_agents::project_rules_dir_at(&local, &project_cwd).expect("project_rules_dir");
        fs::create_dir_all(&proj_rules_dir).unwrap();
        let pr_body = b"Always verify exit codes.\n";
        fs::write(proj_rules_dir.join("verify-exit.md"), pr_body).unwrap();
        fs::write(
            proj_rules_dir.join(".approved.json"),
            serde_json::json!({ "verify-exit": sha256_hex(pr_body) }).to_string(),
        )
        .unwrap();

        fs::write(
            local.join("state.json"),
            r#"{"consent":{"value":"yes","at":"2026-12-01T00:00:00Z"},"pause":true}"#,
        )
        .unwrap();
        fs::write(
            local.join("signals").join("signals.claude.jsonl"),
            "{\"v\":1,\"ts\":\"2026-12-03T12:00:00Z\",\"agent\":\"claude\",\"kind\":\"turn_end\",\"proj\":\"0092cdce\"}\n",
        )
        .unwrap();
        let pending_dir = home.join(".clew").join("pending");
        fs::create_dir_all(&pending_dir).unwrap();
        let pid = "20261203T150000Z-123456";
        fs::write(
            pending_dir.join(format!("{pid}.json")),
            serde_json::json!({
                "v": 1,
                "id": pid,
                "created": "2026-12-03T15:00:00Z",
                "agent": "claude",
                "kind": "append",
                "summary": "테스트 제안",
                "preview": "+ 규칙",
                "payload": { "op": "append", "target": format!("rules/{pid}.md"), "text": "짧게 답한다." }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            local.join("stats.json"),
            r#"{"v":1,"weeks":{"2026-W49":{"approve":3,"reject":1,"edit":2},"2026-W48":{"approve":1,"reject":0,"edit":1}}}"#,
        )
        .unwrap();

        let pool_root = home.join(".clew").join("skills");
        let pool_skill = pool_root.join("demo-skill");
        fs::create_dir_all(&pool_skill).unwrap();
        fs::write(
            pool_skill.join("SKILL.md"),
            "# Demo Skill\r\nIntro\r\n\r\n## Alpha Section\r\n```md\r\n## Ignored Fence Heading\r\n```\r\nAlpha line\r\n\r\n## Beta Section\r\nBeta body\r\n",
        )
        .unwrap();
        for mixed in ["Alpha-skill", "beta-skill", "_under-skill"] {
            let d = pool_root.join(mixed);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("SKILL.md"), "# Mixed\r\nBody\r\n").unwrap();
        }

        Self {
            base,
            home,
            local,
            project_cwd,
        }
    }

    fn run(&self, argv: &[&str], lang: &str) -> (i32, String, String) {
        let ctx = CliContext {
            home: self.home.clone(),
            local_root: self.local.clone(),
            cwd: self.project_cwd.clone(),
            env_lang: Some(lang.to_string()),
            test_now: Some("2026-12-04T09:00:00Z".to_string()),
            self_exe: None,
            path_override: None,
            no_window: true,
            stdin_is_tty: Some(false),
        };
        let rust_argv: Vec<String> = argv.iter().map(|s| (*s).to_string()).collect();
        let mut r_stdout = Vec::new();
        let mut r_stderr = Vec::new();
        let r_code = dispatch_cli(&rust_argv, &ctx, &mut r_stdout, &mut r_stderr);
        (
            r_code,
            String::from_utf8_lossy(&r_stdout).replace("\r\n", "\n"),
            String::from_utf8_lossy(&r_stderr).replace("\r\n", "\n"),
        )
    }
}

impl Drop for QueryFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn all_six_v4a_commands_produce_deterministic_outputs_in_ko_and_en() {
    let fx = QueryFixture::setup();

    let (rc_st, out_st, _) = fx.run(&["status"], "ko");
    assert_eq!(rc_st, 0);
    assert!(out_st.contains("제안 1건") && out_st.contains("규칙 2개"));

    let (rc_st_en, out_st_en, _) = fx.run(&["status"], "en");
    assert_eq!(rc_st_en, 0);
    assert!(out_st_en.contains("1 pending") && out_st_en.contains("2 rules"));

    let (rc_cost, out_cost, _) = fx.run(&["cost", "--detail"], "ko");
    assert_eq!(rc_cost, 0);
    assert!(out_cost.contains("my-skill") && out_cost.contains("프로젝트 규칙"));
    assert_eq!(fx.run(&["cost", "--detail"], "en").0, 0);

    let (rc_rep, out_rep, _) = fx.run(&["report", "--weeks", "3"], "ko");
    assert_eq!(rc_rep, 0);
    assert!(out_rep.contains("2026-W49") && out_rep.contains("2026-W48"));
    assert_eq!(fx.run(&["report", "--weeks", "99"], "ko").0, 2);

    let (rc_aud, out_aud, _) = fx.run(&["rules", "audit"], "ko");
    assert_eq!(rc_aud, 0);
    assert!(!out_aud.trim().is_empty());
    assert_ne!(fx.run(&["rules", "audit", "--days", "0"], "ko").0, 0);

    let (rc_list, out_list, _) = fx.run(&["skill", "--list"], "ko");
    assert_eq!(rc_list, 0);
    assert!(out_list.contains("demo-skill") && out_list.contains("Alpha-skill"));

    let (rc_toc, out_toc, _) = fx.run(&["skill", "demo-skill", "--toc"], "ko");
    assert_eq!(rc_toc, 0);
    assert!(out_toc.contains("Alpha Section") && !out_toc.contains("Ignored Fence Heading"));

    let (rc_sec, out_sec, _) = fx.run(&["skill", "demo-skill", "--section", "beta"], "ko");
    assert_eq!(rc_sec, 0);
    assert!(out_sec.contains("Beta body"));
    assert_ne!(
        fx.run(&["skill", "demo-skill", "--section", "nonexistent"], "ko")
            .0,
        0
    );
    assert_ne!(fx.run(&["skill", "missing-skill"], "ko").0, 0);

    let (rc_ttl, out_ttl, _) = fx.run(
        &[
            "title",
            "--project",
            "clew-v4",
            "--date",
            "26-12-27",
            "커널",
            "읽기",
            "구현",
        ],
        "ko",
    );
    assert_eq!(rc_ttl, 0);
    assert_eq!(out_ttl.trim(), "[clew-v4] 커널 읽기 구현 26-12-27");

    let (rc_long, out_long, _) = fx.run(
        &[
            "title",
            "아주",
            "긴",
            "세션",
            "역할",
            "문구를",
            "넣어서",
            "마흔네",
            "글자",
            "제한",
            "줄임표",
            "검증",
        ],
        "ko",
    );
    assert_eq!(rc_long, 0);
    assert!(out_long.contains('…') || out_long.chars().count() <= 46);
}
