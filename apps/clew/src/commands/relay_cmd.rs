//! `clew relay <agent>` 네이티브 핸들러 (V6-08).

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_agents::approved_rules_at;
use clew_contracts::ValueKind;
use clew_kernel::atomic::{strip_bom, write_atomic_bytes};
use clew_kernel::py_err::format_python_os_error;
use clew_platform::{resolve_in_path_with_cwd, run_process, ProcessSpec};
use clew_security::scan_secrets;

use crate::cli::CliContext;
use crate::commands::proof_cmd::resolve_target_cwd;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const USAGE: &str = "clew relay [-h] [--cwd CWD] [--out OUT] {claude,codex,antigravity}";
const PROG: &str = "clew relay";
const MAX_HANDOFF_CHARS: usize = 4000;
const GIT_RELAY_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn is_guard_scan_kind(kind: ValueKind) -> bool {
    matches!(
        kind,
        ValueKind::Email
            | ValueKind::Token
            | ValueKind::PrivateKey
            | ValueKind::SecretAssign
            | ValueKind::HomePath
            | ValueKind::Username
    )
}

fn git_output(ctx: &CliContext, cwd: &Path, git_args: &[&str]) -> String {
    if !cwd.is_dir() {
        return String::new();
    }
    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    let Some(git_exe) = resolve_in_path_with_cwd(
        "git",
        path_var.as_deref(),
        pathext_var.as_deref(),
        Some(cwd),
    ) else {
        return String::new();
    };
    let mut spec = ProcessSpec::new(git_exe);
    spec.args = git_args.iter().map(OsString::from).collect();
    spec.cwd = Some(cwd.to_path_buf());
    spec.timeout = GIT_RELAY_TIMEOUT;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
    match run_process(&spec) {
        Ok(out) if out.success() => out.stdout_utf8_lossy().trim().to_string(),
        _ => String::new(),
    }
}

fn sanitize_lines(text: String) -> (String, usize) {
    let bad_lines: BTreeSet<usize> = scan_secrets(&text, &[])
        .into_iter()
        .filter(|h| is_guard_scan_kind(h.kind))
        .map(|h| h.line)
        .collect();
    if bad_lines.is_empty() {
        return (text, 0);
    }
    let cleaned: Vec<&str> = text
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            if bad_lines.contains(&(idx + 1)) {
                "[clew relay: 비밀값/개인경로 마스킹됨 ***]"
            } else {
                line
            }
        })
        .collect();
    (cleaned.join("\n"), bad_lines.len())
}

fn build_relay_prompt(ctx: &CliContext, target_agent: &str, cwd: &Path) -> (String, usize) {
    let folder_name = cwd
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut parts = vec![
        format!("# clew relay → {target_agent}"),
        format!("작업 폴더: `{folder_name}` (이전 에이전트에서 이어받음)"),
        String::new(),
    ];

    let handoff = cwd.join("HANDOFF.md");
    if handoff.is_file() {
        let raw_bytes = fs::read(&handoff).unwrap_or_default();
        let lossy = String::from_utf8_lossy(&raw_bytes);
        let stripped = strip_bom(&lossy);
        let truncated: String = stripped.chars().take(MAX_HANDOFF_CHARS).collect();
        parts.push("## HANDOFF.md 요약".to_string());
        parts.push(truncated.trim().to_string());
        parts.push(String::new());
    } else {
        parts.push("## HANDOFF.md".to_string());
        parts.push("(없음 — git 변경과 최근 커밋을 기준으로 이어받는다)".to_string());
        parts.push(String::new());
    }

    let status = git_output(ctx, cwd, &["status", "--short"]);
    let diff_stat = git_output(ctx, cwd, &["diff", "--stat"]);
    let last_log = git_output(ctx, cwd, &["log", "-3", "--oneline"]);
    if !last_log.is_empty() {
        parts.extend([
            "## 최근 커밋".to_string(),
            "```text".to_string(),
            last_log,
            "```".to_string(),
            String::new(),
        ]);
    }
    if !status.is_empty() {
        parts.extend([
            "## git status".to_string(),
            "```text".to_string(),
            status,
            "```".to_string(),
            String::new(),
        ]);
    }
    if !diff_stat.is_empty() {
        parts.extend([
            "## git diff --stat".to_string(),
            "```text".to_string(),
            diff_stat,
            "```".to_string(),
            String::new(),
        ]);
    }

    let proj_rules = approved_rules_at(&ctx.local_root, cwd).unwrap_or_default();
    if !proj_rules.is_empty() {
        parts.push("## 승인된 프로젝트 규칙".to_string());
        for (name, rule_text) in proj_rules {
            parts.push(format!("### {name}\n{}", rule_text.trim()));
        }
        parts.push(String::new());
    }

    parts.push("위 인계 상태를 기준으로 다음 작업을 바로 이어서 진행해 주세요.".to_string());
    let mut raw = parts.join("\n").trim_end().to_string();
    raw.push('\n');
    sanitize_lines(raw)
}

pub fn run_relay<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut agent_opt: Option<&str> = None;
    let mut cwd_opt: Option<String> = None;
    let mut out_opt: Option<String> = None;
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
                    "usage: {USAGE}\n\npositional arguments:\n  {{claude,codex,antigravity}}\n                        이어받을 대상 에이전트\n\noptions:\n  -h, --help            show this help message and exit\n  --cwd CWD             대상 프로젝트 폴더 (기본: 현재 폴더)\n  --out OUT             추가로 저장할 파일 경로\n"
                );
                return 0;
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
            match match_opt_with_value(args, idx, "--out") {
                Ok(Some((val, consumed))) => {
                    out_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --out: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                idx += 1;
                continue;
            }
        }
        if agent_opt.is_none() {
            agent_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
        idx += 1;
    }

    let Some(raw_agent) = agent_opt else {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            "the following arguments are required: agent",
        );
    };
    if !matches!(raw_agent, "claude" | "codex" | "antigravity") {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!(
                "argument agent: invalid choice: '{raw_agent}' (choose from claude, codex, antigravity)"
            ),
        );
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
    if !cwd.is_dir() {
        let _ = writeln!(stderr, "폴더를 찾지 못했다: {}", cwd.display());
        return 1;
    }

    let (prompt, masked) = build_relay_prompt(ctx, raw_agent, &cwd);
    let relay_file = ctx
        .home
        .join(".clew")
        .join("relay")
        .join(format!("latest-{raw_agent}.md"));
    if let Err(err) = write_atomic_bytes(&relay_file, prompt.as_bytes(), false) {
        let _ = writeln!(
            stderr,
            "relay 실패: {}",
            format_python_os_error(&err, &relay_file)
        );
        return 1;
    }
    if let Some(out_raw) = out_opt {
        let out_path = if Path::new(&out_raw).is_absolute() {
            PathBuf::from(&out_raw)
        } else {
            ctx.cwd.join(&out_raw)
        };
        if let Err(err) = write_atomic_bytes(&out_path, prompt.as_bytes(), false) {
            let _ = writeln!(
                stderr,
                "relay 실패: {}",
                format_python_os_error(&err, &out_path)
            );
            return 1;
        }
    }

    let _ = write!(stdout, "{prompt}");
    let note = if masked > 0 {
        format!(" (민감 줄 {masked}건 *** 마스킹됨)")
    } else {
        String::new()
    };
    let _ = writeln!(stderr, "\n저장함: {}{note}", relay_file.display());
    0
}
