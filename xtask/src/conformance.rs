use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde::Deserialize;

use crate::conformance_case::{load_and_run_case, CaseKind, CaseOutcome, ImplRunner};
use crate::conformance_sandbox::Sandbox;
pub use crate::conformance_tree::discover_cases;
use crate::layers_input::workspace_root;

#[path = "conformance_v6.rs"]
pub mod conformance_v6;

#[cfg(test)]
#[path = "conformance_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "conformance_v5_tests.rs"]
mod v5_tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceArgs {
    pub impl_target: String,
    pub filter: Option<String>,
}

#[derive(Deserialize)]
struct MinimalMetadata {
    target_directory: String,
}

pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse_args(args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    match execute(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask conformance FAIL: {err}");
            ExitCode::from(1)
        }
    }
}

pub fn parse_args(args: &[String]) -> Result<ConformanceArgs, String> {
    let usage = "사용법: cargo xtask conformance --impl <clew-hook|clew|경로> [--filter <접두>]";
    let mut impl_target: Option<String> = None;
    let mut filter: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--impl" {
            let Some(val) = args.get(i + 1) else {
                return Err(usage.to_string());
            };
            impl_target = Some(val.clone());
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--impl=") {
            if val.is_empty() {
                return Err(usage.to_string());
            }
            impl_target = Some(val.to_string());
            i += 1;
        } else if arg == "--filter" {
            let Some(val) = args.get(i + 1) else {
                return Err(usage.to_string());
            };
            filter = Some(val.clone());
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--filter=") {
            filter = Some(val.to_string());
            i += 1;
        } else {
            return Err(format!("알 수 없는 인자 `{arg}`\n{usage}"));
        }
    }
    let Some(impl_target) = impl_target else {
        return Err(usage.to_string());
    };
    if impl_target == "python" {
        return Err(
            "Python 런타임이 제거되어 --impl python은 더 이상 지원하지 않습니다 (`--impl clew` 또는 `--impl clew-hook` 사용)."
                .to_string(),
        );
    }
    Ok(ConformanceArgs {
        impl_target,
        filter,
    })
}

fn execute(args: &ConformanceArgs) -> Result<(), String> {
    let root = workspace_root()?;
    let cases_root = root.join("tests").join("conformance").join("cases");

    let all_cases = discover_cases(&cases_root)?;
    let selected = select_cases(&all_cases, args.filter.as_deref())?;
    let runner = resolve_runner(&root, &args.impl_target)?;

    let outcomes = run_cases_parallel(&selected, &runner)?;
    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut failed_cases: Vec<(String, Vec<String>)> = Vec::new();
    for (case_id, outcome) in outcomes {
        match outcome {
            CaseOutcome::Passed => passed += 1,
            CaseOutcome::Skipped => skipped += 1,
            CaseOutcome::Failed(diffs) => failed_cases.push((case_id, diffs)),
        }
    }

    if !failed_cases.is_empty() {
        for (case_id, diffs) in &failed_cases {
            eprintln!("=== FAIL: {case_id} ===");
            for d in diffs {
                eprintln!("  - {d}");
            }
        }
        return Err(format!(
            "통과 {passed}건, 건너뜀 {skipped}건, 실패 {}건",
            failed_cases.len()
        ));
    }
    if passed == 0 {
        return Err(format!(
            "실행된 사례가 0건입니다 (건너뜀 {skipped}건 — 현재 --impl 대상 종류와 일치하는 사례 없음)"
        ));
    }

    println!(
        "xtask conformance ({}): OK (통과 {passed}건, 건너뜀 {skipped}건, 실패 0건)",
        args.impl_target
    );
    Ok(())
}

pub fn select_cases<'a>(
    all_cases: &'a [(String, PathBuf)],
    filter: Option<&str>,
) -> Result<Vec<&'a (String, PathBuf)>, String> {
    let prefixes: Vec<&str> = match filter {
        Some(raw) => {
            let parts: Vec<&str> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if parts.is_empty() {
                return Err(format!("--filter `{raw}`와 일치하는 사례가 0건입니다"));
            }
            parts
        }
        None => Vec::new(),
    };
    let selected: Vec<&'a (String, PathBuf)> = all_cases
        .iter()
        .filter(|(id, _)| {
            prefixes.is_empty() || prefixes.iter().any(|prefix| id.starts_with(prefix))
        })
        .collect();
    if selected.is_empty() {
        return Err(match filter {
            Some(prefix) => format!("--filter `{prefix}`와 일치하는 사례가 0건입니다"),
            None => "실행할 사례가 0건입니다".to_string(),
        });
    }
    Ok(selected)
}

fn run_cases_parallel(
    selected: &[&(String, PathBuf)],
    runner: &ImplRunner,
) -> Result<Vec<(String, CaseOutcome)>, String> {
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4)
        .min(selected.len());
    if workers <= 1 {
        let mut out = Vec::with_capacity(selected.len());
        for (id, dir) in selected {
            out.push((id.clone(), load_and_run_case(id, dir, runner)?));
        }
        return Ok(out);
    }
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(usize, Result<CaseOutcome, String>)>> =
        std::sync::Mutex::new(Vec::with_capacity(selected.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if idx >= selected.len() {
                    break;
                }
                let (id, dir) = selected[idx];
                let res = load_and_run_case(id, dir, runner);
                if let Ok(mut guard) = results.lock() {
                    guard.push((idx, res));
                }
            });
        }
    });
    let mut collected = results
        .into_inner()
        .map_err(|_| "병렬 워커 뮤텍스 손상".to_string())?;
    collected.sort_by_key(|(idx, _)| *idx);
    let mut ordered = Vec::with_capacity(collected.len());
    for (idx, res) in collected {
        ordered.push((selected[idx].0.clone(), res?));
    }
    Ok(ordered)
}

fn resolve_runner(root: &Path, impl_target: &str) -> Result<ImplRunner, String> {
    let py_exe = resolve_python_exe(root).ok();
    let repo_root = root.to_path_buf();
    match impl_target {
        "clew-hook" => Ok(ImplRunner {
            exe: build_and_locate_bin(root, "clew-hook")?,
            only_kind: Some(CaseKind::Hook),
            repo_root,
            py_exe,
        }),
        "clew" => Ok(ImplRunner {
            exe: build_and_locate_bin(root, "clew")?,
            only_kind: Some(CaseKind::Cli),
            repo_root,
            py_exe,
        }),
        custom => {
            let path = PathBuf::from(custom);
            if !path.is_file() {
                return Err(format!("실행 파일 경로를 찾을 수 없습니다: {custom}"));
            }
            Ok(ImplRunner {
                exe: path,
                only_kind: None,
                repo_root,
                py_exe,
            })
        }
    }
}

pub(crate) fn build_and_locate_bin(root: &Path, pkg_and_bin: &str) -> Result<PathBuf, String> {
    let manifest = root.join("Cargo.toml");
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "-p",
            pkg_and_bin,
            "--bin",
            pkg_and_bin,
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .current_dir(root)
        .output()
        .map_err(|e| format!("{pkg_and_bin} 빌드 실행 실패: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "{pkg_and_bin} 빌드 실패: {}",
            String::from_utf8_lossy(&build.stderr).trim()
        ));
    }
    let meta_out = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--locked",
            "--offline",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo metadata 실행 실패: {e}"))?;
    if !meta_out.status.success() {
        return Err(format!(
            "cargo metadata 실패: {}",
            String::from_utf8_lossy(&meta_out.stderr).trim()
        ));
    }
    let meta: MinimalMetadata = serde_json::from_slice(&meta_out.stdout)
        .map_err(|e| format!("cargo metadata JSON 오류: {e}"))?;
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let exe = PathBuf::from(meta.target_directory)
        .join("debug")
        .join(format!("{pkg_and_bin}{ext}"));
    if !exe.is_file() {
        return Err(format!("빌드된 실행 파일이 없습니다: {}", exe.display()));
    }
    Ok(exe)
}

pub fn resolve_python_exe(root: &Path) -> Result<PathBuf, String> {
    const PROBE: &[&str] = &[
        "-B",
        "-X",
        "utf8",
        "-P",
        "-c",
        "import sys; print(sys.executable)",
    ];
    let progs: &[(&str, bool)] = if cfg!(windows) {
        &[("py", true), ("python", false)]
    } else {
        &[("python3", false), ("python", false)]
    };
    for &(prog, use_py3) in progs {
        let mut cmd = Command::new(prog);
        if use_py3 {
            cmd.arg("-3");
        }
        if let Ok(out) = cmd.args(PROBE).current_dir(root).output() {
            if out.status.success() {
                if let Ok(s) = String::from_utf8(out.stdout) {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Ok(PathBuf::from(trimmed));
                    }
                }
            }
        }
    }
    Err("Python 3 실행 파일을 찾을 수 없습니다.".to_string())
}

pub fn build_effective_path(
    sandbox: &Sandbox,
    prepend_rels: &[String],
    hide_bins: &[String],
) -> Result<Option<OsString>, String> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for rel in prepend_rels {
        let dir = sandbox.resolve_virtual_rel(Path::new(rel))?;
        #[cfg(unix)]
        if dir.is_dir() {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten().filter(|e| e.path().is_file()) {
                    let _ = fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o755));
                }
            }
        }
        dirs.push(dir);
    }
    let orig_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    let has_host_clew = orig_dirs.iter().any(|d| dir_has_bin(d, "clew"));
    if prepend_rels.is_empty() && hide_bins.is_empty() && !has_host_clew {
        return Ok(None);
    }
    if hide_bins.is_empty() && !has_host_clew {
        dirs.extend(orig_dirs);
    } else {
        let orig_git = find_bin_in_dirs(&orig_dirs, "git");
        let kept: Vec<PathBuf> = orig_dirs
            .into_iter()
            .filter(|d| !dir_has_bin(d, "clew") && !hide_bins.iter().any(|b| dir_has_bin(d, b)))
            .collect();
        if find_bin_in_dirs(&kept, "git").is_none() {
            if let Some(git_exe) = orig_git {
                let shim_dir = sandbox.base.join("git_shim");
                fs::create_dir_all(&shim_dir)
                    .map_err(|e| format!("git_shim 폴더 생성 실패: {e}"))?;
                #[cfg(unix)]
                {
                    let _ = std::os::unix::fs::symlink(&git_exe, shim_dir.join("git"));
                }
                #[cfg(windows)]
                {
                    let body = format!("@echo off\r\n\"{}\" %*\r\n", git_exe.display());
                    let _ = fs::write(shim_dir.join("git.cmd"), body.as_bytes());
                }
                dirs.push(shim_dir);
            }
        }
        dirs.extend(kept);
    }
    std::env::join_paths(dirs)
        .map(Some)
        .map_err(|e| format!("PATH 조합 실패: {e}"))
}

fn dir_has_bin(dir: &Path, stem: &str) -> bool {
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat", ".com"]
    } else {
        &[""]
    };
    exts.iter()
        .any(|ext| dir.join(format!("{stem}{ext}")).is_file())
}

fn find_bin_in_dirs(dirs: &[PathBuf], stem: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    for d in dirs {
        for ext in exts {
            let cand = d.join(format!("{stem}{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}
