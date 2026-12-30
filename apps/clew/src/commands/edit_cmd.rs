//! `clew edit <id> [--text <새 본문>]` 네이티브 핸들러 (V6-02 · V6-08).

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clew_consent::{record_profile_commit_locked, ApprovalTier, AssumeYesPolicy};
use clew_evolve::{edit_approve_locked_with_audit_at, ApproveError};
use clew_install::detect_checkout_root_at;
use clew_kernel::KernelLockError;
use clew_platform::{resolve_in_path_with_cwd, run_process, ProcessSpec};
use clew_queue::{
    prepare_edit_with_editor_at, prepare_edit_with_text_at, QueueTransitionError, StatsKind,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_tier_action;
use crate::commands::queue_cmds::{bump_weekly_counter, check_profile_started};
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

fn resolve_editor_program(raw_prog: &str, ctx: &CliContext) -> Option<PathBuf> {
    let cand = Path::new(raw_prog);
    if cand.is_absolute() {
        return cand.is_file().then(|| cand.to_path_buf());
    }
    if raw_prog.contains(['/', '\\']) {
        let joined = ctx.cwd.join(cand);
        return joined.is_file().then_some(joined);
    }
    let pathext = env::var_os("PATHEXT");
    match &ctx.path_override {
        Some(p) => resolve_in_path_with_cwd(
            raw_prog,
            Some(p.as_os_str()),
            pathext.as_deref(),
            Some(&ctx.cwd),
        ),
        None => resolve_in_path_with_cwd(
            raw_prog,
            env::var_os("PATH").as_deref(),
            pathext.as_deref(),
            Some(&ctx.cwd),
        ),
    }
}

fn spawn_editor_for_cli(
    cmd: &[String],
    file_path: &Path,
    ctx: &CliContext,
) -> io::Result<(i32, f64)> {
    let Some(first) = cmd.first() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty editor"));
    };
    // 무창 모드(적합성 시험 · 무인 환경)에서는 기본 메모장(`notepad`) 창을 절대 띄우지 않는다.
    if ctx.no_window
        && (first.eq_ignore_ascii_case("notepad") || first.eq_ignore_ascii_case("notepad.exe"))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "CLEW_NO_WINDOW blocks GUI notepad",
        ));
    }
    let Some(exe) = resolve_editor_program(first, ctx) else {
        return Err(io::Error::new(io::ErrorKind::NotFound, first.as_str()));
    };

    let started = Instant::now();
    if ctx.no_window {
        let mut spec = ProcessSpec::new(exe);
        spec.args = cmd[1..]
            .iter()
            .map(OsString::from)
            .chain(std::iter::once(file_path.as_os_str().to_os_string()))
            .collect();
        spec.cwd = Some(ctx.cwd.clone());
        spec.timeout = Duration::from_secs(30);
        let out = run_process(&spec).map_err(|e| io::Error::other(e.to_string()))?;
        Ok((out.exit_code.unwrap_or(1), started.elapsed().as_secs_f64()))
    } else {
        let mut proc = std::process::Command::new(exe);
        proc.args(&cmd[1..]).arg(file_path).current_dir(&ctx.cwd);
        #[cfg(windows)]
        proc.env("NoDefaultCurrentDirectoryInExePath", "1");
        let status = proc.status()?;
        Ok((status.code().unwrap_or(1), started.elapsed().as_secs_f64()))
    }
}

fn write_edit_error<WErr: Write>(msg: &str, stderr: &mut WErr) -> i32 {
    let _ = writeln!(stderr, "edit 실패: {msg}");
    if msg.contains("index.lock") {
        let _ = writeln!(stderr, "profile의 다른 git 작업이 끝난 뒤 다시 실행한다.");
    }
    1
}

pub fn run_edit<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew edit [-h] [--text TEXT] id";
    const PROG: &str = "clew edit";

    let mut id_opt: Option<&str> = None;
    let mut text_opt: Option<String> = None;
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
                    "usage: {USAGE}\n\npositional arguments:\n  id\n\noptions:\n  -h, --help   show this help message and exit\n  --text TEXT  편집기 대신 쓸 새 본문\n"
                );
                return 0;
            }
            match match_opt_with_value(args, idx, "--text") {
                Ok(Some((val, consumed))) => {
                    text_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --text: expected one argument",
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
        if id_opt.is_none() {
            id_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
        idx += 1;
    }

    let Some(proposal_id) = id_opt else {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            "the following arguments are required: id",
        );
    };
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }
    if !check_profile_started(&ctx.home, ctx.lang(), stderr) {
        return 1;
    }

    let editor_env = env::var("EDITOR").ok();
    let prep_res = match &text_opt {
        Some(txt) => prepare_edit_with_text_at(&ctx.home, proposal_id, txt),
        None => prepare_edit_with_editor_at(
            &ctx.home,
            proposal_id,
            editor_env.as_deref(),
            |cmd, path| spawn_editor_for_cli(cmd, path, ctx),
        ),
    };
    let prepared = match prep_res {
        Ok(p) => p,
        Err(QueueTransitionError::Editor(msg) | QueueTransitionError::Busy(msg)) => {
            let _ = writeln!(stderr, "{msg}");
            return 1;
        }
        Err(QueueTransitionError::NotFound(_)) => {
            let p = ctx
                .home
                .join(".clew")
                .join("pending")
                .join(format!("{proposal_id}.json"));
            let _ = writeln!(stderr, "없는 id이거나 파일이 없다: {}", p.display());
            return 1;
        }
        Err(other) => return write_edit_error(&other.to_string(), stderr),
    };

    let _ = writeln!(stdout, "{}", prepared.preview);
    let title = format!("clew edit {proposal_id}");
    let Some(approval) = confirm_with_tier_action(
        ctx,
        ApprovalTier::Tier2,
        "edit",
        AssumeYesPolicy::Forbidden,
        false,
        &title,
        &prepared.preview,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let dev_repo_root = detect_checkout_root_at(&ctx.home);
    let now_secs = ctx.now_utc().unix_secs;
    match edit_approve_locked_with_audit_at(
        &ctx.home,
        &ctx.local_root,
        dev_repo_root.as_deref(),
        &prepared,
        &approval,
        now_secs,
        |held, info| {
            record_profile_commit_locked(
                &ctx.home,
                held,
                info.tier,
                info.action,
                &info.commit_sha,
                Some(info.method),
                Some(&info.summary),
                ctx.test_now.as_deref(),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        },
    ) {
        Ok(outcome) => {
            bump_weekly_counter(ctx, StatsKind::Edit, stderr);
            for path in &outcome.changed {
                let _ = writeln!(stdout, "반영: {}", path.display());
            }
            let _ = writeln!(stdout, "수정 승인: {proposal_id}");
            0
        }
        Err(ApproveError::Lock(msg)) if msg == KernelLockError::Busy.to_string() => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        Err(ApproveError::CommittedNotSynced { message, .. }) => {
            let _ = writeln!(stderr, "{message}");
            1
        }
        Err(ApproveError::NotFound(path)) => {
            let _ = writeln!(stderr, "없는 id이거나 파일이 없다: {}", path.display());
            1
        }
        Err(other) => write_edit_error(&other.to_string(), stderr),
    }
}
