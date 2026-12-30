//! `clew sync` 네이티브 핸들러: 미리보기(unified diff) → 승인 등급 검증 → 관리 구간 + Orca 프로필 동기화 (V5-06 · V5-10).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_consent::{inspect_unapproved_commits_at, ConsentAction};
use clew_install::{
    detect_checkout_root_at, find_legacy_at, format_legacy_error, plan_orca_profiles_sync_at,
    sync_with_orca_at, OrcaSyncOptions,
};
use clew_kernel::atomic::display_path;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_observe::active_pending_count_lenient_at;
use clew_queue::unified_diff_lines;
use clew_rules::{plan_at, SyncPlanError, SyncWriteError};

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::{is_help_token, write_argparse_error};

fn format_unified_preview(path: &Path, new_bytes: &[u8]) -> String {
    let old_bytes = if path.exists() {
        fs::read(path).unwrap_or_default()
    } else {
        Vec::new()
    };
    let old_text = String::from_utf8_lossy(&old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let path_str = path.to_string_lossy();
    unified_diff_lines(&old_lines, &new_lines, &path_str, &path_str).join("\n")
}

fn write_sync_error<WErr: Write>(stderr: &mut WErr, msg: &str) -> i32 {
    if msg.starts_with("파일이 없다 (") {
        let _ = writeln!(stderr, "sync 실패: {msg}. `clew init`을 먼저 실행한다.");
    } else {
        let _ = writeln!(stderr, "sync 실패: {msg}");
    }
    1
}

fn run_sync_inner<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew sync [-h] [--yes]";
    const PROG: &str = "clew sync";

    let mut assume_yes = false;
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
                    "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --yes       묻지 않고 진행한다\n"
                );
                return 0;
            }
            if arg == "--yes" {
                assume_yes = true;
                continue;
            }
        }
        unrecognized.push(arg.as_str());
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let dev_repo_root = detect_checkout_root_at(&ctx.home);
    let found = match plan_at(&ctx.home, dev_repo_root.as_deref()) {
        Ok(p) => p,
        Err(SyncPlanError::Other(msg) | SyncPlanError::Region(msg)) => {
            return write_sync_error(stderr, &msg);
        }
        Err(SyncPlanError::Git(g)) => {
            return write_sync_error(stderr, &g.to_string());
        }
    };

    let orca_opts = OrcaSyncOptions {
        dev_repo_root: dev_repo_root.as_deref(),
        ..Default::default()
    };
    let (orca_plans, orca_warns) = match plan_orca_profiles_sync_at(&ctx.home, &orca_opts) {
        Ok(pair) => pair,
        Err(msg) => return write_sync_error(stderr, &msg),
    };

    for warning in found.warnings.iter().chain(orca_warns.iter()) {
        let _ = writeln!(stdout, "경고: {warning}");
    }

    if found.plans.is_empty() && orca_plans.is_empty() {
        let _ = writeln!(stdout, "바뀐 파일이 없다.");
        return 0;
    }

    let mut preview_lines = Vec::new();
    let mut targets: Vec<PathBuf> = vec![ctx.home.join(".clew")];
    for (path, new_bytes) in &found.plans {
        preview_lines.push(format!("바꾼다: {}", display_path(path)));
        preview_lines.push(format_unified_preview(path, new_bytes));
        targets.push(path.clone());
    }
    for (path, new_bytes) in &orca_plans {
        preview_lines.push(format!("바꾼다: {}", display_path(path)));
        preview_lines.push(format_unified_preview(path, new_bytes));
        targets.push(path.clone());
    }
    let preview_body = preview_lines.join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let touches_rules = match inspect_unapproved_commits_at(&ctx.home) {
        Ok(rep) => rep.touches_rules,
        Err(err) => return write_sync_error(stderr, &err.to_string()),
    };
    let action = if touches_rules {
        ConsentAction::SyncUnapprovedRules
    } else {
        ConsentAction::SyncApproved
    };

    let Some(approval) = confirm_with_consent(
        ctx,
        &action,
        assume_yes,
        "clew sync",
        &preview_body,
        targets,
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let existing_vault = read_profile_repo_at(&ctx.home)
        .ok()
        .and_then(|p| p.orca_vault);
    let legacy_files = find_legacy_at(&ctx.home, existing_vault.as_deref().map(Path::new));
    if !legacy_files.is_empty() {
        let _ = writeln!(stderr, "{}", format_legacy_error(&legacy_files));
        return 1;
    }

    match sync_with_orca_at(&ctx.home, &orca_opts, Some(&approval), false) {
        Ok((changed, _)) => {
            for path in changed {
                let _ = writeln!(stdout, "갱신: {}", path.display());
            }
            0
        }
        Err(SyncWriteError::Plan(SyncPlanError::Other(msg) | SyncPlanError::Region(msg))) => {
            write_sync_error(stderr, &msg)
        }
        Err(other) => write_sync_error(stderr, &other.to_string()),
    }
}

pub fn run_sync<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let code = run_sync_inner(args, ctx, stdout, stderr);
    if code != 2 {
        let count = active_pending_count_lenient_at(
            &ctx.home.join(".clew").join("pending"),
            ctx.now_utc().unix_secs,
        );
        if count > 0 {
            let _ = writeln!(stdout, "대기 제안 {count}건. 확인: clew pending");
        }
    }
    code
}
