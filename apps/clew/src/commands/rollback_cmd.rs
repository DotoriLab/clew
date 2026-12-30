//! `clew rollback` 네이티브 핸들러 (V6-02 · V6-08).

use std::io::Write;

use clew_consent::{record_profile_commit_locked, ApprovalTier, AssumeYesPolicy};
use clew_evolve::{last_approval_at, rollback_locked_with_audit_at, RollbackError};
use clew_install::detect_checkout_root_at;
use clew_kernel::KernelLockError;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_tier_action;
use crate::commands::queue_cmds::check_profile_started;
use crate::commands::{is_help_token, write_argparse_error};

pub fn run_rollback<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew rollback [-h]";
    const PROG: &str = "clew rollback";

    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    for arg in args {
        let s = arg.as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && is_help_token(s) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n"
            );
            return 0;
        }
        unrecognized.push(s);
    }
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

    let target = {
        let clew_root = ctx.home.join(".clew");
        let _held = match clew_kernel::acquire_lock(Some(&clew_root.join("clew.lock"))) {
            Ok(h) => h,
            Err(KernelLockError::Busy) => {
                let _ = writeln!(stderr, "{}", KernelLockError::Busy);
                return 1;
            }
            Err(err) => {
                let _ = writeln!(stderr, "rollback 실패: {err}");
                return 1;
            }
        };
        match last_approval_at(&ctx.home) {
            Ok(pair) => pair,
            Err(err) => {
                let _ = writeln!(stderr, "rollback 실패: {err}");
                return 1;
            }
        }
    };

    let summary = format!("되돌릴 승인: {}", target.1);
    let _ = writeln!(stdout, "{summary}");
    let Some(approval) = confirm_with_tier_action(
        ctx,
        ApprovalTier::Tier2,
        "rollback",
        AssumeYesPolicy::Forbidden,
        false,
        "clew rollback",
        &summary,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let dev_repo_root = detect_checkout_root_at(&ctx.home);
    match rollback_locked_with_audit_at(
        &ctx.home,
        dev_repo_root.as_deref(),
        &target,
        &approval,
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
            let _ = writeln!(stdout, "되돌림: {}", outcome.subject);
            for path in outcome.changed {
                let _ = writeln!(stdout, "갱신: {}", path.display());
            }
            0
        }
        Err(RollbackError::Lock(msg)) if msg == KernelLockError::Busy.to_string() => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        Err(RollbackError::CommittedNotSynced { message, .. }) => {
            let _ = writeln!(
                stderr,
                "되돌림은 끝났다. 다시 `rollback`하지 않는다.\n{message}"
            );
            1
        }
        Err(other) => {
            let _ = writeln!(stderr, "rollback 실패: {other}");
            1
        }
    }
}
