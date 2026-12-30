use std::fs;
use std::path::PathBuf;

use clew_agents::clew_bin_file_at;
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

use super::*;

fn default_inputs() -> AuditInputs {
    AuditInputs {
        py_check_disabled: false,
        shadowed_clew: None,
        repair_cmd: "clew init".to_string(),
    }
}

#[test]
fn healthy_home_has_zero_findings_and_drifted_items_each_emit_warning() {
    let base = std::env::temp_dir().join(format!("clew-obs-audit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let local = base.join("local");
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
    fs::create_dir_all(&local).unwrap();

    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"agents":["claude","codex","antigravity"]}"#,
    )
    .unwrap();
    // 안전한 환경 변수 참조 MCP 헤더와 clew 관리 `.clew-bak` 파일은 경고를 내지 않아야 한다 (중대 2-2).
    fs::write(
        home.join(".gemini").join("config").join("mcp_config.json"),
        r#"{"mcpServers":{"safe1":{"headers":{"Authorization":"Bearer ${SAFE_ENV_TOKEN}"}},"safe2":{"headers":{"Authorization":"$SAFE_ENV_TOKEN","X-Key":"%WIN_ENV_KEY%"}}}}"#,
    )
    .unwrap();
    fs::write(home.join(".claude").join("CLAUDE.md.clew-bak"), "managed").unwrap();
    fs::write(home.join(".claude").join("settings.json.clew-bak"), "{}").unwrap();
    fs::write(home.join(".claude.json.clew-bak"), "{}").unwrap();

    let clean = audit_at(&home, &local, &default_inputs());
    assert_eq!(clean.python_delegated_commands, 0);
    assert!(
        clean.findings.is_empty(),
        "정상 대역(.clew-bak 포함)에서는 경고가 0건이어야 함: {:?}",
        clean.findings
    );

    // 1) 평문 MCP 헤더 (비밀값 자체는 reason에 절대 노출되지 않아야 함)
    let fake_token = format!("Bearer raw_{}", "x".repeat(24));
    fs::write(
        home.join(".gemini").join("config").join("mcp_config.json"),
        serde_json::json!({
            "mcpServers": {
                "bad-srv": {
                    "url": "https://example.com",
                    "headers": { "Authorization": fake_token }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let r_mcp = audit_at(&home, &local, &default_inputs());
    assert!(r_mcp
        .findings
        .iter()
        .any(|f| f.code == "plaintext_mcp_auth" && !f.reason.contains("raw_")));
    fs::remove_file(home.join(".gemini").join("config").join("mcp_config.json")).unwrap();

    // 2) 남은 *.bak* 백업 파일 (.clew-bak은 무시하고 settings.json.bak만 1개 감지)
    let bak = home.join(".claude").join("settings.json.bak");
    fs::write(&bak, "{}").unwrap();
    let r_bak = audit_at(&home, &local, &default_inputs());
    assert!(r_bak
        .findings
        .iter()
        .any(|f| f.code == "leftover_backups" && f.reason.contains("(1개)")));
    fs::remove_file(&bak).unwrap();

    // 3) 개발 직결(install_mode=dev)
    let rt_path = home.join(".clew").join("runtime.json");
    fs::write(&rt_path, r#"{"install_mode":"dev"}"#).unwrap();
    let r_dev = audit_at(&home, &local, &default_inputs());
    assert!(r_dev.findings.iter().any(|f| f.code == "dev_install_mode"));
    fs::remove_file(&rt_path).unwrap();

    // 4) .py 검사 꺼짐 + 남은 Python 위임 명령 수
    let mut py_off = default_inputs();
    py_off.py_check_disabled = true;
    let r_py = audit_at(&home, &local, &py_off);
    assert!(r_py
        .findings
        .iter()
        .any(|f| f.code == "py_check_disabled" && f.reason.contains("0개")));

    // 5) clew 이름 충돌
    let mut shadowed = default_inputs();
    shadowed.shadowed_clew = Some(PathBuf::from("/early/clew"));
    let r_sh = audit_at(&home, &local, &shadowed);
    assert!(r_sh.findings.iter().any(|f| f.code == "shadowing_clew"));

    // 6) 미승인 profile/ 커밋 (기준선 뒤 직접 커밋)
    let prof = home.join(".clew").join("profile");
    git_at_raw(&prof, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &prof,
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &prof,
        &["config", "--local", "user.email", "clew@localhost"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(&prof, &["add", "profile.json"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &prof,
        &["commit", "-q", "-m", "baseline"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let head_out = git_at_raw(&prof, &["rev-parse", "HEAD"], None, PROFILE_GIT_TIMEOUT).unwrap();
    let base_sha = String::from_utf8_lossy(&head_out.stdout).trim().to_string();

    fs::create_dir_all(home.join(".clew").join("audit")).unwrap();
    fs::write(
        home.join(".clew").join("audit").join("approvals.jsonl"),
        format!("{{\"kind\":\"baseline\",\"commit\":\"{base_sha}\"}}\n"),
    )
    .unwrap();
    assert!(audit_at(&home, &local, &default_inputs())
        .findings
        .is_empty());

    fs::create_dir_all(prof.join("rules")).unwrap();
    fs::write(prof.join("rules").join("direct.md"), "- 직접 규칙\n").unwrap();
    git_at_raw(
        &prof,
        &["add", "rules/direct.md"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &prof,
        &["commit", "-q", "-m", "direct"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let r_unapp = audit_at(&home, &local, &default_inputs());
    assert!(r_unapp
        .findings
        .iter()
        .any(|f| f.code == "unapproved_profile_commits"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn detects_four_mcp_plaintext_regressions_and_audits_clew_bin_hash() {
    let base = std::env::temp_dir().join(format!("clew-obs-audit-21-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let local = base.join("local");
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"agents":["claude","codex","antigravity"]}"#,
    )
    .unwrap();

    // 재현 1: `.claude.json`의 `projects.<경로>.mcpServers` 내부 평문 헤더
    fs::write(
        home.join(".claude.json"),
        serde_json::json!({
            "projects": {
                "/workspace/proj-one": {
                    "mcpServers": {
                        "proj-mcp": {
                            "headers": { "Authorization": "Bearer plain-project-header" }
                        }
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let r1 = audit_at(&home, &local, &default_inputs());
    assert!(
        r1.findings
            .iter()
            .any(|f| f.code == "plaintext_mcp_auth" && f.reason.contains("proj-mcp.Authorization")),
        "재현 1 실패: {:?}",
        r1.findings
    );
    fs::remove_file(home.join(".claude.json")).unwrap();

    // 재현 2: Codex TOML 인라인 표 (`http_headers = { Authorization = "..." }`)
    fs::write(
        home.join(".codex").join("config.toml"),
        "[mcp_servers.inline-srv]\nurl = \"https://example.com\"\nhttp_headers = { Authorization = \"Bearer plain-inline-val\" }\n",
    )
    .unwrap();
    let r2 = audit_at(&home, &local, &default_inputs());
    assert!(
        r2.findings.iter().any(|f| f.code == "plaintext_mcp_auth"
            && f.reason.contains("inline-srv.Authorization")
            && !f.reason.contains("plain-inline-val")),
        "재현 2 실패: {:?}",
        r2.findings
    );

    // 재현 3: Codex TOML 섹션 헤더 줄 끝 주석 (`[mcp_servers.commented] # comment`)
    fs::write(
        home.join(".codex").join("config.toml"),
        "[mcp_servers.commented] # prod endpoint\nbearer_token = \"plain-commented-val\"\n\n[mcp_servers.commented-hdr.headers] # trailing note\nX-Api-Key = \"plain-hdr-val\"\n",
    )
    .unwrap();
    let r3 = audit_at(&home, &local, &default_inputs());
    assert!(
        r3.findings.iter().any(|f| f.code == "plaintext_mcp_auth"
            && f.reason.contains("commented.bearer_token")
            && f.reason.contains("commented-hdr.X-Api-Key")),
        "재현 3 실패: {:?}",
        r3.findings
    );
    fs::remove_file(home.join(".codex").join("config.toml")).unwrap();

    // 재현 4: 문자열 중간에 `$`가 섞인 평문 (`pa$sword123`, `Bearer tok$en12`, `pre_${MID}_post`)
    fs::write(
        home.join(".gemini").join("config").join("mcp_config.json"),
        serde_json::json!({
            "mcpServers": {
                "mid1": { "headers": { "X-Secret": "pa$sword123" } },
                "mid2": { "headers": { "Authorization": "Bearer tok$en12" } },
                "mid3": { "headers": { "Api-Key": "pre_${MID}_post" } }
            }
        })
        .to_string(),
    )
    .unwrap();
    let r4 = audit_at(&home, &local, &default_inputs());
    assert!(
        r4.findings
            .iter()
            .any(|f| f.code == "plaintext_mcp_auth" && f.reason.contains("(3건)")),
        "재현 4 실패: {:?}",
        r4.findings
    );
    fs::remove_file(home.join(".gemini").join("config").join("mcp_config.json")).unwrap();

    // 경미 2-10: `~/.clew/bin/clew(.exe)` 존재 시 runtime.json에 `clew` 해시 누락 및 불일치 감사
    let clew_bin = clew_bin_file_at(&home);
    fs::write(&clew_bin, b"native-clew-binary").unwrap();
    fs::write(
        home.join(".clew").join("runtime.json"),
        r#"{"bin_hashes":{}}"#,
    )
    .unwrap();
    let r_bin_missing = audit_at(&home, &local, &default_inputs());
    assert!(
        r_bin_missing
            .findings
            .iter()
            .any(|f| f.code == "bin_integrity" && f.reason == "runtime.json에 clew 해시가 없다"),
        "clew 해시 누락 미탐지: {:?}",
        r_bin_missing.findings
    );

    fs::write(
        home.join(".clew").join("runtime.json"),
        format!("{{\"bin_hashes\":{{\"clew\":\"{}\"}}}}", "0".repeat(64)),
    )
    .unwrap();
    let r_bin_mismatch = audit_at(&home, &local, &default_inputs());
    assert!(
        r_bin_mismatch
            .findings
            .iter()
            .any(|f| f.code == "bin_integrity"
                && f.reason
                    .contains("실행 파일 해시가 runtime.json과 다르다 (clew)")),
        "clew 해시 불일치 미탐지: {:?}",
        r_bin_mismatch.findings
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn audit_verifies_slot_manifest_bin_hashes_and_missing_or_corrupt_current_txt() {
    use clew_agents::{exe_name, hook_bin_file_at};
    use clew_contracts::{sha256_hex, slot_bin_rel_path};

    let base = std::env::temp_dir().join(format!("clew-obs-slot-audit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let local = base.join("local");
    fs::create_dir_all(home.join(".clew").join("bin")).unwrap();
    fs::create_dir_all(&local).unwrap();

    fs::write(
        home.join(".clew").join("runtime.json"),
        r#"{"install_mode":"slot"}"#,
    )
    .unwrap();

    // 1) current.txt 누락
    let r_missing = audit_at(&home, &local, &default_inputs());
    assert!(
        r_missing
            .findings
            .iter()
            .any(|f| f.code == "bin_integrity" && f.reason == "~/.clew/app/current.txt가 없다"),
        "findings={:?}",
        r_missing.findings
    );

    // 2) current.txt 손상
    let app_dir = home.join(".clew").join("app");
    fs::create_dir_all(&app_dir).unwrap();
    fs::write(app_dir.join("current.txt"), "../bad\nline2\n").unwrap();
    let r_corrupt = audit_at(&home, &local, &default_inputs());
    assert!(
        r_corrupt
            .findings
            .iter()
            .any(|f| f.code == "bin_integrity"
                && f.reason == "~/.clew/app/current.txt 형식이 틀렸다"),
        "findings={:?}",
        r_corrupt.findings
    );

    // 3) 유효 슬롯 + bin/ 일치 -> bin_integrity 0건, 변조 시 불일치 탐지
    let sdir = app_dir.join("2.0.0");
    fs::create_dir_all(sdir.join("bin")).unwrap();
    let os = std::env::consts::OS;
    let hook_bytes = b"slot-hook-v2";
    let clew_bytes = b"slot-clew-v2";
    let h_hook = sha256_hex(hook_bytes);
    let h_clew = sha256_hex(clew_bytes);
    fs::write(sdir.join("bin").join(exe_name("clew-hook")), hook_bytes).unwrap();
    fs::write(sdir.join("bin").join(exe_name("clew")), clew_bytes).unwrap();
    fs::write(hook_bin_file_at(&home), hook_bytes).unwrap();
    fs::write(clew_bin_file_at(&home), clew_bytes).unwrap();

    let man = serde_json::json!({
        "v": 1,
        "version": "2.0.0",
        "os": os,
        "arch": std::env::consts::ARCH,
        "files": {
            slot_bin_rel_path(os, "clew-hook"): h_hook,
            slot_bin_rel_path(os, "clew"): h_clew,
        },
        "bin_hashes": {
            "clew-hook": h_hook,
            "clew": h_clew,
        }
    });
    fs::write(sdir.join("manifest.json"), man.to_string()).unwrap();
    fs::write(app_dir.join("current.txt"), "2.0.0\n").unwrap();

    let r_ok = audit_at(&home, &local, &default_inputs());
    assert!(
        !r_ok.findings.iter().any(|f| f.code == "bin_integrity"),
        "findings={:?}",
        r_ok.findings
    );

    fs::write(clew_bin_file_at(&home), b"tampered").unwrap();
    let r_tamper = audit_at(&home, &local, &default_inputs());
    assert!(
        r_tamper.findings.iter().any(|f| f.code == "bin_integrity"
            && f.reason
                .contains("실행 파일 해시가 슬롯 manifest.json과 다르다 (clew)")),
        "findings={:?}",
        r_tamper.findings
    );

    let _ = fs::remove_dir_all(&base);
}
