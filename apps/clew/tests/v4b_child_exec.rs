#![forbid(unsafe_code)]
//! `clew` 실제 바이너리(`CARGO_BIN_EXE_clew`) 순수 Rust E2E 통합 시험 (V4-10 · V7-02):
//! `CLEW_TEST_USER_PATH_FILE`로 사용자 PATH를 격리해 `HKCU\Environment\Path` 불변을 보장하면서
//! `clew init --yes` → `clew sync --yes` → 무Python `PATH`에서의 `clew evolve --deep` 실행을 검증한다.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use clew_contracts::sha256_hex;
use clew_platform::{
    os_temp_candidates, read_system_user_path, real_account_home, resolve_in_path,
};

fn read_hkcu_user_path_digest() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    let (val, kind) = read_system_user_path().unwrap_or_else(|_| (String::new(), 0));
    sha256_hex(format!("{kind}:{val}").as_bytes())
}

#[test]
fn real_clew_binary_executes_init_sync_and_evolve_deep_without_python() {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v4b-child-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let home = dir.join("home");
    let local_parent = dir.join("appdata_local");
    let bin_src = dir.join("fake-bins");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local_parent).unwrap();
    fs::create_dir_all(&bin_src).unwrap();

    for (stem, payload) in [
        ("clew-hook", &b"hook-bin"[..]),
        ("clew-sh", &b"sh-bin"[..]),
        ("clew", &b"clew-bin"[..]),
    ] {
        let fname = if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        };
        fs::write(bin_src.join(fname), payload).unwrap();
    }

    let sandbox_path_file = home.join(".clew").join("_sandbox_user_path.txt");
    fs::write(&sandbox_path_file, "C:\\tools;\n").unwrap();

    let mut git_only_parts: Vec<PathBuf> = Vec::new();
    if let Some(git_dir) = resolve_in_path("git").and_then(|g| g.parent().map(|p| p.to_path_buf()))
    {
        git_only_parts.push(git_dir);
    }
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        git_only_parts.push(PathBuf::from(sys_root).join("System32"));
    }
    let git_only_path = std::env::join_paths(&git_only_parts).unwrap_or_default();

    let clew_exe = env!("CARGO_BIN_EXE_clew");
    let roaming = home.join("AppData").join("Roaming");
    let hkcu_before = read_hkcu_user_path_digest();

    // 1) Python이 제거된 PATH에서 `clew init --yes` 실행 -> 성공 + HKCU 불변
    let seed = Command::new(clew_exe)
        .args(["init", "--yes"])
        .current_dir(&dir)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", &roaming)
        .env("XDG_CONFIG_HOME", &home)
        .env("LOCALAPPDATA", &local_parent)
        .env("XDG_DATA_HOME", &local_parent)
        .env("PATH", &git_only_path)
        .env("CLEW_TEST_USER_PATH_FILE", &sandbox_path_file)
        .env("CLEW_BIN_SRC_DIR", &bin_src)
        .env("CLEW_TEST_NOW", "2026-12-04T09:00:00Z")
        .env("CLEW_NO_WINDOW", "1")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .output()
        .expect("clew.exe init --yes 실행");
    assert!(
        seed.status.success(),
        "clew init 실패: stdout={}\nstderr={}",
        String::from_utf8_lossy(&seed.stdout),
        String::from_utf8_lossy(&seed.stderr)
    );
    let hkcu_after = read_hkcu_user_path_digest();
    assert_eq!(
        hkcu_before, hkcu_after,
        "clew init이 실제 HKCU\\Environment\\Path를 변경해서는 안 됨"
    );

    // 2) CLAUDE.md 관리 구간을 지운 뒤 `clew.exe sync --yes` 실행 -> 관리 구간 복구 확인
    let claude_md = home.join(".claude").join("CLAUDE.md");
    fs::write(&claude_md, "# user header\n").unwrap();

    let sync_out = Command::new(clew_exe)
        .args(["sync", "--yes"])
        .current_dir(&dir)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", &roaming)
        .env("XDG_CONFIG_HOME", &home)
        .env("LOCALAPPDATA", &local_parent)
        .env("XDG_DATA_HOME", &local_parent)
        .env("PATH", &git_only_path)
        .env("CLEW_TEST_USER_PATH_FILE", &sandbox_path_file)
        .env("CLEW_TEST_NOW", "2026-12-04T09:00:00Z")
        .env("CLEW_NO_WINDOW", "1")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .output()
        .expect("clew.exe sync --yes 실행");
    assert!(
        sync_out.status.success(),
        "clew.exe sync 실패: {}",
        String::from_utf8_lossy(&sync_out.stderr)
    );
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .contains("<!-- BEGIN CLEW -->"));
    assert!(String::from_utf8_lossy(&sync_out.stdout).contains("갱신: "));

    // 3) Python 없는 git-only PATH로 `clew.exe evolve --deep` 실행 -> 결정적 종료(0)
    let deep_out = Command::new(clew_exe)
        .args(["evolve", "--deep"])
        .current_dir(&dir)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", &roaming)
        .env("XDG_CONFIG_HOME", &home)
        .env("LOCALAPPDATA", &local_parent)
        .env("XDG_DATA_HOME", &local_parent)
        .env("PATH", &git_only_path)
        .env("CLEW_TEST_NOW", "2026-12-04T09:00:00Z")
        .env("CLEW_NO_WINDOW", "1")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .output()
        .expect("clew.exe evolve --deep 실행");
    assert!(
        deep_out.status.success(),
        "clew.exe evolve --deep 실패: {}",
        String::from_utf8_lossy(&deep_out.stderr)
    );
    assert!(String::from_utf8_lossy(&deep_out.stdout).contains("AI 심화 분석 불가:"));

    let _ = fs::remove_dir_all(&dir);
}
