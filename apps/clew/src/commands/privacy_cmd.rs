//! `clew privacy {pause,resume,show,consent,wipe}` 네이티브 핸들러 (V5-06).

use std::fs;
use std::io::Write;
use std::path::Path;

use clew_consent::ConsentAction;
use clew_contracts::{parse_utc_timestamp_secs, AgentId, ConsentValue};
use clew_evolve::use_summary_at;
use clew_install::{
    consent_notice_at, consent_text_at, pause_collection_at, record_consent_at,
    resume_collection_at, wipe_at, wipe_plan_at,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::py_err::format_python_os_error;
use clew_kernel::state::read_salt_at;
use clew_observe::{
    active_pending_count_lenient_at, collection_text_at, read_stats_at, rule_count_at,
    signal_span_lenient_at,
};
use clew_queue::{EXPIRE_DAYS, QUEUE_CAP};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::consent_flow::{ask_privacy_consent, confirm_with_consent};
use crate::commands::{is_help_token, write_argparse_error};

const USAGE_MAIN: &str = "clew privacy [-h] {pause,resume,show,consent,wipe} ...";
const PROG_MAIN: &str = "clew privacy";

fn is_exact_iso_utc_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[19] == b'Z'
        && parse_utc_timestamp_secs(s).is_some()
}

fn count_snoozed_lenient_at(pending_dir: &Path, now_secs: i64) -> usize {
    if !pending_dir.is_dir() || is_link(pending_dir) {
        return 0;
    }
    let Ok(rd) = fs::read_dir(pending_dir) else {
        return 0;
    };
    let mut files: Vec<_> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json") && p.is_file())
        .collect();
    files.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    let oldest = now_secs - i64::from(EXPIRE_DAYS) * 86_400;
    let mut snoozed_count = 0usize;
    for path in files.into_iter().take(QUEUE_CAP) {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(strip_bom(&raw)) else {
            continue;
        };
        if obj.get("v").and_then(Value::as_i64) != Some(1)
            || obj.get("id").and_then(Value::as_str) != Some(stem)
        {
            continue;
        };
        let Some(created_secs) = obj
            .get("created")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
        else {
            continue;
        };
        if created_secs < oldest {
            continue;
        }
        let is_snoozed = obj
            .get("snoozed_until")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
            .is_some_and(|until| until > now_secs);
        if is_snoozed {
            snoozed_count += 1;
        }
    }
    snoozed_count
}
fn read_notified_stamp_at(local_root: &Path, agent: AgentId) -> String {
    let path = local_root.join(format!("notified.{}.json", agent.as_str()));
    if is_link(&path) {
        return "없음".to_string();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return "없음".to_string();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(strip_bom(&raw)) else {
        return "없음".to_string();
    };
    match map.get("last").and_then(Value::as_str) {
        Some(ts) if is_exact_iso_utc_stamp(ts) => ts.to_string(),
        _ => "없음".to_string(),
    }
}

fn build_privacy_show_lines(ctx: &CliContext) -> Vec<String> {
    let now = ctx.now_utc();
    let state_path = ctx.local_root.join("state.json");
    let salt_status = if read_salt_at(&state_path).is_some() {
        "있음"
    } else {
        "없음"
    };
    let mut lines = vec![format!(
        "수집: {} · 동의: {} · salt: {salt_status}",
        collection_text_at(&state_path),
        consent_text_at(&ctx.local_root),
    )];

    for agent in AgentId::ALL {
        let (count, first, last) =
            signal_span_lenient_at(&ctx.local_root, agent).unwrap_or((0, None, None));
        let detail = match (count, first, last) {
            (c, Some(f), Some(l)) if c > 0 => format!("{c}줄 ({f} ~ {l})"),
            _ => "없음".to_string(),
        };
        lines.push(format!("신호 {}: {detail}", agent.as_str()));
    }

    let pending_dir = ctx.home.join(".clew").join("pending");
    let snoozed = count_snoozed_lenient_at(&pending_dir, now.unix_secs);
    let active = active_pending_count_lenient_at(&pending_dir, now.unix_secs);
    lines.push(format!("대기 제안: {active}건 (미룬 건 {snoozed})"));

    for agent in AgentId::ALL {
        lines.push(format!(
            "알림 시각 {}: {}",
            agent.as_str(),
            read_notified_stamp_at(&ctx.local_root, agent)
        ));
    }

    let stats_path = ctx.local_root.join("stats.json");
    if is_link(&stats_path) || stats_path.is_dir() {
        lines.push("주간 카운터: 읽지 못했다".to_string());
    } else {
        match read_stats_at(&stats_path, 1, &now) {
            Ok(rows) if rows.len() == 1 => {
                let (week, counts) = &rows[0];
                lines.push(format!(
                    "주간 카운터 {week}: 승인 {} · 거절 {} · 수정 {}",
                    counts.approve, counts.reject, counts.edit
                ));
            }
            _ => lines.push("주간 카운터: 읽지 못했다".to_string()),
        }
    }

    let (used, days) =
        use_summary_at(&ctx.local_root.join("rule_use.json"), &now).unwrap_or((0, 0));
    lines.push(format!("규칙 사용 기록: 규칙 {used}개 · /evolve {days}일"));
    let rules_n = rule_count_at(&ctx.home);
    lines.push(format!("승인 규칙: {rules_n}개 (wipe가 지우지 않는다)"));
    lines.push(format!(
        "저장 위치: {} · {}",
        ctx.local_root.display(),
        pending_dir.display()
    ));
    lines
}

fn check_no_extra_args<WOut: Write, WErr: Write>(
    sub: &str,
    rest: &[String],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Option<i32> {
    let usage = format!("clew privacy {sub} [-h]");
    let mut unrecognized = Vec::new();
    for arg in rest {
        if is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {usage}\n\noptions:\n  -h, --help  show this help message and exit\n"
            );
            return Some(0);
        }
        unrecognized.push(arg.as_str());
    }
    if !unrecognized.is_empty() {
        return Some(write_argparse_error(
            stderr,
            USAGE_MAIN,
            PROG_MAIN,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        ));
    }
    None
}

pub fn run_privacy<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let Some(first) = args.first().map(String::as_str) else {
        return write_argparse_error(
            stderr,
            USAGE_MAIN,
            PROG_MAIN,
            "the following arguments are required: action",
        );
    };
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {USAGE_MAIN}\n\npositional arguments:\n  {{pause,resume,show,consent,wipe}}\n\noptions:\n  -h, --help            show this help message and exit\n"
        );
        return 0;
    }

    let state_path = ctx.local_root.join("state.json");
    let rest = &args[1..];

    match first {
        "pause" => {
            if let Some(code) = check_no_extra_args("pause", rest, stdout, stderr) {
                return code;
            }
            match pause_collection_at(&ctx.local_root) {
                Ok(()) => {
                    let _ = writeln!(stdout, "수집 멈춤. 다시 켜기: clew privacy resume");
                    0
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "privacy pause 실패: {}",
                        format_python_os_error(&err, &state_path)
                    );
                    1
                }
            }
        }
        "resume" => {
            if let Some(code) = check_no_extra_args("resume", rest, stdout, stderr) {
                return code;
            }
            match resume_collection_at(&ctx.local_root) {
                Ok(()) => {
                    let _ = writeln!(stdout, "수집: {}", collection_text_at(&state_path));
                    0
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "privacy resume 실패: {}",
                        format_python_os_error(&err, &state_path)
                    );
                    1
                }
            }
        }
        "show" => {
            if let Some(code) = check_no_extra_args("show", rest, stdout, stderr) {
                return code;
            }
            for line in build_privacy_show_lines(ctx) {
                let _ = writeln!(stdout, "{line}");
            }
            0
        }
        "consent" => {
            const USAGE: &str = "clew privacy consent [-h] [--no]";
            let mut decline = false;
            let mut unrecognized = Vec::new();
            for arg in rest {
                if is_help_token(arg) {
                    let _ = write!(
                        stdout,
                        "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --no        거부를 기록한다\n"
                    );
                    return 0;
                }
                if arg == "--no" {
                    decline = true;
                    continue;
                }
                unrecognized.push(arg.as_str());
            }
            if !unrecognized.is_empty() {
                return write_argparse_error(
                    stderr,
                    USAGE_MAIN,
                    PROG_MAIN,
                    &format!("unrecognized arguments: {}", unrecognized.join(" ")),
                );
            }

            let notice = consent_notice_at(&ctx.local_root);
            let _ = writeln!(stdout, "{notice}");
            let chosen = if decline {
                Some(ConsentValue::No)
            } else {
                ask_privacy_consent(ctx, &notice, stdout, stderr).map(|_| ConsentValue::Yes)
            };
            let Some(val) = chosen else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            let now_iso = ctx.now_utc().format_iso_utc();
            match record_consent_at(&ctx.local_root, val, Some(&now_iso)) {
                Ok(()) => {
                    let _ = writeln!(stdout, "동의: {}", consent_text_at(&ctx.local_root));
                    let _ = writeln!(stdout, "수집: {}", collection_text_at(&state_path));
                    0
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "privacy consent 실패: {}",
                        format_python_os_error(&err, &state_path)
                    );
                    1
                }
            }
        }
        "wipe" => {
            const USAGE: &str = "clew privacy wipe [-h] [--yes]";
            let mut assume_yes = false;
            let mut unrecognized = Vec::new();
            for arg in rest {
                if is_help_token(arg) {
                    let _ = write!(
                        stdout,
                        "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --yes       묻지 않고 지운다\n"
                    );
                    return 0;
                }
                if arg == "--yes" {
                    assume_yes = true;
                    continue;
                }
                unrecognized.push(arg.as_str());
            }
            if !unrecognized.is_empty() {
                return write_argparse_error(
                    stderr,
                    USAGE_MAIN,
                    PROG_MAIN,
                    &format!("unrecognized arguments: {}", unrecognized.join(" ")),
                );
            }

            let plan = wipe_plan_at(&ctx.home, &ctx.local_root);
            let mut preview_lines = vec!["지울 파일 수".to_string()];
            for (name, files) in &plan {
                preview_lines.push(format!("  {name}: {}개", files.len()));
            }
            let preview_body = preview_lines.join("\n");
            let _ = writeln!(stdout, "{preview_body}");

            let Some(approval) = confirm_with_consent(
                ctx,
                &ConsentAction::PrivacyWipe,
                assume_yes,
                "clew privacy wipe",
                &preview_body,
                vec![ctx.home.join(".clew"), ctx.local_root.clone()],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };

            match wipe_at(&ctx.home, &ctx.local_root, &approval) {
                Ok((removed, errors)) => {
                    for (name, count) in removed {
                        let _ = writeln!(stdout, "지움: {name} {count}개");
                    }
                    let _ = writeln!(stdout, "salt: 새 값으로 바꿨다");
                    let _ = writeln!(stdout, "남김: profile/ · consent · pause");
                    for msg in &errors {
                        let _ = writeln!(stderr, "{msg}");
                    }
                    if errors.is_empty() {
                        0
                    } else {
                        1
                    }
                }
                Err(err) => {
                    let _ = writeln!(stderr, "privacy wipe 실패: {err}");
                    1
                }
            }
        }
        other => write_argparse_error(
            stderr,
            USAGE_MAIN,
            PROG_MAIN,
            &format!(
                "argument action: invalid choice: '{other}' (choose from 'pause', 'resume', 'show', 'consent', 'wipe')"
            ),
        ),
    }
}
