use super::*;
use std::ffi::OsString;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_test_dir(tag: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("clew-plat-proc-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn resolve_in_path_ignores_relative_entries_and_cwd() {
    let dir = temp_test_dir("path");
    let fake_cwd = dir.join("cwd");
    let abs_bin = dir.join("bin");
    fs::create_dir_all(&fake_cwd).unwrap();
    fs::create_dir_all(&abs_bin).unwrap();

    #[cfg(windows)]
    let tool_file = "clew_dummy_tool.cmd";
    #[cfg(not(windows))]
    let tool_file = "clew_dummy_tool";

    let cwd_exe = fake_cwd.join(tool_file);
    fs::write(&cwd_exe, b"@echo off\r\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&cwd_exe).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&cwd_exe, perms).unwrap();
    }

    // 상대 경로(".", "cwd")만 들어 있는 PATH에서는 절대 찾지 않아야 한다.
    let rel_only = env::join_paths([Path::new("."), Path::new("cwd")]).unwrap();
    assert_eq!(
        resolve_in_path_with(
            "clew_dummy_tool",
            Some(&rel_only),
            Some(OsStr::new(".EXE;.CMD"))
        ),
        None
    );

    // 절대 경로 폴더에 놓으면 정확히 그 절대 경로만 반환한다.
    let abs_exe = abs_bin.join(tool_file);
    fs::copy(&cwd_exe, &abs_exe).unwrap();
    let mixed = env::join_paths([Path::new("."), abs_bin.as_path()]).unwrap();
    let found = resolve_in_path_with(
        "clew_dummy_tool",
        Some(&mixed),
        Some(OsStr::new(".EXE;.CMD")),
    )
    .expect("절대 PATH 항목에서 찾아야 함");
    assert_eq!(found, abs_exe);

    // 경로 구분자가 든 이름은 거부한다.
    assert_eq!(
        resolve_in_path_with("./clew_dummy_tool", Some(&mixed), None),
        None
    );

    // D10 [경미 B-4]: PATH에 현재 작업 폴더(cwd)의 절대 경로(및 `.` / 슬래시 변형)가 들어 있어도 제외한다.
    let cwd_dot_variant = fake_cwd.join(".");
    let path_only_abs_cwd =
        env::join_paths([fake_cwd.as_path(), cwd_dot_variant.as_path()]).unwrap();
    assert_eq!(
        resolve_in_path_with_cwd(
            "clew_dummy_tool",
            Some(&path_only_abs_cwd),
            Some(OsStr::new(".EXE;.CMD")),
            Some(&fake_cwd),
        ),
        None
    );
    let path_cwd_then_bin = env::join_paths([fake_cwd.as_path(), abs_bin.as_path()]).unwrap();
    assert_eq!(
        resolve_in_path_with_cwd(
            "clew_dummy_tool",
            Some(&path_cwd_then_bin),
            Some(OsStr::new(".EXE;.CMD")),
            Some(&fake_cwd),
        ),
        Some(abs_exe)
    );

    // 실제 프로세스 current_dir()과 동일한 절대 PATH 항목도 resolve_in_path_with가 제외해야 한다.
    let real_cwd = env::current_dir().unwrap();
    let only_real_cwd = env::join_paths([real_cwd.as_path()]).unwrap();
    assert_eq!(
        resolve_in_path_with(
            "Cargo.toml",
            Some(&only_real_cwd),
            Some(OsStr::new(".TOML"))
        ),
        None
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_process_rejects_relative_program_and_enforces_timeout_and_env_scrub() {
    let rel_spec = ProcessSpec::new(PathBuf::from("git"));
    assert!(matches!(
        run_process(&rel_spec),
        Err(ProcessError::NonAbsoluteProgram(_))
    ));

    let Some(py_exe) = resolve_python_in_path() else {
        return;
    };

    // 1) PYTHON* 환경 변수 제거 확인 (대소문자 변형 포함)
    let mut env_spec = ProcessSpec::new(py_exe.clone());
    env_spec.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from(
            "import os,sys; sys.stdout.write(str(any(k.upper().startswith('PYTHON') for k in os.environ)))",
        ),
    ];
    env_spec.set_envs = vec![(OsString::from("CLEW_MARKER"), OsString::from("ok"))];
    env_spec.remove_env_prefixes = vec!["PYTHON".to_string()];
    let out = run_process(&env_spec).expect("python env check");
    assert!(out.success());
    assert_eq!(out.stdout_utf8_lossy(), "False");

    // 2) 타임아웃 시 자식 프로세스 강제 종료 확인
    let mut slow_spec = ProcessSpec::new(py_exe);
    slow_spec.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from("import time; time.sleep(10)"),
    ];
    slow_spec.timeout = Duration::from_millis(120);
    let started = Instant::now();
    let res = run_process(&slow_spec);
    assert!(matches!(res, Err(ProcessError::TimedOut(_))));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn git_readonly_and_d10_python_syntax_check_work_end_to_end() {
    let dir = temp_test_dir("git_py");

    // 비-git 폴더에서는 git_show_toplevel이 None을 반환한다.
    assert_eq!(git_show_toplevel(&dir, DEFAULT_GIT_TIMEOUT), None);

    if let Some(git_exe) = resolve_in_path("git") {
        let mut init = ProcessSpec::new(git_exe);
        init.args = vec![OsString::from("init"), OsString::from("-q")];
        init.cwd = Some(dir.clone());
        init.remove_env_prefixes = vec!["GIT_".to_string()];
        let init_out = run_process(&init).expect("git init");
        assert!(init_out.success());

        let ok_py = dir.join("ok.py");
        let bad_py = dir.join("broken.py");
        fs::write(
            &ok_py,
            "def add(a: int, b: int) -> int:\n    return a + b\n",
        )
        .unwrap();
        fs::write(&bad_py, "x = 1\ndef broken(:\n    pass\n").unwrap();

        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let top = git_show_toplevel(&sub, DEFAULT_GIT_TIMEOUT).expect("git toplevel");
        assert!(top.is_dir());

        let porcelain =
            git_status_porcelain_z(&sub, DEFAULT_GIT_TIMEOUT).expect("git status porcelain -z");
        let changed = parse_git_porcelain_z(&porcelain);
        assert!(changed.contains(&"ok.py".to_string()));
        assert!(changed.contains(&"broken.py".to_string()));

        if let Some(errors) = check_python_syntax(
            &[
                ("ok.py".to_string(), ok_py),
                ("broken.py".to_string(), bad_py),
            ],
            DEFAULT_PYTHON_SYNTAX_TIMEOUT,
        )
        .expect("d10 syntax check")
        {
            assert_eq!(errors, vec!["broken.py:2".to_string()]);
        }
    }

    // porcelain -z 파서 단위 검증 (삭제 무시 · 이름 변경 R 토큰 건너뛰기)
    let sample = " M a.py\0D  deleted.py\0R  new_name.py\0old_name.py\0?? untracked.py\0";
    assert_eq!(
        parse_git_porcelain_z(sample),
        vec![
            "a.py".to_string(),
            "new_name.py".to_string(),
            "untracked.py".to_string()
        ]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_process_waits_for_remaining_timeout_budget_on_pipe_drain() {
    let Some(py_exe) = resolve_python_in_path() else {
        return;
    };

    // 부모가 즉시 종료된 뒤 파이프가 60ms를 넘겨(200ms) 닫혀도 남은 타임아웃 예산 안에서 출력을 온전히 수집해야 한다 (2A-5).
    let script = concat!(
        "import subprocess, sys; ",
        "kw = {'creationflags': 0x08000000} if sys.platform == 'win32' else {}; ",
        "subprocess.Popen([sys.executable, '-I', '-c', ",
        "\"import sys, time; time.sleep(0.20); sys.stdout.write('delayed-out'); sys.stdout.flush(); ",
        "sys.stderr.write('delayed-err'); sys.stderr.flush()\"], ",
        "stdout=1, stderr=2, close_fds=False, **kw)"
    );
    let mut spec = ProcessSpec::new(py_exe.clone());
    spec.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from(script),
    ];
    spec.timeout = Duration::from_secs(3);
    let out = run_process(&spec).expect("delayed pipe drain");
    assert!(out.success());
    assert_eq!(out.stdout_utf8_lossy(), "delayed-out");
    assert_eq!(out.stderr_utf8_lossy(), "delayed-err");

    // 반대로 손자 프로세스가 타임아웃 예산을 넘겨 파이프를 붙잡고 있으면 예산 한도 부근에서 반환되어야 한다.
    let leak_script = concat!(
        "import subprocess, sys; ",
        "kw = {'creationflags': 0x08000000} if sys.platform == 'win32' else {}; ",
        "subprocess.Popen([sys.executable, '-I', '-c', 'import time; time.sleep(3)'], ",
        "stdout=1, stderr=2, close_fds=False, **kw)"
    );
    let mut leak_spec = ProcessSpec::new(py_exe);
    leak_spec.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from(leak_script),
    ];
    leak_spec.timeout = Duration::from_millis(250);
    let started = Instant::now();
    let _ = run_process(&leak_spec).expect("bounded pipe wait");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn run_process_marks_stdout_and_stderr_truncation_only_above_cap() {
    let Some(py_exe) = resolve_python_in_path() else {
        return;
    };

    // 정확히 상한(64B)과 같으면 절단되지 않은 것으로 판정한다.
    let mut exact = ProcessSpec::new(py_exe.clone());
    exact.max_output_bytes = 64;
    exact.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from("import sys; sys.stdout.write('a' * 64); sys.stderr.write('b' * 64)"),
    ];
    let exact_out = run_process(&exact).expect("exact cap run");
    assert!(exact_out.success());
    assert_eq!(exact_out.stdout.len(), 64);
    assert_eq!(exact_out.stderr.len(), 64);
    assert!(!exact_out.stdout_truncated);
    assert!(!exact_out.stderr_truncated);

    // 상한을 1바이트라도 넘기면 버퍼는 상한에서 자르되 truncated 플래그를 true로 기록한다.
    let mut over = ProcessSpec::new(py_exe);
    over.max_output_bytes = 64;
    over.args = vec![
        OsString::from("-I"),
        OsString::from("-c"),
        OsString::from("import sys; sys.stdout.write('a' * 65); sys.stderr.write('b' * 100)"),
    ];
    let over_out = run_process(&over).expect("over cap run");
    assert!(over_out.success());
    assert_eq!(over_out.stdout.len(), 64);
    assert_eq!(over_out.stderr.len(), 64);
    assert!(over_out.stdout_truncated);
    assert!(over_out.stderr_truncated);
}
