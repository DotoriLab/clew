//! V5 Wave 4 단위 시험: `clew mode safety` (V5-17) · `clew lens` 모드 프리셋 통합 (V5-06 ①·③) ·
//! `clew init --allow-write` 무인 등급 2 거부 검증.

use std::fs;

use clew_consent::{
    inspect_unapproved_commits_at, profile_head_sha_at, read_audit_records_at,
    record_profile_commit_at, ApprovalTier,
};
use clew_contracts::{Approval, ApprovalMethod, AuditRecordKind, SafetyMode};
use clew_kernel::profile_repo::{read_profile_repo_at, set_safety_gate_mode_at};
use clew_kernel::settings_edit::{read_json_mcp_args, read_toml_mcp_args};

use crate::cli::{dispatch_cli, CliContext};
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

#[test]
fn v5_17_mode_safety_queries_upgrades_without_prompt_and_rejects_unattended_downgrade() {
    let base = make_os_temp_sandbox("v5-17-safety");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    for stem in ["clew", "clew-hook"] {
        fs::write(
            home.join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(stem)),
            b"stub-bin",
        )
        .unwrap();
    }
    fs::create_dir_all(&local).unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T12:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    // 0) init 전에도 현재 모드 조회(등급 0) 가능
    let (q0, out0, err0) = run_in_ctx(&ctx, &["mode", "safety"]);
    assert_eq!(q0, 0, "err={err0}");
    assert!(out0.contains("safety_gate_mode:"), "out={out0}");

    // 1) init --yes 후 기본 모드 상태에서 하향(deny -> warn, deny -> off) 무인 · --yes 모두 거부
    let (ic, _, ierr) = run_in_ctx(&ctx, &["init", "--yes"]);
    assert_eq!(ic, 0, "init err={ierr}");

    #[allow(clippy::disallowed_methods)]
    let seed_approval = Approval::__mint_from_consent(
        ApprovalTier::Tier2,
        "safety_downgrade",
        ApprovalMethod::OsAuth,
        "2026-12-28T12:00:00Z",
    )
    .unwrap();
    set_safety_gate_mode_at(&home, SafetyMode::Warn, &seed_approval).unwrap();
    let seeded_sha = profile_head_sha_at(&home).unwrap();
    record_profile_commit_at(
        &home,
        ApprovalTier::Tier2,
        "safety_downgrade",
        &seeded_sha,
        None,
        Some("test seed warn"),
    )
    .unwrap();
    let commits_before = read_audit_records_at(&home).unwrap().len();

    // 2) warn -> deny 올림은 등급 0이라 확인 창이나 --yes 없이 즉시 반영되고 커밋 감사를 남긴다.
    let (uc, uout, uerr) = run_in_ctx(&ctx, &["mode", "safety", "deny"]);
    assert_eq!(uc, 0, "upgrade err={uerr}");
    assert!(
        uout.contains("safety_gate_mode 변경 완료: warn -> deny"),
        "uout={uout}"
    );
    assert!(
        uerr.is_empty(),
        "등급 0 올림은 확인 창 알림을 띄우면 안 됨: {uerr}"
    );
    assert_eq!(
        read_profile_repo_at(&home).unwrap().safety_gate_mode,
        Some(SafetyMode::Deny)
    );
    let records_after = read_audit_records_at(&home).unwrap();
    assert!(records_after.len() > commits_before);
    assert!(records_after
        .iter()
        .any(|r| { r.kind == AuditRecordKind::Commit && r.action == "safety_upgrade" }));
    assert!(inspect_unapproved_commits_at(&home)
        .unwrap()
        .unapproved_commits
        .is_empty());

    // 3) deny -> warn 및 deny -> off 내림은 등급 2라 --yes와 무인 실행에서 모두 거부되고 profile.json이 불변이다.
    for bad_args in [
        &["mode", "safety", "warn"][..],
        &["mode", "safety", "warn", "--yes"][..],
        &["mode", "safety", "off"][..],
        &["mode", "safety", "off", "--yes"][..],
    ] {
        let (dc, dout, _) = run_in_ctx(&ctx, bad_args);
        assert_eq!(dc, 1, "등급 2 하향이 거부되어야 함: {bad_args:?}");
        assert!(dout.contains("취소했다. 바꾼 것이 없다."), "dout={dout}");
        assert_eq!(
            read_profile_repo_at(&home).unwrap().safety_gate_mode,
            Some(SafetyMode::Deny),
            "거부 후 모드가 바뀌면 안 됨: {bad_args:?}"
        );
    }

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn v5_06_lens_unifies_with_mode_presets_and_migrates_legacy_with_backup() {
    let base = make_os_temp_sandbox("v5-06-lens");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local).unwrap();

    // 옛 lenses.json 및 .clew-disabled-skills 시드
    fs::write(
        home.join(".clew").join("lenses.json"),
        "{\"legacy_work\": [\"spec\", \"anvil\"]}\n",
    )
    .unwrap();
    let claude_skills = home.join(".claude").join("skills");
    for s in ["evolve", "spec", "clash"] {
        let d = claude_skills.join(s);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("SKILL.md"), format!("---\nname: {s}\n---\n")).unwrap();
    }
    let stashed = claude_skills.join(".clew-disabled-skills").join("anvil");
    fs::create_dir_all(&stashed).unwrap();
    fs::write(stashed.join("SKILL.md"), "---\nname: anvil\n---\n").unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local,
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T13:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    // 1) lens list는 읽기 전용으로 기본 modes.json + 옛 사용자 프리셋을 함께 표시한다.
    let (lc, lout, _) = run_in_ctx(&ctx, &["lens", "list"]);
    assert_eq!(lc, 0);
    assert!(lout.contains("core         [기본]"));
    assert!(lout.contains("legacy_work  [사용자]  spec, anvil"));

    // 2) lens save는 활성 스킬만 스캔(보관된 anvil 제외)한 뒤 백업 이관 후 profile.json modes에 커밋한다.
    let (sc, sout, serr) = run_in_ctx(&ctx, &["lens", "save", "my_custom"]);
    assert_eq!(sc, 0, "serr={serr}");
    assert_eq!(sout.trim(), "저장함: my_custom (3개 스킬)");
    assert!(!home.join(".clew").join("lenses.json").exists());
    assert!(!claude_skills.join(".clew-disabled-skills").exists());
    assert!(home.join(".clew").join("backup").join("lens").is_dir());

    let prof = read_profile_repo_at(&home).unwrap();
    assert!(prof.custom_modes.iter().any(|(k, _)| k == "legacy_work"));
    assert!(prof
        .custom_modes
        .iter()
        .any(|(k, v)| k == "my_custom" && v == &vec!["clash", "evolve", "spec"]));

    // 3) lens use legacy_work --yes로 전환하면 .clew-disabled-skills 없이 공용 풀 기반으로 clash가 꺼지고 anvil이 켜진다.
    let (uc, uout, uerr) = run_in_ctx(&ctx, &["lens", "use", "legacy_work", "--yes"]);
    assert_eq!(uc, 0, "uerr={uerr}");
    assert!(
        uout.contains("전환 끝: 활성 모드 `legacy_work`"),
        "uout={uout}"
    );
    assert!(claude_skills.join("spec").is_dir());
    assert!(claude_skills.join("anvil").is_dir());
    assert!(!claude_skills.join("clash").exists());
    assert!(!claude_skills.join(".clew-disabled-skills").exists());
    assert!(home.join(".clew").join("skills").join("clash").is_dir());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn v5_06_init_allow_write_rejects_unattended_and_applies_with_tier2_approval() {
    let base_raw = make_os_temp_sandbox("v5-06-allow-write");
    let base = fs::canonicalize(&base_raw).unwrap_or(base_raw);
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    let extra_dir = base.join("shared_out");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&extra_dir).unwrap();

    fs::write(
        home.join(".claude.json"),
        "{\"mcpServers\": {\"clew-sh\": {\"command\": \"clew-sh\", \"args\": [\"mcp\"]}}}\n",
    )
    .unwrap();
    fs::write(
        home.join(".codex").join("config.toml"),
        "[mcp_servers.clew-sh]\ncommand = \"clew-sh\"\nargs = [\"mcp\"]\n",
    )
    .unwrap();

    let ctx = CliContext {
        home: home.clone(),
        local_root: local.clone(),
        cwd: base.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-28T14:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };

    // 1) CLI에서 --allow-write --yes 및 무인 호출은 등급 2라 거부되고 MCP 설정이 불변이다.
    let dir_str = extra_dir.to_string_lossy().into_owned();
    for bad in [
        &["init", "--yes", "--allow-write", &dir_str][..],
        &["init", "--allow-write", &dir_str][..],
    ] {
        let (rc, out, _) = run_in_ctx(&ctx, bad);
        assert_eq!(rc, 1);
        assert!(out.contains("취소했다. 바꾼 것이 없다."), "out={out}");
    }
    assert_eq!(
        read_json_mcp_args(&home.join(".claude.json"), "clew-sh").unwrap(),
        vec!["mcp"]
    );
    assert_eq!(
        read_toml_mcp_args(&home.join(".codex").join("config.toml"), "clew-sh").unwrap(),
        vec!["mcp"]
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn v5_06_rust_uninstall_removes_all_four_binaries_and_restores_sandbox_user_path() {
    use clew_agents::exe_name;
    use clew_contracts::{sha256_hex, Approval, ApprovalMethod};
    use clew_install::{resolve_user_path_backend_for, uninstall_at};
    use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
    use std::collections::BTreeMap;

    #[allow(clippy::disallowed_methods)]
    fn mint_tier2_uninstall() -> Approval {
        Approval::__mint_from_consent(
            ApprovalTier::Tier2,
            "uninstall",
            ApprovalMethod::OsAuth,
            "2026-12-28T15:00:00Z",
        )
        .unwrap()
    }

    let base = make_os_temp_sandbox("v5-06-uninst4");
    let home = base.join("home");
    let local = base.join("appdata_local").join("clew");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    for stem in ["clew", "clew-hook"] {
        fs::write(
            home.join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(stem)),
            b"stub-bin",
        )
        .unwrap();
    }
    fs::create_dir_all(&local).unwrap();

    // 1) 4개 바이너리(xtask install 상당) + 샌드박스 사용자 PATH 파일 준비 후 init --yes
    let bin_dir = home.join(".clew").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let mut hashes = BTreeMap::new();
    for stem in ["clew-hook", "clew-sh", "clew", "clew-ui"] {
        let payload = format!("bin-{stem}-v5").into_bytes();
        hashes.insert(stem.to_string(), sha256_hex(&payload));
        fs::write(bin_dir.join(exe_name(stem)), &payload).unwrap();
    }
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    rt.bin_hashes = Some(hashes);
    save_runtime_at_unlocked(&rt_path, &rt).unwrap();

    let path_file = home.join(".clew").join("_sandbox_user_path.txt");
    fs::write(&path_file, "C:\\tools;\n").unwrap();

    let mut backend = resolve_user_path_backend_for(&home, Some(&path_file.to_string_lossy()));
    let added = clew_install::add_to_path_at(&home, backend.as_mut()).unwrap();
    if cfg!(windows) {
        assert!(added);
        assert!(fs::read_to_string(&path_file)
            .unwrap()
            .contains(&bin_dir.to_string_lossy().into_owned()));
    }

    // 2) 등급 2 승인 하에 Rust uninstall_at 실행 -> 4개 바이너리 + 빈 bin 폴더 제거 + 샌드박스 PATH 원복
    let approval = mint_tier2_uninstall();
    let out = uninstall_at(
        &home,
        &local,
        None,
        &approval,
        backend.as_mut(),
        Some("2026-12-28T15:00:00Z"),
    )
    .unwrap();
    assert!(out.errors.is_empty(), "errors={:?}", out.errors);
    assert!(
        !bin_dir.exists(),
        "4개 바이너리 모두 제거 후 .clew/bin 폴더가 삭제되어야 함"
    );
    if cfg!(windows) {
        assert_eq!(fs::read_to_string(&path_file).unwrap(), "C:\\tools;\n");
    }

    let _ = fs::remove_dir_all(&base);
}
