//! V5-09 숨김 내부 감사 하위 명령 `clew _audit-commit` 통합 시험
//! (실제 `clew` 실행 파일 기동 · 커밋 기록 · 부모 프로세스 `clew.lock` 점유 재진입 · 초기 기준선 1회 기록 · 공개 31개 명령 불변).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use clew_consent::{
    ensure_initial_baseline_once_at, inspect_unapproved_commits_at, read_audit_records_at,
};
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier, AuditRecordKind};
use clew_kernel::acquire_lock;
use clew_kernel::profile_git::run_profile_git_at;
use clew_kernel::profile_repo::{init_profile_at, set_orca_at};
use clew_platform::{os_temp_candidates, real_account_home};

#[allow(clippy::disallowed_methods)]
fn test_mint_baseline() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier2,
        "baseline",
        ApprovalMethod::OsAuth,
        "2026-12-28T00:00:00Z",
    )
    .unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v509-audit-cli-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_clew_bin(home: &Path, local: &Path, args: &[&str]) -> Output {
    let exe = env!("CARGO_BIN_EXE_clew");
    Command::new(exe)
        .args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", local)
        .env("XDG_DATA_HOME", local)
        .env("APPDATA", home.join("AppData").join("Roaming"))
        .env("CLEW_NO_WINDOW", "1")
        .env("CLEW_TEST_NOW", "2026-12-28T00:00:00Z")
        .env_remove("CLEW_TEST_AUTO_APPROVE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn clew binary")
}

#[test]
fn audit_commit_cli_records_commits_supports_parent_lock_and_keeps_31_public_commands() {
    let sb = make_temp_sandbox("cli");
    let home = sb.join("home");
    let local = sb.join("local");
    let vault = sb.join("vault");
    for d in [&home, &local, &vault] {
        fs::create_dir_all(d).unwrap();
    }

    // 0) 인자 없이 실행한 최상위 사용법에는 31개 공개 명령만 노출되고 `_audit-commit` · `_consent`는 숨겨져야 한다.
    let help_out = run_clew_bin(&home, &local, &[]);
    assert_eq!(help_out.status.code(), Some(2));
    let usage = String::from_utf8_lossy(&help_out.stderr);
    assert!(!usage.contains("_audit-commit"), "usage={usage}");
    assert!(!usage.contains("_consent"), "usage={usage}");
    assert_eq!(usage.matches(" | ").count() + 1, 31, "usage={usage}");

    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    // 1) HEAD 자동 해석으로 첫 커밋 기록 -> 미승인 커밋 0건
    let out1 = run_clew_bin(
        &home,
        &local,
        &[
            "_audit-commit",
            "--tier",
            "1",
            "--action",
            "init_first_install",
            "--summary",
            "clew init",
        ],
    );
    assert_eq!(
        out1.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(String::from_utf8_lossy(&out1.stdout).contains("\"recorded\":true"));
    assert!(!inspect_unapproved_commits_at(&home)
        .unwrap()
        .has_unapproved());

    // 2) 부모 프로세스가 실제 OS 파일 잠금(`clew.lock`)을 점유 중일 때:
    //    `--parent-locked` 없이는 Busy 실패(1), `--parent-locked`가 있으면 실제 커밋 검증 후 성공(0)
    set_orca_at(&home, Some(&vault.to_string_lossy())).unwrap();
    let head_out = run_profile_git_at(
        &home.join(".clew").join("profile"),
        &["rev-parse", "HEAD"],
        None,
    )
    .unwrap();
    let second_sha = String::from_utf8_lossy(&head_out.stdout).trim().to_string();

    let held = acquire_lock(Some(&home.join(".clew").join("clew.lock"))).unwrap();
    let out_busy = run_clew_bin(
        &home,
        &local,
        &[
            "_audit-commit",
            "--tier",
            "1",
            "--action",
            "init",
            "--commit",
            &second_sha,
        ],
    );
    assert_eq!(out_busy.status.code(), Some(1));

    // 존재하지 않는 위조 40자 해시는 `--parent-locked`라도 거부되어야 한다.
    let fake_sha = "0".repeat(40);
    let out_fake = run_clew_bin(
        &home,
        &local,
        &[
            "_audit-commit",
            "--parent-locked",
            "--tier",
            "1",
            "--action",
            "init",
            "--commit",
            &fake_sha,
        ],
    );
    assert_eq!(out_fake.status.code(), Some(1));

    let out_ok = run_clew_bin(
        &home,
        &local,
        &[
            "_audit-commit",
            "--parent-locked",
            "--tier",
            "1",
            "--action",
            "init",
            "--commit",
            &second_sha,
            "--summary",
            "orca vault",
        ],
    );
    assert_eq!(
        out_ok.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&out_ok.stdout).contains(&second_sha));
    drop(held);

    assert!(!inspect_unapproved_commits_at(&home)
        .unwrap()
        .has_unapproved());

    // 3) 초기 기준선 1회 기록: 자식 프로세스에 CLEW_NO_WINDOW=1이 설정되어 창 없이 무인 거부(exit 3),
    //    등급 2 승인으로 1회 기록된 후에는 `--baseline` 재호출이 창 요청 없이 `already_exists: true`(exit 0)로 멱등 통과!
    let unatt_out = run_clew_bin(&home, &local, &["_audit-commit", "--baseline"]);
    assert_eq!(unatt_out.status.code(), Some(3));

    let baseline_app = test_mint_baseline();
    let (base_rec, created) =
        ensure_initial_baseline_once_at(&home, &baseline_app, Some("초기 기준선")).unwrap();
    assert!(created);
    assert_eq!(base_rec.kind, AuditRecordKind::Baseline);

    let (_, created_again) =
        ensure_initial_baseline_once_at(&home, &baseline_app, Some("중복 호출")).unwrap();
    assert!(!created_again);

    let idem_out = run_clew_bin(&home, &local, &["_audit-commit", "--baseline"]);
    assert_eq!(
        idem_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&idem_out.stderr)
    );
    assert!(String::from_utf8_lossy(&idem_out.stdout).contains("\"already_exists\":true"));
    assert_eq!(
        read_audit_records_at(&home)
            .unwrap()
            .iter()
            .filter(|r| r.kind == AuditRecordKind::Baseline)
            .count(),
        1
    );

    let _ = fs::remove_dir_all(&sb);
}
