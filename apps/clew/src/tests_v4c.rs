//! V4c 관측 기능 4건(V4-11 · V4-12 · V4-13 · V4-14) CLI 통합 및 `modes.json` 정본 검증 시험.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

use clew_contracts::{default_modes_spec, validate_status_snapshot_json};
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

use crate::cli::{dispatch_cli, CliContext};
use crate::tests::{make_os_temp_sandbox, svec};

fn create_dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

fn run_cli(ctx: &CliContext, argv: &[&str]) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let rc = dispatch_cli(&svec(argv), ctx, &mut out, &mut err);
    (
        rc,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

#[test]
fn v4_14_modes_json_matches_clew_rules_default_modes_invariants() {
    let rust_spec = default_modes_spec().expect("Rust 정본 modes.json 해석");
    assert_eq!(clew_rules::default_modes(), rust_spec.modes);
    assert!(
        rust_spec.modes.iter().any(|m| m.name == "core"),
        "기본 모드 집합에 core 모드가 포함되어야 함"
    );
    assert!(
        rust_spec
            .modes
            .iter()
            .all(|m| !m.name.is_empty() && !m.label.is_empty()),
        "모든 기본 모드는 비어 있지 않은 이름과 설명을 가져야 함"
    );
}

#[test]
fn v4_14_status_json_conforms_to_snapshot_schema_in_empty_and_populated_homes() {
    let base = make_os_temp_sandbox("v4-14-snap");
    let home = base.join("home");
    let local = base.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local.clone(),
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-04T00:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    // 1) 빈 HOME에서도 status --json이 스키마를 100% 만족한다.
    let (rc0, out0, err0) = run_cli(&ctx, &["status", "--json"]);
    assert_eq!(rc0, 0, "stderr={err0}");
    let snap0 = validate_status_snapshot_json(&out0).expect("빈 HOME 스냅샷 스키마 통과");
    assert_eq!(snap0.v, 1);
    assert_eq!(snap0.rule_count, Some(0));
    assert!(!snap0.collection.enabled);

    // 2) 알 수 없는 옵션은 새 usage(`clew status [-h] [--json]`)와 함께 exit 2
    let (rc_bad, _, err_bad) = run_cli(&ctx, &["status", "--unknown"]);
    assert_eq!(rc_bad, 2);
    assert!(err_bad.contains("usage: clew status [-h] [--json]"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn v4_11_and_v4_12_cost_counts_linked_skills_session_start_and_actual_usage() {
    let base = make_os_temp_sandbox("v4-11-12-cost");
    let home = base.join("home");
    let local = base.join("local");
    let work = base.join("work");
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".claude").join("skills").join("plain")).unwrap();
    fs::create_dir_all(home.join(".claude").join("projects").join("demo")).unwrap();
    fs::create_dir_all(home.join("ext-linked-skill")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&work).unwrap();

    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"language":"ko","agents":["claude"],"extras":["compact-handoff"]}"#,
    )
    .unwrap();
    fs::write(
        home.join(".claude").join("CLAUDE.md"),
        "<!-- BEGIN CLEW -->\n12345678\n<!-- END CLEW -->\n밖의 메모\n",
    )
    .unwrap();
    fs::write(
        home.join(".claude")
            .join("skills")
            .join("plain")
            .join("SKILL.md"),
        "---\nname: plain\ndescription: plain skill\n---\n",
    )
    .unwrap();
    fs::write(
        home.join("ext-linked-skill").join("SKILL.md"),
        "---\nname: orca-cli\ndescription: linked orca skill\n---\n",
    )
    .unwrap();
    assert!(create_dir_link(
        &home.join("ext-linked-skill"),
        &home.join(".claude").join("skills").join("orca-cli")
    ));

    // SessionStart: clew 통합 훅(compact-handoff -> work/HANDOFF.md) + 사용자 reminder.txt 훅
    fs::write(work.join("HANDOFF.md"), "인계 본문 데이터\n").unwrap();
    fs::write(
        home.join(".claude").join("reminder.txt"),
        "Remember rules.\n",
    )
    .unwrap();
    fs::write(
        home.join(".claude").join("settings.json"),
        serde_json::json!({
            "hooks": {
                "SessionStart": [
                    { "hooks": [{ "type": "command", "command": "clew-hook claude session_start" }] },
                    { "hooks": [{ "type": "command", "command": "cat ~/.claude/reminder.txt" }] }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    // 세션 기록 첫 usage: 100 + 18000 + 23070 = 41170
    fs::write(
        home.join(".claude")
            .join("projects")
            .join("demo")
            .join("session.jsonl"),
        concat!(
            "{\"type\":\"user\",\"message\":{\"content\":\"대화 원문 비노출 검증 문자열\"}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":100,\"cache_creation_input_tokens\":18000,\"cache_read_input_tokens\":23070}}}\n"
        ),
    )
    .unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local.clone(),
        cwd: work,
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-04T00:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    let (rc_det, out_det, err_det) = run_cli(&ctx, &["cost", "--detail"]);
    assert_eq!(rc_det, 0, "stderr={err_det}");
    assert!(out_det.contains("[skill] orca-cli:"));
    assert!(out_det.contains("[skill] plain:"));
    assert!(
        out_det.contains("SessionStart 훅 출력: 훅 2개") && out_det.contains("compact 전용 1개"),
        "out_det={out_det}"
    );
    assert!(
        out_det.contains("[SessionStart · compact 전용] claude (clew:compact-handoff):"),
        "out_det={out_det}"
    );
    assert!(out_det.contains("[SessionStart] claude (cat reminder.txt):"));

    let (rc_act, out_act, err_act) = run_cli(&ctx, &["cost", "--actual"]);
    assert_eq!(rc_act, 0, "stderr={err_act}");
    assert!(out_act.contains("claude 실제 첫 턴 입력 (첫 usage): 41170토큰"));
    // compact 전용(clew:compact-handoff)은 제외되고 reminder.txt(16바이트=4토큰)만 SessionStart에 합산
    assert!(
        out_act.contains("SessionStart 4)"),
        "compact 전용 훅이 첫 턴 비용에서 제외되어야 함: {out_act}"
    );
    assert!(out_act.contains("통제 불가:"));
    assert!(!out_act.contains("대화 원문 비노출 검증 문자열"));

    // 경미 2-5(초과 표시) · 2-6(앞 2,000줄 내 usage 없음) · 2-8(Codex cached_input_tokens) CLI 출력 검증
    fs::create_dir_all(home.join(".codex").join("sessions")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("sessions")).unwrap();
    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"language":"ko","agents":["codex","antigravity"]}"#,
    )
    .unwrap();
    fs::write(
        home.join(".codex").join("AGENTS.md"),
        format!(
            "<!-- BEGIN CLEW -->\n{}\n<!-- END CLEW -->\n",
            "x".repeat(400)
        ),
    )
    .unwrap();
    fs::write(
        home.join(".gemini").join("config").join("GEMINI.md"),
        "<!-- BEGIN CLEW -->\nabcd\n<!-- END CLEW -->\n",
    )
    .unwrap();
    fs::write(
        home.join(".codex").join("sessions").join("r1.jsonl"),
        "{\"payload\":{\"info\":{\"last_token_usage\":{\"input_tokens\":60,\"cached_input_tokens\":20}}}}\n",
    )
    .unwrap();
    fs::write(
        home.join(".gemini")
            .join("sessions")
            .join("empty_usage.jsonl"),
        "{\"type\":\"meta\"}\n",
    )
    .unwrap();
    let (rc_edge, out_edge, _) = run_cli(&ctx, &["cost", "--actual"]);
    assert_eq!(rc_edge, 0);
    assert!(
        out_edge.contains(
            "codex 실제 첫 턴 입력 (첫 usage): 60토큰 (입력 40 · 캐시 생성 0 · 캐시 읽기 20)"
        ),
        "out_edge={out_edge}"
    );
    assert!(
        out_edge.contains("초과해 상한 적용"),
        "추정값 초과 안내 누락: {out_edge}"
    );
    assert!(
        out_edge
            .contains("antigravity 실제 첫 턴 입력 (첫 usage): 세션 기록 앞 2,000줄 내 usage 없음"),
        "앞 2,000줄 usage 부재 구분 누락: {out_edge}"
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn v4_13_doctor_and_weekly_report_audit_warnings_only_on_drifted_state() {
    let base = make_os_temp_sandbox("v4-13-audit");
    let home = base.join("home");
    let local = base.join("local");
    let rogue_dir = base.join("rogue_bin");
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&rogue_dir).unwrap();

    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"language":"ko","agents":["claude"]}"#,
    )
    .unwrap();
    fs::write(
        home.join(".claude").join("CLAUDE.md"),
        "<!-- BEGIN CLEW -->\n<!-- END CLEW -->\n",
    )
    .unwrap();
    git_at_raw(
        &home.join(".clew").join("profile"),
        &["init", "-q"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &home.join(".clew").join("profile"),
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &home.join(".clew").join("profile"),
        &["config", "--local", "user.email", "clew@localhost"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &home.join(".clew").join("profile"),
        &["add", "profile.json"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &home.join(".clew").join("profile"),
        &["commit", "-q", "-m", "init"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    // 어긋난 상태 주입: 무-Python PATH + clew 이름 충돌 + install_mode=dev + 백업 파일 + 평문 MCP 헤더
    let rogue_clew = rogue_dir.join(if cfg!(windows) { "clew.exe" } else { "clew" });
    fs::write(&rogue_clew, b"rogue").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&rogue_clew, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(
        home.join(".clew").join("runtime.json"),
        r#"{"install_mode":"dev"}"#,
    )
    .unwrap();
    fs::write(home.join(".claude").join("settings.json.bak"), "{}").unwrap();
    fs::write(
        home.join(".gemini").join("config").join("mcp_config.json"),
        r#"{"mcpServers":{"s1":{"url":"https://example.com","headers":{"Authorization":"Bearer raw_tok_val"}}}}"#,
    )
    .unwrap();

    let sep = if cfg!(windows) { ";" } else { ":" };
    let path_ov = OsString::from(format!(
        "{}{sep}{}",
        rogue_dir.display(),
        home.join(".clew").join("bin").display()
    ));

    let ctx_ko = CliContext {
        home: home.clone(),
        local_root: local.clone(),
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-04T00:00:00Z".into()),
        self_exe: None,
        path_override: Some(path_ov.clone()),
        no_window: true,
        stdin_is_tty: Some(false),
    };
    let (_, doc_ko, _) = run_cli(&ctx_ko, &["doctor"]);
    assert!(doc_ko.contains("평문 MCP 인증 헤더가 있다"));
    assert!(!doc_ko.contains("raw_tok_val"));
    assert!(doc_ko.contains("백업 파일이 남아 있다"));
    assert!(doc_ko.contains("install_mode=dev"));
    assert!(doc_ko.contains(".py 검사 꺼짐 (남은 Python 위임 명령 0개)"));
    assert!(doc_ko.contains("앞쪽에 다른 clew 실행 파일이 있다"));

    let mut ctx_en = ctx_ko.clone();
    ctx_en.env_lang = Some("en".into());
    let (_, doc_en, _) = run_cli(&ctx_en, &["doctor"]);
    assert!(doc_en.contains("plaintext MCP auth header detected"));
    assert!(doc_en.contains("leftover backup files in agent config folders"));
    assert!(doc_en.contains("installed in development direct-link mode (install_mode=dev)"));
    assert!(doc_en.contains("Python not found in PATH: .py checks disabled"));
    assert!(doc_en.contains("another clew binary precedes ~/.clew/bin in PATH"));

    let (rc_wk, wk_out, _) = run_cli(&ctx_ko, &["weekly"]);
    assert_eq!(rc_wk, 0);
    assert!(wk_out.contains("- 보안·운영 감사: 경고"));
    assert!(wk_out.contains(".py 검사 꺼짐"));
    assert!(wk_out.contains("다른 clew 실행 파일이 있다"));

    let _ = fs::remove_dir_all(&base);
}
