//! V5-12 숨김 내부 하위 명령 `clew _allow-once` CLI 통합 시험
//! (공개 31개 명령 수 불변 · 인자 검증 `exit 2` · `CLEW_TEST_AUTO_APPROVE=1` 무인 환경에서도 등급 2 거부 `exit 3`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use clew_consent::allow_once_file_at;
use clew_platform::{os_temp_candidates, real_account_home};

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v512-allow-cli-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_clew_bin(home: &Path, local: &Path, auto_approve: bool, args: &[&str]) -> Output {
    let exe = env!("CARGO_BIN_EXE_clew");
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", local)
        .env("XDG_DATA_HOME", local)
        .env("APPDATA", home.join("AppData").join("Roaming"))
        .env("CLEW_NO_WINDOW", "1")
        .env("CLEW_TEST_NOW", "2026-12-28T00:00:00Z")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if auto_approve {
        cmd.env("CLEW_TEST_AUTO_APPROVE", "1");
    } else {
        cmd.env_remove("CLEW_TEST_AUTO_APPROVE");
    }
    cmd.output().expect("spawn clew binary")
}

#[test]
fn allow_once_cli_stays_hidden_validates_flags_and_blocks_unattended_tier2_without_window() {
    let sb = make_temp_sandbox("cli");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();

    // 1) 최상위 사용법 31개 공개 명령 수 불변 및 `_allow-once` 비노출 검증
    let usage_out = run_clew_bin(&home, &local, false, &[]);
    assert_eq!(usage_out.status.code(), Some(2));
    let usage = String::from_utf8_lossy(&usage_out.stderr);
    assert!(!usage.contains("_allow-once"), "usage={usage}");
    assert_eq!(usage.matches(" | ").count() + 1, 31, "usage={usage}");

    // 2) 잘못된 인자 · `--help` · `--yes` · 미지원 `--agent` · 범위 밖 `--ttl`은 모두 exit 2로 거부
    for bad_args in [
        &["_allow-once", "--help"][..],
        &["_allow-once", "--rule", "git-reset-hard"][..],
        &["_allow-once", "--command", "git reset --hard"][..],
        &[
            "_allow-once",
            "--yes",
            "--rule",
            "git-reset-hard",
            "--command",
            "git reset --hard",
        ][..],
        &[
            "_allow-once",
            "--rule",
            "git-reset-hard",
            "--command",
            "git reset --hard",
            "--agent",
            "unknown-agent",
        ][..],
        &[
            "_allow-once",
            "--rule",
            "git-reset-hard",
            "--command",
            "git reset --hard",
            "--ttl",
            "901",
        ][..],
    ] {
        let out = run_clew_bin(&home, &local, false, bad_args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "args={bad_args:?}, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!allow_once_file_at(&home).exists());
    }

    // 3) `clew-hook`의 Ask 차단 안내(`clew _allow-once --rule <id> --command <cmd>`)와 동일한 호출 형식에서,
    //    무인 환경(`CLEW_NO_WINDOW=1`)은 `CLEW_TEST_AUTO_APPROVE=1`이 켜져 있어도 등급 2이므로 절대 자동 승인되지 않고
    //    창 없이 즉시 `exit 3`으로 거부하며 `allow_once.json`을 생성하지 않아야 한다.
    let unatt = run_clew_bin(
        &home,
        &local,
        true,
        &[
            "_allow-once",
            "--rule",
            "git-reset-hard",
            "--command",
            "git reset --hard",
            "--agent",
            "claude",
        ],
    );
    assert_eq!(
        unatt.status.code(),
        Some(3),
        "stderr={}",
        String::from_utf8_lossy(&unatt.stderr)
    );
    assert!(!allow_once_file_at(&home).exists());

    let _ = fs::remove_dir_all(&sb);
}
