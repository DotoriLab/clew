//! `clew status` 네이티브 핸들러: 1줄 요약 및 `--json` (`schemas/snapshot.json` 스키마 검증 출력, V4-14).

use std::io::Write;

use clew_contracts::validate_status_snapshot_json;
use clew_kernel::i18n::t_for;
use clew_observe::{format_status_line_en, status_line_at, status_snapshot_at};

use crate::cli::CliContext;
use crate::commands::{is_help_token, write_argparse_error};

pub fn run_status<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew status [-h] [--json]";
    const PROG: &str = "clew status";

    let lang = ctx.lang();
    let mut json_mode = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in args {
        if !after_dd && arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let json_help = t_for(
                lang,
                "상태 스냅샷을 JSON(schemas/snapshot.json)으로 출력한다",
                "Output status snapshot as JSON (schemas/snapshot.json)",
            );
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --json      {json_help}\n"
            );
            return 0;
        }
        if !after_dd && arg == "--json" {
            json_mode = true;
        } else {
            unrecognized.push(arg.as_str());
        }
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let now_secs = ctx.now_utc().unix_secs;
    if json_mode {
        let snap = match status_snapshot_at(&ctx.home, &ctx.local_root, now_secs) {
            Ok(s) => s,
            Err(err) => {
                let msg = if lang.is_en() {
                    format!("status failed: {err}")
                } else {
                    format!("status 실패: {err}")
                };
                let _ = writeln!(stderr, "{msg}");
                return 1;
            }
        };
        let encoded = match serde_json::to_string_pretty(&snap) {
            Ok(s) => s,
            Err(err) => {
                let _ = writeln!(stderr, "status JSON 직렬화 실패: {err}");
                return 1;
            }
        };
        if let Err(err) = validate_status_snapshot_json(&encoded) {
            let _ = writeln!(stderr, "status JSON 스키마 검증 실패: {err}");
            return 1;
        }
        let _ = writeln!(stdout, "{encoded}");
        return 0;
    }

    match status_line_at(&ctx.home, &ctx.local_root, now_secs) {
        Ok(line) => {
            let formatted = if lang.is_en() {
                format_status_line_en(&line)
            } else {
                line
            };
            let _ = writeln!(stdout, "{formatted}");
            0
        }
        Err(err) => {
            let msg = if lang.is_en() {
                format!("status failed: {err}")
            } else {
                format!("status 실패: {err}")
            };
            let _ = writeln!(stderr, "{msg}");
            1
        }
    }
}
