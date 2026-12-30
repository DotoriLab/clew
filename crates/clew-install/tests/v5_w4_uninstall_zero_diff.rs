#![forbid(unsafe_code)]
//! V5 Wave 4 독립 리뷰 `[중대 T3-1]`:
//! T3 전체 구성(에이전트 3종 + Orca 프로필 3곳 + MCP 3곳 + 네이티브 바이너리 4개 + 샌드박스 사용자 PATH)을
//! 임시 HOME에 시드하고 `install_at` + `add_to_path_at` 뒤 등급 2 `Approval` 대역으로 Rust `uninstall_at`을 실행해
//! 설치 전 상태 대비 **비-`.clew` 전체 트리 바이트 차이 0** · `*.clew-bak` 0건 · 바이너리 4개 및 `bin` 삭제 ·
//! 샌드박스 사용자 PATH 원복을 검증한다 (실제 `HKCU\Environment\Path` 접근 0건).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    exe_name, global_instruction_file_at, hook_settings_file_at, orca_profiles_root_at,
};
use clew_contracts::{sha256_hex, AgentId, Approval, ApprovalMethod, ApprovalTier, InstallMode};
use clew_install::{
    add_to_path_at, install_at, planned_agents_at, resolve_user_path_backend_for, uninstall_at,
    InstallOptions,
};
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use clew_kernel::settings_edit::is_clew_command;
use clew_platform::{os_temp_candidates, real_account_home};

#[allow(clippy::disallowed_methods)]
fn mint_test_approval(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T17:00:00Z").unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v5w4-t3r-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn write_file_p(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

/// `.clew` 내부 상태(`profile/`, `backup/`, `runtime.json`, `audit/` 등)를 제외한 `home` 전체 파일 바이트 스냅샷.
fn snapshot_non_clew_tree(home: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, cur: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(cur) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let rel = p.strip_prefix(root).unwrap();
            let first = rel
                .components()
                .next()
                .and_then(|c| c.as_os_str().to_str())
                .unwrap_or("");
            if first == ".clew" {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out);
            } else if p.is_file() {
                let posix = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(posix, fs::read(&p).unwrap());
            }
        }
    }
    let mut snap = BTreeMap::new();
    walk(home, home, &mut snap);
    snap
}

fn collect_clew_bak_files(root: &Path) -> Vec<PathBuf> {
    fn walk(cur: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(cur) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".clew-bak"))
            {
                out.push(p);
            }
        }
    }
    let mut found = Vec::new();
    walk(root, &mut found);
    found
}

#[test]
fn rust_uninstall_at_restores_full_t3_three_agents_three_orca_three_mcp_and_four_binaries_with_zero_diff(
) {
    let sb = make_temp_sandbox("full-zero-diff");
    let home = sb.join("home");
    let local_data = sb.join("appdata_local").join("clew");
    let prev_live_dir = sb.join("prev-live-v5");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local_data).unwrap();
    fs::create_dir_all(&prev_live_dir).unwrap();

    // 1. 에이전트 3종 초기 설정 시드 (UTF-8 BOM · CRLF · 기존 사용자 훅 포함)
    write_file_p(
        &global_instruction_file_at(&home, AgentId::Claude),
        "# 사용자 기존 메모\r\n보존 확인\r\n".as_bytes(),
    );
    write_file_p(
        &hook_settings_file_at(&home, AgentId::Claude),
        b"\xef\xbb\xbf{\r\n  \"hooks\": {\r\n    \"PreToolUse\": [\r\n      {\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"my-user-linter\"}]}\r\n    ]\r\n  }\r\n}\r\n",
    );
    write_file_p(
        &global_instruction_file_at(&home, AgentId::Codex),
        "# 사용자 Codex 규칙\n".as_bytes(),
    );
    write_file_p(
        &hook_settings_file_at(&home, AgentId::Codex),
        b"{\"trust\": {\"ok\": true}, \"hooks\": {}}\n",
    );
    write_file_p(
        &global_instruction_file_at(&home, AgentId::Antigravity),
        "# 사용자 Gemini 규칙\n".as_bytes(),
    );
    write_file_p(
        &hook_settings_file_at(&home, AgentId::Antigravity),
        b"{\"trustedWorkspaces\": [\"D:/work\"]}\n",
    );

    // 2. Orca 프로필 3곳(`p1`, `p2`, `p3`) 시드
    let orca_root = orca_profiles_root_at(&home).expect("orca root");
    let p1 = orca_root.join("p1").join("home").join("settings.json");
    let p2 = orca_root.join("p2").join("home").join("settings.json");
    let p3 = orca_root.join("p3").join("home").join("settings.json");
    write_file_p(
        &p1,
        b"{\r\n  \"env\": {\"KEEP\": \"1\"},\r\n  \"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"orca-p1-user\"}]}]}\r\n}\r\n",
    );
    write_file_p(
        &p2,
        b"{\"hooks\": {\"UserPromptSubmit\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"orca-p2-user\"}]}]}}\n",
    );
    write_file_p(
        &p3,
        b"{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"orca-p3-user\"}]}]}}\n",
    );

    // 3. MCP 3곳(`.gemini/config/mcp_config.json`, `.claude.json`, `.codex/config.toml`) 시드
    let live_old_sh = prev_live_dir.join(exe_name("clew-sh"));
    write_file_p(
        &live_old_sh,
        if cfg!(windows) {
            b"MZ-prev-clew-sh"
        } else {
            b"#!/bin/sh\nexit 0\n"
        },
    );
    write_file_p(
        &home.join(".gemini").join("config").join("mcp_config.json"),
        b"\xef\xbb\xbf{\r\n  \"mcpServers\": {\r\n    \"keep-srv\": {\"command\": \"npx\"}\r\n  }\r\n}\r\n",
    );
    let claude_mcp = serde_json::to_string(&serde_json::json!({
        "theme": "dark",
        "mcpServers": {
            "clew-sh": {
                "command": live_old_sh.to_string_lossy(),
                "args": ["mcp"]
            }
        }
    }))
    .unwrap()
        + "\n";
    write_file_p(&home.join(".claude.json"), claude_mcp.as_bytes());
    write_file_p(
        &home.join(".codex").join("config.toml"),
        b"# user header\r\nmodel = \"gpt-5\"\r\n",
    );

    let before_snapshot = snapshot_non_clew_tree(&home);

    // 4. `xtask install` 상당의 바이너리 4개 + runtime.json(install_mode=local, bin_hashes) + 샌드박스 PATH 시드
    let bin_dir = home.join(".clew").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let mut bin_hashes = BTreeMap::new();
    for stem in ["clew-hook", "clew-sh", "clew", "clew-ui"] {
        let bytes = format!("native-{stem}-v5-t3").into_bytes();
        bin_hashes.insert(stem.to_string(), sha256_hex(&bytes));
        write_file_p(&bin_dir.join(exe_name(stem)), &bytes);
    }
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    rt.install_mode = Some(InstallMode::Local);
    rt.bin_hashes = Some(bin_hashes);
    save_runtime_at_unlocked(&rt_path, &rt).unwrap();

    let user_path_file = home.join(".clew").join("_sandbox_user_path.txt");
    let initial_path = if cfg!(windows) {
        "C:\\tools;\n"
    } else {
        "/usr/local/bin\n"
    };
    write_file_p(&user_path_file, initial_path.as_bytes());
    let mut path_backend =
        resolve_user_path_backend_for(&home, Some(&user_path_file.to_string_lossy()));

    // 5. Rust `install_at` + `add_to_path_at` 실행 및 설치 반영 확인
    let repo = repo_root();
    let (agents, _) = planned_agents_at(&home, Some(&repo)).unwrap();
    assert_eq!(agents.len(), 3);
    let init_approval = mint_test_approval(
        ApprovalTier::Tier1,
        "init_first_install",
        ApprovalMethod::TestAuto,
    );
    let opts = InstallOptions {
        agents,
        orca: false,
        orca_vault: None,
        with_extras: Vec::new(),
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&init_approval),
        first_install: true,
        bin_src_dir: None,
        env_bin_src_dir: None,
        dev_repo_root: Some(repo),
        cmd_prefix_override: None,
        orca_profiles_override: None,
        local_data_dir: local_data.clone(),
        test_now: Some("2026-12-28T17:00:00Z".into()),
    };
    let inst_out = install_at(&home, &opts, path_backend.as_mut()).unwrap();
    assert!(!inst_out.sync_deferred);
    let added_path = add_to_path_at(&home, path_backend.as_mut()).unwrap();
    if cfg!(windows) {
        assert!(added_path);
    }

    for a in AgentId::ALL {
        let md = fs::read_to_string(global_instruction_file_at(&home, a)).unwrap();
        assert!(md.contains("<!-- BEGIN CLEW -->"), "{a:?}");
    }
    for orca_p in [&p1, &p2, &p3] {
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(orca_p).unwrap()).unwrap();
        let has_clew = parsed["hooks"]["PreToolUse"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["hooks"].as_array().into_iter().flatten())
            .filter_map(|h| h["command"].as_str())
            .any(is_clew_command);
        assert!(has_clew, "Orca 프로필 동기화 누락: {}", orca_p.display());
    }
    assert_ne!(snapshot_non_clew_tree(&home), before_snapshot);

    // 6. 등급 2 `Approval` 대역으로 Rust `uninstall_at` 실행 -> 차이 0 검증
    let uninstall_approval =
        mint_test_approval(ApprovalTier::Tier2, "uninstall", ApprovalMethod::OsAuth);
    let un_out = uninstall_at(
        &home,
        &local_data,
        None,
        &uninstall_approval,
        path_backend.as_mut(),
        Some("2026-12-28T17:05:00Z"),
    )
    .unwrap();
    assert!(un_out.errors.is_empty(), "errors={:?}", un_out.errors);

    let after_snapshot = snapshot_non_clew_tree(&home);
    assert_eq!(
        after_snapshot, before_snapshot,
        "Rust uninstall_at 후 에이전트 3종 · Orca 프로필 3곳 · MCP 3곳 전체 트리가 설치 전 바이트와 100% 일치해야 함 (차이 0)"
    );
    assert!(
        collect_clew_bak_files(&home).is_empty(),
        "제거 후 *.clew-bak 잔여 파일이 0개여야 함"
    );
    assert!(
        !bin_dir.exists(),
        "4개 바이너리 모두 제거 후 ~/.clew/bin 폴더가 삭제되어야 함"
    );
    if cfg!(windows) {
        assert_eq!(fs::read_to_string(&user_path_file).unwrap(), initial_path);
    }

    let _ = fs::remove_dir_all(&sb);
}
