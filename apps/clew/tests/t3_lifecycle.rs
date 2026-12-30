#![forbid(unsafe_code)]
//! V7-02 무Python 환경 T3 생애주기 순수 Rust E2E 회귀 시험 (`test_t3_lifecycle.py` 이관).
//!
//! `PATH`에서 Python을 완전히 제거한 격리 임시 HOME 환경에서:
//! `clew init --yes` -> `clew status --json` -> `clew doctor` -> 설치된 `clew-hook` 실행(`turn_start` · `pre_tool` 차단)
//! -> 멱등 재실행 `clew init --yes` -> 무인 등급 2 거부 `clew uninstall --yes` 및 `HKCU\Environment\Path` 100% 불변을 검증한다.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use clew_agents::{exe_name, hook_bin_file_at, orca_profiles_root_at};
use clew_contracts::{sha256_hex, validate_status_snapshot_json};
use clew_platform::{
    os_temp_candidates, read_system_user_path, real_account_home, resolve_in_path,
    resolve_python_in_path_with_cwd,
};
use serde_json::{json, Value};

const FIXED_NOW: &str = "2026-12-29T09:00:00Z";

fn read_hkcu_digest() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    let (val, kind) = read_system_user_path().unwrap_or_else(|_| (String::new(), 0));
    sha256_hex(format!("{kind}:{val}").as_bytes())
}

fn locate_or_build_clew_hook(clew_exe: &Path) -> PathBuf {
    let hook_fname = exe_name("clew-hook");
    if let Some(sibling) = clew_exe
        .parent()
        .map(|d| d.join(&hook_fname))
        .filter(|p| p.is_file())
    {
        return sibling;
    }
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");
    let st = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "-p",
            "clew-hook",
            "--bin",
            "clew-hook",
        ])
        .current_dir(workspace_root)
        .status()
        .expect("clew-hook 빌드 실행");
    assert!(st.success(), "clew-hook 빌드 실패");
    clew_exe
        .parent()
        .expect("target debug dir")
        .join(hook_fname)
}

fn build_pythonless_path(sandbox_base: &Path) -> OsString {
    let git_shim_dir = sandbox_base.join("git_only_bin");
    fs::create_dir_all(&git_shim_dir).unwrap();
    let git_exe = resolve_in_path("git").expect("호스트 git 실행 파일");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&git_exe, git_shim_dir.join("git")).unwrap();
    }
    #[cfg(windows)]
    {
        let body = format!("@echo off\r\n\"{}\" %*\r\n", git_exe.display());
        fs::write(git_shim_dir.join("git.cmd"), body.as_bytes()).unwrap();
    }

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut dirs = vec![git_shim_dir];
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        let sys32 = PathBuf::from(sys_root).join("System32");
        if resolve_python_in_path_with_cwd(Some(sys32.as_os_str()), None, None).is_none() {
            dirs.push(sys32);
        }
    }
    let joined = std::env::join_paths(dirs).unwrap();
    assert!(
        resolve_python_in_path_with_cwd(Some(&joined), None, None).is_none(),
        "무Python PATH에는 어떤 Python 실행 파일도 해석되면 안 됨: {joined:?}"
    );
    joined
}

struct T3Env {
    home: PathBuf,
    local_parent: PathBuf,
    work: PathBuf,
    no_py_path: OsString,
    sandbox_path_file: PathBuf,
}

impl T3Env {
    fn run(
        &self,
        program: &Path,
        args: &[&str],
        bin_src: Option<&Path>,
        stdin_payload: Option<&[u8]>,
    ) -> Output {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(&self.work)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("APPDATA", self.home.join("AppData").join("Roaming"))
            .env("LOCALAPPDATA", &self.local_parent)
            .env("XDG_DATA_HOME", &self.local_parent)
            .env("PATH", &self.no_py_path)
            .env("CLEW_TEST_USER_PATH_FILE", &self.sandbox_path_file)
            .env("CLEW_TEST_NOW", FIXED_NOW)
            .env("CLEW_NO_WINDOW", "1")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("CLEW_SAFETY_MODE")
            .env_remove("PYTHONPATH")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(src) = bin_src {
            cmd.env("CLEW_BIN_SRC_DIR", src);
        } else {
            cmd.env_remove("CLEW_BIN_SRC_DIR");
        }
        if stdin_payload.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        let mut child = cmd.spawn().expect("격리 프로세스 기동");
        if let Some(bytes) = stdin_payload {
            child.stdin.take().unwrap().write_all(bytes).unwrap();
        }
        child.wait_with_output().unwrap()
    }
}

#[test]
fn pythonless_t3_lifecycle_init_status_doctor_hook_reinit_and_unattended_uninstall_guard() {
    let hkcu_before = read_hkcu_digest();
    let real_home = real_account_home();
    let real_rt_before = real_home
        .as_ref()
        .and_then(|h| fs::read(h.join(".clew").join("runtime.json")).ok());

    let tmp_root = real_home
        .as_ref()
        .and_then(|real| os_temp_candidates(real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let sb = tmp_root.join(format!("clew-v7-t3-lifecycle-{}", std::process::id()));
    let _ = fs::remove_dir_all(&sb);

    let home = sb.join("home");
    let local_parent = sb.join("local");
    let work = sb.join("work");
    let bin_src = sb.join("bin_src");
    for d in [
        &home.join(".claude"),
        &home.join(".codex"),
        &home.join(".gemini").join("config"),
        &home.join(".clew"),
        &local_parent,
        &work,
        &bin_src,
    ] {
        fs::create_dir_all(d).unwrap();
    }

    if let Some(orca_root) = orca_profiles_root_at(&home) {
        let p1 = orca_root.join("p1").join("home").join("settings.json");
        fs::create_dir_all(p1.parent().unwrap()).unwrap();
        fs::write(&p1, "{\"hooks\": {}}\n").unwrap();
    }

    let clew_exe = Path::new(env!("CARGO_BIN_EXE_clew"));
    let hook_src = locate_or_build_clew_hook(clew_exe);
    fs::copy(clew_exe, bin_src.join(exe_name("clew"))).unwrap();
    fs::copy(&hook_src, bin_src.join(exe_name("clew-hook"))).unwrap();
    fs::write(bin_src.join(exe_name("clew-sh")), b"stub-clew-sh").unwrap();

    let sandbox_path_file = home.join(".clew").join("_sandbox_user_path.txt");
    fs::write(&sandbox_path_file, "C:\\tools;\n").unwrap();
    let no_py_path = build_pythonless_path(&sb);
    let env_ctx = T3Env {
        home: home.clone(),
        local_parent,
        work: work.clone(),
        no_py_path,
        sandbox_path_file,
    };

    // 1) Python 없는 PATH에서 `clew init --yes` 설치
    let init_out = env_ctx.run(clew_exe, &["init", "--yes"], Some(&bin_src), None);
    assert!(
        init_out.status.success(),
        "init 실패:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&init_out.stdout),
        String::from_utf8_lossy(&init_out.stderr)
    );
    let rt_raw = fs::read_to_string(home.join(".clew").join("runtime.json")).unwrap();
    let rt_val: Value = serde_json::from_str(&rt_raw).unwrap();
    assert!(
        rt_val.get("python").is_none(),
        "순수 Rust init 뒤 runtime.json에 python 키가 기록되면 안 됨: {rt_raw}"
    );
    assert!(!home.join(".clew").join("bin").join("run.py").exists());
    assert!(!home.join(".clew").join("bin").join("clew.cmd").exists());

    // 2) `clew status --json` 스키마 통과
    let st_out = env_ctx.run(clew_exe, &["status", "--json"], None, None);
    assert!(st_out.status.success());
    let st_str = String::from_utf8(st_out.stdout).unwrap();
    let snap = validate_status_snapshot_json(&st_str).expect("status --json 스키마 통과");
    assert_eq!(snap.v, 1);

    // 3) `clew doctor` 종료 코드 0 (`문제 없음`)
    let doc_out = env_ctx.run(clew_exe, &["doctor"], None, None);
    let doc_stdout = String::from_utf8_lossy(&doc_out.stdout);
    assert!(
        doc_out.status.success(),
        "무Python 환경에서 doctor는 문제 0건(exit 0)이어야 함:\nstdout={doc_stdout}\nstderr={}",
        String::from_utf8_lossy(&doc_out.stderr)
    );
    assert!(doc_stdout.contains("문제 없음"), "stdout={doc_stdout}");

    // 4) 설치된 `~/.clew/bin/clew-hook` 실제 발동 (`turn_start` + `pre_tool` deny)
    let installed_hook = hook_bin_file_at(&home);
    assert!(installed_hook.is_file());

    let mode_deny = env_ctx.run(clew_exe, &["mode", "safety", "deny"], None, None);
    assert!(mode_deny.status.success());

    let ts_out = env_ctx.run(
        &installed_hook,
        &["claude", "turn_start"],
        None,
        Some(
            json!({"cwd": work.to_string_lossy()})
                .to_string()
                .as_bytes(),
        ),
    );
    assert!(ts_out.status.success());
    assert!(ts_out.stderr.is_empty());

    let pt_out = env_ctx.run(
        &installed_hook,
        &["claude", "pre_tool"],
        None,
        Some(
            json!({"tool_name": "Bash", "tool_input": {"command": "cat .env"}})
                .to_string()
                .as_bytes(),
        ),
    );
    assert!(pt_out.status.success());
    let pt_val: Value = serde_json::from_slice(&pt_out.stdout).unwrap();
    assert_eq!(pt_val["hookSpecificOutput"]["permissionDecision"], "deny");

    // 5) 재설치(`clew init --yes`) 멱등 통과 및 무인 `clew uninstall --yes` 등급 2 거부 확인
    let reinit = env_ctx.run(clew_exe, &["init", "--yes"], Some(&bin_src), None);
    assert!(reinit.status.success());

    let un_out = env_ctx.run(clew_exe, &["uninstall", "--yes"], None, None);
    assert_eq!(
        un_out.status.code(),
        Some(1),
        "무인 환경에서 등급 2 uninstall --yes는 거부되어야 함"
    );
    assert!(installed_hook.is_file());

    // 6) 호스트 실제 HKCU\Environment\Path 및 실제 ~/.clew/runtime.json 100% 불변 검증
    assert_eq!(read_hkcu_digest(), hkcu_before);
    let real_rt_after = real_home
        .as_ref()
        .and_then(|h| fs::read(h.join(".clew").join("runtime.json")).ok());
    assert_eq!(real_rt_after, real_rt_before);

    let _ = fs::remove_dir_all(&sb);
}
