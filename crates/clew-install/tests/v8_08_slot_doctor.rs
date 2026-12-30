//! V8-08 슬롯 설치 6단계 · 이전 슬롯 1개 보존 · `packs/` 조회 우선순위 · `doctor` 슬롯 해시 검증 단위/통합 시험.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::exe_name;
use clew_contracts::{
    sha256_hex, slot_bin_rel_path, Approval, ApprovalMethod, ApprovalTier, InstallMode,
    SlotManifest, SLOT_MANIFEST_NAME, SLOT_SHA256SUMS_NAME,
};
use clew_install::{
    app_dir_at, bin_dest_at, bin_problems_at, current_slot_file_at, detect_checkout_root_at,
    install_slot_bundle_at, read_current_slot_at, resolve_packs_root_at, resolve_system_tar_exe,
    rollback_slot_at, runtime_problem_at, slot_dir_at, DoctorEnv,
};
use clew_kernel::clock::now_utc;
use clew_kernel::runtime::read_runtime_at;
use clew_platform::{os_temp_candidates, real_account_home, run_process, ProcessSpec};

#[allow(clippy::disallowed_methods)]
fn mint_tier1_update() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "update",
        ApprovalMethod::AssumeYes,
        "2026-12-29T12:00:00Z",
    )
    .unwrap()
}

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|r| os_temp_candidates(&r).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(env::temp_dir);
    let dir = base.join(format!("clew-v808-slot-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn create_test_slot_bundle_dir(base: &Path, version: &str) -> PathBuf {
    let bdir = base.join(format!("bundle-{version}"));
    fs::create_dir_all(bdir.join("bin")).unwrap();
    fs::create_dir_all(bdir.join("packs").join("spec")).unwrap();

    let os = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();
    let mut files = BTreeMap::new();
    let mut bin_hashes = BTreeMap::new();

    let stems: &[&str] = if cfg!(windows) {
        &["clew-hook", "clew-sh", "clew", "clew-ui"]
    } else {
        &["clew-hook", "clew", "clew-ui"]
    };
    for &stem in stems {
        let payload = format!("slot-bin-{stem}-{version}").into_bytes();
        let sha = sha256_hex(&payload);
        let rel = slot_bin_rel_path(&os, stem);
        let dst = bdir.join("bin").join(exe_name(stem));
        fs::write(&dst, &payload).unwrap();
        files.insert(rel, sha.clone());
        bin_hashes.insert(stem.to_string(), sha);
    }

    let pack_man = br#"{"v":1,"packs":[{"name":"spec","kind":"skill","description":"slot spec","source":"local","license":"MIT","agents":["claude"]}]}"#;
    let pack_skill =
        format!("---\nname: spec\ndescription: slot {version}\n---\n# Spec {version}\n");
    fs::write(bdir.join("packs").join("manifest.json"), pack_man).unwrap();
    fs::write(
        bdir.join("packs").join("spec").join("SKILL.md"),
        pack_skill.as_bytes(),
    )
    .unwrap();
    files.insert("packs/manifest.json".to_string(), sha256_hex(pack_man));
    files.insert(
        "packs/spec/SKILL.md".to_string(),
        sha256_hex(pack_skill.as_bytes()),
    );

    let manifest = SlotManifest {
        v: 1,
        version: version.to_string(),
        os,
        arch,
        files: files.clone(),
        bin_hashes,
    };
    let mut man_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    man_bytes.push(b'\n');
    let man_sha = sha256_hex(&man_bytes);
    fs::write(bdir.join(SLOT_MANIFEST_NAME), &man_bytes).unwrap();

    let mut sums = files;
    sums.insert(SLOT_MANIFEST_NAME.to_string(), man_sha);
    let mut sum_text = String::new();
    for (k, v) in &sums {
        sum_text.push_str(&format!("{v}  {k}\n"));
    }
    fs::write(bdir.join(SLOT_SHA256SUMS_NAME), sum_text.as_bytes()).unwrap();
    bdir
}

fn archive_bundle_dir(bundle_dir: &Path, archive_path: &Path) -> PathBuf {
    let tar_exe = resolve_system_tar_exe().expect("시스템 tar");
    let mut spec = ProcessSpec::new(tar_exe);
    if archive_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        spec.args.push(OsString::from("-a"));
        spec.args.push(OsString::from("-cf"));
    } else {
        spec.args.push(OsString::from("-czf"));
    }
    spec.args.push(archive_path.as_os_str().to_os_string());
    spec.args.push(OsString::from("-C"));
    spec.args.push(bundle_dir.as_os_str().to_os_string());
    for item in ["bin", "packs", SLOT_MANIFEST_NAME, SLOT_SHA256SUMS_NAME] {
        spec.args.push(OsString::from(item));
    }
    let out = run_process(&spec).expect("tar archive 실행");
    assert!(
        out.success(),
        "tar 실패: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sha = sha256_hex(&fs::read(archive_path).unwrap());
    let sidecar = PathBuf::from(format!("{}.sha256", archive_path.display()));
    let fname = archive_path.file_name().unwrap().to_string_lossy();
    fs::write(&sidecar, format!("{sha}  {fname}\n")).unwrap();
    sidecar
}

fn doctor_env_for(home: &Path, local_root: &Path) -> DoctorEnv {
    DoctorEnv {
        home: home.to_path_buf(),
        local_root: local_root.to_path_buf(),
        now_utc: now_utc(),
        claude_config_dir: None,
        checkout_root: detect_checkout_root_at(home),
    }
}

#[test]
fn slot_lifecycle_prunes_older_than_one_previous_resolves_packs_and_omits_dev_repo_root() {
    let sb = make_sandbox("lifecycle");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local).unwrap();

    // 기존 local 모드(dev_repo_root + bin_hashes + 모르는 키)에서 slot 전환 시 dev_repo_root·bin_hashes가 제거되고 모르는 키는 보존된다.
    fs::write(
        home.join(".clew").join("runtime.json"),
        r#"{"path_added":true,"dev_repo_root":"/srv/old-dev","install_mode":"local","custom_note":"keep"}"#,
    )
    .unwrap();

    let b1_dir = create_test_slot_bundle_dir(&sb, "1.0.0");
    let b2_dir = create_test_slot_bundle_dir(&sb, "2.0.0");
    let b3_dir = create_test_slot_bundle_dir(&sb, "3.0.0");

    let arch_ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let b2_arch = sb.join(format!("clew-2.0.0.{arch_ext}"));
    let b2_sidecar = archive_bundle_dir(&b2_dir, &b2_arch);

    let approval = mint_tier1_update();

    // 1) 잘못된 .sha256 사이드카를 가진 아카이브는 걸음 1에서 즉시 거부되고 current.txt가 생기지 않는다.
    let orig_sidecar = fs::read_to_string(&b2_sidecar).unwrap();
    fs::write(&b2_sidecar, format!("{}  bad\n", "0".repeat(64))).unwrap();
    assert!(install_slot_bundle_at(&home, &b2_arch, None, &approval).is_err());
    assert!(!current_slot_file_at(&home).exists());
    fs::write(&b2_sidecar, orig_sidecar).unwrap();

    // 2) v1.0.0(폴더 묶음) 설치 -> v2.0.0(아카이브 묶음) 업그레이드 -> v3.0.0 업그레이드
    let out1 = install_slot_bundle_at(&home, &b1_dir, None, &approval).unwrap();
    assert_eq!(out1.active_version, "1.0.0");
    assert_eq!(read_current_slot_at(&home).unwrap(), "1.0.0");

    let rt = read_runtime_at(&home.join(".clew").join("runtime.json"));
    assert_eq!(rt.install_mode, Some(InstallMode::Slot));
    assert!(
        rt.dev_repo_root.is_none(),
        "slot 모드에서는 dev_repo_root가 없어야 함"
    );
    assert!(
        rt.bin_hashes.is_none(),
        "slot 모드에서는 슬롯 manifest.json이 해시 정본임"
    );
    assert_eq!(rt.path_added, Some(true));
    assert_eq!(
        rt.extra.get("custom_note").and_then(|v| v.as_str()),
        Some("keep")
    );
    assert!(
        detect_checkout_root_at(&home).is_none(),
        "slot 모드에서는 현재 작업 폴더가 git 체크아웃이어도 dev_repo_root로 오인하면 안 됨"
    );

    let out2 = install_slot_bundle_at(&home, &b2_arch, None, &approval).unwrap();
    assert_eq!(out2.previous_version.as_deref(), Some("1.0.0"));
    assert_eq!(out2.active_version, "2.0.0");
    assert!(slot_dir_at(&home, "1.0.0").is_dir());
    assert!(slot_dir_at(&home, "2.0.0").is_dir());

    let out3 = install_slot_bundle_at(&home, &b3_dir, None, &approval).unwrap();
    assert_eq!(out3.active_version, "3.0.0");
    assert_eq!(out3.pruned_slots, vec!["1.0.0".to_string()]);
    assert!(
        !slot_dir_at(&home, "1.0.0").exists(),
        "이전 슬롯 1개(2.0.0)보다 오래된 1.0.0은 정리되어야 함"
    );
    assert!(slot_dir_at(&home, "2.0.0").is_dir());
    assert!(slot_dir_at(&home, "3.0.0").is_dir());

    // packs/ 우선순위: 활성 슬롯(3.0.0)의 packs/ 경로를 가리켜야 한다.
    assert_eq!(
        resolve_packs_root_at(&home),
        Some(slot_dir_at(&home, "3.0.0").join("packs"))
    );
    assert_eq!(
        fs::read(bin_dest_at(&home, "clew")).unwrap(),
        b"slot-bin-clew-3.0.0"
    );

    // 3) --rollback: 3.0.0 -> 2.0.0 복귀 및 packs/ 전환 검증
    let rb = rollback_slot_at(&home, &approval).unwrap();
    assert_eq!(rb.previous_version.as_deref(), Some("3.0.0"));
    assert_eq!(rb.active_version, "2.0.0");
    assert_eq!(read_current_slot_at(&home).unwrap(), "2.0.0");
    assert_eq!(
        resolve_packs_root_at(&home),
        Some(slot_dir_at(&home, "2.0.0").join("packs"))
    );
    assert_eq!(
        fs::read(bin_dest_at(&home, "clew-hook")).unwrap(),
        b"slot-bin-clew-hook-2.0.0"
    );

    let env_doc = doctor_env_for(&home, &local);
    assert!(runtime_problem_at(&env_doc).is_none());
    assert!(bin_problems_at(&env_doc).is_empty());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn doctor_verifies_slot_hashes_and_detects_tampering_missing_or_corrupt_current_txt() {
    let sb = make_sandbox("doctor");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local).unwrap();

    let b1_dir = create_test_slot_bundle_dir(&sb, "1.2.0");
    let approval = mint_tier1_update();
    install_slot_bundle_at(&home, &b1_dir, None, &approval).unwrap();

    let env_doc = doctor_env_for(&home, &local);
    // 1) 일치 상태: 문제 0건
    assert!(bin_problems_at(&env_doc).is_empty());

    // 2) bin/ 실행 파일 변조 시 슬롯 manifest.json 불일치 탐지
    let hook_bin = bin_dest_at(&home, "clew-hook");
    let orig_hook = fs::read(&hook_bin).unwrap();
    fs::write(&hook_bin, b"tampered-hook-bytes").unwrap();
    let probs_tamper = bin_problems_at(&env_doc);
    assert!(
        probs_tamper
            .iter()
            .any(|(r, _)| r.contains("실행 파일 해시가 슬롯 manifest.json과 다르다 (clew-hook)")),
        "probs_tamper={probs_tamper:?}"
    );
    fs::write(&hook_bin, &orig_hook).unwrap();
    assert!(bin_problems_at(&env_doc).is_empty());

    // 3) current.txt 손상(여러 줄 · 경로 이탈 문자열) 탐지
    let cur_file = current_slot_file_at(&home);
    fs::write(&cur_file, "../evil\nsecond-line\n").unwrap();
    let probs_corrupt = bin_problems_at(&env_doc);
    assert!(
        probs_corrupt
            .iter()
            .any(|(r, _)| r == "~/.clew/app/current.txt 형식이 틀렸다"),
        "probs_corrupt={probs_corrupt:?}"
    );

    // 4) current.txt 누락 탐지
    fs::remove_file(&cur_file).unwrap();
    let probs_missing = bin_problems_at(&env_doc);
    assert!(
        probs_missing
            .iter()
            .any(|(r, _)| r == "~/.clew/app/current.txt가 없다"),
        "probs_missing={probs_missing:?}"
    );

    // 5) current.txt가 가리키는 슬롯 폴더 누락 탐지
    fs::write(&cur_file, "9.9.9\n").unwrap();
    let probs_no_slot = bin_problems_at(&env_doc);
    assert!(
        probs_no_slot
            .iter()
            .any(|(r, _)| r.contains("현재 슬롯 폴더가 없다 (9.9.9)")),
        "probs_no_slot={probs_no_slot:?}"
    );

    // 6) runtime.json에 slot 모드와 dev_repo_root가 동시에 있으면 계약 위반 탐지
    fs::write(
        home.join(".clew").join("runtime.json"),
        format!(
            r#"{{"install_mode":"slot","dev_repo_root":"{}"}}"#,
            app_dir_at(&home).to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    assert_eq!(
        runtime_problem_at(&env_doc).as_deref(),
        Some("runtime.json의 slot 모드에는 dev_repo_root를 둘 수 없다")
    );

    let _ = fs::remove_dir_all(&sb);
}
