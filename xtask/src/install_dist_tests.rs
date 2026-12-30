//! V5-13 `cargo xtask install` · `install --dev` · `dist` 임시 HOME 단위·통합 시험.

use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{sha256_hex, Approval, ApprovalMethod, ApprovalTier, InstallMode};
use clew_kernel::runtime::read_runtime_at;

use crate::dist::{
    dist_bundle_archive_name, dist_gui_asset_name, execute_dist_with_version_at, parse_dist_args,
    verify_dist_bundle_at, DIST_MANIFEST_NAME, DIST_SHA256SUMS_NAME,
};
use crate::install::{
    bin_filename, execute_install_at, parse_install_args, resolve_four_binaries_in_dirs,
    DevInstallAuthorizer, INSTALL_BIN_ORDER,
};
use crate::layers_input::workspace_root;

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

struct MockAuthorizer {
    result: Result<Approval, String>,
}

impl DevInstallAuthorizer for MockAuthorizer {
    fn authorize_dev_install(
        &mut self,
        _home: &Path,
        _repo_root: &Path,
    ) -> Result<Approval, String> {
        self.result.clone()
    }
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("clew-v513-xtask-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_fake_build_dir(dir: &Path, version_tag: &str) {
    fs::create_dir_all(dir).unwrap();
    for stem in INSTALL_BIN_ORDER {
        fs::write(
            dir.join(bin_filename(stem)),
            format!("fake-{stem}-{version_tag}").as_bytes(),
        )
        .unwrap();
    }
}

#[test]
fn xtask_install_reinstalls_over_old_bins_preserves_registrations_and_enforces_tier2_for_dev() {
    assert_eq!(
        INSTALL_BIN_ORDER,
        ["clew-hook", "clew-sh", "clew", "clew-ui"]
    );
    let parsed = parse_install_args(&[
        "--dev".to_string(),
        "--home=/tmp/h".to_string(),
        "--bin-dir".to_string(),
        "/tmp/b".to_string(),
    ])
    .unwrap();
    assert!(parsed.dev);
    assert_eq!(parsed.home, Some(PathBuf::from("/tmp/h")));
    assert_eq!(parsed.bin_dir, Some(PathBuf::from("/tmp/b")));

    let sb = make_temp_sandbox("install");
    let home = sb.join("home");
    let build_v1 = sb.join("build_v1");
    let build_v2 = sb.join("build_v2");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew")).unwrap();
    write_fake_build_dir(&build_v1, "v1");
    write_fake_build_dir(&build_v2, "v2");

    // 에이전트 설정과 runtime.json 기존 필드가 건드려지지 않는지 확인하기 위한 시드
    let claude_settings = home.join(".claude").join("settings.json");
    let claude_before = b"{\"hooks\":{\"Stop\":[]}}\n";
    fs::write(&claude_settings, claude_before).unwrap();
    fs::write(
        home.join(".clew").join("runtime.json"),
        r#"{"path_added":true,"future_key":"keep-me"}"#,
    )
    .unwrap();

    let root = workspace_root().expect("workspace root");

    // 1) `--dev` 무인 거부 대역 또는 등급 1 위조 승인은 파일 1개도 쓰기 전에 즉시 거부되어야 한다!
    let mut denied_auth = MockAuthorizer {
        result: Err("무인 환경에서 등급 2 동작(install_dev)을 진행할 수 없다".to_string()),
    };
    assert!(
        execute_install_at(&home, &root, Some(&build_v1), true, &mut denied_auth).is_err(),
        "무인 거부 시 --dev는 즉시 실패해야 함"
    );

    let mut tier1_auth = MockAuthorizer {
        result: Ok(test_mint(
            ApprovalTier::Tier1,
            "init",
            ApprovalMethod::Dialog,
        )),
    };
    assert!(
        execute_install_at(&home, &root, Some(&build_v1), true, &mut tier1_auth).is_err(),
        "--dev에 등급 1 승인은 거부되어야 함"
    );
    assert!(
        !home.join(".clew").join("bin").exists(),
        "승인 거부 시 .clew/bin에 어떤 파일도 놓이면 안 됨"
    );

    // 2) 일반 `xtask install` 초기 설치 (`install_mode == "local"`)
    let mut unused_auth = MockAuthorizer {
        result: Err("local 모드에서는 호출되면 안 됨".to_string()),
    };
    let out1 = execute_install_at(&home, &root, Some(&build_v1), false, &mut unused_auth).unwrap();
    assert_eq!(out1.install_mode, InstallMode::Local);
    assert_eq!(out1.written.len(), 4);

    let rt1 = read_runtime_at(&home.join(".clew").join("runtime.json"));
    assert_eq!(rt1.install_mode, Some(InstallMode::Local));
    assert_eq!(rt1.path_added, Some(true));
    assert_eq!(
        rt1.extra.get("future_key").and_then(|v| v.as_str()),
        Some("keep-me")
    );
    assert_eq!(fs::read(&claude_settings).unwrap(), claude_before);

    // 3) 옛 사본 + 잔여 `.old` 파일이 있는 상태에서 v2 빌드로 재설치 검증 (`bin/`에 옛 사본 존재 사례)
    let stale_old = home
        .join(".clew")
        .join("bin")
        .join(format!("{}.0.1.0-9999.old", bin_filename("clew-hook")));
    fs::write(&stale_old, b"stale-old-hook").unwrap();

    let out2 = execute_install_at(&home, &root, Some(&build_v2), false, &mut unused_auth).unwrap();
    assert_eq!(out2.written.len(), 4);
    assert!(
        !stale_old.exists(),
        "재설치 시 이전 실행의 잔여 .old 파일이 정리되어야 함"
    );
    for stem in INSTALL_BIN_ORDER {
        let installed = home.join(".clew").join("bin").join(bin_filename(stem));
        let expected_bytes = format!("fake-{stem}-v2").into_bytes();
        assert_eq!(fs::read(&installed).unwrap(), expected_bytes);
        assert_eq!(
            out2.bin_hashes.get(stem).map(String::as_str),
            Some(sha256_hex(&expected_bytes).as_str())
        );
    }

    // 동일 바이너리로 한 번 더 돌리면 멱등(갱신 0개)이어야 한다.
    let out_idem =
        execute_install_at(&home, &root, Some(&build_v2), false, &mut unused_auth).unwrap();
    assert!(out_idem.written.is_empty());

    // 4) 등급 2 `install_dev` 승인을 받은 `xtask install --dev`는 `install_mode: "dev"`와 `dev_repo_root`를 기록한다.
    let mut tier2_auth = MockAuthorizer {
        result: Ok(test_mint(
            ApprovalTier::Tier2,
            "install_dev",
            ApprovalMethod::OsAuth,
        )),
    };
    let out_dev = execute_install_at(&home, &root, Some(&build_v2), true, &mut tier2_auth).unwrap();
    assert_eq!(out_dev.install_mode, InstallMode::Dev);
    let rt_dev = read_runtime_at(&home.join(".clew").join("runtime.json"));
    assert_eq!(rt_dev.install_mode, Some(InstallMode::Dev));
    assert!(rt_dev.dev_repo_root.is_some());
    assert_eq!(fs::read(&claude_settings).unwrap(), claude_before);

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn xtask_dist_creates_slot_bundle_packs_archive_d8_gui_asset_and_detects_tampering() {
    let parsed =
        parse_dist_args(&["--version=2.0.0".to_string(), "--out=/tmp/out".to_string()]).unwrap();
    assert_eq!(parsed.version.as_deref(), Some("2.0.0"));
    assert_eq!(parsed.out_dir, Some(PathBuf::from("/tmp/out")));

    assert_eq!(dist_gui_asset_name("windows", "x86_64"), "clew-ui.exe");
    assert_eq!(
        dist_gui_asset_name("macos", "aarch64"),
        "clew-ui-macos-arm64"
    );
    assert_eq!(dist_gui_asset_name("linux", "x86_64"), "clew-ui-linux-x64");
    assert_eq!(
        dist_bundle_archive_name("windows", "x86_64"),
        "clew-windows-x86_64.zip"
    );
    assert_eq!(
        dist_bundle_archive_name("linux", "x86_64"),
        "clew-linux-x86_64.tar.gz"
    );

    let sb = make_temp_sandbox("dist");
    let build_dir = sb.join("build");
    let dist_dir = sb.join("dist_bundle");
    write_fake_build_dir(&build_dir, "release-v8");

    let root = workspace_root().expect("workspace root");
    let out =
        execute_dist_with_version_at(&root, &dist_dir, Some(&build_dir), Some("2.0.0")).unwrap();
    assert!(out.manifest_path.ends_with(DIST_MANIFEST_NAME));
    assert!(out.checksums_path.ends_with(DIST_SHA256SUMS_NAME));
    assert!(out.archive_path.is_file());
    assert!(out.archive_sha256_path.is_file());
    assert!(out.gui_asset_path.is_file());
    assert!(out.gui_asset_sha256_path.is_file());
    assert_eq!(out.manifest.v, 1);
    assert_eq!(out.manifest.version, "2.0.0");
    assert_eq!(out.manifest.bin_hashes.len(), 4);
    assert!(out.manifest.files.contains_key("packs/manifest.json"));
    assert!(out.manifest.files.len() > 10);

    let verified = verify_dist_bundle_at(&dist_dir).unwrap();
    assert_eq!(verified, out.manifest);

    // bin/ 아래 실행 파일 1바이트 변조 시 verify_dist_bundle_at이 즉시 거부해야 한다.
    let hook_file = dist_dir.join("bin").join(bin_filename("clew-hook"));
    let mut tampered = fs::read(&hook_file).unwrap();
    tampered.push(0xff);
    fs::write(&hook_file, tampered).unwrap();
    assert!(verify_dist_bundle_at(&dist_dir).is_err());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn resolve_four_binaries_enforces_single_profile_and_rejects_mixed_or_partial_profiles() {
    let sb = make_temp_sandbox("single-profile");
    let release_dir = sb.join("target").join("release");
    let debug_dir = sb.join("target").join("debug");
    fs::create_dir_all(&release_dir).unwrap();
    fs::create_dir_all(&debug_dir).unwrap();

    // 1) release에 2개, debug에 나머지 2개만 나뉘어 있으면 섞지 않고 즉시 오류를 내야 한다.
    for stem in ["clew-hook", "clew"] {
        fs::write(release_dir.join(bin_filename(stem)), b"rel").unwrap();
    }
    for stem in ["clew-sh", "clew-ui"] {
        fs::write(debug_dir.join(bin_filename(stem)), b"dbg").unwrap();
    }
    let split_err =
        resolve_four_binaries_in_dirs(&[release_dir.clone(), debug_dir.clone()]).unwrap_err();
    assert!(
        split_err.contains("누락") && split_err.contains(&bin_filename("clew-sh")),
        "split_err={split_err}"
    );

    // 2) debug에 4개가 모두 있더라도 우선 탐색되는 release에 3개(일부만 빌드됨)가 있으면
    //    섞거나 옛 debug로 몰래 대체하지 않고 오류를 내야 한다.
    write_fake_build_dir(&debug_dir, "dbg-all");
    fs::write(release_dir.join(bin_filename("clew-sh")), b"rel").unwrap();
    let partial_err =
        resolve_four_binaries_in_dirs(&[release_dir.clone(), debug_dir.clone()]).unwrap_err();
    assert!(
        partial_err.contains(&bin_filename("clew-ui")),
        "partial_err={partial_err}"
    );

    // 3) release에 4개 중 하나도 없을 때(0개)는 debug 단일 프로필 폴더에서 4개를 모두 골라야 한다.
    fs::remove_dir_all(&release_dir).unwrap();
    fs::create_dir_all(&release_dir).unwrap();
    let from_debug =
        resolve_four_binaries_in_dirs(&[release_dir.clone(), debug_dir.clone()]).unwrap();
    assert_eq!(from_debug.len(), 4);
    for (_, path) in &from_debug {
        assert_eq!(path.parent(), Some(debug_dir.as_path()));
    }

    // 4) release에도 4개가 모두 갖춰지면 release 단일 프로필 폴더에서 4개를 모두 골라야 한다.
    write_fake_build_dir(&release_dir, "rel-all");
    let from_release =
        resolve_four_binaries_in_dirs(&[release_dir.clone(), debug_dir.clone()]).unwrap();
    assert_eq!(from_release.len(), 4);
    for (_, path) in &from_release {
        assert_eq!(path.parent(), Some(release_dir.as_path()));
    }

    let _ = fs::remove_dir_all(&sb);
}
