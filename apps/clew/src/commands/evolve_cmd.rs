//! `clew evolve` 네이티브 핸들러: `--prepare` · `--submit` · `--auto` ·
//! `--deep`(V6-07 등급 2 외부 전송 동의) · `--review`(V6-07 등급 2) · `--rewrite`(V6-02 / D18 등급 2).

use std::env;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use clew_consent::{ApprovalTier, AssumeYesPolicy};
use clew_contracts::AgentId;
use clew_evolve::{
    auto_propose_locked_at, deep_propose_at, find_deep_cli_in_path, prepare_evolve_at,
    review_proposal_at, rewrite_pending_text_locked_at, run_deep_cli_spec, submit_evolve_at,
    DeepCliSpec, EvolveError, FnDeepCliRunner, DEEP_CLI_TIMEOUT_SECS,
};
use clew_kernel::settings_edit::py_json_dumps;
use clew_queue::{
    cleanup_unlocked_at, count_queue_at, list_raw_v1_at, prune_signals_at, QUEUE_CAP,
};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_tier_action;
use crate::commands::queue_cmds::check_profile_started;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const EVOLVE_USAGE: &str = "clew evolve [-h]\n                   (--prepare | --submit 파일 | --auto | --deep | --review ID | --rewrite ID)\n                   [--text TEXT] [--agent {claude,codex,antigravity}]";
const EVOLVE_PROG: &str = "clew evolve";
const BODY_PREVIEW_LIMIT_CHARS: usize = 3500;

#[derive(Debug, Clone, PartialEq, Eq)]
enum EvolveMode {
    Prepare,
    Submit(String),
    Auto,
    Deep,
    Review(String),
    Rewrite(String),
}

impl EvolveMode {
    const fn flag_label(&self) -> &'static str {
        match self {
            Self::Prepare => "--prepare",
            Self::Submit(_) => "--submit",
            Self::Auto => "--auto",
            Self::Deep => "--deep",
            Self::Review(_) => "--review",
            Self::Rewrite(_) => "--rewrite",
        }
    }
}

fn write_evolve_err<WErr: Write>(err: EvolveError, stderr: &mut WErr) -> i32 {
    match err {
        EvolveError::Busy(msg) => {
            let _ = writeln!(stderr, "{msg}");
            1
        }
        other => {
            let _ = writeln!(stderr, "evolve 실패: {other}");
            1
        }
    }
}

fn resolve_submit_or_deep_cli(ctx: &CliContext) -> Option<DeepCliSpec> {
    let path_var = ctx.path_override.clone().or_else(|| env::var_os("PATH"));
    let pathext_var = env::var_os("PATHEXT");
    find_deep_cli_in_path(path_var.as_deref(), pathext_var.as_deref(), Some(&ctx.cwd))
}

fn cli_display_name(spec: &DeepCliSpec) -> &'static str {
    if spec.backend.starts_with("claude") {
        "claude"
    } else {
        "codex"
    }
}

fn resolve_submit_path(cwd: &Path, raw: &str) -> std::path::PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

#[allow(clippy::too_many_lines)]
pub fn run_evolve<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut mode: Option<EvolveMode> = None;
    let mut text_opt: Option<String> = None;
    let mut agent_opt: Option<AgentId> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    let set_mode = |slot: &mut Option<EvolveMode>, next: EvolveMode| -> Result<(), String> {
        if let Some(prev) = slot {
            if prev.flag_label() != next.flag_label() {
                return Err(format!(
                    "argument {}: not allowed with argument {}",
                    next.flag_label(),
                    prev.flag_label()
                ));
            }
        }
        *slot = Some(next);
        Ok(())
    };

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
                    "usage: {EVOLVE_USAGE}\n\noptions:\n  -h, --help            show this help message and exit\n  --prepare             지시문과 입력을 출력한다\n  --submit 파일           pending/inbox/의 제출 파일을 저장한다\n  --auto                최근 14일 로컬 신호에서 규칙 제안을 자동 생성한다\n  --deep                로컬 경량 에이전트로 14일 신호·현재 규칙을 심화 교차 분석한다\n  --review ID           대기 제안 1건을 제3자 경량 에이전트로 리뷰해 JSON으로 출력한다\n  --rewrite ID          대기 제안의 본문을 압축 본문으로 교체한다(--text 필요)\n  --text TEXT           --rewrite에 쓸 새 규칙 본문\n  --agent {{claude,codex,antigravity}}\n"
                );
                return 0;
            }
            if s == "--prepare" {
                if let Err(msg) = set_mode(&mut mode, EvolveMode::Prepare) {
                    return write_argparse_error(stderr, EVOLVE_USAGE, EVOLVE_PROG, &msg);
                }
                idx += 1;
                continue;
            }
            if s == "--auto" {
                if let Err(msg) = set_mode(&mut mode, EvolveMode::Auto) {
                    return write_argparse_error(stderr, EVOLVE_USAGE, EVOLVE_PROG, &msg);
                }
                idx += 1;
                continue;
            }
            if s == "--deep" {
                if let Err(msg) = set_mode(&mut mode, EvolveMode::Deep) {
                    return write_argparse_error(stderr, EVOLVE_USAGE, EVOLVE_PROG, &msg);
                }
                idx += 1;
                continue;
            }
            let mut matched_mode_opt = false;
            for (flag, ctor) in [
                ("--submit", EvolveMode::Submit as fn(String) -> EvolveMode),
                ("--review", EvolveMode::Review as fn(String) -> EvolveMode),
                ("--rewrite", EvolveMode::Rewrite as fn(String) -> EvolveMode),
            ] {
                match match_opt_with_value(args, idx, flag) {
                    Ok(Some((val, consumed))) => {
                        if let Err(msg) = set_mode(&mut mode, ctor(val.to_string())) {
                            return write_argparse_error(stderr, EVOLVE_USAGE, EVOLVE_PROG, &msg);
                        }
                        idx += if consumed { 2 } else { 1 };
                        matched_mode_opt = true;
                        break;
                    }
                    Err(()) => {
                        return write_argparse_error(
                            stderr,
                            EVOLVE_USAGE,
                            EVOLVE_PROG,
                            &format!("argument {flag}: expected one argument"),
                        );
                    }
                    Ok(None) => {}
                }
            }
            if matched_mode_opt {
                continue;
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
                        EVOLVE_USAGE,
                        EVOLVE_PROG,
                        "argument --text: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(args, idx, "--agent") {
                Ok(Some((val, consumed))) => {
                    let Some(parsed) = AgentId::parse(val) else {
                        return write_argparse_error(
                            stderr,
                            EVOLVE_USAGE,
                            EVOLVE_PROG,
                            &format!(
                                "argument --agent: invalid choice: '{val}' (choose from claude, codex, antigravity)"
                            ),
                        );
                    };
                    agent_opt = Some(parsed);
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        EVOLVE_USAGE,
                        EVOLVE_PROG,
                        "argument --agent: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(s);
        idx += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            EVOLVE_USAGE,
            EVOLVE_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }
    let Some(selected_mode) = mode else {
        return write_argparse_error(
            stderr,
            EVOLVE_USAGE,
            EVOLVE_PROG,
            "one of the arguments --prepare --submit --auto --deep --review --rewrite is required",
        );
    };

    if matches!(selected_mode, EvolveMode::Prepare | EvolveMode::Submit(_)) && agent_opt.is_none() {
        return write_argparse_error(
            stderr,
            EVOLVE_USAGE,
            EVOLVE_PROG,
            "--prepare / --submit에는 --agent가 필요하다.",
        );
    }
    if matches!(selected_mode, EvolveMode::Rewrite(_))
        && text_opt.as_deref().is_none_or(str::is_empty)
    {
        return write_argparse_error(
            stderr,
            EVOLVE_USAGE,
            EVOLVE_PROG,
            "--rewrite에는 --text가 필요하다.",
        );
    }

    if !check_profile_started(&ctx.home, ctx.lang(), stderr) {
        return 1;
    }

    let now = ctx.now_utc();
    let _ = prune_signals_at(&ctx.local_root, now.unix_secs);
    let pending_dir = ctx.home.join(".clew").join("pending");

    match selected_mode {
        EvolveMode::Prepare => {
            let _ = cleanup_unlocked_at(&pending_dir, now.unix_secs);
            let agent = agent_opt.expect("checked --agent");
            match prepare_evolve_at(&ctx.home, &ctx.local_root, agent, &now) {
                Ok(prompt) => {
                    let _ = writeln!(stdout, "{prompt}");
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
        EvolveMode::Submit(raw_file) => {
            let _ = cleanup_unlocked_at(&pending_dir, now.unix_secs);
            let agent = agent_opt.expect("checked --agent");
            let submit_path = resolve_submit_path(&ctx.cwd, &raw_file);
            match submit_evolve_at(&ctx.home, &ctx.local_root, &submit_path, agent, &now) {
                Ok(lines) => {
                    let _ = writeln!(stdout, "{}", lines.join("\n"));
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
        EvolveMode::Auto => {
            let agents_vec = agent_opt.map(|a| vec![a]);
            match auto_propose_locked_at(&ctx.home, &ctx.local_root, agents_vec.as_deref(), &now) {
                Ok(lines) => {
                    let _ = writeln!(stdout, "{}", lines.join("\n"));
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
        EvolveMode::Deep => {
            let q_now = count_queue_at(&pending_dir);
            if q_now >= QUEUE_CAP {
                let _ = writeln!(
                    stdout,
                    "큐 가득: 대기 {q_now}건. 기존 제안을 승인·거절한 뒤 다시 실행한다."
                );
                return 0;
            }
            let Some(cli_spec) = resolve_submit_or_deep_cli(ctx) else {
                let _ = writeln!(
                    stdout,
                    "AI 심화 분석 불가: 로컬 claude/codex CLI 없음 (채팅에서 `/evolve`를 실행하세요)"
                );
                return 0;
            };
            let cli_name = cli_display_name(&cli_spec);
            let scope_label = agent_opt.map_or("all", AgentId::as_str);
            let summary = format!(
                "최근 14일 신호 요약과 현재 개인 규칙을 로컬 외부 에이전트 CLI({cli_name}, {})로 전송해 심화 분석한다 (대상: {scope_label}).",
                cli_spec.backend
            );
            let _ = writeln!(stdout, "{summary}");
            let Some(approval) = confirm_with_tier_action(
                ctx,
                ApprovalTier::Tier2,
                "external_send",
                AssumeYesPolicy::Forbidden,
                false,
                "clew evolve --deep",
                &summary,
                vec![ctx.home.join(".clew")],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            let agents_vec = agent_opt.map(|a| vec![a]);
            let mut runner = FnDeepCliRunner(|prompt: &str| {
                run_deep_cli_spec(
                    &cli_spec,
                    prompt,
                    Duration::from_secs(DEEP_CLI_TIMEOUT_SECS),
                )
            });
            match deep_propose_at(
                &ctx.home,
                &ctx.local_root,
                agents_vec.as_deref(),
                &now,
                &approval,
                Some(&mut runner),
            ) {
                Ok(lines) => {
                    let _ = writeln!(stdout, "{}", lines.join("\n"));
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
        EvolveMode::Review(proposal_id) => {
            let _ = cleanup_unlocked_at(&pending_dir, now.unix_secs);
            let entries = match list_raw_v1_at(&pending_dir) {
                Ok((v, _)) => v,
                Err(err) => {
                    let _ = writeln!(stderr, "evolve 실패: {err}");
                    return 1;
                }
            };
            let Some(found) = entries
                .iter()
                .find(|e| e.map.get("id").and_then(Value::as_str) == Some(proposal_id.as_str()))
            else {
                let _ = writeln!(
                    stderr,
                    "evolve 실패: 대기 제안을 찾지 못했다: {proposal_id}"
                );
                return 1;
            };
            let Some(cli_spec) = resolve_submit_or_deep_cli(ctx) else {
                let _ = writeln!(stderr, "evolve 실패: 로컬 claude/codex CLI 없음");
                return 1;
            };
            let cli_name = cli_display_name(&cli_spec);
            let prop_summary = found.shown_field("summary");
            let summary = format!(
                "제안 {proposal_id} ({prop_summary}) 및 현재 개인 규칙을 로컬 외부 에이전트 CLI({cli_name}, {})로 전송해 독립 리뷰한다.",
                cli_spec.backend
            );
            let _ = writeln!(stdout, "{summary}");
            let Some(approval) = confirm_with_tier_action(
                ctx,
                ApprovalTier::Tier2,
                "external_send",
                AssumeYesPolicy::Forbidden,
                false,
                "clew evolve --review",
                &summary,
                vec![ctx.home.join(".clew")],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            let mut runner = FnDeepCliRunner(|prompt: &str| {
                run_deep_cli_spec(
                    &cli_spec,
                    prompt,
                    Duration::from_secs(DEEP_CLI_TIMEOUT_SECS),
                )
            });
            match review_proposal_at(&ctx.home, &proposal_id, &approval, Some(&mut runner)) {
                Ok(review) => {
                    let _ = writeln!(stdout, "{}", py_json_dumps(&review.to_json_value()));
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
        EvolveMode::Rewrite(proposal_id) => {
            let new_text = text_opt.expect("checked --text");
            let raw_body = format!("제안 ID: {proposal_id}\n\n새 규칙 본문:\n{new_text}");
            let body: String = raw_body.chars().take(BODY_PREVIEW_LIMIT_CHARS).collect();
            let Some(approval) = confirm_with_tier_action(
                ctx,
                ApprovalTier::Tier2,
                "evolve_rewrite",
                AssumeYesPolicy::Forbidden,
                false,
                "clew evolve --rewrite",
                &body,
                vec![ctx.home.join(".clew")],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            match rewrite_pending_text_locked_at(
                &ctx.home,
                &proposal_id,
                &new_text,
                &approval,
                &now,
            ) {
                Ok(updated) => {
                    let id = updated.get("id").and_then(Value::as_str).unwrap_or("");
                    let sum = updated.get("summary").and_then(Value::as_str).unwrap_or("");
                    let _ = writeln!(stdout, "갱신: {id} {sum}");
                    0
                }
                Err(err) => write_evolve_err(err, stderr),
            }
        }
    }
}
