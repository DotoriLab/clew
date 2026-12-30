//! `clew probe` 네이티브 핸들러: `diff` · `pack`(결정 D10 Python AST) · `ui` (V4-10).

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_install::format_python_json_decode_error;
use clew_platform::resolve_python_in_path_with_cwd;
use clew_probe::{
    analyze_diff, encode_snapshot_pretty, format_report, pack_paths_with_exe, run_git_diff,
    verify_pack_with_exe, SymbolPackOutcome, PYTHON_NO_INSTALL_NOTICE, UI_PROBE_JS,
};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew probe [-h] {diff,pack,ui} ...";
const TOP_PROG: &str = "clew probe";

fn resolve_against_cwd(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

fn resolve_probe_python(ctx: &CliContext) -> Option<PathBuf> {
    let pathext = env::var_os("PATHEXT");
    match &ctx.path_override {
        Some(p) => {
            resolve_python_in_path_with_cwd(Some(p.as_os_str()), pathext.as_deref(), Some(&ctx.cwd))
        }
        None => resolve_python_in_path_with_cwd(
            env::var_os("PATH").as_deref(),
            pathext.as_deref(),
            Some(&ctx.cwd),
        ),
    }
}

fn run_probe_ui<WOut: Write, WErr: Write>(
    args: &[String],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const UI_USAGE: &str = "clew probe ui [-h] [--print-js]";
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in args {
        if !after_dd && arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd {
            if is_help_token(arg) {
                let _ = write!(
                    stdout,
                    "usage: {UI_USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --print-js  브라우저 평가용 순수 JS 페이로드를 출력\n"
                );
                return 0;
            }
            if arg == "--print-js" {
                continue;
            }
        }
        unrecognized.push(arg.as_str());
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let _ = writeln!(stdout, "{UI_PROBE_JS}");
    0
}

fn run_probe_diff<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const DIFF_USAGE: &str = "clew probe diff [-h] [--staged] [--base REF] [--cwd CWD]";
    const DIFF_PROG: &str = "clew probe diff";

    let mut staged = false;
    let mut base: Option<String> = None;
    let mut cwd_opt = ".".to_string();
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = args[idx].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(arg) {
                let _ = write!(
                    stdout,
                    "usage: {DIFF_USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --staged    staged 변경만 검사\n  --base REF  기준 브랜치/커밋 대비 HEAD 검사\n  --cwd CWD   대상 저장소 경로\n"
                );
                return 0;
            }
            if arg == "--staged" {
                staged = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(args, idx, "--base") {
                Ok(Some((val, consumed))) => {
                    base = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        DIFF_USAGE,
                        DIFF_PROG,
                        "argument --base: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(args, idx, "--cwd") {
                Ok(Some((val, consumed))) => {
                    cwd_opt = val.to_string();
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        DIFF_USAGE,
                        DIFF_PROG,
                        "argument --cwd: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(arg);
        idx += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let target_cwd = resolve_against_cwd(&ctx.cwd, &cwd_opt);
    let (raw, truncated) = match run_git_diff(&target_cwd, staged, base.as_deref()) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = writeln!(stderr, "probe diff 실패: {err}");
            return 1;
        }
    };
    let rep = analyze_diff(&raw, truncated);
    let _ = writeln!(stdout, "{}", format_report(&rep));
    if rep.tier == "T2" {
        1
    } else {
        0
    }
}

fn run_probe_pack<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const PACK_USAGE: &str = "clew probe pack [-h] [--out JSON] [--verify JSON] [paths ...]";
    const PACK_PROG: &str = "clew probe pack";

    let mut out_opt: Option<String> = None;
    let mut verify_opt: Option<String> = None;
    let mut paths: Vec<String> = Vec::new();
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = args[idx].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(arg) {
                let _ = write!(
                    stdout,
                    "usage: {PACK_USAGE}\n\npositional arguments:\n  paths          대상 파일 또는 폴더\n\noptions:\n  -h, --help     show this help message and exit\n  --out JSON     스냅샷 JSON 저장 경로\n  --verify JSON  저장된 스냅샷 대비 누락 심볼 검증\n"
                );
                return 0;
            }
            match match_opt_with_value(args, idx, "--out") {
                Ok(Some((val, consumed))) => {
                    out_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        PACK_USAGE,
                        PACK_PROG,
                        "argument --out: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(args, idx, "--verify") {
                Ok(Some((val, consumed))) => {
                    verify_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        PACK_USAGE,
                        PACK_PROG,
                        "argument --verify: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            if arg.starts_with('-') && arg != "-" {
                unrecognized.push(arg);
                idx += 1;
                continue;
            }
        }
        paths.push(arg.to_string());
        idx += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    if let Some(verify_arg) = verify_opt {
        let verify_path = resolve_against_cwd(&ctx.cwd, &verify_arg);
        let raw_snap = match fs::read_to_string(&verify_path) {
            Ok(s) => s,
            Err(err) => {
                let _ = writeln!(stderr, "스냅샷 읽기 실패: {err}");
                return 1;
            }
        };
        let snap_val: Value = match serde_json::from_str(&raw_snap) {
            Ok(v) => v,
            Err(err) => {
                let py_msg = format_python_json_decode_error(&raw_snap, &err);
                let _ = writeln!(stderr, "스냅샷 읽기 실패: {py_msg}");
                return 1;
            }
        };

        let py_exe = resolve_probe_python(ctx);
        return match verify_pack_with_exe(py_exe.as_deref(), &snap_val, &ctx.cwd) {
            Ok(SymbolPackOutcome::SkippedNoPython) => {
                let _ = writeln!(stdout, "{PYTHON_NO_INSTALL_NOTICE}");
                0
            }
            Ok(SymbolPackOutcome::Completed(missing)) => {
                if !missing.is_empty() {
                    let _ = writeln!(stdout, "심볼 누락 {}건:", missing.len());
                    for line in missing {
                        let _ = writeln!(stdout, "- {line}");
                    }
                    1
                } else {
                    let _ = writeln!(stdout, "PASS · 스냅샷 심볼 누락 없음");
                    0
                }
            }
            Err(err) => {
                let _ = writeln!(stderr, "probe pack 실패: {err}");
                1
            }
        };
    }

    if paths.is_empty() {
        return write_argparse_error(
            stderr,
            PACK_USAGE,
            PACK_PROG,
            "대상 경로 또는 --verify <json>이 필요하다.",
        );
    }

    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let py_exe = resolve_probe_python(ctx);
    match pack_paths_with_exe(py_exe.as_deref(), &path_bufs, &ctx.cwd) {
        Ok(SymbolPackOutcome::SkippedNoPython) => {
            let _ = writeln!(stdout, "{PYTHON_NO_INSTALL_NOTICE}");
            0
        }
        Ok(SymbolPackOutcome::Completed(snap)) => {
            let encoded = match encode_snapshot_pretty(&snap) {
                Ok(s) => s,
                Err(err) => {
                    let _ = writeln!(stderr, "probe pack 실패: {err}");
                    return 1;
                }
            };
            if let Some(out_arg) = out_opt {
                let out_path = resolve_against_cwd(&ctx.cwd, &out_arg);
                if let Err(err) = fs::write(&out_path, &encoded) {
                    let _ = writeln!(stderr, "probe pack 실패: {err}");
                    return 1;
                }
                let _ = writeln!(
                    stdout,
                    "저장: {out_arg} (파일 {}개 · 심볼 {}개)",
                    snap.files.len(),
                    snap.total_symbols()
                );
            } else {
                let _ = write!(stdout, "{encoded}");
            }
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "probe pack 실패: {err}");
            1
        }
    }
}

pub fn run_probe<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let Some(first) = args.first().map(String::as_str) else {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        );
    };
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{diff,pack,ui}}\n    diff          git diff의 비밀값·테스트 훼손·except:pass·대량 삭제를 0-토큰 검사\n    pack          Python AST 심볼 체크리스트 생성 또는 누락 검증\n    ui            0-토큰 DOM 물리 결함 검사 JS 정본 출력(Orca·DevTools 즉시 실행)\n\noptions:\n  -h, --help      show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "ui" => run_probe_ui(&args[1..], stdout, stderr),
        "diff" => run_probe_diff(&args[1..], ctx, stdout, stderr),
        "pack" => run_probe_pack(&args[1..], ctx, stdout, stderr),
        other => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("argument action: invalid choice: '{other}' (choose from diff, pack, ui)"),
        ),
    }
}
