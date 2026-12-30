use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::layers_input::workspace_root;

const DEFAULT_WARM_RUNS: usize = 50;
const COLD_RUNS: usize = 10;
const BENCH_STDIN: &[u8] =
    br#"{"tool_name":"Bash","tool_input":{"command":"git status --short"},"cwd":"D:/w/proj"}"#;
const PROFILE_JSON: &str = r#"{"language":"ko","agents":["claude"],"extras":["token-gate-claude"],"safety_gate_mode":"warn"}"#;

#[derive(Deserialize)]
struct MinimalMetadata {
    target_directory: String,
}

struct BenchSandbox {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
    cold: PathBuf,
}

impl BenchSandbox {
    fn create() -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base =
            std::env::temp_dir().join(format!("clew-bench-hook-{}-{nanos}", std::process::id()));
        let home = base.join("home");
        let local = base.join("local");
        let roaming = home.join("AppData").join("Roaming");
        let cold = base.join("cold");
        let profile_dir = home.join(".clew").join("profile");

        for dir in [&roaming, &local, &cold, &profile_dir] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("임시 폴더 생성 실패 ({}): {e}", dir.display()))?;
        }
        fs::write(profile_dir.join("profile.json"), PROFILE_JSON)
            .map_err(|e| format!("임시 profile.json 쓰기 실패: {e}"))?;

        Ok(Self {
            base,
            home,
            local,
            roaming,
            cold,
        })
    }
}

impl Drop for BenchSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct RowStats {
    label: &'static str,
    warm_runs: usize,
    warm_p50: f64,
    warm_p95: f64,
    cold_runs: usize,
    cold_p50: f64,
    cold_p95: f64,
}

pub fn run(args: &[String]) -> ExitCode {
    let warm_runs = match parse_runs(args) {
        Ok(n) => n,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    match execute_bench(warm_runs) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("bench-hook 실패: {err}");
            ExitCode::from(1)
        }
    }
}

fn parse_runs(args: &[String]) -> Result<usize, String> {
    if args.is_empty() {
        return Ok(DEFAULT_WARM_RUNS);
    }
    let raw = match args {
        [flag, val] if flag == "--runs" => val.as_str(),
        [single] if single.starts_with("--runs=") => &single["--runs=".len()..],
        _ => return Err("사용법: cargo xtask bench-hook [--runs <횟수>]".to_string()),
    };
    let n: usize = raw
        .parse()
        .map_err(|_| format!("유효하지 않은 --runs 값: {raw}"))?;
    if n == 0 {
        return Err("--runs 값은 1 이상이어야 합니다.".to_string());
    }
    Ok(n)
}

fn execute_bench(warm_runs: usize) -> Result<(), String> {
    let root = workspace_root()?;
    let target_dir = resolve_target_dir(&root)?;
    build_release_binaries(&root)?;

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let noop_exe = target_dir
        .join("release")
        .join("examples")
        .join(format!("noop{ext}"));
    let hook_exe = target_dir.join("release").join(format!("clew-hook{ext}"));

    let sandbox = BenchSandbox::create()?;

    let noop_stats = bench_binary("noop", &noop_exe, &[], None, warm_runs, ext, &sandbox)?;
    let hook_stats = bench_binary(
        "clew-hook",
        &hook_exe,
        &["claude", "pre_tool"],
        Some(BENCH_STDIN),
        warm_runs,
        ext,
        &sandbox,
    )?;
    let hook_size = fs::metadata(&hook_exe)
        .map_err(|e| format!("clew-hook 크기 조회 실패: {e}"))?
        .len();

    println!(
        "| 대상 | 웜 횟수 | 웜 p50 (ms) | 웜 p95 (ms) | 콜드 횟수 | 콜드 p50 (ms) | 콜드 p95 (ms) |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|");
    for row in [&noop_stats, &hook_stats] {
        println!(
            "| `{}` | {} | {:.2} | {:.2} | {} | {:.2} | {:.2} |",
            row.label,
            row.warm_runs,
            row.warm_p50,
            row.warm_p95,
            row.cold_runs,
            row.cold_p50,
            row.cold_p95
        );
    }
    println!();
    println!("파일 캐시까지 비우지 못한다.");
    println!(
        "clew-hook release 크기: {} bytes ({:.2} KiB)",
        hook_size,
        hook_size as f64 / 1024.0
    );

    Ok(())
}

fn resolve_target_dir(root: &Path) -> Result<PathBuf, String> {
    let manifest = root.join("Cargo.toml");
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .arg("--manifest-path")
        .arg(&manifest)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo metadata 실행 실패: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata 실패: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let meta: MinimalMetadata = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("cargo metadata JSON 해석 실패: {e}"))?;
    Ok(PathBuf::from(meta.target_directory))
}

fn build_release_binaries(root: &Path) -> Result<(), String> {
    let manifest = root.join("Cargo.toml");
    let out = Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "-p",
            "clew-hook",
            "--bin",
            "clew-hook",
            "--example",
            "noop",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo build 실행 실패: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "clew-hook release 빌드 실패: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn bench_binary(
    label: &'static str,
    exe: &Path,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    warm_runs: usize,
    ext: &str,
    sandbox: &BenchSandbox,
) -> Result<RowStats, String> {
    let mut cold_samples = Vec::with_capacity(COLD_RUNS);
    for i in 0..COLD_RUNS {
        let copied = sandbox.cold.join(format!("{label}-cold-{i}{ext}"));
        fs::copy(exe, &copied).map_err(|e| format!("{label} 임시 복사 실패: {e}"))?;
        let ms = measure_once(label, &copied, args, stdin_bytes, sandbox)?;
        let _ = fs::remove_file(&copied);
        cold_samples.push(ms);
    }

    let mut warm_samples = Vec::with_capacity(warm_runs);
    for _ in 0..warm_runs {
        warm_samples.push(measure_once(label, exe, args, stdin_bytes, sandbox)?);
    }

    Ok(RowStats {
        label,
        warm_runs,
        warm_p50: median_ms(&warm_samples),
        warm_p95: percentile_ms(&warm_samples, 95),
        cold_runs: COLD_RUNS,
        cold_p50: median_ms(&cold_samples),
        cold_p95: percentile_ms(&cold_samples, 95),
    })
}

fn measure_once(
    label: &str,
    program: &Path,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    sandbox: &BenchSandbox,
) -> Result<f64, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&sandbox.base)
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("XDG_CONFIG_HOME", &sandbox.home)
        .env("LOCALAPPDATA", &sandbox.local)
        .env("XDG_DATA_HOME", &sandbox.local)
        .env("APPDATA", &sandbox.roaming)
        .env("CLEW_NO_WINDOW", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("CLEW_SAFETY_MODE")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let start = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{label} 프로세스 실행 실패: {e}"))?;
    if let Some(bytes) = stdin_bytes {
        if let Some(mut sin) = child.stdin.take() {
            sin.write_all(bytes)
                .map_err(|e| format!("{label} stdin 전달 실패: {e}"))?;
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{label} 프로세스 대기 실패: {e}"))?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    if !out.status.success() {
        return Err(format!("{label} 비정상 종료 코드: {:?}", out.status.code()));
    }
    if !out.stdout.is_empty() {
        return Err(format!(
            "{label} 통과 입력에서 예상치 못한 stdout 출력: {}",
            String::from_utf8_lossy(&out.stdout)
        ));
    }
    Ok(elapsed_ms)
}

fn median_ms(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

fn percentile_ms(samples: &[f64], pct: usize) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (sorted.len() * pct)
        .div_ceil(100)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_runs_flag_and_percentiles() {
        assert_eq!(parse_runs(&[]).unwrap(), 50);
        assert_eq!(
            parse_runs(&["--runs".to_string(), "30".to_string()]).unwrap(),
            30
        );
        assert_eq!(parse_runs(&["--runs=15".to_string()]).unwrap(), 15);
        assert!(parse_runs(&["--runs=0".to_string()]).is_err());
        assert!(parse_runs(&["--unknown".to_string()]).is_err());

        let vals = vec![10.0, 2.0, 8.0, 4.0, 6.0, 12.0, 14.0, 16.0, 18.0, 20.0];
        assert!((median_ms(&vals) - 11.0).abs() < 1e-9);
        assert!((percentile_ms(&vals, 95) - 20.0).abs() < 1e-9);
    }
}
