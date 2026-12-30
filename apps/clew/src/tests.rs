//! `apps/clew` 단위 시험 1: 순수 Rust `COMMANDS_ORDER` 31개 명령 분기, 사용법 오류(종료 코드 2),
//! 내부 보조 명령(`_consent`, `_audit-commit`, `_allow-once`) 라우팅 검증 (V7-02).

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use clew_platform::{os_temp_candidates, real_account_home};

use crate::cli::{dispatch_cli, usage_line, CliContext, COMMANDS_ORDER};

pub(super) fn make_os_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-app-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn commands_order_lists_all_31_unique_native_commands_and_rejects_unknown_flags() {
    let order_set: BTreeSet<&str> = COMMANDS_ORDER.iter().copied().collect();
    assert_eq!(COMMANDS_ORDER.len(), 31);
    assert_eq!(
        order_set.len(),
        31,
        "COMMANDS_ORDER에 중복 항목이 없어야 함"
    );

    let dir = make_os_temp_sandbox("dispatch");
    let ctx = CliContext {
        home: dir.join("home"),
        local_root: dir.join("local"),
        cwd: dir.clone(),
        env_lang: Some("ko".into()),
        test_now: Some("2026-12-04T00:00:00Z".into()),
        self_exe: None,
        path_override: None,
        no_window: true,
        stdin_is_tty: Some(false),
    };
    fs::create_dir_all(&ctx.home).unwrap();
    fs::create_dir_all(&ctx.local_root).unwrap();

    // 1) 빈 인자 -> usage + 종료 코드 2
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(dispatch_cli(&[], &ctx, &mut out, &mut err), 2);
    assert_eq!(
        String::from_utf8_lossy(&err).trim(),
        usage_line(),
        "빈 인자는 표준 사용법 1줄을 출력해야 함"
    );

    // 2) 미지원 상위 플래그(`--force-rust`) 및 알 수 없는 명령 -> 종료 코드 2
    for bad in [&["--force-rust", "status"][..], &["no-such-cmd"][..]] {
        out.clear();
        err.clear();
        assert_eq!(dispatch_cli(&svec(bad), &ctx, &mut out, &mut err), 2);
        assert!(String::from_utf8_lossy(&err).starts_with("사용법: clew <init | doctor |"));
    }

    // 3) 31개 전 명령이 Python 없이 네이티브 핸들러로 직접 라우팅되어 `--help`가 종료 코드 0을 돌려준다.
    for &cmd in COMMANDS_ORDER {
        out.clear();
        err.clear();
        let rc = dispatch_cli(&svec(&[cmd, "--help"]), &ctx, &mut out, &mut err);
        assert_eq!(
            rc,
            0,
            "`clew {cmd} --help`는 종료 코드 0이어야 함 (stderr={})",
            String::from_utf8_lossy(&err)
        );
        assert!(
            !out.is_empty(),
            "`clew {cmd} --help`는 도움말 본문을 stdout에 출력해야 함"
        );
    }

    // 4) 순수 조회 명령(`status`) 즉시 실행 확인
    out.clear();
    err.clear();
    assert_eq!(
        dispatch_cli(&svec(&["status"]), &ctx, &mut out, &mut err),
        0
    );
    assert!(String::from_utf8_lossy(&out).starts_with("clew: 제안 0건"));

    let _ = fs::remove_dir_all(&dir);
}
