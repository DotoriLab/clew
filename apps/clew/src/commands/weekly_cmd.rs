//! `clew weekly` 네이티브 핸들러: 주간 위생 요약 · 스케줄 안내 · `--deep`(`clew.exe evolve --deep` 자식 실행) (V4-10).

use std::io::Write;

use clew_evolve::{format_weekly_digest_with_audit, schedule_hint, WeeklyVaultSection};
use clew_observe::audit_at;
use clew_vault::{resolve_vault_at, scan_vault_hygiene};

use crate::cli::CliContext;
use crate::commands::{
    is_help_token, match_opt_with_value, spawn_self_captured, write_argparse_error,
};

pub fn run_weekly<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew weekly [-h] [--stale-days STALE_DAYS] [--deep] [--schedule-cmd]";
    const PROG: &str = "clew weekly";

    let mut stale_days: i64 = 60;
    let mut deep = false;
    let mut schedule_cmd = false;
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
                    "usage: {USAGE}\n\noptions:\n  -h, --help            show this help message and exit\n  --stale-days STALE_DAYS\n                        노후 노트 기준 일수 (기본 60)\n  --deep                주간 점검과 함께 `evolve --deep`도 실행\n  --schedule-cmd        주간 스케줄 등록 명령 예시만 출력\n"
                );
                return 0;
            }
            if arg == "--deep" {
                deep = true;
                idx += 1;
                continue;
            }
            if arg == "--schedule-cmd" {
                schedule_cmd = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(args, idx, "--stale-days") {
                Ok(Some((raw, consumed_next))) => {
                    match raw.trim().parse::<i64>() {
                        Ok(val) => stale_days = val,
                        Err(_) => {
                            return write_argparse_error(
                                stderr,
                                USAGE,
                                PROG,
                                &format!("argument --stale-days: invalid int value: '{raw}'"),
                            );
                        }
                    }
                    idx += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --stale-days: expected one argument",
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

    if schedule_cmd {
        let _ = writeln!(stdout, "{}", schedule_hint());
        return 0;
    }

    let clamped_days = stale_days.max(1).min(i64::from(u32::MAX)) as u32;
    let now = ctx.now_utc();
    let vault_sec = match resolve_vault_at(&ctx.home) {
        Ok(vault_path) => {
            let hyg = scan_vault_hygiene(&vault_path, clamped_days, now.timestamp_f64());
            WeeklyVaultSection::Scanned {
                total_notes: hyg.total_notes,
                stale_notes: hyg.stale_notes,
                orphan_notes: hyg.orphan_notes,
            }
        }
        Err(_) => WeeklyVaultSection::Unconfigured,
    };

    let audit_rep = audit_at(
        &ctx.home,
        &ctx.local_root,
        &ctx.audit_inputs("clew init".to_string()),
    );
    let digest = format_weekly_digest_with_audit(
        &ctx.home,
        clamped_days,
        &vault_sec,
        &audit_rep.weekly_reasons(),
    );
    let _ = writeln!(stdout, "{digest}");
    let _ = stdout.flush();

    if deep {
        return match spawn_self_captured(ctx, &["evolve", "--deep"]) {
            Ok(out) => {
                let _ = stdout.write_all(&out.stdout);
                let _ = stderr.write_all(&out.stderr);
                out.status.code().unwrap_or(1)
            }
            Err(err) => {
                let _ = writeln!(stderr, "weekly --deep 실행 실패: {err}");
                1
            }
        };
    }

    0
}
