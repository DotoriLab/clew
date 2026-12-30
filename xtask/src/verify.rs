//! 원커맨드 다층 검증 러너 (`tools/verify.py` 이관, V7-03).
//!
//! - `T0`: `xtask pre-commit --all` · `xtask layers` · `xtask gen-policy-ts --check` ·
//!   `cargo clippy --workspace --all-targets -- -D warnings` · (설치 시) `cargo deny check`
//!   (`PLAN_v2.md` V7-03 ③에 따라 Python 구조 동결 · 도달성 검사는 제외한다).
//! - `T1/T2`: `cargo test --workspace` + 남는 팩 스크립트 Python 시험(`tests/test_assay.py` 등).
//! - 선택 `TC` (`--with-tc`): `xtask conformance --impl clew-hook` · `--impl clew`.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use clew_platform::{
    os_temp_candidates, real_account_home, resolve_in_path, run_process, ProcessSpec,
};

use crate::conformance::resolve_python_exe;
use crate::layers_input::workspace_root;

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;

const USAGE: &str = "사용법: cargo xtask verify [-j|--jobs <N>] [--with-tc] [--skip-python]";
const PYTHON_TEST_TIMEOUT: Duration = Duration::from_secs(180);

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyArgs {
    pub jobs: usize,
    pub with_tc: bool,
    pub skip_python: bool,
}

pub fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4)
}

pub fn parse_verify_args(args: &[String]) -> Result<VerifyArgs, String> {
    let mut jobs = default_jobs();
    let mut with_tc = false;
    let mut skip_python = false;
    let mut i = 0usize;
    while i < args.len() {
        let cur = args[i].as_str();
        if matches!(cur, "-h" | "--help") {
            return Err(USAGE.to_string());
        } else if matches!(cur, "-j" | "--jobs") {
            let Some(raw) = args.get(i + 1) else {
                return Err(format!("{cur} 값이 누락되었다\n{USAGE}"));
            };
            jobs = parse_positive_jobs(raw)?;
            i += 2;
        } else if let Some(raw) = cur.strip_prefix("--jobs=") {
            jobs = parse_positive_jobs(raw)?;
            i += 1;
        } else if cur == "--with-tc" {
            with_tc = true;
            i += 1;
        } else if cur == "--skip-python" {
            skip_python = true;
            i += 1;
        } else {
            return Err(format!("알 수 없는 인자 `{cur}`\n{USAGE}"));
        }
    }
    Ok(VerifyArgs {
        jobs,
        with_tc,
        skip_python,
    })
}

fn parse_positive_jobs(raw: &str) -> Result<usize, String> {
    match raw.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!(
            "--jobs 값은 1 이상의 정수여야 한다: `{raw}`\n{USAGE}"
        )),
    }
}

pub fn cargo_lock_args_from_env(
    offline_var: Option<&str>,
    ci_var: Option<&str>,
) -> Vec<&'static str> {
    if offline_var == Some("true") || ci_var != Some("true") {
        vec!["--locked", "--offline"]
    } else {
        vec!["--locked"]
    }
}

pub fn workspace_scope_args(is_windows: bool) -> Vec<&'static str> {
    if is_windows {
        vec!["--workspace"]
    } else {
        vec!["--workspace", "--exclude", "clew-sh"]
    }
}

pub fn os_default_temp_dir() -> PathBuf {
    if let Some(real_home) = real_account_home() {
        if cfg!(windows) {
            let win_tmp = real_home.join("AppData").join("Local").join("Temp");
            if win_tmp.is_dir() {
                return win_tmp;
            }
        }
        for cand in os_temp_candidates(&real_home) {
            if cand.is_dir() {
                return cand;
            }
        }
    }
    env::temp_dir()
}

pub fn discover_pack_python_tests(repo_root: &Path) -> Vec<String> {
    let tests_dir = repo_root.join("tests");
    let Ok(rd) = fs::read_dir(&tests_dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with("test_") && name.ends_with(".py") && name != "test_contract_corpus.py" {
            files.push(format!("tests/{name}"));
        }
    }
    files.sort();
    files
}

struct TempAppDataDir {
    path: PathBuf,
}

impl TempAppDataDir {
    fn create(os_temp: &Path, label: &str) -> Result<Self, String> {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = os_temp.join(format!("clew-verify-{label}-{}-{seq}", std::process::id()));
        fs::create_dir_all(&path)
            .map_err(|e| format!("격리 LOCALAPPDATA 폴더 생성 실패 ({}): {e}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for TempAppDataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn build_isolated_child_env(
    os_temp: &Path,
    isolated_appdata: &Path,
    existing_target_dir: Option<&OsString>,
) -> Vec<(OsString, OsString)> {
    let temp_os = os_temp.as_os_str().to_os_string();
    let appdata_os = isolated_appdata.as_os_str().to_os_string();
    let mut envs = vec![
        (OsString::from("CLEW_NO_WINDOW"), OsString::from("1")),
        (OsString::from("PYTHONUTF8"), OsString::from("1")),
        (OsString::from("TEMP"), temp_os.clone()),
        (OsString::from("TMP"), temp_os.clone()),
        (OsString::from("TMPDIR"), temp_os),
        (OsString::from("LOCALAPPDATA"), appdata_os.clone()),
        (OsString::from("XDG_DATA_HOME"), appdata_os),
    ];
    if existing_target_dir.filter(|v| !v.is_empty()).is_none() {
        let fallback_target = os_temp.join("clew-verify").join("ws-target");
        envs.push((
            OsString::from("CARGO_TARGET_DIR"),
            fallback_target.into_os_string(),
        ));
    }
    envs
}

pub fn git_env_keys_to_scrub<I>(vars: I) -> Vec<OsString>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    vars.into_iter()
        .filter_map(|(k, _)| {
            k.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
                .then_some(k)
        })
        .collect()
}

fn run_cargo_streaming(
    repo_root: &Path,
    args: &[&str],
    extra_envs: &[(OsString, OsString)],
) -> Result<(), String> {
    let cargo_bin = resolve_in_path("cargo").unwrap_or_else(|| PathBuf::from("cargo"));
    let mut cmd = Command::new(cargo_bin);
    cmd.args(args)
        .current_dir(repo_root)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    for key in git_env_keys_to_scrub(env::vars_os()) {
        cmd.env_remove(key);
    }
    #[cfg(windows)]
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    for (k, v) in extra_envs {
        cmd.env(k, v);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("cargo 실행 실패 ({}): {e}", args.join(" ")))?;
    if !status.success() {
        return Err(format!(
            "cargo 명령 실패 ({}, 종료 코드 {:?})",
            args.join(" "),
            status.code()
        ));
    }
    Ok(())
}

fn parse_unittest_ran_count(stderr: &str) -> usize {
    for line in stderr.lines() {
        if let Some(rest) = line.trim().strip_prefix("Ran ") {
            if let Some(num_tok) = rest.split_whitespace().next() {
                if let Ok(n) = num_tok.parse::<usize>() {
                    return n;
                }
            }
        }
    }
    0
}

fn run_single_python_test(
    py_exe: &Path,
    repo_root: &Path,
    rel_file: &str,
    child_envs: &[(OsString, OsString)],
) -> (String, bool, usize, String, String) {
    let mut spec = ProcessSpec::new(py_exe.to_path_buf());
    spec.cwd = Some(repo_root.to_path_buf());
    spec.timeout = PYTHON_TEST_TIMEOUT;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = child_envs.to_vec();
    for a in ["-B", "-X", "utf8", "-m", "unittest", rel_file, "-q"] {
        spec.args.push(OsString::from(a));
    }
    match run_process(&spec) {
        Ok(out) => {
            let stdout = out.stdout_utf8_lossy();
            let stderr = out.stderr_utf8_lossy();
            let ran = parse_unittest_ran_count(&stderr);
            (rel_file.to_string(), out.success(), ran, stdout, stderr)
        }
        Err(err) => (
            rel_file.to_string(),
            false,
            0,
            String::new(),
            format!("실행 오류: {err}"),
        ),
    }
}

fn run_pack_python_tests(
    repo_root: &Path,
    os_temp: &Path,
    jobs: usize,
    existing_target: Option<&OsString>,
) -> Result<(), String> {
    let files = discover_pack_python_tests(repo_root);
    if files.is_empty() {
        println!("[T1] 남는 팩 Python 시험 없음 — 건너뜀");
        return Ok(());
    }
    println!(
        "[T1] 남는 팩 스크립트 Python 시험 ({}개 파일)...",
        files.len()
    );
    let py_exe = resolve_python_exe(repo_root)?;
    let appdata = TempAppDataDir::create(os_temp, "py-pack")?;
    let child_envs = build_isolated_child_env(os_temp, &appdata.path, existing_target);
    let workers = jobs.clamp(1, files.len());
    let started = Instant::now();

    let next_idx = AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::with_capacity(files.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= files.len() {
                    break;
                }
                let res = run_single_python_test(&py_exe, repo_root, &files[idx], &child_envs);
                if let Ok(mut guard) = results.lock() {
                    guard.push(res);
                }
            });
        }
    });

    let mut outcomes = results
        .into_inner()
        .map_err(|_| "Python 시험 병렬 뮤텍스 오류".to_string())?;
    outcomes.sort_by(|a, b| a.0.cmp(&b.0));

    let mut total_tests = 0usize;
    let mut failures = Vec::new();
    for (rel, ok, ran, out, err) in outcomes {
        total_tests += ran;
        if !ok {
            failures.push((rel, out, err));
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    if !failures.is_empty() {
        for (rel, out, err) in &failures {
            eprintln!("\n=== FAIL: {rel} ===");
            if !out.trim().is_empty() {
                eprintln!("{}", out.trim_end());
            }
            if !err.trim().is_empty() {
                eprintln!("{}", err.trim_end());
            }
        }
        return Err(format!(
            "팩 Python 시험 실패 ({}/{} 파일 실패, {elapsed:.1}s)",
            failures.len(),
            files.len()
        ));
    }
    println!(
        "  OK ({} 파일 · {total_tests} tests, {workers} workers, {elapsed:.1}s)",
        files.len()
    );
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse_verify_args(args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let root = match workspace_root() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };

    let offline_var = env::var("CARGO_NET_OFFLINE").ok();
    let ci_var = env::var("CI").ok();
    let lock_args = cargo_lock_args_from_env(offline_var.as_deref(), ci_var.as_deref());
    let scope_args = workspace_scope_args(cfg!(windows));
    let os_temp = os_default_temp_dir();
    let existing_target = env::var_os("CARGO_TARGET_DIR");

    let appdata_holder = match TempAppDataDir::create(&os_temp, "rust-ws") {
        Ok(h) => h,
        Err(err) => {
            eprintln!("xtask verify FAIL: {err}");
            return ExitCode::from(1);
        }
    };
    let ws_envs =
        build_isolated_child_env(&os_temp, &appdata_holder.path, existing_target.as_ref());

    println!("[T0] 개인정보·비밀값 가드 (`xtask pre-commit --all`)...");
    if crate::pre_commit::run_in_dir(&root, &["--all".to_string()]) != ExitCode::SUCCESS {
        return ExitCode::from(1);
    }
    println!("  OK");

    println!("[T0] Rust 크레이트 계층·폐포 검사 (`xtask layers`)...");
    if crate::layers::run(&[]) != ExitCode::SUCCESS {
        return ExitCode::from(1);
    }

    println!("[T0] TS 비밀 규칙 정본 동기화 검사 (`xtask gen-policy-ts --check`)...");
    if crate::gen_policy_ts::run(&["--check".to_string()]) != ExitCode::SUCCESS {
        return ExitCode::from(1);
    }

    println!("[T0] Rust 워크스페이스 clippy (`-D warnings`)...");
    let mut clippy_args = vec!["clippy"];
    clippy_args.extend_from_slice(&scope_args);
    clippy_args.push("--all-targets");
    clippy_args.extend_from_slice(&lock_args);
    clippy_args.extend(["--", "-D", "warnings"]);
    if let Err(err) = run_cargo_streaming(&root, &clippy_args, &ws_envs) {
        eprintln!("xtask verify FAIL: {err}");
        return ExitCode::from(1);
    }

    if resolve_in_path("cargo-deny").is_some() {
        println!("[T0] 공급망 단일 게이트 (`cargo deny check`)...");
        let mut deny_args = vec!["deny"];
        deny_args.extend_from_slice(&lock_args);
        deny_args.push("check");
        if let Err(err) = run_cargo_streaming(&root, &deny_args, &ws_envs) {
            eprintln!("xtask verify FAIL: {err}");
            return ExitCode::from(1);
        }
    } else {
        println!("  WARN: cargo-deny 미설치 — 로컬 공급망 검사는 건너뜁니다 (CI 필수 게이트).");
    }
    println!("  OK");

    println!("[T1/T2] Rust 워크스페이스 단위·계약·도구 시험 (`cargo test --workspace`)...");
    let mut test_args = vec!["test"];
    test_args.extend_from_slice(&scope_args);
    test_args.extend_from_slice(&lock_args);
    if let Err(err) = run_cargo_streaming(&root, &test_args, &ws_envs) {
        eprintln!("xtask verify FAIL: {err}");
        return ExitCode::from(1);
    }

    if !parsed.skip_python {
        if let Err(err) =
            run_pack_python_tests(&root, &os_temp, parsed.jobs, existing_target.as_ref())
        {
            eprintln!("xtask verify FAIL: {err}");
            return ExitCode::from(1);
        }
    }

    if parsed.with_tc {
        println!("[TC] 흑상자 동등성 러너 (`clew-hook` · `clew`)...");
        for target in ["clew-hook", "clew"] {
            if crate::conformance::run(&["--impl".to_string(), target.to_string()])
                != ExitCode::SUCCESS
            {
                return ExitCode::from(1);
            }
        }
        println!("ALL VERIFY GATES PASSED (T0/T1/T2/TC)");
        return ExitCode::SUCCESS;
    }

    println!("ALL VERIFY GATES PASSED (T0/T1/T2)");
    ExitCode::SUCCESS
}
