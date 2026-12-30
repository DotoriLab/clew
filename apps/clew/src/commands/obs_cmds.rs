//! `clew report` 주간 카운터 명령 핸들러 (`clew/commands/report.py` 바이트 일치).

use std::io::Write;

use clew_observe::{format_report_line, read_stats_at, turn_costs_at, zero_stats, WEEKS_KEPT};

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

pub fn run_report<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew report [-h] [--weeks N]";
    const PROG: &str = "clew report";

    let mut weeks: usize = 1;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --weeks N\n"
            );
            return 0;
        }
        if !after_dd {
            match match_opt_with_value(args, i, "--weeks") {
                Ok(Some((raw_val, consumed_next))) => {
                    let Ok(parsed) = raw_val.trim().parse::<i64>() else {
                        return write_argparse_error(
                            stderr,
                            USAGE,
                            PROG,
                            &format!("argument --weeks: invalid int value: '{raw_val}'"),
                        );
                    };
                    if !(1..=(WEEKS_KEPT as i64)).contains(&parsed) {
                        return write_argparse_error(
                            stderr,
                            USAGE,
                            PROG,
                            &format!(
                                "argument --weeks: invalid choice: '{parsed}' (choose from 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)"
                            ),
                        );
                    }
                    weeks = parsed as usize;
                    i += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --weeks: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(arg);
        i += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let now = ctx.now_utc();
    let stats_path = ctx.local_root.join("stats.json");
    let rows = match read_stats_at(&stats_path, weeks, &now) {
        Ok(r) => r,
        Err(err) => {
            let _ = writeln!(stderr, "경고: 주간 카운터를 읽지 못했다: {err}");
            zero_stats(weeks, &now)
        }
    };

    let token_part = match turn_costs_at(&ctx.home) {
        Ok(costs) => {
            let total: usize = costs.iter().map(|r| r.region_tokens).sum();
            format!(" · 매 턴 고정 약 {total}토큰")
        }
        Err(_) => String::new(),
    };

    if let Some(((cur_week, cur_counts), earlier)) = rows.split_first() {
        let _ = writeln!(
            stdout,
            "{}{token_part}",
            format_report_line(cur_week, cur_counts)
        );
        for (week, counts) in earlier {
            let _ = writeln!(stdout, "{}", format_report_line(week, counts));
        }
    }
    0
}
