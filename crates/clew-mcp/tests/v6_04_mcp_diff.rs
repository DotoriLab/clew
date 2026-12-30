//! V6-04 · V7-02 `clew-mcp` 순수 Rust 자기완결 회귀 시험:
//! `render_catalog` (3대 에이전트 + TOML 역직렬화 + `${VAR}` 주의 문구),
//! `build_apply_commands` · `build_remove_commands` + 경고 목록,
//! `format_command_windows` · `format_command_posix`.

use std::fs;
use std::path::PathBuf;

use clew_contracts::AgentId;
use clew_mcp::{
    build_apply_commands, build_remove_commands, format_command_posix, format_command_windows,
    load_catalog, render_catalog, render_codex_toml,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::json;

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v604-diff-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn rust_clew_mcp_renders_catalog_commands_warnings_and_shell_quoting() {
    let sb = make_sandbox("oracle");
    let cat_with_ref = sb.join("with_ref.mcp.json");
    let cat_plain = sb.join("plain.mcp.json");

    fs::write(
        &cat_with_ref,
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "qmd-vault": {
                    "command": r#"C:\Tools\bin\qmd "v1".exe"#,
                    "args": ["mcp", "--root", r"D:\Data\notes\vault", "line1\nline2"],
                    "cwd": "/opt/vault",
                    "env": {
                        "API_KEY": "${API_KEY}",
                        "DOT.KEY": "val\"with\\slash"
                    }
                },
                "remote-docs": {
                    "type": "http",
                    "url": "https://mcp.example.com/sse",
                    "headers": {
                        "Authorization": "Bearer ${REMOTE_DOCS_TOKEN}"
                    }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    fs::write(
        &cat_plain,
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "my.dotted": {
                    "command": "qmd",
                    "args": ["mcp", "a b", "it's"],
                    "env": { "QMD_COLLECTION": "vault" }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let rs_with_ref = load_catalog(&cat_with_ref, true).unwrap();
    let rs_plain = load_catalog(&cat_plain, true).unwrap();

    // Codex TOML 출력이 표준 TOML 파서로도 완전히 역직렬화되는지 확인
    let codex_toml_ref = render_codex_toml(&rs_with_ref);
    let parsed_doc: toml_edit::DocumentMut = codex_toml_ref.parse().unwrap();
    assert_eq!(
        parsed_doc["mcp_servers"]["qmd-vault"]["command"].as_str(),
        Some(r#"C:\Tools\bin\qmd "v1".exe"#)
    );
    assert_eq!(
        parsed_doc["mcp_servers"]["qmd-vault"]["env"]["DOT.KEY"].as_str(),
        Some("val\"with\\slash")
    );

    let mut rs_apply_warns_all = Vec::new();
    let rs_apply_all = build_apply_commands(&rs_with_ref, None, &mut rs_apply_warns_all).unwrap();
    let mut rs_apply_warns_agy = Vec::new();
    let rs_apply_agy = build_apply_commands(
        &rs_with_ref,
        Some(AgentId::Antigravity),
        &mut rs_apply_warns_agy,
    )
    .unwrap();
    let mut rs_rm_warns = Vec::new();
    let rs_rm_all = build_remove_commands(&rs_with_ref, None, &mut rs_rm_warns).unwrap();
    let mut rs_rm_warns_agy = Vec::new();
    let rs_rm_agy = build_remove_commands(
        &rs_with_ref,
        Some(AgentId::Antigravity),
        &mut rs_rm_warns_agy,
    )
    .unwrap();

    let sample_argv: Vec<String> = rs_apply_all[0].clone();
    let rs_win_fmt = format_command_windows(&sample_argv);
    let rs_posix_fmt = format_command_posix(&sample_argv);

    let render_all = render_catalog(&rs_with_ref, None);
    let render_claude = render_catalog(&rs_with_ref, Some(AgentId::Claude));
    let render_codex = render_catalog(&rs_with_ref, Some(AgentId::Codex));
    let render_agy = render_catalog(&rs_with_ref, Some(AgentId::Antigravity));
    assert_eq!(
        render_all,
        format!("{render_claude}\n\n{render_codex}\n\n{render_agy}")
    );
    assert!(render_all.contains("REMOTE_DOCS_TOKEN"));
    assert!(render_claude.contains("qmd-vault") && render_claude.contains("remote-docs"));
    assert!(render_codex.contains("[mcp_servers.qmd-vault]"));
    assert!(render_agy.contains("mcpServers"));

    let parsed_plain: toml_edit::DocumentMut = render_codex_toml(&rs_plain).parse().unwrap();
    assert_eq!(
        parsed_plain["mcp_servers"]["my.dotted"]["command"].as_str(),
        Some("qmd")
    );

    assert!(!rs_apply_all.is_empty());
    assert!(!rs_apply_warns_all.is_empty());
    assert!(rs_apply_agy.is_empty());
    assert!(!rs_apply_warns_agy.is_empty());
    assert!(!rs_rm_all.is_empty());
    assert!(rs_rm_warns.is_empty());
    assert!(rs_rm_agy.is_empty());
    assert!(!rs_rm_warns_agy.is_empty());

    assert!(!rs_win_fmt.is_empty() && !rs_posix_fmt.is_empty());
    assert_eq!(
        format_command_windows(&["prog".into(), "a b".into(), "c\"d".into()]),
        r#"prog "a b" c\"d"#
    );
    assert_eq!(
        format_command_posix(&["prog".into(), "a b".into(), "it's".into()]),
        r#"prog 'a b' 'it'"'"'s'"#
    );

    let _ = fs::remove_dir_all(&sb);
}
