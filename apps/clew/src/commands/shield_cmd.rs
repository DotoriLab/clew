//! `clew shield` 네이티브 핸들러 (V6-08 · 결정 D10).

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::py_err::{format_python_json_decode_error, format_python_os_error};
use clew_platform::{
    parse_git_porcelain_z, resolve_in_path_with_cwd, resolve_python_in_path_with_cwd, run_process,
    ProcessError, ProcessSpec,
};
use clew_security::{is_forbidden_repo_path, scan_secrets};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::proof_cmd::resolve_target_cwd;
use crate::commands::relay_cmd::is_guard_scan_kind;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const USAGE: &str = "clew shield [-h] [--all] [--cwd CWD]";
const PROG: &str = "clew shield";
const GIT_SHIELD_TIMEOUT: Duration = Duration::from_secs(15);
const PY_SHIELD_TIMEOUT: Duration = Duration::from_secs(15);

const SHIELD_PY_CHECK_SCRIPT: &str = r#"import json, sys, traceback
out = []
for rel, full in json.load(sys.stdin):
    try:
        with open(full, "rb") as f:
            src = f.read()
        compile(src, full, "exec", dont_inherit=True)
    except Exception as exc:
        msg = "".join(traceback.format_exception_only(type(exc), exc))
        out.append([rel, msg])
sys.stdout.write(json.dumps(out, ensure_ascii=False))
"#;

fn changed_files(ctx: &CliContext, cwd: &Path, check_all: bool) -> Vec<PathBuf> {
    if !cwd.is_dir() {
        return Vec::new();
    }
    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    let Some(git_exe) = resolve_in_path_with_cwd(
        "git",
        path_var.as_deref(),
        pathext_var.as_deref(),
        Some(cwd),
    ) else {
        return Vec::new();
    };
    let mut spec = ProcessSpec::new(git_exe);
    spec.args = if check_all {
        vec![OsString::from("ls-files"), OsString::from("-z")]
    } else {
        vec![
            OsString::from("status"),
            OsString::from("--porcelain"),
            OsString::from("-z"),
        ]
    };
    spec.cwd = Some(cwd.to_path_buf());
    spec.timeout = GIT_SHIELD_TIMEOUT;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];

    let Ok(out) = run_process(&spec) else {
        return Vec::new();
    };
    if !out.success() {
        return Vec::new();
    }
    let stdout_str = out.stdout_utf8_lossy();
    let rels: Vec<String> = if check_all {
        stdout_str
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        parse_git_porcelain_z(&stdout_str)
    };

    let mut files: Vec<PathBuf> = rels
        .into_iter()
        .map(|rel| cwd.join(rel))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    files.dedup();
    files
}

fn check_python_files_d10<WErr: Write>(
    ctx: &CliContext,
    cwd: &Path,
    py_files: &[(String, PathBuf)],
    stderr: &mut WErr,
) -> (BTreeMap<String, String>, bool) {
    let mut errors = BTreeMap::new();
    if py_files.is_empty() {
        return (errors, false);
    }
    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    let Some(py_exe) =
        resolve_python_in_path_with_cwd(path_var.as_deref(), pathext_var.as_deref(), Some(cwd))
    else {
        let _ = writeln!(
            stderr,
            "경고: PATH에 Python이 없어 .py 구문 검사를 건너뛰었다."
        );
        return (errors, true);
    };

    let pairs: Vec<[String; 2]> = py_files
        .iter()
        .filter(|(_, full)| !is_link(full) && full.is_file())
        .map(|(rel, full)| [rel.clone(), full.to_string_lossy().into_owned()])
        .collect();
    if pairs.is_empty() {
        return (errors, false);
    }
    let Ok(stdin_payload) = serde_json::to_vec(&pairs) else {
        let _ = writeln!(
            stderr,
            "경고: Python 검사 입력 직렬화 실패로 .py 구문 검사를 건너뛰었다."
        );
        return (errors, true);
    };

    let mut spec = ProcessSpec::new(py_exe);
    spec.args = vec![
        OsString::from("-I"),
        OsString::from("-X"),
        OsString::from("utf8"),
        OsString::from("-B"),
        OsString::from("-c"),
        OsString::from(SHIELD_PY_CHECK_SCRIPT),
    ];
    spec.stdin_bytes = Some(stdin_payload);
    spec.timeout = PY_SHIELD_TIMEOUT;
    spec.remove_env_prefixes = vec!["PYTHON".to_string()];

    match run_process(&spec) {
        Ok(out) if out.success() => match serde_json::from_slice::<Vec<[String; 2]>>(&out.stdout) {
            Ok(rows) => {
                for [rel, msg] in rows {
                    errors.insert(rel, msg);
                }
                (errors, false)
            }
            Err(_) => {
                let _ = writeln!(
                    stderr,
                    "경고: Python 검사 출력 해석 실패로 .py 구문 검사를 건너뛰었다."
                );
                (errors, true)
            }
        },
        Ok(out) => {
            let code_label = out
                .exit_code
                .map_or_else(|| "비정상 종료".to_string(), |c| format!("exit {c}"));
            let _ = writeln!(
                stderr,
                "경고: Python 비정상 종료({code_label})로 .py 구문 검사를 건너뛰었다."
            );
            (errors, true)
        }
        Err(ProcessError::TimedOut(_)) => {
            let _ = writeln!(
                stderr,
                "경고: Python 실행 시간 초과(15초)로 .py 구문 검사를 건너뛰었다."
            );
            (errors, true)
        }
        Err(err) => {
            let reason = err
                .to_string()
                .lines()
                .next()
                .unwrap_or("실행 오류")
                .trim()
                .to_string();
            let _ = writeln!(
                stderr,
                "경고: Python 실행 실패로 .py 구문 검사를 건너뛰었다 ({reason})."
            );
            (errors, true)
        }
    }
}

fn check_files<WErr: Write>(
    ctx: &CliContext,
    cwd: &Path,
    files: &[PathBuf],
    stderr: &mut WErr,
) -> (Vec<String>, bool) {
    let mut pre_scanned: Vec<(String, PathBuf, Option<String>)> = Vec::with_capacity(files.len());
    let mut py_targets: Vec<(String, PathBuf)> = Vec::new();
    let mut issues = Vec::new();

    for path in files {
        let rel = path
            .strip_prefix(cwd)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if is_forbidden_repo_path(&rel) {
            pre_scanned.push((rel, path.clone(), None));
            continue;
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("py"))
        {
            py_targets.push((rel.clone(), path.clone()));
        }
        pre_scanned.push((rel, path.clone(), Some(String::new())));
    }

    let (py_errors, py_unchecked) = check_python_files_d10(ctx, cwd, &py_targets, stderr);

    for (rel, path, marker) in pre_scanned {
        if marker.is_none() {
            issues.push(format!("{rel}: 금지된 비밀 파일"));
            continue;
        }
        let raw = match fs::read(&path) {
            Ok(b) => b,
            Err(err) => {
                issues.push(format!(
                    "{rel}: 읽기 실패 ({})",
                    format_python_os_error(&err, &path)
                ));
                continue;
            }
        };
        let lossy = String::from_utf8_lossy(&raw);
        let text = strip_bom(&lossy);
        for hit in scan_secrets(text, &[]) {
            if is_guard_scan_kind(hit.kind) {
                issues.push(format!("{rel}:{}: {}", hit.line, hit.kind.korean_label()));
            }
        }
        let ext_low = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match ext_low.as_str() {
            "py" => {
                if let Some(msg) = py_errors.get(&rel) {
                    issues.push(format!("{rel}: Python 구문 오류 ({msg})"));
                }
            }
            "json" => {
                if let Err(err) = serde_json::from_str::<Value>(text) {
                    let py_msg = format_python_json_decode_error(text, &err);
                    issues.push(format!("{rel}: JSON 구문 오류 ({py_msg})"));
                }
            }
            "toml" => {
                if let Err(err) = text.parse::<toml_edit::DocumentMut>() {
                    issues.push(format!("{rel}: TOML 구문 오류 ({err})"));
                }
            }
            _ => {}
        }
    }
    (issues, py_unchecked)
}

pub fn run_shield<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut check_all = false;
    let mut cwd_opt: Option<String> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < args.len() {
        let s = args[idx].as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --all       변경 파일 대신 전체 추적 파일을 점검한다\n  --cwd CWD   대상 프로젝트 폴더 (기본: 현재 폴더)\n"
                );
                return 0;
            }
            if s == "--all" {
                check_all = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(args, idx, "--cwd") {
                Ok(Some((val, consumed))) => {
                    cwd_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --cwd: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(s);
        idx += 1;
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
    let files = changed_files(ctx, &cwd, check_all);
    if files.is_empty() {
        let _ = writeln!(stdout, "shield: 점검할 파일 없음 (통과)");
        return 0;
    }
    let (issues, py_unchecked) = check_files(ctx, &cwd, &files, stderr);
    if !issues.is_empty() {
        let _ = writeln!(
            stderr,
            "shield 차단: {}건 발견 ({}개 파일 점검):",
            issues.len(),
            files.len()
        );
        for line in issues.iter().take(30) {
            let _ = writeln!(stderr, "  - {line}");
        }
        return 1;
    }
    if py_unchecked {
        let _ = writeln!(
            stdout,
            "shield 통과: {}개 파일 (비밀값 · .json/.toml 구문 이상 없음, .py 미검사)",
            files.len()
        );
    } else {
        let _ = writeln!(
            stdout,
            "shield 통과: {}개 파일 (비밀값 · .py/.json/.toml 구문 이상 없음)",
            files.len()
        );
    }
    0
}
