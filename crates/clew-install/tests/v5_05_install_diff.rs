//! V5-05 · V7-02 `clew-install` (`install_at` · `uninstall_at` · `add_to_path_at` · `rollback_path_and_shim_at`)
//! 가짜 `UserPathBackend` 격리 순수 Rust 자기완결 회귀 시험 (`HKCU\Environment\Path` 접근 0건).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{exe_name, global_instruction_file_at, hook_settings_file_at};
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_install::{
    add_to_path_at, install_at, planned_agents_at, rollback_path_and_shim_at, run_file_at,
    shim_file_at, uninstall_at, FakeUserPathBackend, InstallOptions, REG_EXPAND_SZ_KIND,
};
use clew_kernel::runtime::read_runtime_at;
use clew_platform::{os_temp_candidates, real_account_home};

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v505-inst-{tag}-{}", std::process::id()));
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

#[test]
fn install_native_upgrade_from_legacy_shim_rollback_and_uninstall_preserve_user_bytes() {
    let sb = make_temp_sandbox("lifecycle");
    let rs_home = sb.join("rs_home");
    let rs_local = sb.join("rs_local").join("clew");
    let bin_src = sb.join("bin_src");
    let old_sh_dir = sb.join("old_mcp_bin");
    for d in [&rs_home, &rs_local, &bin_src, &old_sh_dir] {
        fs::create_dir_all(d).unwrap();
    }

    let old_sh = old_sh_dir.join(exe_name("clew-sh"));
    fs::write(&old_sh, b"old-clew-sh-bin").unwrap();
    for stem in ["clew-hook", "clew-sh", "clew"] {
        fs::write(
            bin_src.join(exe_name(stem)),
            format!("native-{stem}-v7").as_bytes(),
        )
        .unwrap();
    }

    let init_claude_cfg = "\u{feff}{\r\n  \"permissions\": {\"allow\": [\"Read\"]}\r\n}\r\n";
    let init_codex_cfg = "{\"trust\": {\"ok\": true}, \"hooks\": {}}\n";
    let init_agy_cfg = "{\n  \"trustedWorkspaces\": [\"D:\\\\work\"]\n}\n";
    let init_claude_md = "# 내 Claude 규칙\r\n보존 줄\r\n";
    let init_mcp_json = format!(
        "{{\n  \"mcpServers\": {{\n    \"clew-sh\": {{\n      \"command\": {},\n      \"args\": [\"mcp\"]\n    }}\n  }}\n}}\n",
        serde_json::to_string(&old_sh.to_string_lossy()).unwrap()
    );

    for agent in AgentId::ALL {
        let s = hook_settings_file_at(&rs_home, agent);
        fs::create_dir_all(s.parent().unwrap()).unwrap();
    }
    fs::write(
        hook_settings_file_at(&rs_home, AgentId::Claude),
        init_claude_cfg,
    )
    .unwrap();
    fs::write(
        hook_settings_file_at(&rs_home, AgentId::Codex),
        init_codex_cfg,
    )
    .unwrap();
    fs::write(
        hook_settings_file_at(&rs_home, AgentId::Antigravity),
        init_agy_cfg,
    )
    .unwrap();
    fs::write(
        global_instruction_file_at(&rs_home, AgentId::Claude),
        init_claude_md,
    )
    .unwrap();
    fs::write(rs_home.join(".claude.json"), &init_mcp_json).unwrap();

    // 구 V3 Python shim(`clew.cmd`/`clew` + `run.py`) 및 구 `runtime.json`(`"python"` 포함) 시드
    let sfile = shim_file_at(&rs_home);
    let rfile = run_file_at(&rs_home);
    fs::create_dir_all(sfile.parent().unwrap()).unwrap();
    let legacy_shim: &[u8] = if cfg!(windows) {
        b"@echo off\r\nrem clew-shim\r\nsetlocal\r\nset \"NoDefaultCurrentDirectoryInExePath=1\"\r\npy -3 -P -X utf8 \"%~dp0run.py\" %* && ((goto) 2>nul & cmd /c exit 0) || ((goto) 2>nul & cmd /c exit 1)\r\n"
    } else {
        b"#!/bin/sh\n# clew-shim\nPYTHONPATH='/repo' exec python3 -P -X utf8 -m clew \"$@\"\n"
    };
    let legacy_run = b"# clew-run\nimport runpy\nimport sys\n\nsys.path.insert(0, '/repo')\nrunpy.run_module(\"clew\", run_name=\"__main__\", alter_sys=True)\n";
    fs::write(&sfile, legacy_shim).unwrap();
    fs::write(&rfile, legacy_run).unwrap();
    fs::create_dir_all(rs_home.join(".clew")).unwrap();
    fs::write(
        rs_home.join(".clew").join("runtime.json"),
        r#"{"python":"C:/legacy/python.exe","path_added":true}"#,
    )
    .unwrap();

    let repo = repo_root();
    let (planned, added) = planned_agents_at(&rs_home, Some(&repo)).unwrap();
    assert_eq!(planned.len(), 3);
    assert!(added.is_empty());

    let initial_bin_dir = rs_home
        .join(".clew")
        .join("bin")
        .to_string_lossy()
        .into_owned();
    let mut fake_path =
        FakeUserPathBackend::new(format!(r"C:\tools;{initial_bin_dir}"), REG_EXPAND_SZ_KIND);
    let tier1 = test_mint(
        ApprovalTier::Tier1,
        "init_first_install",
        ApprovalMethod::AssumeYes,
    );

    // 0) 네이티브 실행 파일(원본·설치본)이 모두 없으면 파일 쓰기 전에 거부하고 구 Python shim을 보존해야 함(리뷰 중대 A)
    let opts_missing_bins = InstallOptions {
        agents: planned.clone(),
        orca: true,
        orca_vault: None,
        with_extras: Vec::new(),
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&tier1),
        first_install: true,
        bin_src_dir: None,
        env_bin_src_dir: None,
        dev_repo_root: Some(repo.clone()),
        cmd_prefix_override: None,
        orca_profiles_override: Some(Vec::new()),
        local_data_dir: rs_local.clone(),
        test_now: Some("2026-12-28T00:00:00Z".to_string()),
    };
    let mut untouched_path = FakeUserPathBackend::new(fake_path.value.clone(), REG_EXPAND_SZ_KIND);
    let err_missing = install_at(&rs_home, &opts_missing_bins, &mut untouched_path)
        .expect_err("네이티브 실행 파일 부재 시 설치를 선행 거부해야 함");
    assert!(
        err_missing.contains("cargo xtask install"),
        "cargo xtask install 복구 안내가 포함되어야 함: {err_missing}"
    );
    assert!(sfile.is_file(), "거부 시 구 Python shim은 보존되어야 함");
    assert!(rfile.is_file(), "거부 시 구 run.py는 보존되어야 함");
    assert!(
        !rs_home.join(".clew").join("profile").exists(),
        "거부 시 profile/ 저장소가 생성되면 안 됨"
    );

    // 1) 구 Python shim 상태에서 순수 Rust 네이티브 설치 -> 스냅샷 백업 후 구 shim 철거 및 python 키 제거 확인
    let opts_native = InstallOptions {
        agents: planned,
        orca: true,
        orca_vault: None,
        with_extras: vec!["agents".to_string(), "reply-guard".to_string()],
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&tier1),
        first_install: true,
        bin_src_dir: Some(bin_src),
        env_bin_src_dir: None,
        dev_repo_root: Some(repo),
        cmd_prefix_override: None,
        orca_profiles_override: Some(Vec::new()),
        local_data_dir: rs_local.clone(),
        test_now: Some("2026-12-28T00:00:00Z".to_string()),
    };
    let out_native = install_at(&rs_home, &opts_native, &mut fake_path).unwrap();
    assert!(!out_native.sync_deferred);
    assert!(
        !rfile.exists(),
        "구 run.py는 네이티브 설치 시 철거되어야 함"
    );
    if cfg!(windows) {
        assert!(
            !sfile.exists(),
            "구 clew.cmd는 네이티브 설치 시 철거되어야 함"
        );
    }
    let rt_after = read_runtime_at(&rs_home.join(".clew").join("runtime.json"));
    assert!(
        !rt_after.extra.contains_key("python"),
        "재설치 시 옛 runtime.json의 python 키가 정리되어야 함"
    );

    // 제3자 PATH 항목 추가 후 롤백 시 제3자 경로 보존 + 구 스냅샷 복원 확인
    if cfg!(windows) {
        fake_path.value = format!("{};D:\\third-party\\bin", fake_path.value);
        let (rolled_val, _) = rollback_path_and_shim_at(&rs_home, None, &mut fake_path).unwrap();
        assert!(rolled_val.contains(r"D:\third-party\bin"));
        assert!(rolled_val.contains(".clew\\bin"));
        assert!(sfile.is_file());
        assert!(rfile.is_file());
        assert!(!rs_home.join(".clew").join("bin").join("clew.exe").exists());
    }

    // 다시 네이티브로 재설치 후 BOM · CRLF · 고정 진입점 훅 반영 확인
    let mut opts_reinstall = opts_native.clone();
    opts_reinstall.first_install = false;
    let _ = install_at(&rs_home, &opts_reinstall, &mut fake_path).unwrap();
    if cfg!(windows) {
        let _ = add_to_path_at(&rs_home, &mut fake_path).unwrap();
    }

    let claude_installed = fs::read(hook_settings_file_at(&rs_home, AgentId::Claude)).unwrap();
    assert!(claude_installed.starts_with(b"\xef\xbb\xbf"));
    assert!(claude_installed.windows(2).any(|w| w == b"\r\n"));
    assert!(String::from_utf8_lossy(&claude_installed).contains("clew-hook"));

    // 1b) `--without` 선택 기능 해제는 임시 HOME에서도 등급 2 Approval 없이는 거부된다.
    let mut opts_without_unapproved = opts_reinstall.clone();
    opts_without_unapproved.without_extras = vec!["reply-guard".to_string()];
    opts_without_unapproved.approval = None;
    assert!(install_at(&rs_home, &opts_without_unapproved, &mut fake_path).is_err());
    opts_without_unapproved.approval = Some(&tier1);
    assert!(install_at(&rs_home, &opts_without_unapproved, &mut fake_path).is_err());

    // 1c) uninstall_at 역시 등급 1 Approval은 거부하고 등급 2 Approval만 허용한다.
    let tier2_un = test_mint(ApprovalTier::Tier2, "uninstall", ApprovalMethod::OsAuth);
    assert!(uninstall_at(
        &rs_home,
        &rs_local,
        Some(&[]),
        &tier1,
        &mut fake_path,
        Some("2026-12-28T00:00:00Z"),
    )
    .is_err());

    // 2) PATH 쓰기 실패 주입 시 uninstall이 제거한 바이너리를 되살려 재시도 가능 상태를 유지하는지 검증
    fake_path.fail_write = true;
    let failed_un = uninstall_at(
        &rs_home,
        &rs_local,
        Some(&[]),
        &tier2_un,
        &mut fake_path,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    if cfg!(windows) {
        assert!(!failed_un.errors.is_empty());
        assert!(rs_home
            .join(".clew")
            .join("bin")
            .join(exe_name("clew"))
            .is_file());
    }

    // 3) 정상 uninstall 후 사용자 원본 바이트 100% 복원 확인
    fake_path.fail_write = false;
    let ok_un = uninstall_at(
        &rs_home,
        &rs_local,
        Some(&[]),
        &tier2_un,
        &mut fake_path,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert!(
        ok_un.errors.is_empty(),
        "uninstall 오류: {:?}",
        ok_un.errors
    );

    assert_eq!(
        fs::read_to_string(hook_settings_file_at(&rs_home, AgentId::Claude)).unwrap(),
        init_claude_cfg
    );
    assert_eq!(
        fs::read_to_string(hook_settings_file_at(&rs_home, AgentId::Codex)).unwrap(),
        init_codex_cfg
    );
    assert_eq!(
        fs::read_to_string(hook_settings_file_at(&rs_home, AgentId::Antigravity)).unwrap(),
        init_agy_cfg
    );
    assert_eq!(
        fs::read_to_string(global_instruction_file_at(&rs_home, AgentId::Claude)).unwrap(),
        init_claude_md
    );
    assert!(!global_instruction_file_at(&rs_home, AgentId::Codex).exists());
    assert!(!global_instruction_file_at(&rs_home, AgentId::Antigravity).exists());
    assert_eq!(
        fs::read_to_string(rs_home.join(".claude.json")).unwrap(),
        init_mcp_json
    );
    if cfg!(windows) {
        assert!(!fake_path.value.contains(".clew\\bin"));
        assert!(fake_path.value.contains(r"D:\third-party\bin"));
    }

    let _ = fs::remove_dir_all(&sb);
}
