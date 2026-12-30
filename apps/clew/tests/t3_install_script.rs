#![forbid(unsafe_code)]
//! V8-05 `install.cmd` · `install.sh` 통합 시험 (`E2`):
//! - ASCII 전용 · 무Python 호출 검증
//! - SHA-256 불일치 묶음 즉시 거부(exit 1, `current.txt` 미생성)
//! - 4단계 중단 `.new` 자동 rename 복구
//! - 레거시 `Desktop\clew.exe` 및 `pipx` 경고 출력(자동 삭제 금지, C3 M-01/02)
//! - 정상 묶음 부트스트랩(`clew update --bundle ...` + `clew init --yes`) 및 `HKCU\Environment\Path` 불변 검증.

mod t3_slot_support;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use clew_agents::exe_name;
use clew_contracts::sha256_hex;
use clew_install::{bin_dest_at, current_slot_file_at, read_current_slot_at};
use serde_json::Value;

use t3_slot_support::{
    build_real_slot_bundle, make_sandbox, read_hkcu_digest, workspace_root, IsolatedEnv,
};

#[test]
fn release_urls_across_installers_and_docs_match_official_dotorilab_repo() {
    let root = workspace_root();
    let official_url = "https://github.com/DotoriLab/clew/releases";
    for rel in [
        "install.cmd",
        "install.sh",
        "README.md",
        "README.ko.md",
        "site/index.html",
    ] {
        let text = fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert!(
            text.contains(official_url),
            "{rel}에 공식 릴리스 URL({official_url})이 있어야 함"
        );
        assert!(
            !text.contains("Dawnilove/clew"),
            "{rel}에 비공식 저장소 주소(Dawnilove/clew)가 남아 있으면 안 됨"
        );
    }
}

#[test]
fn t3_install_dir_bundle_pinned_sha256_blocks_sha256sums_bypass_and_metachars_never_execute() {
    let hkcu_before = read_hkcu_digest();
    let root = workspace_root();
    let install_cmd = root.join("install.cmd");
    let install_sh = root.join("install.sh");

    let sb = make_sandbox("install-l3-l12");
    let iso = IsolatedEnv::new(&sb);
    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));

    let run_installer = |args: &[&str]| -> Output {
        if cfg!(windows) {
            let mut full_args = vec!["/d", "/c", install_cmd.to_str().unwrap()];
            full_args.extend_from_slice(args);
            let cmd_exe = env::var_os("SystemRoot")
                .map(|r| PathBuf::from(r).join("System32").join("cmd.exe"))
                .unwrap_or_else(|| PathBuf::from("cmd.exe"));
            iso.run(&cmd_exe, &full_args, &[("CLEW_NO_PAUSE", "1")])
        } else {
            let mut full_args = vec![install_sh.to_str().unwrap()];
            full_args.extend_from_slice(args);
            iso.run(Path::new("/bin/sh"), &full_args, &[])
        }
    };

    // L-12: 셸 메타문자(& | < >)가 포함된 인자가 명령으로 새어 실행되지 않아야 함
    let meta_rec = run_installer(&["--recover-only", "x&echo INJECTED_ARG"]);
    assert!(meta_rec.status.success());
    let rec_combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&meta_rec.stdout),
        String::from_utf8_lossy(&meta_rec.stderr)
    );
    assert!(
        !rec_combined.contains("INJECTED_ARG"),
        "메타문자 인자가 셸 명령으로 실행되면 안 됨: {rec_combined}"
    );

    let (bdir, good_arch, _) =
        build_real_slot_bundle(&sb, "1.6.0", Some(clew_exe), None, None, true);
    let bad_sha_arg = "000000000000000000000000000000000000000000000&echo INJECTED_SHA1";
    assert_eq!(bad_sha_arg.len(), 64);
    let meta_sha = run_installer(&[
        "--bundle",
        good_arch.to_str().unwrap(),
        "--sha256",
        bad_sha_arg,
        "--yes",
    ]);
    assert_eq!(meta_sha.status.code(), Some(1));
    let sha_combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&meta_sha.stdout),
        String::from_utf8_lossy(&meta_sha.stderr)
    );
    assert!(
        !sha_combined.contains("INJECTED_SHA1"),
        "--sha256 메타문자가 셸 명령으로 실행되면 안 됨: {sha_combined}"
    );

    // L-3: 폴더 묶음 + --sha256 고정 시 SHA256SUMS와 bin/clew(.exe)를 함께 변조해도 실행 전 거부되어야 함
    let pinned_man_sha = sha256_hex(&fs::read(bdir.join("manifest.json")).unwrap());
    let clew_rel_bin = bdir.join("bin").join(exe_name("clew"));
    let orig_clew_bytes = fs::read(&clew_rel_bin).unwrap();
    let orig_sums = fs::read_to_string(bdir.join("SHA256SUMS")).unwrap();

    let mut tampered_clew = orig_clew_bytes.clone();
    tampered_clew.extend_from_slice(b"\0TAMPERED_CLEW_L3\0");
    let tampered_clew_sha = sha256_hex(&tampered_clew);
    fs::write(&clew_rel_bin, &tampered_clew).unwrap();
    let rel_key = format!("bin/{}", exe_name("clew"));
    let forged_sums: String = orig_sums
        .lines()
        .map(|line| {
            if line.ends_with(&rel_key) {
                format!("{tampered_clew_sha}  {rel_key}\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    fs::write(bdir.join("SHA256SUMS"), forged_sums).unwrap();

    let l3_out = run_installer(&[
        "--bundle",
        bdir.to_str().unwrap(),
        "--sha256",
        &pinned_man_sha,
        "--yes",
    ]);
    assert_eq!(
        l3_out.status.code(),
        Some(1),
        "L-3: manifest.json 고정 해시와 다른 bin/clew(.exe)는 SHA256SUMS를 위조해도 거부되어야 함:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&l3_out.stdout),
        String::from_utf8_lossy(&l3_out.stderr)
    );
    assert!(!current_slot_file_at(&iso.home).exists());

    // 원상 복구 후 폴더 묶음 + --sha256 정상 설치 확인
    fs::write(&clew_rel_bin, &orig_clew_bytes).unwrap();
    fs::write(bdir.join("SHA256SUMS"), &orig_sums).unwrap();
    let clean_dir_out = run_installer(&[
        "--bundle",
        bdir.to_str().unwrap(),
        "--sha256",
        &pinned_man_sha,
        "--yes",
    ]);
    assert!(
        clean_dir_out.status.success(),
        "정상 폴더 묶음 --sha256 설치 실패:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&clean_dir_out.stdout),
        String::from_utf8_lossy(&clean_dir_out.stderr)
    );
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "1.6.0");

    assert_eq!(read_hkcu_digest(), hkcu_before);
    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn t3_install_script_rejects_bad_sha256_recovers_new_warns_legacy_and_bootstraps() {
    let hkcu_before = read_hkcu_digest();
    let root = workspace_root();
    let install_cmd = root.join("install.cmd");
    let install_sh = root.join("install.sh");

    let cmd_bytes = fs::read(&install_cmd).expect("install.cmd 읽기");
    assert!(
        cmd_bytes.iter().all(u8::is_ascii),
        "install.cmd는 100% ASCII 전용이어야 함"
    );
    let cmd_text_lower = String::from_utf8(cmd_bytes).unwrap().to_ascii_lowercase();
    assert!(
        !cmd_text_lower.contains("python"),
        "install.cmd에 python 호출 금지"
    );
    let sh_text_lower = fs::read_to_string(&install_sh)
        .expect("install.sh 읽기")
        .to_ascii_lowercase();
    assert!(
        !sh_text_lower.contains("python"),
        "install.sh에 python 호출 금지"
    );

    let sb = make_sandbox("install-script");
    let iso = IsolatedEnv::new(&sb);
    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));

    let (_, good_arch, sidecar) =
        build_real_slot_bundle(&sb, "1.5.0", Some(clew_exe), None, None, true);
    let real_sidecar = fs::read_to_string(&sidecar).unwrap();

    let run_installer = |args: &[&str]| -> Output {
        if cfg!(windows) {
            let mut full_args = vec!["/d", "/c", install_cmd.to_str().unwrap()];
            full_args.extend_from_slice(args);
            let cmd_exe = env::var_os("SystemRoot")
                .map(|r| PathBuf::from(r).join("System32").join("cmd.exe"))
                .unwrap_or_else(|| PathBuf::from("cmd.exe"));
            iso.run(&cmd_exe, &full_args, &[("CLEW_NO_PAUSE", "1")])
        } else {
            let mut full_args = vec![install_sh.to_str().unwrap()];
            full_args.extend_from_slice(args);
            iso.run(Path::new("/bin/sh"), &full_args, &[])
        }
    };

    // 1) 해시가 틀린 묶음 거부 검증 (exit 1, current.txt 미생성)
    fs::write(&sidecar, format!("{}  tampered\n", "f".repeat(64))).unwrap();
    let bad_out = run_installer(&["--bundle", good_arch.to_str().unwrap(), "--yes"]);
    assert_eq!(
        bad_out.status.code(),
        Some(1),
        "해시 불일치 묶음은 즉시 exit 1로 거부되어야 함:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&bad_out.stdout),
        String::from_utf8_lossy(&bad_out.stderr)
    );
    assert!(!current_slot_file_at(&iso.home).exists());
    fs::write(&sidecar, real_sidecar).unwrap();

    // 2) 4단계 중단 `.new` 자동 복구 + 레거시 Desktop GUI · pipx 경고(자동 삭제 금지) + 정상 부트스트랩
    let bin_dir = iso.home.join(".clew").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let clew_fname = exe_name("clew");
    let orphan_new = bin_dir.join(format!("{clew_fname}.new"));
    fs::write(&orphan_new, b"interrupted-step4-clew").unwrap();

    let legacy_desktop_gui = iso.home.join("Desktop").join("clew.exe");
    fs::create_dir_all(legacy_desktop_gui.parent().unwrap()).unwrap();
    fs::write(&legacy_desktop_gui, b"legacy-gui-do-not-delete").unwrap();

    let legacy_pipx_dir = iso
        .home
        .join(".local")
        .join("pipx")
        .join("venvs")
        .join("clew");
    fs::create_dir_all(&legacy_pipx_dir).unwrap();

    let rec_only = run_installer(&["--recover-only"]);
    assert!(rec_only.status.success());
    assert!(
        bin_dir.join(&clew_fname).is_file() && !orphan_new.exists(),
        "4단계 중단으로 남은 clew(.exe).new가 자동 rename 복구되어야 함"
    );

    let ok_out = run_installer(&["--bundle", good_arch.to_str().unwrap(), "--yes"]);
    let ok_stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(
        ok_out.status.success(),
        "정상 묶음 설치 실패:\nstdout={ok_stdout}\nstderr={}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert!(ok_stdout.contains("WARNING: Legacy GUI file found"));
    assert!(ok_stdout.contains("WARNING: Legacy pipx installation"));
    assert!(
        legacy_desktop_gui.is_file() && legacy_pipx_dir.is_dir(),
        "레거시 GUI 및 pipx 폴더는 경고만 출력하고 자동 삭제하면 안 됨 (C3 M-01/02)"
    );
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "1.5.0");

    let rt_val: Value = serde_json::from_str(
        &fs::read_to_string(iso.home.join(".clew").join("runtime.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        rt_val.get("install_mode").and_then(Value::as_str),
        Some("slot")
    );
    assert!(rt_val.get("dev_repo_root").is_none());

    let doc_out = iso.run(&bin_dest_at(&iso.home, "clew"), &["doctor"], &[]);
    assert!(doc_out.status.success());

    assert_eq!(read_hkcu_digest(), hkcu_before);
    let _ = fs::remove_dir_all(&sb);
}
