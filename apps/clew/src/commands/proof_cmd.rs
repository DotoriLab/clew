//! `clew proof {record,check}` 네이티브 핸들러 (V6-08).

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use clew_contracts::sha256_hex;
use clew_kernel::atomic::{strip_bom, write_atomic_bytes};
use clew_kernel::paths::resolve_existing_or_lexical;
use clew_kernel::py_err::format_python_os_error;
use clew_platform::{resolve_in_path_with_cwd, run_process, ProcessSpec};
use clew_security::is_forbidden_repo_path;
use serde_json::{json, Map, Value};

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew proof [-h] {record,check} ...";
const TOP_PROG: &str = "clew proof";
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const GIT_LS_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) fn resolve_target_cwd(base_cwd: &Path, cwd_arg: Option<&str>) -> PathBuf {
    let raw = match cwd_arg {
        Some(s) => {
            let p = Path::new(s);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                base_cwd.join(p)
            }
        }
        None => base_cwd.to_path_buf(),
    };
    let resolved = resolve_existing_or_lexical(&raw).unwrap_or(raw);
    let s = resolved.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        resolved
    }
}

fn decode_sha256_hex_32(hex_str: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    let bytes = hex_str.as_bytes();
    for (idx, slot) in out.iter_mut().enumerate() {
        let hi = (bytes[idx * 2] as char).to_digit(16).unwrap_or(0) as u8;
        let lo = (bytes[idx * 2 + 1] as char).to_digit(16).unwrap_or(0) as u8;
        *slot = (hi << 4) | lo;
    }
    out
}

fn collect_non_git_files(root: &Path, cur: &Path, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(cur) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|d| d.path())).collect();
    entries.sort();
    for p in entries {
        if p.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            collect_non_git_files(root, &p, out);
        } else if meta.is_file() {
            if let Ok(rel) = p.strip_prefix(root) {
                out.push(rel.to_string_lossy().into_owned());
            }
        }
    }
}

fn git_ls_files(ctx: &CliContext, cwd: &Path) -> Option<Vec<String>> {
    if !cwd.is_dir() {
        return None;
    }
    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    let git_exe = resolve_in_path_with_cwd(
        "git",
        path_var.as_deref(),
        pathext_var.as_deref(),
        Some(cwd),
    )?;
    let mut spec = ProcessSpec::new(git_exe);
    spec.args = vec![OsString::from("ls-files"), OsString::from("-z")];
    spec.cwd = Some(cwd.to_path_buf());
    spec.timeout = GIT_LS_TIMEOUT;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
    let out = run_process(&spec).ok()?;
    if !out.success() {
        return None;
    }
    Some(
        out.stdout_utf8_lossy()
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

fn source_hash(ctx: &CliContext, cwd: &Path) -> (String, usize) {
    let mut names = match git_ls_files(ctx, cwd) {
        Some(list) => list,
        None => {
            let mut list = Vec::new();
            collect_non_git_files(cwd, cwd, &mut list);
            list
        }
    };
    names.sort();

    let mut acc = Vec::new();
    let mut count = 0usize;
    for rel in names {
        if is_forbidden_repo_path(&rel) {
            continue;
        }
        let p = cwd.join(&rel);
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(file_bytes) = fs::read(&p) else {
            continue;
        };
        let file_digest = decode_sha256_hex_32(&sha256_hex(&file_bytes));
        acc.extend_from_slice(rel.as_bytes());
        acc.push(0);
        acc.extend_from_slice(&file_digest);
        count += 1;
    }
    let hex = sha256_hex(&acc);
    (hex[..24].to_string(), count)
}

fn load_records(proof_path: &Path) -> Map<String, Value> {
    if !proof_path.is_file() {
        return Map::new();
    }
    let Ok(raw) = fs::read_to_string(proof_path) else {
        return Map::new();
    };
    match serde_json::from_str::<Value>(strip_bom(&raw)) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn format_py_field(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => "None".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn run_proof_record<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew proof record [-h] [--cwd CWD] ...";
    const SUB_PROG: &str = "clew proof record";

    let mut cwd_opt: Option<String> = None;
    let mut remainder: Vec<String> = Vec::new();
    let mut idx = 0usize;

    while idx < sub_args.len() {
        let s = sub_args[idx].as_str();
        if s == "--" {
            remainder.extend_from_slice(&sub_args[idx..]);
            break;
        }
        if is_help_token(s) {
            let _ = write!(
                stdout,
                "usage: {SUB_USAGE}\n\npositional arguments:\n  cmd         실행할 시험 명령\n\noptions:\n  -h, --help  show this help message and exit\n  --cwd CWD   대상 프로젝트 폴더 (기본: 현재 폴더)\n"
            );
            return 0;
        }
        match match_opt_with_value(sub_args, idx, "--cwd") {
            Ok(Some((val, consumed))) => {
                cwd_opt = Some(val.to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return write_argparse_error(
                    stderr,
                    SUB_USAGE,
                    SUB_PROG,
                    "argument --cwd: expected one argument",
                );
            }
            Ok(None) => {}
        }
        if s.starts_with('-') {
            return write_argparse_error(
                stderr,
                TOP_USAGE,
                TOP_PROG,
                &format!("unrecognized arguments: {s}"),
            );
        }
        remainder.extend_from_slice(&sub_args[idx..]);
        break;
    }

    let cmd_tokens: Vec<String> = remainder.into_iter().filter(|c| c != "--").collect();
    if cmd_tokens.is_empty() {
        let _ = writeln!(
            stderr,
            "실행할 명령을 적어야 한다. 예: clew proof record -- python -m unittest"
        );
        return 2;
    }

    let cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
    let key = sha256_hex(cwd.to_string_lossy().as_bytes())[..16].to_string();
    let (before_hash, count) = source_hash(ctx, &cwd);

    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    let prog = if !cmd_tokens[0].contains(['/', '\\', ':']) {
        resolve_in_path_with_cwd(
            &cmd_tokens[0],
            path_var.as_deref(),
            pathext_var.as_deref(),
            Some(&cwd),
        )
        .unwrap_or_else(|| PathBuf::from(&cmd_tokens[0]))
    } else {
        PathBuf::from(&cmd_tokens[0])
    };

    let _ = stdout.flush();
    let _ = stderr.flush();
    let mut command = Command::new(&prog);
    command
        .args(&cmd_tokens[1..])
        .current_dir(&cwd)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    #[cfg(windows)]
    command.env("NoDefaultCurrentDirectoryInExePath", "1");
    if let Some(path_ov) = &ctx.path_override {
        command.env("PATH", path_ov);
    }

    let status_res = match command.status() {
        Ok(st) => st,
        Err(err) => {
            let _ = writeln!(
                stderr,
                "proof 실패: {}",
                format_python_os_error(&err, Path::new(&cmd_tokens[0]))
            );
            return 1;
        }
    };
    let rc = status_res.code().unwrap_or(1);

    let (after_hash, _) = source_hash(ctx, &cwd);
    let proof_path = ctx.home.join(".clew").join("proof.json");
    let mut records = load_records(&proof_path);
    records.insert(
        key,
        json!({
            "at": ctx.now_utc().format_iso_utc(),
            "cmd": cmd_tokens.join(" "),
            "returncode": rc,
            "hash": after_hash,
            "changed_during_run": before_hash != after_hash,
            "files": count,
        }),
    );
    let mut serialized =
        serde_json::to_string_pretty(&Value::Object(records)).unwrap_or_else(|_| "{}".to_string());
    serialized.push('\n');
    if let Err(err) = write_atomic_bytes(&proof_path, serialized.as_bytes(), false) {
        let _ = writeln!(
            stderr,
            "proof 실패: {}",
            format_python_os_error(&err, &proof_path)
        );
        return 1;
    }

    let status = if rc == 0 {
        "통과".to_string()
    } else {
        format!("실패(exit {rc})")
    };
    let _ = writeln!(
        stdout,
        "proof 기록함: {status} · 해시 {after_hash} ({count}개 파일)"
    );
    rc
}

fn run_proof_check<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew proof check [-h] [--cwd CWD]";
    const SUB_PROG: &str = "clew proof check";

    let mut cwd_opt: Option<String> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < sub_args.len() {
        let s = sub_args[idx].as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --cwd CWD   대상 프로젝트 폴더 (기본: 현재 폴더)\n"
                );
                return 0;
            }
            match match_opt_with_value(sub_args, idx, "--cwd") {
                Ok(Some((val, consumed))) => {
                    cwd_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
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
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
    let key = sha256_hex(cwd.to_string_lossy().as_bytes())[..16].to_string();
    let proof_path = ctx.home.join(".clew").join("proof.json");
    let records = load_records(&proof_path);
    let Some(rec) = records.get(&key).and_then(Value::as_object) else {
        let _ = writeln!(
            stdout,
            "미확인: 이 폴더의 proof 기록이 없다 (`clew proof record -- <시험 명령>`)"
        );
        return 1;
    };

    let (cur_hash, count) = source_hash(ctx, &cwd);
    let at_str = format_py_field(rec.get("at"));
    let rc_opt = rec.get("returncode").and_then(Value::as_i64);
    if rc_opt != Some(0) {
        let rc_str = format_py_field(rec.get("returncode"));
        let _ = writeln!(
            stdout,
            "실패 기록: 마지막 실행({at_str})이 exit {rc_str}로 끝났다"
        );
        return 1;
    }
    let rec_hash = rec.get("hash").and_then(Value::as_str);
    if rec_hash != Some(cur_hash.as_str()) {
        let prev_hash = format_py_field(rec.get("hash"));
        let _ = writeln!(
            stdout,
            "변경됨: 마지막 통과({at_str}, {prev_hash}) 이후 소스가 바뀌었다 (현재 {cur_hash})"
        );
        return 1;
    }
    let _ = writeln!(
        stdout,
        "일치: 마지막 통과({at_str}) 이후 소스 변경 없음 (해시 {cur_hash}, {count}개 파일)"
    );
    0
}

pub fn run_proof<WOut: Write, WErr: Write>(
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
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{record,check}}\n    record         시험 명령을 실행하고 통과 시 소스 해시를 기록한다\n    check          현재 소스가 마지막 통과 기록과 일치하는지 확인한다\n\noptions:\n  -h, --help       show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "record" => run_proof_record(&args[1..], ctx, stdout, stderr),
        "check" => run_proof_check(&args[1..], ctx, stdout, stderr),
        other if other.starts_with('-') => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", args.join(" ")),
        ),
        other => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("argument action: invalid choice: '{other}' (choose from record, check)"),
        ),
    }
}
