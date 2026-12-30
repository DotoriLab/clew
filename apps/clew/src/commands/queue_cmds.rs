//! `clew approve`, `clew reject`, `clew later` 네이티브 핸들러 (V6-02 · V6-08).

use std::io::Write;
use std::path::Path;

use clew_consent::{record_profile_commit_locked, ApprovalTier, AssumeYesPolicy};
use clew_evolve::{approve_locked_with_audit_at, ApproveError};
use clew_install::detect_checkout_root_at;
use clew_kernel::i18n::{t_for, Lang};
use clew_kernel::py_err::format_python_os_error;
use clew_kernel::KernelLockError;
use clew_queue::{
    apply_reject_at, bump_stats_at, later_at, prepare_approve_at, prepare_reject_at,
    QueueTransitionError, QueueWriteError, StatsKind, SNOOZE_MAX_DAYS,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_tier_action;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const NO_PROFILE_KO: &str = "profile 저장소가 없다. `clew init`을 먼저 실행한다.";
const NO_PROFILE_EN: &str = "Profile repository not found. Run `clew init` first.";

pub(crate) fn check_profile_started<WErr: Write>(
    home: &Path,
    lang: Lang,
    stderr: &mut WErr,
) -> bool {
    if !home.join(".clew").join("profile").join(".git").is_dir() {
        let _ = writeln!(stderr, "{}", t_for(lang, NO_PROFILE_KO, NO_PROFILE_EN));
        return false;
    }
    true
}

pub(crate) fn bump_weekly_counter<WErr: Write>(
    ctx: &CliContext,
    kind: StatsKind,
    stderr: &mut WErr,
) {
    let stats_path = ctx.local_root.join("stats.json");
    let now = ctx.now_utc();
    if let Err(err) = bump_stats_at(&stats_path, kind, &now) {
        let detail = match err {
            QueueWriteError::Io(io_err) => format_python_os_error(&io_err, &stats_path),
            other => other.to_string(),
        };
        if ctx.lang().is_en() {
            let _ = writeln!(stderr, "Warning: failed to update weekly counter: {detail}");
        } else {
            let _ = writeln!(stderr, "경고: 주간 카운터를 쓰지 못했다: {detail}");
        }
    }
}

fn parse_single_positional_id<'a, WOut: Write, WErr: Write>(
    args: &'a [String],
    usage: &str,
    prog: &str,
    help_body: &str,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<&'a str, i32> {
    let mut id_opt: Option<&'a str> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in args {
        let s = arg.as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && is_help_token(s) {
            let _ = write!(stdout, "{help_body}");
            return Err(0);
        }
        if !after_dd && s.starts_with('-') {
            unrecognized.push(s);
        } else if id_opt.is_none() {
            id_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
    }
    if let Some(id) = id_opt {
        if !unrecognized.is_empty() {
            return Err(write_argparse_error(
                stderr,
                usage,
                prog,
                &format!("unrecognized arguments: {}", unrecognized.join(" ")),
            ));
        }
        Ok(id)
    } else {
        Err(write_argparse_error(
            stderr,
            usage,
            prog,
            "the following arguments are required: id",
        ))
    }
}

fn write_approve_or_edit_fail<WErr: Write>(cmd_label: &str, msg: &str, stderr: &mut WErr) -> i32 {
    let _ = writeln!(stderr, "{cmd_label} 실패: {msg}");
    if msg.contains("index.lock") {
        let _ = writeln!(stderr, "profile의 다른 git 작업이 끝난 뒤 다시 실행한다.");
    }
    1
}

pub fn run_approve<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew approve [-h] id";
    const PROG: &str = "clew approve";
    const HELP: &str = "usage: clew approve [-h] id\n\npositional arguments:\n  id\n\noptions:\n  -h, --help  show this help message and exit\n";

    let proposal_id = match parse_single_positional_id(args, USAGE, PROG, HELP, stdout, stderr) {
        Ok(id) => id,
        Err(code) => return code,
    };
    if !check_profile_started(&ctx.home, ctx.lang(), stderr) {
        return 1;
    }

    let prepared = match prepare_approve_at(&ctx.home, proposal_id) {
        Ok(p) => p,
        Err(QueueTransitionError::Busy(msg)) => {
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
        Err(other) => return write_approve_or_edit_fail("approve", &other.to_string(), stderr),
    };

    let _ = writeln!(stdout, "{}", prepared.preview);
    let title = format!("clew approve {proposal_id}");
    let Some(approval) = confirm_with_tier_action(
        ctx,
        ApprovalTier::Tier2,
        "approve",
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
    match approve_locked_with_audit_at(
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
            bump_weekly_counter(ctx, StatsKind::Approve, stderr);
            for path in &outcome.changed {
                let _ = writeln!(stdout, "반영: {}", path.display());
            }
            if outcome.changed.is_empty() {
                let _ = writeln!(stdout, "커밋했다. 바뀐 에이전트 파일은 없다.");
            }
            0
        }
        Err(ApproveError::Lock(msg)) if msg == KernelLockError::Busy.to_string() => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        Err(ApproveError::CommittedNotSynced { message, .. }) => {
            bump_weekly_counter(ctx, StatsKind::Approve, stderr);
            let _ = writeln!(stderr, "{message}");
            1
        }
        Err(ApproveError::NotFound(path)) => {
            let _ = writeln!(stderr, "없는 id이거나 파일이 없다: {}", path.display());
            1
        }
        Err(other) => write_approve_or_edit_fail("approve", &other.to_string(), stderr),
    }
}

pub fn run_reject<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew reject [-h] id";
    const PROG: &str = "clew reject";
    const HELP: &str = "usage: clew reject [-h] id\n\npositional arguments:\n  id\n\noptions:\n  -h, --help  show this help message and exit\n";

    let proposal_id = match parse_single_positional_id(args, USAGE, PROG, HELP, stdout, stderr) {
        Ok(id) => id,
        Err(code) => return code,
    };
    if !check_profile_started(&ctx.home, ctx.lang(), stderr) {
        return 1;
    }

    let prepared = match prepare_reject_at(&ctx.home, proposal_id) {
        Ok(p) => p,
        Err(QueueTransitionError::Busy(msg)) => {
            let _ = writeln!(stderr, "{msg}");
            return 1;
        }
        Err(QueueTransitionError::NotFound(_)) => {
            let _ = writeln!(stderr, "없는 id다: {proposal_id}");
            return 1;
        }
        Err(other) => {
            let _ = writeln!(stderr, "reject 실패: {other}");
            return 1;
        }
    };

    let _ = writeln!(stdout, "{}", prepared.summary);
    let title = format!("clew reject {proposal_id}");
    let Some(approval) = confirm_with_tier_action(
        ctx,
        ApprovalTier::Tier1,
        "reject",
        AssumeYesPolicy::Forbidden,
        false,
        &title,
        &prepared.summary,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let now = ctx.now_utc();
    match apply_reject_at(&ctx.home, &ctx.local_root, &prepared, &approval, &now) {
        Ok(()) => {
            bump_weekly_counter(ctx, StatsKind::Reject, stderr);
            let _ = writeln!(stdout, "거절: {proposal_id}");
            0
        }
        Err(QueueTransitionError::Busy(msg)) => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        Err(QueueTransitionError::NotFound(_)) => {
            let _ = writeln!(stderr, "없는 id다: {proposal_id}");
            1
        }
        Err(other) => {
            let _ = writeln!(stderr, "reject 실패: {other}");
            1
        }
    }
}

pub fn run_later<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew later [-h] [--days N] id";
    const PROG: &str = "clew later";

    let mut id_opt: Option<&str> = None;
    let mut days: u32 = 1;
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
                    "usage: {USAGE}\n\npositional arguments:\n  id\n\noptions:\n  -h, --help  show this help message and exit\n  --days N    1 ~ {SNOOZE_MAX_DAYS} (기본 1)\n"
                );
                return 0;
            }
            match match_opt_with_value(args, idx, "--days") {
                Ok(Some((raw, consumed))) => {
                    let Ok(parsed) = raw.trim().parse::<i64>() else {
                        return write_argparse_error(
                            stderr,
                            USAGE,
                            PROG,
                            &format!("argument --days: invalid int value: '{raw}'"),
                        );
                    };
                    if !(1..=i64::from(SNOOZE_MAX_DAYS)).contains(&parsed) {
                        let choices = (1..=SNOOZE_MAX_DAYS)
                            .map(|n| n.to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        return write_argparse_error(
                            stderr,
                            USAGE,
                            PROG,
                            &format!(
                                "argument --days: invalid choice: '{parsed}' (choose from {choices})"
                            ),
                        );
                    }
                    days = parsed as u32;
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --days: expected one argument",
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

    let now = ctx.now_utc();
    match later_at(&ctx.home, &ctx.local_root, proposal_id, days, &now) {
        Ok(until) => {
            let _ = writeln!(
                stdout,
                "나중에: {proposal_id} ({until}까지 알림 · status 건수에서 뺀다)"
            );
            0
        }
        Err(QueueTransitionError::Busy(msg)) => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        Err(QueueTransitionError::NotFound(_)) => {
            let _ = writeln!(stderr, "없는 id다: {proposal_id}");
            1
        }
        Err(other) => {
            let _ = writeln!(stderr, "later 실패: {other}");
            1
        }
    }
}
