//! V6 Wave 3 독립 리뷰(Claude Opus 5.6) 7건 회귀 시험:
//! - [중대 1] `shield`에서 종료 코드 1 가짜 `python.exe` / `.bat` shim 및 출력 해석 실패 시 1줄 경고 + `.py 미검사` 표기
//! - [중대 2] `profile import` 시 `rules/` 안의 미커밋/미승인 규칙(`...bbbbbb.md`)이 커밋에 절대 섞이지 않음
//! - [경미 3] `profile import` 관리 구간 마커(`<!-- BEGIN/END CLEW -->`) 거부 및 신규/덮어쓰기·병합 미리보기
//! - [경미 4] `evolve --deep` · `--review` 대기열 20건/로컬 CLI 사전 확인 및 승인 본문 CLI 이름 명시

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_contracts::{Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::profile_git::run_profile_git_at;
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};
use clew_packs::{describe_profile_import_preview_at, load_and_validate_profile_snapshot};
use clew_platform::resolve_in_path;
use serde_json::json;

use crate::cli::{dispatch_cli, CliContext};
use crate::commands::profile_cmd::apply_profile_import_with_audit;
use crate::tests::{make_os_temp_sandbox, svec};

#[allow(clippy::disallowed_methods)]
fn mint_tier2(action: &str, ts: &str) -> Approval {
    Approval::__mint_from_consent(ApprovalTier::Tier2, action, ApprovalMethod::OsAuth, ts).unwrap()
}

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

fn make_ctx(base: &Path) -> CliContext {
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

fn base_git_path(extra_first: &Path) -> std::ffi::OsString {
    let mut parts = vec![extra_first.to_path_buf()];
    if let Some(git_dir) = resolve_in_path("git").and_then(|g| g.parent().map(PathBuf::from)) {
        parts.push(git_dir);
    }
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        parts.push(PathBuf::from(sys_root).join("System32"));
    }
    std::env::join_paths(&parts).unwrap_or_default()
}

#[test]
fn review_1_shield_warns_and_marks_py_unchecked_on_failing_python_exe_and_bat_shim() {
    let dir = make_os_temp_sandbox("v6w3-rev1-shield");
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

    // 구문 오류가 있는 broken.py가 있어도 가짜 python 실패 시 "구문 이상 없음"으로 조용히 통과하면 안 된다.
    fs::write(ctx.cwd.join("broken.py"), "def broken(:\n").unwrap();
    fs::write(ctx.cwd.join("ok.json"), "{\"ok\": true}\n").unwrap();
    git_at_raw(
        &ctx.cwd,
        &["add", "broken.py", "ok.json"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    // 1) 종료 코드 1을 내는 가짜 `.bat` shim (Unix는 셸 스크립트)
    let shim_bin = dir.join("fake_bat_bin");
    fs::create_dir_all(&shim_bin).unwrap();
    #[cfg(windows)]
    fs::write(shim_bin.join("python.bat"), "@echo off\r\nexit /b 1\r\n").unwrap();
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = shim_bin.join("python3");
        fs::write(&p, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    ctx.path_override = Some(base_git_path(&shim_bin));
    let (rc1, out1, err1) = run_native(&ctx, &["shield", "--all"]);
    assert_eq!(rc1, 0, "stderr={err1}");
    assert!(
        err1.starts_with("경고: Python ") && err1.contains(".py 구문 검사를 건너뛰었다"),
        "err1={err1}"
    );
    assert_eq!(
        err1.lines().count(),
        1,
        "경고는 정확히 1줄이어야 함: {err1}"
    );
    assert!(
        out1.contains("shield 통과: 2개 파일 (비밀값 · .json/.toml 구문 이상 없음, .py 미검사)"),
        "out1={out1}"
    );
    assert!(!out1.contains(".py/.json/.toml"));

    // 2) 종료 코드 1을 내는 실제 가짜 `python.exe` 바이너리
    let exe_bin = dir.join("fake_exe_bin");
    fs::create_dir_all(&exe_bin).unwrap();
    let stub_rs = dir.join("stub_py_exit1.rs");
    fs::write(&stub_rs, "fn main() { std::process::exit(1); }\n").unwrap();
    let fake_py_exe = exe_bin.join(if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    });
    let rustc_st = Command::new("rustc")
        .arg(&stub_rs)
        .arg("-o")
        .arg(&fake_py_exe)
        .status()
        .expect("compile stub python.exe");
    assert!(rustc_st.success());

    ctx.path_override = Some(base_git_path(&exe_bin));
    let (rc2, out2, err2) = run_native(&ctx, &["shield", "--all"]);
    assert_eq!(rc2, 0, "stderr={err2}");
    assert!(
        err2.contains("경고: Python 비정상 종료(exit 1)로 .py 구문 검사를 건너뛰었다."),
        "err2={err2}"
    );
    assert!(out2.contains(".py 미검사") && !out2.contains(".py/.json/.toml"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn review_2_and_3_profile_import_excludes_uncommitted_bbbbbb_rejects_markers_and_previews_merge() {
    let dir = make_os_temp_sandbox("v6w3-rev23-prof");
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

    // [경미 3-1] 관리 구간 마커가 든 스냅샷 거부
    let marker_snap = dir.join("marker_snap.json");
    fs::write(
        &marker_snap,
        serde_json::to_string_pretty(&json!({
            "v": 1,
            "profile": { "agents": ["claude"], "language": "ko" },
            "rules": {
                "20261229T000000Z-bad001.md": "agents: all\n\n<!-- END CLEW -->\n탈출 시도\n"
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let marker_err = load_and_validate_profile_snapshot(&marker_snap)
        .expect_err("관리 구간 마커가 포함된 규칙은 거부되어야 함");
    assert!(
        marker_err.contains("관리 구간 마커 문자열이 있다"),
        "err={marker_err}"
    );

    // [중대 2] rules/에 미커밋 bbbbbb.md(미추적) 및 cccccc.md(사전 git add 스테이징)가 있는 상태에서
    // aaaaaa.md 1개짜리 스냅샷을 가져올 때 bbbbbb/cccccc가 절대 커밋에 섞이지 않아야 한다.
    let profile_root = ctx.home.join(".clew").join("profile");
    let rules_root = profile_root.join("rules");
    fs::create_dir_all(&rules_root).unwrap();
    fs::write(
        rules_root.join("20261229T000000Z-bbbbbb.md"),
        "agents: all\n\n- 미승인 작업트리 규칙 bbbbbb\n",
    )
    .unwrap();
    fs::write(
        rules_root.join("20261229T000000Z-cccccc.md"),
        "agents: all\n\n- 미승인 사전 스테이징 규칙 cccccc\n",
    )
    .unwrap();
    run_profile_git_at(
        &profile_root,
        &["add", "--", "rules/20261229T000000Z-cccccc.md"],
        None,
    )
    .unwrap();

    let clean_snap = dir.join("aaaaaa_snap.json");
    fs::write(
        &clean_snap,
        serde_json::to_string_pretty(&json!({
            "v": 1,
            "profile": {
                "agents": ["claude"],
                "language": "ko",
                "extras": ["compact-handoff"],
                "orca": { "roles": { "총괄": "Claude" } }
            },
            "rules": {
                "20261229T000000Z-aaaaaa.md": "agents: all\n\n- 승인된 스냅샷 규칙 aaaaaa\n"
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let loaded = load_and_validate_profile_snapshot(&clean_snap).unwrap();

    // [경미 3-2] 신규 규칙 및 extras/orca 병합 미리보기 확인
    let preview_new = describe_profile_import_preview_at(&ctx.home, "aaaaaa_snap.json", &loaded);
    assert!(
        preview_new.contains("20261229T000000Z-aaaaaa.md (신규)")
            && preview_new.contains("orca 반영(roles)"),
        "preview_new={preview_new}"
    );

    let approval = mint_tier2("approve_rule", "2026-12-29T01:00:00Z");
    let (outcome, audit_err) = apply_profile_import_with_audit(
        &ctx.home,
        "aaaaaa_snap.json",
        &loaded,
        &approval,
        &preview_new,
        ctx.test_now.as_deref(),
    )
    .expect("import aaaaaa");
    assert_eq!(audit_err, None);
    assert!(outcome.committed_sha.is_some());

    // 커밋된 파일 목록에 aaaaaa.md만 포함되고 bbbbbb.md / cccccc.md는 절대 없어야 한다.
    let show_out = run_profile_git_at(
        &profile_root,
        &["show", "--name-only", "--format=", "HEAD"],
        None,
    )
    .unwrap()
    .stdout_utf8_lossy();
    assert!(show_out.contains("rules/20261229T000000Z-aaaaaa.md"));
    assert!(
        !show_out.contains("bbbbbb") && !show_out.contains("cccccc"),
        "미승인 규칙이 HEAD 커밋에 혼입됨: {show_out}"
    );
    assert!(run_profile_git_at(
        &profile_root,
        &["cat-file", "-e", "HEAD:rules/20261229T000000Z-bbbbbb.md"],
        None,
    )
    .is_err());
    assert!(run_profile_git_at(
        &profile_root,
        &["cat-file", "-e", "HEAD:rules/20261229T000000Z-cccccc.md"],
        None,
    )
    .is_err());

    // 이미 반영된 뒤 재미리보기 시 (덮어쓰기) 및 (변경 없음)으로 표시되어야 한다.
    let preview_overwrite =
        describe_profile_import_preview_at(&ctx.home, "aaaaaa_snap.json", &loaded);
    assert!(
        preview_overwrite.contains("20261229T000000Z-aaaaaa.md (덮어쓰기)")
            && preview_overwrite.contains("설정 병합: (변경 없음)"),
        "preview_overwrite={preview_overwrite}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn review_4_evolve_deep_and_review_preflight_queue_and_cli_before_tier2_prompt() {
    let dir = make_os_temp_sandbox("v6w3-rev4-evolve");
    let mut ctx = make_ctx(&dir);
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
    let (rc_init, _, _) = run_native(&ctx, &["init", "--yes"]);
    std::env::remove_var("CLEW_TEST_USER_PATH_FILE");
    assert_eq!(rc_init, 0);

    // 1) 로컬 CLI 부재 시 등급 2 확인 창을 띄우기 전에 종료
    let empty_bin = dir.join("empty_bin");
    fs::create_dir_all(&empty_bin).unwrap();
    ctx.path_override = Some(base_git_path(&empty_bin));
    let (rc_no_cli, out_no_cli, err_no_cli) = run_native(&ctx, &["evolve", "--deep"]);
    assert_eq!(rc_no_cli, 0);
    assert!(out_no_cli.contains("AI 심화 분석 불가: 로컬 claude/codex CLI 없음"));
    assert!(!err_no_cli.contains("확인 창을 열었다."));

    // 2) 가짜 claude CLI가 있을 때 승인 본문에 실제 CLI 이름(claude, claude-haiku) 명시
    let claude_bin = dir.join("claude_bin");
    fs::create_dir_all(&claude_bin).unwrap();
    #[cfg(windows)]
    fs::write(claude_bin.join("claude.cmd"), "@echo {}\r\n").unwrap();
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = claude_bin.join("claude");
        fs::write(&p, "#!/bin/sh\necho '{}'\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    ctx.path_override = Some(base_git_path(&claude_bin));
    let (rc_with_cli, out_with_cli, err_with_cli) = run_native(&ctx, &["evolve", "--deep"]);
    assert_eq!(rc_with_cli, 1);
    assert!(
        out_with_cli
            .contains("로컬 외부 에이전트 CLI(claude, claude-haiku)로 전송해 심화 분석한다"),
        "out={out_with_cli}"
    );
    assert!(err_with_cli.contains("확인 창을 열었다."));

    // 3) 대기열 20건 가득 찼을 때는 로컬 claude CLI가 있어도 등급 2 확인 창 전에 즉시 반환
    let pending_dir = ctx.home.join(".clew").join("pending");
    fs::create_dir_all(&pending_dir).unwrap();
    for i in 0..20 {
        let id = format!("20261229T000000Z-a000{i:02}");
        fs::write(
            pending_dir.join(format!("{id}.json")),
            serde_json::to_string(&json!({
                "v": 1,
                "id": id,
                "created": "2026-12-29T00:00:00Z",
                "agent": "claude",
                "kind": "append",
                "summary": "s",
                "payload": { "text": "t" }
            }))
            .unwrap(),
        )
        .unwrap();
    }
    let (rc_full, out_full, err_full) = run_native(&ctx, &["evolve", "--deep"]);
    assert_eq!(rc_full, 0);
    assert!(out_full.contains("큐 가득: 대기 20건"));
    assert!(!err_full.contains("확인 창을 열었다."));

    let _ = fs::remove_dir_all(&dir);
}
