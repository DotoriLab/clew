#![forbid(unsafe_code)]
//! 호스트 경화 · 컨테이너 특권 · 브라우저 쿠키 · 신규 토큰 패턴 정책 검증.

use clew_security::{
    check_command, is_forbidden_repo_path, scan_secrets, Context, Shell, ValueKind, Verdict,
};

fn posix_ctx() -> Context<'static> {
    Context {
        shell: Shell::Posix,
        cwd: Some("/work/proj"),
        workspace: Some("/work/proj"),
        home: Some("/h"),
        temp: Some("/tmp"),
    }
}

#[test]
fn asks_on_ufw_disable_reset_and_allows_safe_ufw_commands() {
    let ctx = posix_ctx();
    for (cmd, expected_rule) in [
        ("ufw disable", "ufw-disable"),
        ("sudo ufw disable", "ufw-disable"),
        ("ufw reset", "ufw-reset"),
        ("sudo ufw --force reset", "ufw-reset"),
    ] {
        let rep = check_command(cmd, &ctx);
        assert_eq!(rep.verdict, Verdict::Ask, "cmd={cmd} rep={rep:?}");
        assert!(
            rep.findings.iter().any(|f| f.rule == expected_rule),
            "cmd={cmd} findings={:?}",
            rep.findings
        );
    }

    for safe in [
        "ufw status verbose",
        "sudo ufw enable",
        "ufw default deny incoming",
    ] {
        let rep = check_command(safe, &ctx);
        assert_eq!(rep.verdict, Verdict::Allow, "safe={safe} rep={rep:?}");
    }
}

#[test]
fn asks_on_privileged_container_run_and_allows_normal_container_run() {
    let ctx = posix_ctx();
    for cmd in [
        "docker run --privileged alpine sh",
        "sudo docker run -it --rm --privileged -v /tmp:/tmp ubuntu bash",
        "podman run --privileged alpine id",
    ] {
        let rep = check_command(cmd, &ctx);
        assert_eq!(rep.verdict, Verdict::Ask, "cmd={cmd} rep={rep:?}");
        assert!(
            rep.findings
                .iter()
                .any(|f| f.rule == "docker-run-privileged"),
            "cmd={cmd} findings={:?}",
            rep.findings
        );
    }

    for safe in [
        "docker run --rm alpine echo ok",
        "docker ps -a",
        "podman run -it --rm ubuntu ls",
    ] {
        let rep = check_command(safe, &ctx);
        assert_eq!(rep.verdict, Verdict::Allow, "safe={safe} rep={rep:?}");
    }
}

#[test]
fn blocks_browser_cookie_db_and_notion_token_reads_and_repo_commits() {
    let ctx = posix_ctx();
    for cmd in [
        "cat ~/.config/browser/Network/Cookies",
        "cat /work/proj/.notion-token",
    ] {
        let rep = check_command(cmd, &ctx);
        assert_eq!(rep.verdict, Verdict::Block, "cmd={cmd} rep={rep:?}");
    }

    for safe in ["cat cookies.txt", "cat README.md"] {
        let rep = check_command(safe, &ctx);
        assert_eq!(rep.verdict, Verdict::Allow, "safe={safe} rep={rep:?}");
    }

    for forbidden in [
        "Network/Cookies",
        "Partitions/browser/Network/Cookies",
        ".notion-token",
        "sub/.notion-token",
        "keys/id_ed25519",
        "id_rsa",
    ] {
        assert!(
            is_forbidden_repo_path(forbidden),
            "should forbid: {forbidden}"
        );
    }
    for allowed in ["src/cookies.rs", "keys/id_ed25519.pub", "docs/notion.md"] {
        assert!(!is_forbidden_repo_path(allowed), "should allow: {allowed}");
    }
}

#[test]
fn scans_figma_notion_and_telegram_bot_tokens_without_false_positives() {
    let body32 = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6";
    let body33 = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q";
    let figma = format!("figd_{body32}");
    let notion_ntn = format!("ntn_{body32}");
    let notion_sec = format!("secret_{body32}");
    let telegram = format!("123456789:AA{body33}");

    for sample in [&figma, &notion_ntn, &notion_sec, &telegram] {
        let hits = scan_secrets(sample, &[]);
        assert!(
            hits.iter().any(|h| h.kind == ValueKind::Token),
            "token not detected: {hits:?}"
        );
    }

    for benign in [
        "figd_short",
        "ntn_short",
        "secret_short",
        "123456:not_a_telegram_bot_token",
    ] {
        let hits = scan_secrets(benign, &[]);
        assert!(hits.is_empty(), "false positive on {benign}: {hits:?}");
    }
}
