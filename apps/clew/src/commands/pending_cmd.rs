//! `clew pending` 네이티브 핸들러: 신호 정리 · 대기열 만료/임시 파일 정리 · 목록 조회 · `--show` 미리보기 (V4-10).

use std::io::Write;
use std::path::Path;

use clew_kernel::i18n::{t_for, Lang};
use clew_queue::{
    cleanup_for_pending_cmd_at, list_raw_v1_at, load_raw_at, render_preview_at, RawLoadError,
    RawPendingEntry,
};

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const FIELDS: [&str; 5] = ["id", "kind", "agent", "created", "summary"];
const NO_PROFILE_KO: &str = "profile 저장소가 없다. `clew init`을 먼저 실행한다.";
const NO_PROFILE_EN: &str = "Profile repository not found. Run `clew init` first.";

fn format_entry_line(entry: &RawPendingEntry, now_secs: i64, lang: Lang) -> String {
    let mut line = FIELDS
        .iter()
        .map(|field| entry.shown_field(field))
        .collect::<Vec<_>>()
        .join("  ");
    if entry.is_snoozed(now_secs) {
        let until = entry.shown_field("snoozed_until");
        if lang.is_en() {
            line.push_str(&format!("  snoozed until {until}"));
        } else {
            line.push_str(&format!("  나중에 {until}"));
        }
    }
    line
}

fn run_show<WOut: Write, WErr: Write>(
    pending_root: &Path,
    profile_root: &Path,
    proposal_id: &str,
    lang: Lang,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let entry = match load_raw_at(pending_root, proposal_id) {
        Ok(e) => e,
        Err(RawLoadError::NotFound) => {
            if lang.is_en() {
                let _ = writeln!(stderr, "Unknown id: {proposal_id}");
            } else {
                let _ = writeln!(stderr, "없는 id다: {proposal_id}");
            }
            return 1;
        }
        Err(err) => {
            if lang.is_en() {
                let _ = writeln!(stderr, "Failed to read proposal: {err}");
            } else {
                let _ = writeln!(stderr, "제안을 읽지 못했다: {err}");
            }
            return 1;
        }
    };

    let preview = match render_preview_at(profile_root, entry.payload()) {
        Ok(p) => p,
        Err(err) => {
            if lang.is_en() {
                let _ = writeln!(stderr, "Failed to read proposal: {err}");
            } else {
                let _ = writeln!(stderr, "제안을 읽지 못했다: {err}");
            }
            return 1;
        }
    };

    for field in FIELDS {
        let _ = writeln!(stdout, "{field}: {}", entry.shown_field(field));
    }
    let _ = writeln!(stdout);
    let _ = writeln!(stdout, "{preview}");
    0
}

pub fn run_pending<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew pending [-h] [--show ID]";
    const PROG: &str = "clew pending";

    let mut show_id: Option<String> = None;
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
                let show_help = t_for(
                    ctx.lang(),
                    "제안 1건의 미리보기",
                    "Preview a single proposal",
                );
                let _ = write!(
                    stdout,
                    "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --show ID   {show_help}\n"
                );
                return 0;
            }
            match match_opt_with_value(args, idx, "--show") {
                Ok(Some((val, consumed_next))) => {
                    show_id = Some(val.to_string());
                    idx += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --show: expected one argument",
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
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let lang = ctx.lang();
    let clew_root = ctx.home.join(".clew");
    let profile_root = clew_root.join("profile");
    if !profile_root.join(".git").is_dir() {
        let _ = writeln!(stderr, "{}", t_for(lang, NO_PROFILE_KO, NO_PROFILE_EN));
        return 1;
    }

    let now_secs = ctx.now_utc().unix_secs;
    clew_signals::prune_at(
        &ctx.local_root,
        now_secs,
        clew_signals::SIGNAL_RETENTION_DAYS,
    );

    let pending_root = clew_root.join("pending");
    let lock_path = clew_root.join("clew.lock");
    if let Err(err) = cleanup_for_pending_cmd_at(&lock_path, &pending_root, now_secs) {
        if lang.is_en() {
            let _ = writeln!(stderr, "pending failed: {err}");
        } else {
            let _ = writeln!(stderr, "pending 실패: {err}");
        }
        return 1;
    }

    if let Some(id) = show_id {
        return run_show(&pending_root, &profile_root, &id, lang, stdout, stderr);
    }

    let (entries, unreadable) = match list_raw_v1_at(&pending_root) {
        Ok(pair) => pair,
        Err(err) => {
            if lang.is_en() {
                let _ = writeln!(stderr, "pending failed: {err}");
            } else {
                let _ = writeln!(stderr, "pending 실패: {err}");
            }
            return 1;
        }
    };

    for entry in &entries {
        let _ = writeln!(stdout, "{}", format_entry_line(entry, now_secs, lang));
    }
    if unreadable > 0 {
        if lang.is_en() {
            let _ = writeln!(
                stdout,
                "{unreadable} unreadable file(s) occupy queue slots: {}",
                pending_root.display()
            );
        } else {
            let _ = writeln!(
                stdout,
                "읽지 못한 파일 {unreadable}개가 큐 자리를 차지한다: {}",
                pending_root.display()
            );
        }
    }
    if lang.is_en() {
        let _ = writeln!(stdout, "Pending: {}", entries.len());
    } else {
        let _ = writeln!(stdout, "대기 {}건", entries.len());
    }
    0
}
