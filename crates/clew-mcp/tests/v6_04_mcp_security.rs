//! V6-04 `clew-mcp` 보안 회귀 · 단위 시험: 등급 2 `Approval` 없는 외부 MCP 등록 거부(필수 회귀!),
//! 평문 비밀 15종 + 유니코드 이스케이프 차단(값 비노출), 평문 인증 헤더 경고, 심볼릭 링크/정션 거부,
//! Windows `.cmd`/`.bat` shim 차단, 3대 에이전트 설정 원자 쓰기 및 목록 조회.

use std::fs;
use std::path::PathBuf;
#[cfg(windows)]
use std::process::Command;

use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_mcp::{
    antigravity_mcp_config_file_at, apply_catalog_with_resolver, build_apply_commands,
    build_remove_commands, claude_mcp_config_file_at, codex_mcp_config_file_at, find_secrets,
    inspect_plaintext_header_warnings, list_registered_mcp_servers_at, load_catalog,
    register_external_mcp_at, remove_catalog_with_resolver, resolve_clew_sh_catalog_at,
    rewrite_clew_sh_registrations_at, unregister_mcp_servers_at, McpError,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v604-sec-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[allow(clippy::disallowed_methods)]
fn mint(tier: ApprovalTier, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, "external_mcp", method, "2026-12-29T00:00:00Z").unwrap()
}

#[test]
fn rejects_external_mcp_registration_without_tier2_human_approval() {
    let sb = make_sandbox("tier2-gate");
    let home = sb.join("home");
    fs::create_dir_all(&home).unwrap();

    let cat_val = json!({
        "mcpServers": {
            "qmd": { "command": "qmd", "args": ["mcp"] }
        }
    });
    let cat_map = cat_val.as_object().unwrap();
    let cmds = build_apply_commands(cat_map, Some(AgentId::Codex), &mut Vec::new()).unwrap();
    assert_eq!(cmds.len(), 1);

    // 등급 0(Immediate) 및 등급 1(AssumeYes · TestAuto · Dialog) 모두 외부 MCP 등록에서 즉시 거부되어야 한다!
    for insufficient in [
        mint(ApprovalTier::Tier0, ApprovalMethod::Immediate),
        mint(ApprovalTier::Tier1, ApprovalMethod::AssumeYes),
        mint(ApprovalTier::Tier1, ApprovalMethod::TestAuto),
        mint(ApprovalTier::Tier1, ApprovalMethod::Dialog),
    ] {
        let mut called = false;
        let err = apply_catalog_with_resolver(
            &cmds,
            &insufficient,
            true,
            |_| Some(PathBuf::from(r"C:\Tools\codex.exe")),
            |_, _| {
                called = true;
                Ok((0, String::new(), String::new()))
            },
        )
        .unwrap_err();
        assert!(matches!(
            err,
            McpError::InsufficientApproval { need: 2, .. }
        ));
        assert!(
            !called,
            "승인 거부 시 하위 프로세스가 절대 실행되면 안 된다"
        );

        let err_cfg = register_external_mcp_at(
            &home,
            cat_map,
            &AgentId::ALL,
            &insufficient,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(matches!(
            err_cfg,
            McpError::InsufficientApproval { need: 2, .. }
        ));
        assert!(!claude_mcp_config_file_at(&home).exists());
        assert!(!codex_mcp_config_file_at(&home).exists());
        assert!(!antigravity_mcp_config_file_at(&home).exists());

        // 제거 역시 무인 AssumeYes / TestAuto / Immediate는 거부한다 (Dialog/OsAuth 사람 확인만 허용)
        if !insufficient.method().is_human_verified() {
            assert!(unregister_mcp_servers_at(
                &home,
                &["qmd".into()],
                &AgentId::ALL,
                &insufficient
            )
            .is_err());
        }
    }

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn blocks_all_plaintext_secrets_unicode_escapes_and_bypasses_without_leaking_values() {
    let sb = make_sandbox("secrets");

    let fake_sk = format!("{}-{}", "sk", "a1b2c3d4e5f6g7h8i9j0k1l2");
    let fake_key = format!("-----BEGIN RSA {}-----", "PRIVATE KEY");
    let fake_val = format!("{}{}", "SuperVal", "ue1234567890");
    let fake_bearer = format!("{} {}", "Bearer", "abcd1234efgh5678ijkl9012");
    let mixed = format!("{}{}", "a1b2c3d4", "e5f6g7h8i9");
    let letters = format!("{}{}", "XqWvTrPlMnBvCxZa", "SdFgHjKlQwErTyUi");
    let basic = format!("{} {}{}", "Basic", "dXNlcjpw", "YXNz");
    let no_digit_sk = format!("{}-{}-{}", "sk", "ant-api", "abcdefghijklmnopqrstuvwxyz");
    let plain = format!("{}{}", "plain", "value");

    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "token",
            json!({"mcpServers":{"s":{"command":"x","env":{"K":fake_sk}}}}),
            &fake_sk,
        ),
        (
            "pem",
            json!({"mcpServers":{"s":{"command":"x","env":{"PEM":fake_key}}}}),
            &fake_key,
        ),
        (
            "assign",
            json!({"mcpServers":{"s":{"command":"x","env":{"API_KEY":fake_val}}}}),
            &fake_val,
        ),
        (
            "bearer",
            json!({"mcpServers":{"s":{"url":"https://mcp.example.com","headers":{"Authorization":fake_bearer}}}}),
            &fake_bearer,
        ),
        (
            "gh_prod",
            json!({"mcpServers":{"s":{"command":"x","env":{"GITHUB_TOKEN_PROD":mixed}}}}),
            &mixed,
        ),
        (
            "api_live",
            json!({"mcpServers":{"s":{"command":"x","env":{"API_KEY_LIVE":mixed}}}}),
            &mixed,
        ),
        (
            "15char",
            json!({"mcpServers":{"s":{"command":"x","env":{"API_KEY":&mixed[..15]}}}}),
            &mixed[..15],
        ),
        (
            "letters_secret",
            json!({"mcpServers":{"s":{"command":"x","env":{"SECRET":letters}}}}),
            &letters,
        ),
        (
            "basic_hdr",
            json!({"mcpServers":{"s":{"url":"https://mcp.example.com","headers":{"Authorization":basic}}}}),
            &basic,
        ),
        (
            "my_cred",
            json!({"mcpServers":{"s":{"command":"x","env":{"MY_CREDENTIAL":mixed}}}}),
            &mixed,
        ),
        (
            "sk_ant",
            json!({"mcpServers":{"s":{"command":"x","env":{"NOTE":no_digit_sk}}}}),
            &no_digit_sk,
        ),
        (
            "arg_pair",
            json!({"mcpServers":{"s":{"command":"x","args":["--api-key",plain]}}}),
            &plain,
        ),
        (
            "arg_eq",
            json!({"mcpServers":{"s":{"command":"x","args":[format!("--token={plain}")]}}}),
            &plain,
        ),
        (
            "arg_key",
            json!({"mcpServers":{"s":{"command":"x","args":["serve","--key",plain]}}}),
            &plain,
        ),
        (
            "x_api_key",
            json!({"mcpServers":{"s":{"url":"https://mcp.example.com","headers":{"X-Api-Key":plain}}}}),
            &plain,
        ),
    ];

    for (label, payload, secret_val) in cases {
        let p = sb.join(format!("{label}.mcp.json"));
        fs::write(&p, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
        let err = load_catalog(&p, true).unwrap_err();
        let msg = err.to_string();
        assert!(matches!(err, McpError::SecretDetected(_)), "{label}: {msg}");
        assert!(
            !msg.contains(secret_val),
            "{label} 오류 문구에 비밀값이 노출됨: {msg}"
        );
    }

    // 유니코드 이스케이프(\u0073k-...) 우회 차단 + remove용 check_secrets=false 허용
    let escaped = format!(
        "{{\n  \"mcpServers\": {{\n    \"s\": {{\n      \"command\": \"x\",\n      \"env\": {{\"TOKEN\": \"{}{}\"}}\n    }}\n  }}\n}}\n",
        "\\u0073", "k-proj1234567890abcdefghijk"
    );
    let u_path = sb.join("unicode.mcp.json");
    fs::write(&u_path, &escaped).unwrap();
    let u_err = load_catalog(&u_path, true).unwrap_err().to_string();
    assert!(u_err.contains("토큰") && !u_err.contains("proj1234567890"));
    assert!(load_catalog(&u_path, false).is_ok());

    // 개인 홈 경로 · 환경변수 참조 · 비-비밀 플래그는 오탐 없이 통과
    let win_home = format!("C:\\{}\\{}", "Users", "alice");
    let clean_val = json!({
        "mcpServers": {
            "a": {
                "command": format!("{win_home}\\tools\\qmd.exe"),
                "args": ["--api-key", "${API_KEY}", "--token=${TOKEN}", "--token-file", "/etc/app/token.txt", "--max-tokens", "40960000"],
                "env": {"GITHUB_TOKEN_PROD": "${GITHUB_TOKEN_PROD}", "API_KEY_PATH": "/etc/ssl/key.pem"}
            },
            "b": {
                "url": "https://mcp.example.com",
                "headers": {"Authorization": "Bearer ${TOKEN}", "X-Api-Key": "${API_KEY}"}
            }
        }
    });
    let clean_path = sb.join("clean.mcp.json");
    let clean_raw = serde_json::to_string_pretty(&clean_val).unwrap();
    fs::write(&clean_path, &clean_raw).unwrap();
    assert!(find_secrets(&clean_raw, Some(&clean_val)).is_empty());
    let loaded = load_catalog(&clean_path, true).unwrap();
    assert!(inspect_plaintext_header_warnings(&loaded).is_empty());

    // 짧은 인증 헤더나 중간 ${MID} 혼합 형태는 값 노출 없이 헤더 경고를 생성
    let short_hdr = json!({
        "s": { "url": "https://mcp.example.com", "headers": { "Authorization": "tok_${MID}_x" } }
    });
    let hdr_warns = inspect_plaintext_header_warnings(short_hdr.as_object().unwrap());
    assert_eq!(hdr_warns.len(), 1);
    assert!(hdr_warns[0].contains("s.Authorization") && !hdr_warns[0].contains("tok_"));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn blocks_shims_bad_names_placeholders_links_and_writes_three_agents_atomically() {
    let sb = make_sandbox("atomic-3agents");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".gemini/config")).unwrap();
    let tier2 = mint(ApprovalTier::Tier2, ApprovalMethod::OsAuth);

    // 1) 선행 하이픈 · 잘못된 서버 이름 · 미치환 <CLEW_SH_EXE> 자리표시자 거부 및 치환
    for bad_name in ["-evil", "--scope", "my.server", "bad name"] {
        let m = json!({ bad_name: { "command": "qmd" } });
        assert!(build_apply_commands(
            m.as_object().unwrap(),
            Some(AgentId::Claude),
            &mut Vec::new()
        )
        .is_err());
        assert!(build_remove_commands(
            m.as_object().unwrap(),
            Some(AgentId::Codex),
            &mut Vec::new()
        )
        .is_err());
    }
    let unexpanded = json!({ "clew-sh": { "command": "<CLEW_SH_EXE>", "args": ["mcp"] } });
    assert!(build_apply_commands(
        unexpanded.as_object().unwrap(),
        Some(AgentId::Claude),
        &mut Vec::new()
    )
    .is_err());
    let resolved = resolve_clew_sh_catalog_at(&home, unexpanded.as_object().unwrap(), None);
    assert!(build_apply_commands(&resolved, Some(AgentId::Claude), &mut Vec::new()).is_ok());

    // 2) Windows .cmd/.bat shim 차단 및 미설치 실행 파일 오류
    let argv = vec![
        "codex".into(),
        "mcp".into(),
        "add".into(),
        "qmd".into(),
        "--".into(),
        "qmd".into(),
    ];
    for shim in [r"C:\npm\codex.cmd", r"C:\npm\CODEX.BAT"] {
        let res = apply_catalog_with_resolver(
            std::slice::from_ref(&argv),
            &tier2,
            true,
            |_| Some(PathBuf::from(shim)),
            |_, _| panic!("배치 shim은 절대 실행하면 안 된다"),
        )
        .unwrap();
        assert_eq!(res[0].returncode, 1);
        assert!(res[0].stderr.contains("직접 실행"));
    }
    let miss = apply_catalog_with_resolver(
        std::slice::from_ref(&argv),
        &tier2,
        true,
        |_| None,
        |_, _| panic!("없는 실행 파일"),
    )
    .unwrap();
    assert_eq!(miss[0].returncode, 1);
    assert!(miss[0].stderr.contains("찾을 수 없다"));

    // 3) BOM + CRLF 및 기존 설정을 보존하는 3대 에이전트 원자 등록 · 목록 조회 · 경로 전환 · 원자 제거
    fs::write(
        claude_mcp_config_file_at(&home),
        "\u{feff}{\r\n  \"theme\": \"dark\",\r\n  \"mcpServers\": {\r\n    \"clew-sh\": {\r\n      \"command\": \"C:\\\\old\\\\clew-sh.exe\"\r\n    }\r\n  }\r\n}\r\n",
    )
    .unwrap();
    fs::write(
        codex_mcp_config_file_at(&home),
        "model = \"gpt-5\"\r\n\r\n[mcp_servers.clew-sh]\r\ncommand = \"C:\\\\old\\\\clew-sh.exe\"\r\n",
    )
    .unwrap();
    fs::write(
        antigravity_mcp_config_file_at(&home),
        "{\n  \"mcpServers\": {\n    \"clew-sh\": {\n      \"command\": \"C:\\\\old\\\\clew-sh.exe\"\n    }\n  }\n}\n",
    )
    .unwrap();

    let ext_cat = json!({
        "mcpServers": {
            "remote-docs": {
                "url": "https://mcp.example.com/sse",
                "headers": { "Authorization": "Bearer ${REMOTE_TOKEN}" }
            }
        }
    });
    let mut reg_warns = Vec::new();
    let written = register_external_mcp_at(
        &home,
        ext_cat.as_object().unwrap(),
        &AgentId::ALL,
        &tier2,
        &mut reg_warns,
    )
    .unwrap();
    assert_eq!(written.len(), 3);
    assert!(reg_warns.is_empty());

    let claude_after = fs::read_to_string(claude_mcp_config_file_at(&home)).unwrap();
    assert!(claude_after.starts_with('\u{feff}') && claude_after.contains("\r\n"));
    assert!(claude_after.contains("\"theme\": \"dark\""));

    let rewritten =
        rewrite_clew_sh_registrations_at(&home, Some(r"C:\fixed\.clew\bin\clew-sh.exe")).unwrap();
    assert_eq!(rewritten.len(), 3);

    let listed = list_registered_mcp_servers_at(&home, None).unwrap();
    assert_eq!(listed.len(), 6); // 3대 에이전트 * (clew-sh + remote-docs)
    assert!(listed.iter().all(|s| s.plaintext_auth_headers.is_empty()));

    let removed =
        unregister_mcp_servers_at(&home, &["remote-docs".into()], &AgentId::ALL, &tier2).unwrap();
    assert_eq!(removed.len(), 3);
    let after_rm = list_registered_mcp_servers_at(&home, None).unwrap();
    assert_eq!(after_rm.len(), 3);
    assert!(after_rm.iter().all(|s| s.name == "clew-sh"));

    // 4) 심볼릭 링크 · Windows 정션 경로 거부 (카탈로그 및 에이전트 설정 폴더)
    #[cfg(windows)]
    {
        let outside = sb.join("outside-cfg");
        fs::create_dir_all(&outside).unwrap();
        let linked_home = sb.join("linked-home");
        fs::create_dir_all(&linked_home).unwrap();
        let j_codex = linked_home.join(".codex");
        let mk_out = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&j_codex)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(mk_out.status.success());
        assert!(matches!(
            list_registered_mcp_servers_at(&linked_home, Some(AgentId::Codex)),
            Err(McpError::LinkedPath(_))
        ));
        assert!(matches!(
            register_external_mcp_at(
                &linked_home,
                ext_cat.as_object().unwrap(),
                &[AgentId::Codex],
                &tier2,
                &mut Vec::new()
            ),
            Err(McpError::LinkedPath(_))
        ));
        let _ = fs::remove_dir(&j_codex);
    }

    // 5) remove_catalog_with_resolver: Windows .cmd shim 차단 및 승인 실행
    let rm_argv = vec![
        "claude".into(),
        "mcp".into(),
        "remove".into(),
        "--scope".into(),
        "user".into(),
        "qmd".into(),
    ];
    let rm_shim = remove_catalog_with_resolver(
        std::slice::from_ref(&rm_argv),
        &tier2,
        true,
        |_| Some(PathBuf::from(r"C:\npm\claude.cmd")),
        |_, _| panic!("remove에서도 배치 shim 실행 금지"),
    )
    .unwrap();
    assert_eq!(rm_shim[0].returncode, 1);
    assert!(rm_shim[0].stderr.contains("직접 실행"));

    let rm_ok = remove_catalog_with_resolver(
        std::slice::from_ref(&rm_argv),
        &tier2,
        true,
        |_| Some(PathBuf::from(r"C:\Tools\claude.exe")),
        |_, args| Ok((0, args.join(" "), String::new())),
    )
    .unwrap();
    assert_eq!(rm_ok[0].returncode, 0);
    let _ = fs::remove_dir_all(&sb);
}
