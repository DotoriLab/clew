//! V5-04 · V7-02 쓰기 커널 `settings_edit` 순수 Rust 자기완결 회귀 시험
//! (3대 에이전트 · 빈 파일 · 손상 JSON · 기존 외부 훅 보존 · 한글/UTF-8 · BOM · CRLF · MCP · 링크 거부).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
#[cfg(windows)]
use std::process::Command;

use clew_contracts::serde_json::{json, Value};
use clew_kernel::settings_edit::{
    add_hook_entry, install_hook_entries_file, is_clew_command, plan_install_entries,
    plan_json_mcp_command, plan_remove_json_mcp_server, plan_remove_toml_mcp_server,
    plan_rewrite_hook_commands, plan_toml_mcp_command, read_json_mcp_command,
    read_toml_mcp_command, remove_hooks_text, uninstall_hooks_file, SettingsEditError,
};
use clew_platform::{os_temp_candidates, real_account_home};

type HookEntrySpec = (Vec<String>, Value);
type RustCase = (PathBuf, &'static str, Vec<HookEntrySpec>, bool);

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v504-diff-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn settings_edit_preserves_bom_crlf_user_hooks_and_edits_3_agents_and_mcp_formats() {
    let sb = make_sandbox("settings");

    // 1) is_clew_command 경계 대조 (`grep -v clew-hook log` 오탐 방지 포함)
    assert!(!is_clew_command("grep -v clew-hook log"));
    assert!(!is_clew_command("my-clew-hooks/run.sh claude turn_start"));
    assert!(is_clew_command(r#""/bin/clew-hook" claude pre_tool"#));

    let cmd_prefix = "C:\\Windows\\System32\\cmd.exe /d /c";
    let claude_cmd = r#""D:\bin\clew-hook.exe" claude pre_tool"#;
    let codex_cmd = format!(r#"{cmd_prefix} ""D:\bin\clew-hook.exe" codex pre_tool""#);
    let agy_stop_cmd = format!(r#"{cmd_prefix} ""D:\bin\clew-hook.exe" antigravity turn_end""#);
    let agy_pre_cmd = format!(r#"{cmd_prefix} ""D:\bin\clew-hook.exe" antigravity pre_tool""#);

    let claude_elem = json!({
        "matcher": "Agent|Task|Bash|PowerShell",
        "hooks": [{ "type": "command", "command": claude_cmd, "timeout": 10 }]
    });
    let codex_elem = json!({
        "matcher": "Agent|spawn_agent|Bash",
        "hooks": [{ "type": "command", "command": codex_cmd, "timeout": 10 }]
    });
    let agy_flat_elem = json!({
        "type": "command",
        "command": agy_stop_cmd,
        "timeout": 10
    });
    let agy_nested_elem = json!({
        "matcher": "run_command",
        "hooks": [{ "type": "command", "command": agy_pre_cmd, "timeout": 10 }]
    });

    let initial_docs: Vec<(&'static str, &str)> = vec![
        ("empty_obj", "{}\n"),
        (
            "crlf_formatted_external_hooks",
            "\u{feff}{\r\n  \"permissions\": {\r\n    \"allow\": [\"Read\"]\r\n  },\r\n  \"hooks\": {\r\n    \"PreToolUse\": [\r\n      {\r\n        \"matcher\": \"Bash\",\r\n        \"hooks\": [\r\n          {\"type\": \"command\", \"command\": \"my-user-guard --한글\"}\r\n        ]\r\n      }\r\n    ]\r\n  }\r\n}\r\n",
        ),
        (
            "agy_existing_orca_group",
            "{\n  \"orca\": {\n    \"PreToolUse\": [{\"hooks\": [{\"command\": \"orca-guard\"}]}]\n  }\n}\n",
        ),
        (
            "hollow_clew_hook",
            "{\n  \"keep\": \"한글\",\n  \"clew-hook\": {\n    \"Stop\": [],\n    \"PreToolUse\": []\n  }\n}\n",
        ),
        ("corrupt_json", "{ broken json "),
        ("array_not_object", "[1, 2, 3]\n"),
    ];

    let agent_configs = [
        (
            "claude",
            vec![(
                vec!["hooks".to_string(), "PreToolUse".to_string()],
                claude_elem,
            )],
        ),
        (
            "codex",
            vec![(
                vec!["hooks".to_string(), "PreToolUse".to_string()],
                codex_elem,
            )],
        ),
        (
            "antigravity",
            vec![
                (
                    vec!["clew-hook".to_string(), "Stop".to_string()],
                    agy_flat_elem,
                ),
                (
                    vec!["clew-hook".to_string(), "PreToolUse".to_string()],
                    agy_nested_elem,
                ),
            ],
        ),
    ];

    let mut rust_files: Vec<RustCase> = Vec::new();
    for (a_idx, (_agent_name, entries_meta)) in agent_configs.iter().enumerate() {
        let rs_missing = sb.join(format!("rs_missing_{a_idx}.json"));
        rust_files.push((rs_missing, "missing_file", entries_meta.clone(), false));

        for (d_idx, (doc_label, doc_text)) in initial_docs.iter().enumerate() {
            let rs_f = sb.join(format!("rs_{a_idx}_{d_idx}.json"));
            fs::write(&rs_f, doc_text.as_bytes()).unwrap();
            rust_files.push((rs_f, doc_label, entries_meta.clone(), true));
        }
    }

    for (rs_path, label, rs_entries, existed_before) in &rust_files {
        let orig_bytes = existed_before.then(|| fs::read(rs_path).unwrap());
        let is_bad = matches!(*label, "corrupt_json" | "array_not_object");

        match plan_install_entries(rs_path, rs_entries) {
            Err(_) => {
                assert!(is_bad, "정상 문서에서 실패함 ({label})");
                if let Some(orig) = orig_bytes {
                    assert_eq!(fs::read(rs_path).unwrap(), orig, "오류 시 원본 무변경 보장");
                }
            }
            Ok(planned) => {
                assert!(!is_bad, "손상 JSON에서 성공함 ({label})");
                let planned_bytes = planned.expect("첫 설치는 변경 바이트를 생성해야 함");
                if let Some(orig) = &orig_bytes {
                    assert_eq!(
                        planned_bytes.starts_with(b"\xef\xbb\xbf"),
                        orig.starts_with(b"\xef\xbb\xbf"),
                        "BOM 유무 보존 실패 ({label})"
                    );
                    if orig.windows(2).any(|w| w == b"\r\n") {
                        assert!(
                            planned_bytes.windows(2).any(|w| w == b"\r\n"),
                            "CRLF 보존 실패 ({label})"
                        );
                    }
                }
                let _ = install_hook_entries_file(rs_path, rs_entries, true).unwrap();
                assert_eq!(fs::read(rs_path).unwrap(), planned_bytes);
                assert_eq!(plan_install_entries(rs_path, rs_entries).unwrap(), None);

                let (changed_un, _warns) = uninstall_hooks_file(rs_path, true).unwrap();
                assert!(changed_un, "설치된 clew 훅은 제거되어야 함 ({label})");
                if rs_path.exists() {
                    let after_txt = fs::read_to_string(rs_path).unwrap();
                    assert!(
                        !after_txt.contains("clew-hook.exe"),
                        "제거 후 clew-hook 실행 경로가 남으면 안 됨 ({label}): {after_txt}"
                    );
                    if *label == "crlf_formatted_external_hooks" {
                        assert!(after_txt.contains("my-user-guard --한글"));
                        assert!(fs::read(rs_path).unwrap().starts_with(b"\xef\xbb\xbf"));
                    } else if *label == "agy_existing_orca_group" {
                        assert!(after_txt.contains("orca-guard"));
                    } else if *label == "hollow_clew_hook" {
                        assert!(after_txt.contains("\"keep\": \"한글\""));
                    }
                }
            }
        }
    }

    // 2) JSON MCP · TOML MCP 바이트 보존 및 서버 교체·삭제 검증
    let mcp_json_raw = "\u{feff}{\r\n  \"other\": \"보존\",\r\n  \"mcpServers\": {\r\n    \"keep\": {\"command\": \"npx\"},\r\n    \"clew-sh\": {\r\n      \"command\": \"D:\\\\old\\\\clew-sh.exe\",\r\n      \"args\": [\"mcp\"]\r\n    }\r\n  }\r\n}\r\n";
    let mcp_toml_raw = "# 사용자 주석 보존\r\nmodel = \"gpt-5\"\r\n\r\n[mcp_servers.clew-sh]\r\ncommand = 'D:\\old\\clew-sh.exe' # 인라인 주석\r\nargs = [\"mcp\"]\r\n\r\n[mcp_servers.other]\r\ncommand = \"other-bin\"\r\n";
    let rs_mj = sb.join("rs_mcp.json");
    let rs_mt = sb.join("rs_config.toml");
    fs::write(&rs_mj, mcp_json_raw.as_bytes()).unwrap();
    fs::write(&rs_mt, mcp_toml_raw.as_bytes()).unwrap();

    let new_sh = r"D:\sandbox-home\.clew\bin\clew-sh.exe";
    let rs_mj_rewritten = plan_json_mcp_command(&rs_mj, "clew-sh", new_sh)
        .unwrap()
        .unwrap();
    assert!(rs_mj_rewritten.starts_with(b"\xef\xbb\xbf"));
    assert!(rs_mj_rewritten.windows(2).any(|w| w == b"\r\n"));
    let mj_rw_path = sb.join("rs_mcp_rw.json");
    fs::write(&mj_rw_path, &rs_mj_rewritten).unwrap();
    assert_eq!(
        read_json_mcp_command(&mj_rw_path, "clew-sh").as_deref(),
        Some(new_sh)
    );

    let rs_mj_removed = plan_remove_json_mcp_server(&rs_mj, "clew-sh")
        .unwrap()
        .unwrap();
    let mj_rm_str = String::from_utf8(rs_mj_removed).unwrap();
    assert!(mj_rm_str.contains("\"other\": \"보존\""));
    assert!(mj_rm_str.contains("\"keep\": {\"command\": \"npx\"}"));
    assert!(!mj_rm_str.contains("clew-sh"));

    let rs_mt_rewritten = plan_toml_mcp_command(&rs_mt, "clew-sh", new_sh)
        .unwrap()
        .unwrap();
    let mt_rw_str = String::from_utf8(rs_mt_rewritten.clone()).unwrap();
    assert!(mt_rw_str.contains("# 사용자 주석 보존\r\n"));
    assert!(mt_rw_str.contains("# 인라인 주석"));
    let mt_rw_path = sb.join("rs_config_rw.toml");
    fs::write(&mt_rw_path, &rs_mt_rewritten).unwrap();
    assert_eq!(
        read_toml_mcp_command(&mt_rw_path, "clew-sh").as_deref(),
        Some(new_sh)
    );

    let rs_mt_removed = plan_remove_toml_mcp_server(&rs_mt, "clew-sh")
        .unwrap()
        .unwrap();
    let mt_rm_str = String::from_utf8(rs_mt_removed).unwrap();
    assert!(mt_rm_str.contains("# 사용자 주석 보존\r\n"));
    assert!(mt_rm_str.contains("[mcp_servers.other]"));
    assert!(!mt_rm_str.contains("clew-sh"));

    // 3) Orca 프로필 제자리 치환 + 정션/링크 거부 검증
    let orca_cfg = sb.join("orca_settings.json");
    fs::write(
        &orca_cfg,
        r#"{"theme":"dark","hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"C:/py.exe\" -I -X utf8 \"D:/repo/clew-hook.py\" claude turn_end","timeout":10}]}]}}"#,
    )
    .unwrap();
    let mut native_kinds = BTreeMap::new();
    native_kinds.insert("Stop".to_string(), "turn_end".to_string());
    let rewritten_orca = plan_rewrite_hook_commands(
        &orca_cfg,
        |kind| format!("\"D:/bin/clew-hook.exe\" claude {kind}"),
        Some(&native_kinds),
    )
    .unwrap()
    .unwrap();
    let rewritten_str = String::from_utf8(rewritten_orca).unwrap();
    assert!(rewritten_str.contains(r#"\"D:/bin/clew-hook.exe\" claude turn_end"#));
    assert!(rewritten_str.starts_with(r#"{"theme":"dark","#));

    let real_dir = sb.join("real_dir");
    let link_dir = sb.join("link_dir");
    fs::create_dir_all(&real_dir).unwrap();
    #[cfg(windows)]
    let linked = Command::new("cmd")
        .args([
            "/d",
            "/c",
            "mklink",
            "/J",
            &link_dir.to_string_lossy(),
            &real_dir.to_string_lossy(),
        ])
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&real_dir, &link_dir).is_ok();
    if linked {
        let linked_settings = link_dir.join("settings.json");
        assert!(matches!(
            plan_install_entries(&linked_settings, &[]),
            Err(SettingsEditError::Linked(_))
        ));
    }

    let _ = add_hook_entry("{}", &["hooks", "Stop"], &json!({"hooks": []})).unwrap();
    let _ = remove_hooks_text("{}").unwrap();

    let _ = fs::remove_dir_all(&sb);
}
