//! V5-14 통합 시험: 숨김 내부 하위 명령 `clew _consent` 프로토콜 검증
//! - 공개 31개 명령 수 불변 및 최상위 `-h` / `--help` 비노출
//! - 등급 0 / 1 / 2 판정 및 JSON `{"approved":true,"tier":N,"method":"..."}`
//! - 등급 2 `--yes` 즉시 거부(`exit 2`) 및 최소 요구 등급 위반(`exit 2`)
//! - 임시 HOME `CLEW_TEST_AUTO_APPROVE=1` 격리(실제 계정 HOME에서는 절대 무시, 등급 2에서도 무시)
//! - 파이프 `stdin`(`y\n`) 및 Windows `NUL` `stdin` 거부(`exit 3`)

use std::fs;
#[cfg(windows)]
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::Value;

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-consent-cli-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_clew_consent(
    home: &Path,
    local_base: &Path,
    args: &[&str],
    extra_envs: &[(&str, &str)],
    stdin_text: Option<&[u8]>,
) -> Output {
    let exe = env!("CARGO_BIN_EXE_clew");
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", local_base)
        .env("XDG_DATA_HOME", local_base)
        .env("APPDATA", home.join("AppData").join("Roaming"))
        .env("CLEW_NO_WINDOW", "1")
        .env_remove("CLEW_TEST_AUTO_APPROVE")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for &(k, v) in extra_envs {
        cmd.env(k, v);
    }
    if stdin_text.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn clew _consent");
    if let Some(bytes) = stdin_text {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(bytes);
        }
    }
    child.wait_with_output().expect("wait clew _consent")
}

#[test]
fn hidden_from_top_level_help_and_validates_arguments() {
    let sb = make_temp_sandbox("help");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();

    for flag in ["-h", "--help"] {
        let out = run_clew_consent(&home, &local, &[flag], &[], None);
        assert_eq!(out.status.code(), Some(2));
        let err_s = String::from_utf8_lossy(&out.stderr);
        assert!(err_s.contains("사용법: clew <init | doctor |"));
        assert!(
            !err_s.contains("_consent"),
            "최상위 도움말에 _consent가 노출됨"
        );
    }

    // 필수 인자 누락 · 범위 밖 등급 · 알 수 없는 플래그 -> exit 2
    for bad_args in [
        &["_consent"][..],
        &["_consent", "--tier", "1"][..],
        &["_consent", "--action", "sync"][..],
        &["_consent", "--tier", "9", "--action", "sync"][..],
        &["_consent", "--tier", "1", "--action", "sync", "--bogus"][..],
        &["_consent", "-h"][..],
    ] {
        let out = run_clew_consent(&home, &local, bad_args, &[], None);
        assert_eq!(
            out.status.code(),
            Some(2),
            "인자 오류는 exit 2여야 함 ({bad_args:?})"
        );
        assert!(out.stdout.is_empty());
    }

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn tier0_tier1_tier2_protocol_and_tier2_yes_rejection() {
    let sb = make_temp_sandbox("protocol");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();

    // 1) 등급 0: 즉시 승인 -> exit 0 + JSON
    let t0 = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "0", "--action", "read_only"],
        &[],
        None,
    );
    assert_eq!(t0.status.code(), Some(0));
    let v0: Value = serde_json::from_slice(&t0.stdout).expect("tier 0 JSON");
    assert_eq!(v0["approved"], true);
    assert_eq!(v0["tier"], 0);
    assert_eq!(v0["action"], "read_only");
    assert_eq!(v0["method"], "immediate");

    // 2) 등급 1 + 임시 HOME `--yes`: 승인 -> exit 0 + method="assume_yes"
    let t1_yes = run_clew_consent(
        &home,
        &local,
        &[
            "_consent",
            "--tier",
            "1",
            "--action",
            "sync",
            "--yes",
            "--summary",
            "CLAUDE.md 반영",
        ],
        &[],
        None,
    );
    assert_eq!(t1_yes.status.code(), Some(0));
    let v1: Value = serde_json::from_slice(&t1_yes.stdout).expect("tier 1 --yes JSON");
    assert_eq!(v1["approved"], true);
    assert_eq!(v1["tier"], 1);
    assert_eq!(v1["action"], "sync");
    assert_eq!(v1["method"], "assume_yes");

    // 3) 등급 1 + 임시 HOME `CLEW_TEST_AUTO_APPROVE=1`: 승인 -> exit 0 + method="test_auto"
    let t1_auto = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "1", "--action", "privacy_wipe"],
        &[("CLEW_TEST_AUTO_APPROVE", "1")],
        None,
    );
    assert_eq!(t1_auto.status.code(), Some(0));
    let v1_auto: Value = serde_json::from_slice(&t1_auto.stdout).expect("tier 1 auto JSON");
    assert_eq!(v1_auto["approved"], true);
    assert_eq!(v1_auto["tier"], 1);
    assert_eq!(v1_auto["action"], "privacy_wipe");
    assert_eq!(v1_auto["method"], "test_auto");

    // 4) 등급 2 + `--yes` (무인 경로 ⑧ `uninstall --yes` 포함): 항상 즉시 거부 -> exit 2
    let t2_yes = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "2", "--action", "uninstall", "--yes"],
        &[("CLEW_TEST_AUTO_APPROVE", "1")],
        None,
    );
    assert_eq!(t2_yes.status.code(), Some(2));
    assert!(t2_yes.stdout.is_empty());

    // 5) 등급 강등 우회 시도 (`uninstall`에 `--tier 1` 요청): 등급 위반 -> exit 2
    let downgrade_attempt = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "1", "--action", "uninstall", "--yes"],
        &[],
        None,
    );
    assert_eq!(downgrade_attempt.status.code(), Some(2));
    assert!(downgrade_attempt.stdout.is_empty());

    // 6) 등급 2 (`--yes` 없음) + 임시 HOME `CLEW_TEST_AUTO_APPROVE=1`: 등급 2는 무인 자동 승인을 절대 허용하지 않음 -> exit 3
    let t2_auto = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "2", "--action", "uninstall"],
        &[("CLEW_TEST_AUTO_APPROVE", "1")],
        None,
    );
    assert_eq!(t2_auto.status.code(), Some(3));
    assert!(t2_auto.stdout.is_empty());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn rejects_pipe_y_nul_stdin_and_auto_approve_outside_temp_home() {
    let sb = make_temp_sandbox("isolation");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();

    // 1) 파이프 stdin으로 `y\n` 전달 -> exit 3 거부
    let piped = run_clew_consent(
        &home,
        &local,
        &["_consent", "--tier", "1", "--action", "sync"],
        &[],
        Some(b"y\n"),
    );
    assert_eq!(piped.status.code(), Some(3));
    assert!(piped.stdout.is_empty());

    // 2) Windows `NUL` 문자 장치 stdin -> exit 3 거부 (실제 파일을 쓰거나 열지 않음)
    #[cfg(windows)]
    {
        let nul_in = File::open("NUL").expect("open NUL");
        let exe = env!("CARGO_BIN_EXE_clew");
        let nul_out = Command::new(exe)
            .args(["_consent", "--tier", "1", "--action", "sync"])
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("LOCALAPPDATA", &local)
            .env("CLEW_NO_WINDOW", "1")
            .stdin(Stdio::from(nul_in))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run with NUL stdin");
        assert_eq!(nul_out.status.code(), Some(3));
        assert!(nul_out.stdout.is_empty());
    }

    // 3) `--target`에 임시 루트 밖 경로(실제 계정 홈 하위 가상 경로, 읽기/쓰기 없음)가 섞이면
    //    `is_temp_home` 판정이 거짓이 되어 `CLEW_TEST_AUTO_APPROVE=1` 및 `TempHomeOnly --yes` 모두 거부(exit 3)된다!
    //    주의: `CLEW_NO_WINDOW=1`은 비임시 대상에서 실제 창을 열려 하므로, `--yes`(`TempHomeOnly`) 경로로 창 없이 즉시 거부를 검증한다.
    if let Some(real_home) = real_account_home() {
        let outside_target = real_home.join("_nonexistent_clew_probe_target");
        let outside_str = outside_target.to_string_lossy().into_owned();
        let out_yes = run_clew_consent(
            &home,
            &local,
            &[
                "_consent",
                "--tier",
                "1",
                "--action",
                "sync",
                "--yes",
                "--target",
                &outside_str,
            ],
            &[("CLEW_TEST_AUTO_APPROVE", "1")],
            None,
        );
        assert_eq!(
            out_yes.status.code(),
            Some(3),
            "임시 HOME 밖 대상이 섞이면 TempHomeOnly --yes가 거부(exit 3)되어야 함"
        );
        assert!(out_yes.stdout.is_empty());
        assert!(!outside_target.exists());
    }

    let _ = fs::remove_dir_all(&sb);
}
