#![forbid(unsafe_code)]
//! `clew` 바이너리 종단간 시험: 하위 프로세스(`clew proof record`)의 음수 종료 코드가
//! 0이나 1로 뭉개지지 않고 그대로 보존되는지 검증한다 (V6-08 31/31 전환 대응).

use std::fs;
use std::process::Command;

use clew_platform::{os_temp_candidates, real_account_home, resolve_python_in_path};

#[test]
fn clew_binary_preserves_child_exit_codes_including_windows_negative_codes() {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-bin-exit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let home = dir.join("home");
    let local = dir.join("local");
    let work = dir.join("work");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&work).unwrap();

    let py_exe = resolve_python_in_path().expect("테스트용 Python");
    let helper_py = work.join("exit_helper.py");
    let helper_src = if cfg!(windows) {
        "import ctypes, sys\ncode = int(sys.argv[1])\nctypes.windll.kernel32.ExitProcess(code & 0xFFFFFFFF)\n"
    } else {
        "import os, sys\nos._exit(int(sys.argv[1]) & 0xFF)\n"
    };
    fs::write(&helper_py, helper_src).unwrap();

    let clew_exe = env!("CARGO_BIN_EXE_clew");

    #[cfg(windows)]
    let cases: &[i32] = &[-1, -1_073_741_819, -1_073_741_510, 17];
    #[cfg(not(windows))]
    let cases: &[i32] = &[1, 17, 255];

    for &expected in cases {
        let status = Command::new(clew_exe)
            .args([
                "proof",
                "record",
                "--cwd",
                &work.to_string_lossy(),
                "--",
                &py_exe.to_string_lossy(),
                "-I",
                "-B",
                &helper_py.to_string_lossy(),
                &expected.to_string(),
            ])
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("LOCALAPPDATA", &local)
            .env("XDG_DATA_HOME", &local)
            .env("CLEW_NO_WINDOW", "1")
            .status()
            .expect("clew 바이너리 실행");
        assert_eq!(status.code(), Some(expected), "종료 코드 {expected} 불일치");
    }

    let _ = fs::remove_dir_all(&dir);
}
