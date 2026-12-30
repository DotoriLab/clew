//! V6 Wave 3 (V6-08) 단위 시험:
//! - 14개 신규 연결 명령 `--help` 및 무인 등급 2 거부
//! - 승인 뒤 `mcp` 반영·제거(`2B-7`) 및 `project` 추가·제거(`2C-3`)의 `approvals.jsonl` 감사 기록 보장
//! - `profile` 내보내기 · 등급 2 가져오기(`profile_snap`) + 커밋 감사 연결 후 `doctor` 무경고
//! - `shield` 결정 D10 무-Python `PATH` 건너뛰기 안내 및 `.json` / `.toml` / 비밀값 검사 유지

use std::fs;
use std::path::PathBuf;

use clew_agents::{prepare_add_rule_at, prepare_remove_rule_at};
use clew_contracts::{Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};
use clew_packs::load_and_validate_profile_snapshot;
use clew_platform::resolve_in_path;
use serde_json::Value;

use crate::cli::{dispatch_cli, CliContext};
use crate::commands::mcp_cmd::execute_mcp_official_with_audit;
use crate::commands::profile_cmd::apply_profile_import_with_audit;
use crate::commands::project_cmd::{apply_project_add_with_audit, apply_project_remove_with_audit};
use crate::tests::{make_os_temp_sandbox, svec};

fn run_native(ctx: &CliContext, argv: &[&str]) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let rc = dispatch_cli(&svec(argv), ctx, &mut out, &mut err);
    (
        rc,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

fn make_ctx(base: &std::path::Path) -> CliContext {
    let home = base.join("home");
    let local = base.join("local");
    let work = base.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&work).unwrap();
    CliContext {
        home,
        local_root: local,
        cwd: work,
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-29T00:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    }
}

#[allow(clippy::disallowed_methods)]
fn mint_tier2_test_approval(action: &str, ts: &str) -> Approval {
    Approval::__mint_from_consent(ApprovalTier::Tier2, action, ApprovalMethod::OsAuth, ts).unwrap()
}

fn read_audit_records(home: &std::path::Path) -> Vec<Value> {
    let path = home.join(".clew").join("audit").join("approvals.jsonl");
    if !path.is_file() {
        return Vec::new();
    }
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect()
}

#[test]
fn all_14_v6_commands_handle_help_natively_without_delegation() {
    let dir = make_os_temp_sandbox("v6w3-help");
    let ctx = make_ctx(&dir);

    for cmd in [
        "approve", "edit", "reject", "later", "rollback", "evolve", "packs", "mcp", "vault",
        "profile", "project", "proof", "relay", "shield",
    ] {
        let (rc, out, err) = run_native(&ctx, &[cmd, "--help"]);
        assert_eq!(rc, 0, "{cmd} --help failed: stderr={err}");
        assert!(
            out.contains(&format!("usage: clew {cmd}")),
            "{cmd} --help unexpected stdout={out}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_and_project_tier2_paths_always_persist_approvals_jsonl_audit_records() {
    let dir = make_os_temp_sandbox("v6w3-2b7-2c3");
    let ctx = make_ctx(&dir);
    let empty_cmds: Vec<Vec<String>> = Vec::new();

    // 1) 2B-7: 공식 MCP 반영(apply) 및 제거(remove) 시 approvals.jsonl 등급 2 감사 기록 보장 + 중복 방지
    let mcp_apply_approval = mint_tier2_test_approval("mcp_apply", "2026-12-29T00:00:00Z");
    let applied = execute_mcp_official_with_audit(
        &ctx.home,
        true,
        &empty_cmds,
        &mcp_apply_approval,
        "mcp apply demo",
    )
    .expect("mcp apply");
    assert!(applied.is_empty());
    // 동일 Approval로 재호출해도 감사 기록이 중복 적재되지 않아야 한다.
    let _ = execute_mcp_official_with_audit(
        &ctx.home,
        true,
        &empty_cmds,
        &mcp_apply_approval,
        "mcp apply demo",
    )
    .unwrap();

    let mcp_rm_approval = mint_tier2_test_approval("mcp_remove", "2026-12-29T00:00:10Z");
    let removed = execute_mcp_official_with_audit(
        &ctx.home,
        false,
        &empty_cmds,
        &mcp_rm_approval,
        "mcp remove demo",
    )
    .expect("mcp remove");
    assert!(removed.is_empty());

    // 2) 2C-3: 프로젝트 규칙 추가(add) 및 제거(remove) 시 approvals.jsonl 등급 2 감사 기록 보장
    let add_preview = prepare_add_rule_at(
        &ctx.local_root,
        &ctx.cwd,
        "no-net",
        "오프라인 시험만 수행한다.",
    )
    .expect("prepare project rule");
    let proj_add_approval =
        mint_tier2_test_approval("project_rule_approve", "2026-12-29T00:00:20Z");
    let saved_rule = apply_project_add_with_audit(
        &ctx.home,
        &ctx.local_root,
        &ctx.cwd,
        &add_preview,
        &proj_add_approval,
    )
    .expect("project add with audit");
    assert!(saved_rule.is_file());

    let rm_preview =
        prepare_remove_rule_at(&ctx.local_root, &ctx.cwd, "no-net").expect("prepare remove rule");
    let proj_rm_approval = mint_tier2_test_approval("project_rule_remove", "2026-12-29T00:00:30Z");
    let removed_rule = apply_project_remove_with_audit(
        &ctx.home,
        &ctx.local_root,
        &ctx.cwd,
        &rm_preview,
        &proj_rm_approval,
    )
    .expect("project remove with audit");
    assert!(!removed_rule.exists());

    let records = read_audit_records(&ctx.home);
    let actions: Vec<&str> = records
        .iter()
        .filter(|r| {
            r.get("kind").and_then(Value::as_str) == Some("approval")
                && r.get("tier").and_then(Value::as_u64) == Some(2)
        })
        .filter_map(|r| r.get("action").and_then(Value::as_str))
        .collect();
    assert_eq!(
        actions,
        vec![
            "mcp_apply",
            "mcp_remove",
            "project_rule_approve",
            "project_rule_remove"
        ]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn profile_export_and_tier2_import_record_profile_commit_audit_cleanly() {
    let dir = make_os_temp_sandbox("v6w3-profile");
    let ctx = make_ctx(&dir);
    fs::create_dir_all(ctx.home.join(".claude")).unwrap();
    fs::create_dir_all(ctx.home.join(".clew").join("bin")).unwrap();
    for s in ["clew", "clew-hook"] {
        fs::write(
            ctx.home
                .join(".clew")
                .join("bin")
                .join(clew_agents::exe_name(s)),
            b"stub",
        )
        .unwrap();
    }
    let user_path_file = ctx.home.join(".clew").join("_sandbox_user_path.txt");
    std::env::set_var("CLEW_TEST_USER_PATH_FILE", &user_path_file);

    let (rc_init, _, err_init) = run_native(&ctx, &["init", "--yes"]);
    std::env::remove_var("CLEW_TEST_USER_PATH_FILE");
    assert_eq!(rc_init, 0, "init failed: {err_init}");

    let snap_file = dir.join("exported_profile.json");
    let (rc_exp, out_exp, err_exp) = run_native(
        &ctx,
        &["profile", "export", "--out", &snap_file.to_string_lossy()],
    );
    assert_eq!(rc_exp, 0, "export failed: {err_exp}");
    assert!(out_exp.contains("내보냄:"));

    let mut snap_val: Value =
        serde_json::from_str(&fs::read_to_string(&snap_file).unwrap()).unwrap();
    snap_val["rules"].as_object_mut().unwrap().insert(
        "20261229T000000Z-a1b2c3.md".into(),
        Value::String("agents: all\n\n- 가져온 팀 규칙을 지킨다.\n".into()),
    );
    let snap2_file = dir.join("import_src.json");
    fs::write(
        &snap2_file,
        serde_json::to_string_pretty(&snap_val).unwrap(),
    )
    .unwrap();

    // 무인 CLI import는 등급 2에서 거부되어야 한다.
    let (rc_unatt, out_unatt, err_unatt) =
        run_native(&ctx, &["profile", "import", &snap2_file.to_string_lossy()]);
    assert_eq!(rc_unatt, 1);
    assert!(out_unatt.contains("취소했다. 바꾼 것이 없다."));
    assert!(err_unatt.contains("확인 창을 열었다."));

    // 등급 2 승인 후 apply_profile_import_with_audit 수행 -> 감사 기록 + CLAUDE.md 동기화 및 미승인 커밋 경고 0건
    let loaded = load_and_validate_profile_snapshot(&snap2_file).unwrap();
    let approval = mint_tier2_test_approval("approve_rule", "2026-12-29T00:01:00Z");
    let (outcome, audit_warn) = apply_profile_import_with_audit(
        &ctx.home,
        "import_src.json",
        &loaded,
        &approval,
        "profile import preview",
        ctx.test_now.as_deref(),
    )
    .expect("import with audit");
    assert_eq!(audit_warn, None);
    assert_eq!(outcome.rule_count, 1);
    std::env::set_var("CLEW_TEST_AUTO_APPROVE", "1");
    let (rc_sync, _, err_sync) = run_native(&ctx, &["sync", "--yes"]);
    std::env::remove_var("CLEW_TEST_AUTO_APPROVE");
    assert_eq!(rc_sync, 0, "sync failed: {err_sync}");
    assert!(
        fs::read_to_string(ctx.home.join(".claude").join("CLAUDE.md"))
            .unwrap()
            .contains("가져온 팀 규칙을 지킨다.")
    );

    let (_, doc_out, _) = run_native(&ctx, &["doctor"]);
    assert!(
        !doc_out.contains("승인 감사 기록에 없는 profile 커밋"),
        "profile import 후 미승인 커밋 경고가 없어야 함: {doc_out}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shield_d10_skips_py_check_with_notice_when_python_absent_from_path() {
    let dir = make_os_temp_sandbox("v6w3-shield-d10");
    let mut ctx = make_ctx(&dir);
    git_at_raw(&ctx.cwd, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &ctx.cwd,
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &ctx.cwd,
        &["config", "--local", "user.email", "noreply@example.invalid"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    fs::write(ctx.cwd.join("broken.py"), "def broken(:\n").unwrap();
    fs::write(ctx.cwd.join("ok.json"), "{\"ok\": true}\n").unwrap();
    git_at_raw(
        &ctx.cwd,
        &["add", "broken.py", "ok.json"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    let mut path_parts: Vec<PathBuf> = Vec::new();
    if let Some(git_exe) = resolve_in_path("git") {
        #[cfg(unix)]
        {
            let git_only_bin = ctx.home.join("git_only_bin");
            fs::create_dir_all(&git_only_bin).unwrap();
            std::os::unix::fs::symlink(&git_exe, git_only_bin.join("git")).unwrap();
            path_parts.push(git_only_bin);
        }
        #[cfg(windows)]
        {
            if let Some(git_dir) = git_exe.parent().map(PathBuf::from) {
                path_parts.push(git_dir);
            }
        }
    }
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        path_parts.push(PathBuf::from(sys_root).join("System32"));
    }
    ctx.path_override = Some(std::env::join_paths(&path_parts).unwrap_or_default());

    let (rc, out, err) = run_native(&ctx, &["shield", "--all"]);
    assert_eq!(rc, 0, "stderr={err}");
    assert!(
        out.contains("shield 통과: 2개 파일 (비밀값 · .json/.toml 구문 이상 없음, .py 미검사)"),
        "out={out}"
    );
    assert!(!out.contains(".py/.json/.toml"));
    assert!(err.contains("경고: PATH에 Python이 없어 .py 구문 검사를 건너뛰었다."));

    fs::write(ctx.cwd.join("ok.json"), "{\"ok\": }\n").unwrap();
    let (rc_bad, _, err_bad) = run_native(&ctx, &["shield", "--all"]);
    assert_eq!(rc_bad, 1);
    assert!(err_bad.contains("ok.json: JSON 구문 오류"));

    let _ = fs::remove_dir_all(&dir);
}
