#![forbid(unsafe_code)]
//! V8-08 T3 슬롯 업그레이드 통합 시험 2종 및 Windows 실행 중 파일 잠금 실측 (`E2`):
//! 1. Windows 실행 중 `.exe`에 대한 (a) 덮어쓰기 실패 (b) 삭제 실패 (c) `<이름>.<옛 버전>.old` rename 성공 실측.
//! 2. 교체 도중 강제 종료 복구: 걸음 3 · 4 · 5 직후 각각 중단 후 재실행 시 정상 수렴.
//! 3. 옛 `clew-sh` 실행 중 연속 2회 업그레이드(`v1 -> v2 -> v3`) + 1회 `--rollback`(`-> v2`) 무충돌 및 `doctor` 녹색 검증.

mod t3_slot_support;

use std::fs;
#[cfg(windows)]
use std::fs::OpenOptions;
#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::time::Instant;

#[cfg(windows)]
use clew_contracts::sha256_hex;
use clew_install::{bin_dest_at, read_current_slot_at, slot_dir_at, TEST_SLOT_CRASH_ENV};
#[cfg(windows)]
use clew_platform::replace_file;

use t3_slot_support::{
    build_real_slot_bundle, locate_tiny_blocking_exe, make_sandbox, read_hkcu_digest, IsolatedEnv,
};

#[cfg(windows)]
#[test]
fn windows_running_exe_lock_empirical_measurement() {
    let sb = make_sandbox("win-lock");
    let iso = IsolatedEnv::new(&sb);
    let sh_src = locate_tiny_blocking_exe();

    let target_dir = sb.join("lock_bin");
    fs::create_dir_all(&target_dir).unwrap();
    let running_exe = target_dir.join("clew-sh.exe");
    let mut v1_bytes = fs::read(&sh_src).unwrap();
    v1_bytes.extend_from_slice(b"\0LOCK_TEST_V1\0");
    fs::write(&running_exe, &v1_bytes).unwrap();

    let mut child = iso.spawn_background_holding_stdin(&running_exe, &[]);

    // (a) 실행 중 덮어쓰기 실패 실측
    let t_ow = Instant::now();
    let ow_err = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&running_exe)
        .expect_err("Windows에서 실행 중인 .exe 덮어쓰기는 반드시 실패해야 함");
    let ow_us = t_ow.elapsed().as_micros();
    let ow_os_code = ow_err.raw_os_error();

    // (b) 실행 중 삭제 실패 실측
    let t_del = Instant::now();
    let del_err = fs::remove_file(&running_exe)
        .expect_err("Windows에서 실행 중인 .exe 삭제는 반드시 실패해야 함");
    let del_us = t_del.elapsed().as_micros();
    let del_os_code = del_err.raw_os_error();

    // (c) 실행 중 `<이름>.<옛 버전>.old` rename 성공 + `<이름>.new` -> `<이름>` 배치 성공 실측
    let old_exe = target_dir.join("clew-sh.exe.1.0.0.old");
    let new_exe = target_dir.join("clew-sh.exe.new");
    let mut v2_bytes = fs::read(&sh_src).unwrap();
    v2_bytes.extend_from_slice(b"\0LOCK_TEST_V2\0");
    fs::write(&new_exe, &v2_bytes).unwrap();

    let t_ren = Instant::now();
    replace_file(&running_exe, &old_exe)
        .expect("Windows에서 실행 중인 .exe를 .1.0.0.old로 rename하는 것은 성공해야 함");
    replace_file(&new_exe, &running_exe)
        .expect(".old 퇴거 직후 .new -> 본래 이름 rename은 성공해야 함");
    let ren_us = t_ren.elapsed().as_micros();

    assert!(
        child.try_wait().unwrap().is_none(),
        "rename 뒤에도 기존 자식 프로세스는 살아 있어야 함"
    );
    assert!(old_exe.is_file());
    assert_eq!(
        sha256_hex(&fs::read(&running_exe).unwrap()),
        sha256_hex(&v2_bytes)
    );

    assert!(fs::remove_file(&old_exe).is_err());

    println!(
        "[E2-LOCK-MEASUREMENT] overwrite_err_kind={:?} overwrite_win32_code={:?} overwrite_us={ow_us} | delete_err_kind={:?} delete_win32_code={:?} delete_us={del_us} | rename_swap_ok=true rename_swap_us={ren_us}",
        ow_err.kind(),
        ow_os_code,
        del_err.kind(),
        del_os_code
    );

    drop(child.stdin.take());
    let _ = child.kill();
    let _ = child.wait();
    fs::remove_file(&old_exe).expect("프로세스 종료 뒤 .old 정리 성공");
    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn t3_slot_interrupted_upgrade_converges_from_step3_step4_and_step5() {
    let hkcu_before = read_hkcu_digest();
    let sb = make_sandbox("crash-recover");
    let iso = IsolatedEnv::new(&sb);

    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));
    let (b1_dir, _, _) = build_real_slot_bundle(&sb, "1.0.0", None, None, None, false);
    let (b2_dir, _, _) = build_real_slot_bundle(&sb, "2.0.0", None, None, None, false);
    let (b2a_dir, _, _) = build_real_slot_bundle(&sb, "2.0.5", None, None, None, false);
    let (b3_dir, _, _) = build_real_slot_bundle(&sb, "2.1.0", None, None, None, false);
    let (b4_dir, _, _) = build_real_slot_bundle(&sb, "2.2.0", None, None, None, false);

    let up1 = iso.run(
        clew_exe,
        &["update", "--bundle", b1_dir.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(
        up1.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&up1.stderr)
    );
    let init_out = iso.run(clew_exe, &["init", "--yes"], &[]);
    assert!(
        init_out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    // (1) 걸음 3 직후 강제 종료 -> 재실행 시 2.0.0 정상 수렴
    let crash3 = iso.run(
        clew_exe,
        &["update", "--bundle", b2_dir.to_str().unwrap(), "--yes"],
        &[(TEST_SLOT_CRASH_ENV, "step3")],
    );
    assert!(!crash3.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "1.0.0");
    let hook_dest = bin_dest_at(&iso.home, "clew-hook");
    let hook_new = hook_dest.with_file_name(format!(
        "{}.new",
        hook_dest.file_name().unwrap().to_string_lossy()
    ));
    assert!(hook_new.is_file());

    let rec3 = iso.run(
        clew_exe,
        &["update", "--bundle", b2_dir.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(rec3.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");
    assert!(!hook_new.exists());
    assert!(iso.run(clew_exe, &["doctor"], &[]).status.success());

    // (1b) 걸음 4 첫 바이너리(clew-hook) 교체 직후 강제 종료 -> 재실행 시 2.0.5 정상 수렴
    let crash4_first = iso.run(
        clew_exe,
        &["update", "--bundle", b2a_dir.to_str().unwrap(), "--yes"],
        &[(TEST_SLOT_CRASH_ENV, "step4_first")],
    );
    assert!(!crash4_first.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");
    assert!(!iso.run(clew_exe, &["doctor"], &[]).status.success());

    let rec4_first = iso.run(
        clew_exe,
        &["update", "--bundle", b2a_dir.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(rec4_first.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.5");
    assert!(iso.run(clew_exe, &["doctor"], &[]).status.success());

    // (2) 걸음 4 직후(확정점 직전) 강제 종료 -> doctor 불일치 탐지 -> 재실행 시 2.1.0 수렴
    let crash4 = iso.run(
        clew_exe,
        &["update", "--bundle", b3_dir.to_str().unwrap(), "--yes"],
        &[(TEST_SLOT_CRASH_ENV, "step4")],
    );
    assert!(!crash4.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.5");
    assert!(!iso.run(clew_exe, &["doctor"], &[]).status.success());

    let rec4 = iso.run(
        clew_exe,
        &["update", "--bundle", b3_dir.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(rec4.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.1.0");
    assert!(iso.run(clew_exe, &["doctor"], &[]).status.success());

    // (3) 걸음 5 직후(걸음 6 정리 전) 강제 종료 -> 재실행 시 직전 슬롯 1개(2.1.0)만 보존하고 2.0.5 정리
    let crash5 = iso.run(
        clew_exe,
        &["update", "--bundle", b4_dir.to_str().unwrap(), "--yes"],
        &[(TEST_SLOT_CRASH_ENV, "step5")],
    );
    assert!(!crash5.status.success());
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.2.0");
    assert!(slot_dir_at(&iso.home, "2.0.5").is_dir());

    let rec5 = iso.run(
        clew_exe,
        &["update", "--bundle", b4_dir.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(rec5.status.success());
    assert!(!slot_dir_at(&iso.home, "2.0.5").exists());
    assert!(slot_dir_at(&iso.home, "2.1.0").is_dir());
    assert!(slot_dir_at(&iso.home, "2.2.0").is_dir());
    assert!(iso.run(clew_exe, &["doctor"], &[]).status.success());

    assert_eq!(read_hkcu_digest(), hkcu_before);
    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn t3_rollback_after_interrupted_upgrade_returns_to_real_previous_slot() {
    let hkcu_before = read_hkcu_digest();
    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));

    for crash_point in ["step3", "step4_first", "step4"] {
        let sb = make_sandbox(&format!("m2-rb-{crash_point}"));
        let iso = IsolatedEnv::new(&sb);
        let (b1_dir, _, _) = build_real_slot_bundle(&sb, "1.0.0", None, None, None, false);
        let (b2_dir, _, _) = build_real_slot_bundle(&sb, "2.0.0", None, None, None, false);
        let (b3_dir, _, _) = build_real_slot_bundle(&sb, "3.0.0", None, None, None, false);

        assert!(iso
            .run(
                clew_exe,
                &["update", "--bundle", b1_dir.to_str().unwrap(), "--yes"],
                &[],
            )
            .status
            .success());
        assert!(iso.run(clew_exe, &["init", "--yes"], &[]).status.success());
        assert!(iso
            .run(
                clew_exe,
                &["update", "--bundle", b2_dir.to_str().unwrap(), "--yes"],
                &[],
            )
            .status
            .success());
        assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");

        // 3.0.0 업그레이드를 확정점(걸음 5) 전에 중단시킨다.
        let crashed = iso.run(
            clew_exe,
            &["update", "--bundle", b3_dir.to_str().unwrap(), "--yes"],
            &[(TEST_SLOT_CRASH_ENV, crash_point)],
        );
        assert!(!crashed.status.success());
        assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");
        assert!(slot_dir_at(&iso.home, "3.0.0").is_dir());

        // M-2: --rollback은 미확정 3.0.0이 아니라 진짜 이전 슬롯 1.0.0으로 되돌아가야 하며 1.0.0을 지우면 안 된다.
        let rb = iso.run(clew_exe, &["update", "--rollback", "--yes"], &[]);
        assert!(
            rb.status.success(),
            "[{crash_point}] rollback 실패:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&rb.stdout),
            String::from_utf8_lossy(&rb.stderr)
        );
        assert_eq!(
            read_current_slot_at(&iso.home).unwrap(),
            "1.0.0",
            "[{crash_point}] 미확정 3.0.0이 아닌 진짜 이전 버전 1.0.0으로 되돌아가야 함"
        );
        assert!(
            slot_dir_at(&iso.home, "1.0.0").is_dir(),
            "[{crash_point}] 진짜 이전 슬롯 1.0.0이 보존되어야 함"
        );
        assert!(
            slot_dir_at(&iso.home, "2.0.0").is_dir(),
            "[{crash_point}] 직전 활성 슬롯 2.0.0이 보존되어야 함"
        );
        assert!(
            !slot_dir_at(&iso.home, "3.0.0").exists(),
            "[{crash_point}] 미확정 잔여 슬롯 3.0.0은 정리되어야 함"
        );

        let doc = iso.run(clew_exe, &["doctor"], &[]);
        assert!(
            doc.status.success(),
            "[{crash_point}] rollback 뒤 doctor 녹색이어야 함: {}",
            String::from_utf8_lossy(&doc.stdout)
        );
        let _ = fs::remove_dir_all(&sb);
    }

    assert_eq!(read_hkcu_digest(), hkcu_before);
}

#[test]
fn t3_running_clew_sh_two_consecutive_upgrades_and_one_rollback() {
    let hkcu_before = read_hkcu_digest();
    let sb = make_sandbox("running-sh");
    let iso = IsolatedEnv::new(&sb);

    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));
    let sh_src = Some(locate_tiny_blocking_exe());

    let (_, b1_arch, _) = build_real_slot_bundle(&sb, "1.0.0", None, None, sh_src.as_deref(), true);
    let (_, b2_arch, _) = build_real_slot_bundle(&sb, "2.0.0", None, None, sh_src.as_deref(), true);
    let (_, b3_arch, _) = build_real_slot_bundle(&sb, "3.0.0", None, None, sh_src.as_deref(), true);

    assert!(iso
        .run(
            clew_exe,
            &["update", "--bundle", b1_arch.to_str().unwrap(), "--yes"],
            &[],
        )
        .status
        .success());
    assert!(iso.run(clew_exe, &["init", "--yes"], &[]).status.success());

    let installed_sh = bin_dest_at(&iso.home, "clew-sh");
    let mut running_sh = iso.spawn_background_holding_stdin(&installed_sh, &[]);

    let up2 = iso.run(
        clew_exe,
        &["update", "--bundle", b2_arch.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(
        up2.status.success(),
        "v1->v2 실패: {}",
        String::from_utf8_lossy(&up2.stderr)
    );
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");
    #[cfg(windows)]
    assert!(installed_sh
        .with_file_name("clew-sh.exe.1.0.0.old")
        .is_file());

    let up3 = iso.run(
        clew_exe,
        &["update", "--bundle", b3_arch.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(
        up3.status.success(),
        "v2->v3 실패: {}",
        String::from_utf8_lossy(&up3.stderr)
    );
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "3.0.0");
    assert!(!slot_dir_at(&iso.home, "1.0.0").exists());
    assert!(slot_dir_at(&iso.home, "2.0.0").is_dir());
    assert!(slot_dir_at(&iso.home, "3.0.0").is_dir());

    let rb = iso.run(clew_exe, &["update", "--rollback", "--yes"], &[]);
    assert!(
        rb.status.success(),
        "v3->v2 rollback 실패: {}",
        String::from_utf8_lossy(&rb.stderr)
    );
    assert_eq!(read_current_slot_at(&iso.home).unwrap(), "2.0.0");
    assert!(running_sh.try_wait().unwrap().is_none());

    let doc_out = iso.run(clew_exe, &["doctor"], &[]);
    let doc_stdout = String::from_utf8_lossy(&doc_out.stdout);
    assert!(
        doc_out.status.success() && doc_stdout.contains("문제 없음"),
        "doctor 실패:\nstdout={doc_stdout}\nstderr={}",
        String::from_utf8_lossy(&doc_out.stderr)
    );

    let packs_out = iso.run(clew_exe, &["packs"], &[]);
    let packs_stdout = String::from_utf8_lossy(&packs_out.stdout);
    assert!(packs_out.status.success() && packs_stdout.contains("spec"));

    drop(running_sh.stdin.take());
    let _ = running_sh.kill();
    let _ = running_sh.wait();

    let up3_again = iso.run(
        clew_exe,
        &["update", "--bundle", b3_arch.to_str().unwrap(), "--yes"],
        &[],
    );
    assert!(up3_again.status.success());
    #[cfg(windows)]
    assert!(!installed_sh
        .with_file_name("clew-sh.exe.1.0.0.old")
        .exists());

    assert_eq!(read_hkcu_digest(), hkcu_before);
    let _ = fs::remove_dir_all(&sb);
}
