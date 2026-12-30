//! V5 Wave 4 독립 리뷰 지적 수정 회귀 시험:
//! 치명 A(`lens use` 로컬 동명 이종 스킬 원본 보존) · 경미 B+B2(`set_safety_gate_mode_at` 잠금 안 등급 2 강제) ·
//! 경미 F(`clew mode` 읽기 전용 조회 시 `.clew-disabled-skills/` 불변) · 경미 G(`update` 비-clew 저장소 거부) ·
//! 경미 H+I(`init` 역할 조정 후 미리보기 갱신 + 실패 경로 커밋 감사 보존) · 경미 N(예약 프리셋 이름 거부).

use std::fs;
use std::path::Path;
use std::process::Command;

use clew_consent::{inspect_unapproved_commits_at, read_audit_records_at, ApprovalTier};
use clew_contracts::{sha256_hex, AgentId, Approval, ApprovalMethod, AuditRecordKind, SafetyMode};
use clew_kernel::pack_store::is_pack;
use clew_kernel::profile_repo::{
    build_roles_for_main, set_custom_mode_at, set_safety_gate_mode_at,
};

use crate::cli::{dispatch_cli, CliContext};
use crate::commands::consent_flow::LAST_CONSENT_SUMMARY;
use crate::commands::init_preview::{
    adjust_roles_from_reader, build_init_preview, TEST_ROLE_PROMPT_INPUT,
};
use crate::tests::{make_os_temp_sandbox, svec};

fn run_in_ctx(ctx: &CliContext, argv: &[&str]) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = dispatch_cli(&svec(argv), ctx, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[allow(clippy::disallowed_methods)]
fn mint_test_approval(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T16:00:00Z").unwrap()
}

fn run_git(repo: &Path, args: &[&str]) {
    let null_cfg = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", null_cfg)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn review_a_lens_use_preserves_distinct_unmarked_local_skill_with_same_name() {
    let base = make_os_temp_sandbox("rev-a-lens-local");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    let claude_skills = home.join(".claude").join("skills");
    let agents_skills = home.join(".agents").join("skills");
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(claude_skills.join("myskill")).unwrap();
    fs::create_dir_all(agents_skills.join("myskill")).unwrap();
    fs::create_dir_all(&local).unwrap();

    let claude_myskill = "---\nname: myskill\n---\n# Claude 버전 myskill\n";
    let agents_myskill =
        "---\nname: myskill\n---\n# 사용자 로컬 원본(.agents) — 절대 덮어쓰거나 지우면 안 됨\n";
    fs::write(
        claude_skills.join("myskill").join("SKILL.md"),
        claude_myskill,
    )
    .unwrap();
    fs::write(
        agents_skills.join("myskill").join("SKILL.md"),
        agents_myskill,
    )
    .unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:10:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    // 1) lens save work -> other 스킬 추가 -> lens use work --yes
    let (sc, _, serr) = run_in_ctx(&ctx, &["lens", "save", "work"]);
    assert_eq!(sc, 0, "serr={serr}");

    for root in [&claude_skills, &agents_skills] {
        fs::create_dir_all(root.join("other")).unwrap();
        fs::write(
            root.join("other").join("SKILL.md"),
            "---\nname: other\n---\n",
        )
        .unwrap();
    }

    let (uc, uout, uerr) = run_in_ctx(&ctx, &["lens", "use", "work", "--yes"]);
    assert_eq!(uc, 0, "uerr={uerr}");
    assert!(
        uout.contains("로컬 원본을 보존하고 건너뛴다"),
        "동명 이종 로컬 스킬 보존 경고가 출력되어야 한다: {uout}"
    );
    assert!(
        !is_pack(&agents_skills.join("myskill")),
        ".agents/skills/myskill에는 표식(.clew-pack.json)을 강제로 찍으면 안 된다"
    );
    assert_eq!(
        fs::read_to_string(agents_skills.join("myskill").join("SKILL.md")).unwrap(),
        agents_myskill,
        ".agents/skills/myskill 원본 바이트가 100% 보존되어야 한다"
    );

    // 2) 다른 프리셋(core)으로 전환해도 .claude/skills/myskill만 풀로 빠지고 .agents/skills/myskill은 삭제되지 않는다.
    let (cc, _, cerr) = run_in_ctx(&ctx, &["lens", "use", "core", "--yes"]);
    assert_eq!(cc, 0, "cerr={cerr}");
    assert!(!claude_skills.join("myskill").exists());
    assert_eq!(
        fs::read_to_string(agents_skills.join("myskill").join("SKILL.md")).unwrap(),
        agents_myskill,
        "core 전환 뒤에도 .agents/skills/myskill 사용자 원본이 삭제되지 않고 보존되어야 한다"
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn review_b_set_safety_gate_mode_enforces_tier2_inside_lock_and_n_rejects_reserved_presets() {
    let base = make_os_temp_sandbox("rev-bn-safety-reserved");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    for s in ["clew", "clew-hook"] {
        fs::write(
            home.join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(s)),
            b"stub",
        )
        .unwrap();
    }
    fs::create_dir_all(&local).unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:20:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };
    let (ic, _, ierr) = run_in_ctx(&ctx, &["init", "--yes"]);
    assert_eq!(ic, 0, "ierr={ierr}");

    // [경미 B+B2] 기본값(deny) 상태에서 등급 0 또는 등급 1 Approval로 하향(warn/off) 호출 시 잠금 안에서 거부됨
    let tier0 = mint_test_approval(
        ApprovalTier::Tier0,
        "safety_upgrade",
        ApprovalMethod::Immediate,
    );
    let tier1 = mint_test_approval(ApprovalTier::Tier1, "mode_switch", ApprovalMethod::TestAuto);
    for (mode, bad_appr) in [
        (SafetyMode::Warn, &tier0),
        (SafetyMode::Warn, &tier1),
        (SafetyMode::Off, &tier0),
        (SafetyMode::Off, &tier1),
    ] {
        let err = set_safety_gate_mode_at(&home, mode, bad_appr)
            .expect_err("등급 2 미만 하향은 잠금 안에서 거부되어야 함");
        assert!(err.contains("등급 2 승인이 필요하다"), "err={err}");
    }

    // 등급 2로 warn 하향 후, warn -> off 역시 등급 1로 호출하면 거부되고 등급 2에서만 허용됨
    let tier2 = mint_test_approval(
        ApprovalTier::Tier2,
        "safety_downgrade",
        ApprovalMethod::OsAuth,
    );
    assert!(set_safety_gate_mode_at(&home, SafetyMode::Warn, &tier2).unwrap());
    assert!(set_safety_gate_mode_at(&home, SafetyMode::Off, &tier1).is_err());
    // warn -> deny 상향은 등급 0으로도 통과
    assert!(set_safety_gate_mode_at(&home, SafetyMode::Deny, &tier0).unwrap());

    // [경미 N] 예약 프리셋 이름(safety, collect, all) 거부
    for reserved in ["safety", "collect", "all"] {
        assert!(
            set_custom_mode_at(&home, reserved, &["spec".to_string()]).is_err(),
            "set_custom_mode_at must reject reserved `{reserved}`"
        );
        let (rc, _, rerr) = run_in_ctx(&ctx, &["lens", "save", reserved]);
        assert_eq!(rc, 1, "clew lens save {reserved} must fail");
        assert!(rerr.contains("허용되지 않는 프리셋 이름"), "rerr={rerr}");
    }

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn review_f_mode_readonly_status_does_not_reactivate_disabled_skills() {
    let base = make_os_temp_sandbox("rev-f-mode-ro");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    for s in ["clew", "clew-hook"] {
        fs::write(
            home.join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(s)),
            b"stub",
        )
        .unwrap();
    }
    fs::create_dir_all(&local).unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:30:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };
    assert_eq!(run_in_ctx(&ctx, &["init", "--yes"]).0, 0);

    // 옛 lenses.json 및 .clew-disabled-skills/clash 시드
    let lenses_path = home.join(".clew").join("lenses.json");
    fs::write(&lenses_path, "{\"old_lens\": [\"spec\"]}\n").unwrap();
    let claude_skills = home.join(".claude").join("skills");
    let stashed_clash = claude_skills.join(".clew-disabled-skills").join("clash");
    fs::create_dir_all(&stashed_clash).unwrap();
    fs::write(stashed_clash.join("SKILL.md"), "---\nname: clash\n---\n").unwrap();

    // 1) 읽기 전용 `clew mode` 조회: 안내만 출력하고 .clew-disabled-skills/clash를 무단 활성화하지 않음
    let (qc, qout, qerr) = run_in_ctx(&ctx, &["mode"]);
    assert_eq!(qc, 0, "qerr={qerr}");
    assert!(
        qout.contains("단순 조회에서는 자동 복구하지 않으며"),
        "qout={qout}"
    );
    assert!(
        lenses_path.is_file(),
        "읽기 전용 조회에서 lenses.json을 지우면 안 됨"
    );
    assert!(
        stashed_clash.is_dir() && !claude_skills.join("clash").exists(),
        "읽기 전용 조회에서 꺼둔 스킬을 무단 활성화하면 안 됨"
    );

    // 2) 쓰기 경로 `clew mode all`: 이관을 실행하고 복구된 스킬 목록을 명시 출력함
    let (wc, wout, werr) = run_in_ctx(&ctx, &["mode", "all"]);
    assert_eq!(wc, 0, "werr={werr}");
    assert!(
        wout.contains("안내: 옛 .clew-disabled-skills/에서 복구한 스킬:") && wout.contains("clash"),
        "쓰기 경로 이관 시 복구 스킬 목록이 명시 출력되어야 함: {wout}"
    );
    assert!(!lenses_path.exists());
    assert!(claude_skills.join("clash").is_dir());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn review_g_update_refuses_arbitrary_non_clew_git_repository() {
    let base = make_os_temp_sandbox("rev-g-update-repo");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    let foreign_bare = base.join("foreign_origin.git");
    let foreign_work = base.join("foreign_app");
    let foreign_pusher = base.join("foreign_pusher");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&foreign_work).unwrap();

    fs::write(foreign_work.join("app.txt"), "v1\n").unwrap();
    run_git(&foreign_work, &["init", "-b", "main"]);
    run_git(&foreign_work, &["config", "user.name", "Test"]);
    run_git(
        &foreign_work,
        &["config", "user.email", "noreply@example.invalid"],
    );
    run_git(&foreign_work, &["add", "--", "."]);
    run_git(&foreign_work, &["commit", "-m", "initial"]);
    run_git(
        &base,
        &[
            "clone",
            "--bare",
            &foreign_work.to_string_lossy(),
            &foreign_bare.to_string_lossy(),
        ],
    );
    run_git(
        &foreign_work,
        &["remote", "add", "origin", &foreign_bare.to_string_lossy()],
    );
    run_git(&foreign_work, &["fetch", "origin"]);
    run_git(
        &foreign_work,
        &["branch", "--set-upstream-to=origin/main", "main"],
    );
    run_git(
        &base,
        &[
            "clone",
            &foreign_bare.to_string_lossy(),
            &foreign_pusher.to_string_lossy(),
        ],
    );
    run_git(&foreign_pusher, &["config", "user.name", "Test"]);
    run_git(
        &foreign_pusher,
        &["config", "user.email", "noreply@example.invalid"],
    );
    fs::write(foreign_pusher.join("app.txt"), "v2-should-not-pull\n").unwrap();
    run_git(&foreign_pusher, &["add", "--", "."]);
    run_git(&foreign_pusher, &["commit", "-m", "ahead"]);
    run_git(&foreign_pusher, &["push", "origin", "main"]);

    // runtime.json의 dev_repo_root가 임의의 비-clew git 저장소를 가리킬 때 거부하고 fast-forward하지 않아야 함
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({ "dev_repo_root": foreign_work }).to_string(),
    )
    .unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: foreign_work.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:40:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    let (uc, _, uerr) = run_in_ctx(&ctx, &["update", "--yes"]);
    assert_eq!(uc, 1);
    assert!(uerr.contains("clew 개발 저장소가 아니다"), "uerr={uerr}");
    assert_eq!(
        fs::read_to_string(foreign_work.join("app.txt")).unwrap(),
        "v1\n",
        "비-clew 저장소가 fast-forward되면 안 된다"
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn review_hi_init_refreshes_preview_after_role_edit_and_audits_commits_on_partial_failure() {
    let base = make_os_temp_sandbox("rev-hi-init");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(&local).unwrap();

    // [경미 H] 역할 미세 조정 전·후 build_init_preview 요약 해시가 조정된 배정표와 일치함을 검증
    let agents = vec![AgentId::Claude, AgentId::Codex];
    let orig_roles = build_roles_for_main(AgentId::Claude, &agents);
    let mut prompt_out = Vec::new();
    let mut prompt_err = Vec::new();
    let mut cursor = std::io::Cursor::new(b"y\n\n\nCodex\n\n\n".as_slice());
    let edited_roles =
        adjust_roles_from_reader(&orig_roles, &mut cursor, &mut prompt_out, &mut prompt_err);
    assert_ne!(orig_roles, edited_roles);
    let preview_before = build_init_preview(
        &home,
        &local,
        &agents,
        &[],
        true,
        None,
        &[],
        &[],
        &[],
        Some(&orig_roles),
    );
    let preview_after = build_init_preview(
        &home,
        &local,
        &agents,
        &[],
        true,
        None,
        &[],
        &[],
        &[],
        Some(&edited_roles),
    );
    assert_ne!(
        sha256_hex(preview_before.as_bytes()),
        sha256_hex(preview_after.as_bytes())
    );
    assert!(preview_after.contains("- 구현: Codex"));

    // 실제 `run_init` 경로에서 대화형 역할 조정 뒤 `confirm_with_consent`에 전달되는 `preview_body`가 갱신됨을 직접 검증
    let role_ctx = CliContext {
        home: home.clone(),
        local_root: local.clone(),
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:49:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(true),
    };
    LAST_CONSENT_SUMMARY.with(|s| *s.borrow_mut() = None);
    TEST_ROLE_PROMPT_INPUT.with(|s| *s.borrow_mut() = Some("y\n\n\nCodex\n\n\n".to_string()));
    let _ = run_in_ctx(&role_ctx, &["init", "--main-agent", "claude"]);
    let captured_summary = LAST_CONSENT_SUMMARY
        .with(|s| s.borrow_mut().take())
        .expect("confirm_with_consent summary captured");
    assert!(
        captured_summary.contains("- 구현: Codex")
            && !captured_summary.contains("- 구현: Claude → Codex"),
        "confirm_with_consent에 전달된 preview_body가 조정된 배정표로 갱신되어야 함:\n{captured_summary}"
    );

    // [경미 I] `state.json` 자리에 디렉터리를 심어 `init_profile_at` + `set_orca_at` 커밋이 생성된 직후
    // `ensure_salt_at`에서 오류가 발생하도록 유도 -> 실패로 빠져나가더라도 생성된 커밋 2건이 모두 감사 기록되어야 함!
    fs::create_dir_all(local.join("state.json")).unwrap();
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    for s in ["clew", "clew-hook"] {
        fs::write(
            home.join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(s)),
            b"stub",
        )
        .unwrap();
    }
    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T16:50:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };
    let (fc, _, ferr) = run_in_ctx(&ctx, &["init", "--yes", "--main-agent", "claude"]);
    assert_eq!(fc, 1);
    assert!(ferr.contains("설치 실패:"), "ferr={ferr}");

    // 실패 경로에서도 중간에 생성된 `clew init` + `clew init: orca 설정` 커밋이 approvals.jsonl에 모두 감사 기록되어 미승인 커밋이 0건이어야 한다!
    let unapproved = inspect_unapproved_commits_at(&home).unwrap();
    assert!(
        unapproved.unapproved_commits.is_empty(),
        "실패 경로 뒤 미승인 커밋이 남으면 안 됨: {:?}",
        unapproved.unapproved_commits
    );
    let records = read_audit_records_at(&home).unwrap();
    assert!(
        records
            .iter()
            .filter(|r| r.kind == AuditRecordKind::Commit)
            .count()
            >= 2
    );

    let _ = fs::remove_dir_all(&base);
}
