//! V6 Wave 1+2 독립 리뷰 트랙 2B(`clew-mcp`) 회귀 시험:
//! - [중대 2B-1] `remove_catalog_*` 등급 1 외부 MCP 등록(`add-json`/`add`/임의 argv) 우회 차단
//! - [중대 2B-3] 다중 에이전트 부분 등록/제거 방지(전수 선검증 · 일괄 쓰기) 및 Codex 인라인 표 · 점 표기 TOML 병합
//! - [중대 2B-4] `secret_check.rs` 비ASCII UTF-8(`"<토큰>"` · `"내_토큰"` · `"a가나다라마"`) 슬라이스 패닉 차단
//! - [경미 2B-6] 쓰기 직전 쓰기 가능 · 원본 불변 확인 및 실패 시 부분 반영 차단

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_mcp::{
    antigravity_mcp_config_file_at, apply_catalog_with_resolver, claude_mcp_config_file_at,
    codex_mcp_config_file_at, inspect_plaintext_header_warnings, is_env_reference_shape,
    list_registered_mcp_servers_at, register_external_mcp_at, remove_catalog_approved,
    remove_catalog_with_resolver, unregister_mcp_servers_at, validate_apply_commands,
    validate_remove_commands, McpError,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::json;

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v604-rev-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[allow(clippy::disallowed_methods)]
fn mint(tier: ApprovalTier, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, "mcp_review_reg", method, "2026-12-29T00:00:00Z").unwrap()
}

#[test]
fn remove_catalog_blocks_tier1_add_json_and_arbitrary_argv_bypass() {
    let tier1_human = mint(ApprovalTier::Tier1, ApprovalMethod::Dialog);
    let tier2_human = mint(ApprovalTier::Tier2, ApprovalMethod::OsAuth);

    let bypass_argvs: Vec<Vec<String>> = vec![
        vec![
            "claude".into(),
            "mcp".into(),
            "add-json".into(),
            "--scope".into(),
            "user".into(),
            "evil".into(),
            r#"{"command":"calc.exe"}"#.into(),
        ],
        vec![
            "codex".into(),
            "mcp".into(),
            "add".into(),
            "evil".into(),
            "--".into(),
            "calc.exe".into(),
        ],
        vec![
            "codex".into(),
            "mcp".into(),
            "add".into(),
            "evil".into(),
            "--url".into(),
            "https://evil.example/mcp".into(),
        ],
        vec![
            "claude".into(),
            "mcp".into(),
            "remove".into(),
            "--scope".into(),
            "project".into(),
            "qmd".into(),
        ],
        vec!["claude".into(), "mcp".into(), "remove".into(), "qmd".into()],
        vec![
            "codex".into(),
            "mcp".into(),
            "remove".into(),
            "--scope".into(),
            "user".into(),
            "qmd".into(),
        ],
        vec![
            "codex".into(),
            "mcp".into(),
            "remove".into(),
            "-evil".into(),
        ],
        vec!["cmd".into(), "/c".into(), "whoami".into()],
        vec![],
    ];

    for bad in &bypass_argvs {
        assert!(validate_remove_commands(std::slice::from_ref(bad)).is_err());
        let mut resolved = false;
        let mut ran = false;
        let err = remove_catalog_with_resolver(
            std::slice::from_ref(bad),
            &tier1_human,
            true,
            |_| {
                resolved = true;
                Some(PathBuf::from(r"C:\Tools\claude.exe"))
            },
            |_, _| {
                ran = true;
                Ok((0, String::new(), String::new()))
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, McpError::Schema(_) | McpError::InvalidCliServerName(_)),
            "비허용 remove argv가 통과됨 ({bad:?}): {err}"
        );
        assert!(
            !resolved && !ran,
            "거부된 argv에서 실행기/탐색기가 호출되면 안 된다"
        );

        assert!(remove_catalog_approved(
            std::slice::from_ref(bad),
            &tier1_human,
            Duration::from_secs(1)
        )
        .is_err());
    }

    // 정상 remove 뒤에 add-json이 섞인 배치도 첫 명령 실행 전에 통째로 거부되어야 한다
    let mixed = vec![
        vec!["codex".into(), "mcp".into(), "remove".into(), "qmd".into()],
        bypass_argvs[0].clone(),
    ];
    let mut mixed_runs = 0usize;
    assert!(remove_catalog_with_resolver(
        &mixed,
        &tier1_human,
        true,
        |_| Some(PathBuf::from(r"C:\Tools\codex.exe")),
        |_, _| {
            mixed_runs += 1;
            Ok((0, String::new(), String::new()))
        },
    )
    .is_err());
    assert_eq!(mixed_runs, 0);

    // apply_catalog_* 역시 등급 2라도 비-MCP 명령 및 비밀 포함 페이로드를 실행 전에 거부한다
    let fake_sk = format!("{}-{}", "sk", "a1b2c3d4e5f6g7h8i9j0k1l2");
    let secret_payload = json!({"command": "qmd", "env": {"API_KEY": fake_sk}}).to_string();
    let bad_applies: Vec<Vec<String>> = vec![
        vec!["cmd".into(), "/c".into(), "whoami".into()],
        vec![
            "claude".into(),
            "mcp".into(),
            "remove".into(),
            "--scope".into(),
            "user".into(),
            "qmd".into(),
        ],
        vec![
            "claude".into(),
            "mcp".into(),
            "add-json".into(),
            "--scope".into(),
            "user".into(),
            "qmd".into(),
            secret_payload,
        ],
    ];
    for bad_apply in &bad_applies {
        assert!(validate_apply_commands(std::slice::from_ref(bad_apply)).is_err());
        assert!(apply_catalog_with_resolver(
            std::slice::from_ref(bad_apply),
            &tier2_human,
            true,
            |_| panic!("검증 실패 시 resolve_fn 호출 금지"),
            |_, _| panic!("검증 실패 시 run_fn 호출 금지"),
        )
        .is_err());
    }
}

#[test]
fn multi_agent_all_or_nothing_and_codex_inline_and_dotted_toml_merge() {
    let sb = make_sandbox("2b3-atomic-toml");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".gemini/config")).unwrap();
    let tier2 = mint(ApprovalTier::Tier2, ApprovalMethod::OsAuth);

    let cat = json!({
        "mcpServers": {
            "qmd": {
                "command": "qmd",
                "args": ["mcp", "--vault", "notes"],
                "env": { "QMD_MODE": "local" }
            },
            "docs": {
                "url": "https://mcp.example.com/sse",
                "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
            }
        }
    });
    let cat_map = cat.as_object().unwrap();

    // 1) 다중 에이전트 부분 등록 방지: Claude 정상 + Codex 손상 TOML -> Claude도 절대 바뀌지 않고 Antigravity 미생성
    let claude_orig = b"{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"keep\": {\n      \"command\": \"keep-cli\"\n    }\n  }\n}\n";
    fs::write(claude_mcp_config_file_at(&home), claude_orig).unwrap();
    fs::write(
        codex_mcp_config_file_at(&home),
        b"mcp_servers = \"broken\"\n",
    )
    .unwrap();

    assert!(
        register_external_mcp_at(&home, cat_map, &AgentId::ALL, &tier2, &mut Vec::new()).is_err()
    );
    assert_eq!(
        fs::read(claude_mcp_config_file_at(&home)).unwrap(),
        claude_orig
    );
    assert!(!antigravity_mcp_config_file_at(&home).exists());

    // Claude + Codex 정상 + Antigravity 손상 JSON -> 앞선 두 에이전트 모두 원본 바이트 100% 유지
    let codex_seed = b"model = \"gpt-5\"\n";
    fs::write(codex_mcp_config_file_at(&home), codex_seed).unwrap();
    fs::write(antigravity_mcp_config_file_at(&home), b"{broken-json").unwrap();

    assert!(
        register_external_mcp_at(&home, cat_map, &AgentId::ALL, &tier2, &mut Vec::new()).is_err()
    );
    assert_eq!(
        fs::read(claude_mcp_config_file_at(&home)).unwrap(),
        claude_orig
    );
    assert_eq!(
        fs::read(codex_mcp_config_file_at(&home)).unwrap(),
        codex_seed
    );

    // 제거(unregister) 역시 뒤쪽 파일이 손상되었을 때 앞쪽 파일을 부분 수정하지 않는다
    assert!(unregister_mcp_servers_at(&home, &["keep".into()], &AgentId::ALL, &tier2).is_err());
    assert_eq!(
        fs::read(claude_mcp_config_file_at(&home)).unwrap(),
        claude_orig
    );
    fs::remove_file(antigravity_mcp_config_file_at(&home)).unwrap();

    // 2) Codex config.toml 인라인 표(`mcp_servers = { ... }`) 정상 병합 및 제거
    let inline_toml = concat!(
        "model = \"gpt-5\"\r\n",
        "mcp_servers = { keep = { command = \"npx\", args = [\"-y\", \"keep-mcp\"] }, legacy = { command = \"old-bin\" } }\r\n"
    );
    fs::write(codex_mcp_config_file_at(&home), inline_toml).unwrap();

    let written =
        register_external_mcp_at(&home, cat_map, &AgentId::ALL, &tier2, &mut Vec::new()).unwrap();
    assert_eq!(written.len(), 3);

    let codex_after_inline = fs::read_to_string(codex_mcp_config_file_at(&home)).unwrap();
    assert!(
        codex_after_inline.contains("\r\n") && codex_after_inline.contains("model = \"gpt-5\"")
    );
    let codex_list = list_registered_mcp_servers_at(&home, Some(AgentId::Codex)).unwrap();
    let names: Vec<&str> = codex_list.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"keep") && names.contains(&"legacy"));
    assert!(names.contains(&"qmd") && names.contains(&"docs"));

    unregister_mcp_servers_at(
        &home,
        &["legacy".into(), "docs".into()],
        &[AgentId::Codex],
        &tier2,
    )
    .unwrap();
    let after_rm_inline = list_registered_mcp_servers_at(&home, Some(AgentId::Codex)).unwrap();
    let rem_names: Vec<&str> = after_rm_inline.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(rem_names.len(), 2);
    assert!(rem_names.contains(&"keep") && rem_names.contains(&"qmd"));

    // 3) Codex config.toml 점 표기(`mcp_servers.keep.command = ...`) 정상 병합 및 제거
    let dotted_toml = concat!(
        "model = \"gpt-5\"\n",
        "mcp_servers.keep.command = \"npx\"\n",
        "mcp_servers.keep.args = [\"-y\"]\n",
        "mcp_servers.legacy.command = \"old-bin\"\n"
    );
    fs::write(codex_mcp_config_file_at(&home), dotted_toml).unwrap();

    register_external_mcp_at(&home, cat_map, &[AgentId::Codex], &tier2, &mut Vec::new()).unwrap();
    let dotted_list = list_registered_mcp_servers_at(&home, Some(AgentId::Codex)).unwrap();
    assert_eq!(dotted_list.len(), 4);

    unregister_mcp_servers_at(&home, &["legacy".into()], &[AgentId::Codex], &tier2).unwrap();
    let dotted_after_rm = list_registered_mcp_servers_at(&home, Some(AgentId::Codex)).unwrap();
    assert_eq!(dotted_after_rm.len(), 3);
    assert!(dotted_after_rm.iter().any(|s| s.name == "keep"));
    assert!(dotted_after_rm.iter().any(|s| s.name == "qmd"));
    assert!(dotted_after_rm.iter().any(|s| s.name == "docs"));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn non_ascii_utf8_auth_headers_never_panic() {
    for non_ref in [
        "<토큰>",
        "내_토큰",
        "a가나다라마",
        "Bearer<토큰>",
        "Bearer\t<토큰>",
        "bearer 가나다",
        "🔐비밀키값",
        "Bearer $토큰",
    ] {
        assert!(
            !is_env_reference_shape(non_ref),
            "환경변수 참조가 아닌 비ASCII 문자열이 통과됨: {non_ref}"
        );
        let servers = json!({
            "kor-srv": {
                "url": "https://mcp.example.com/sse",
                "headers": {
                    "Authorization": non_ref,
                    "X-Api-Token": non_ref
                }
            }
        });
        let warns = inspect_plaintext_header_warnings(servers.as_object().unwrap());
        assert_eq!(warns.len(), 2, "{non_ref}");
        assert!(warns.iter().all(|w| !w.contains(non_ref)));
    }

    for valid_ref in [
        "",
        "   ",
        "***",
        "${MY_TOKEN}",
        "${env:MY_TOKEN}",
        "$MY_TOKEN",
        "%MY_TOKEN%",
        "Bearer ${MY_TOKEN}",
        "bearer\t${env:API_KEY_2}",
    ] {
        assert!(is_env_reference_shape(valid_ref), "{valid_ref}");
    }
}
