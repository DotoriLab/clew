//! 숨김 내부 승인 하위 명령 `clew _consent` (V5-14 · `V5_spec.md` 2.2절).
//! - 프로토콜:
//!   - `exit 0` + `stdout` JSON `{"approved":true,"tier":N,"action":"...","method":"..."}` = 승인됨
//!   - `exit 3` = 거부/취소 또는 무인 환경 거부
//!   - `exit 2` = 인자 오류 · 등급 위반(등급 2에 `--yes` 전달 시 즉시 거부 포함)

use std::io::Write;
use std::path::PathBuf;

use clew_consent::{request_approval_at, ApprovalTier, AssumeYesPolicy, ConsentRequest};
use serde::Serialize;

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value};

#[derive(Serialize)]
struct ConsentSuccessJson<'a> {
    approved: bool,
    tier: u8,
    action: &'a str,
    method: &'a str,
}

fn policy_for_action_id(action_id: &str) -> AssumeYesPolicy {
    match action_id.trim() {
        "init_first_install" => AssumeYesPolicy::Allowed,
        "privacy_consent" => AssumeYesPolicy::Forbidden,
        _ => AssumeYesPolicy::TempHomeOnly,
    }
}

pub fn run_internal_consent<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut tier: Option<ApprovalTier> = None;
    let mut action: Option<String> = None;
    let mut assume_yes = false;
    let mut summary = String::new();
    let mut title: Option<String> = None;
    let mut targets: Vec<PathBuf> = Vec::new();

    let mut idx = 0usize;
    while idx < args.len() {
        let cur = args[idx].as_str();
        if is_help_token(cur) {
            let _ = writeln!(stderr, "_consent: 내부 전용 하위 명령이다");
            return 2;
        }
        if cur == "--yes" {
            assume_yes = true;
            idx += 1;
            continue;
        }
        match match_opt_with_value(args, idx, "--tier") {
            Ok(Some((val, consumed_next))) => {
                if tier.is_some() {
                    let _ = writeln!(stderr, "_consent: --tier 옵션이 중복되었다");
                    return 2;
                }
                let parsed = val.parse::<u8>().ok().and_then(ApprovalTier::from_u8);
                let Some(t) = parsed else {
                    let _ = writeln!(
                        stderr,
                        "_consent: 유효하지 않은 --tier 값이다 (허용: 0 | 1 | 2): {val}"
                    );
                    return 2;
                };
                tier = Some(t);
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_consent: --tier 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--action") {
            Ok(Some((val, consumed_next))) => {
                if action.is_some() {
                    let _ = writeln!(stderr, "_consent: --action 옵션이 중복되었다");
                    return 2;
                }
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    let _ = writeln!(stderr, "_consent: --action 값은 비어 있을 수 없다");
                    return 2;
                }
                action = Some(trimmed.to_string());
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_consent: --action 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--summary") {
            Ok(Some((val, consumed_next))) => {
                summary = val.to_string();
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_consent: --summary 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--title") {
            Ok(Some((val, consumed_next))) => {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    title = Some(trimmed.to_string());
                }
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_consent: --title 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--target") {
            Ok(Some((val, consumed_next))) => {
                if !val.trim().is_empty() {
                    targets.push(PathBuf::from(val));
                }
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_consent: --target 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }

        let _ = writeln!(stderr, "_consent: 알 수 없는 인자다: {cur}");
        return 2;
    }

    let Some(req_tier) = tier else {
        let _ = writeln!(stderr, "_consent: 필수 인자 --tier <0|1|2>가 누락되었다");
        return 2;
    };
    let Some(req_action) = action else {
        let _ = writeln!(stderr, "_consent: 필수 인자 --action <id>가 누락되었다");
        return 2;
    };

    let effective_title = title.unwrap_or_else(|| format!("clew {req_action}"));
    let policy = policy_for_action_id(&req_action);
    let req = ConsentRequest::new(req_tier, &req_action, effective_title, summary)
        .with_assume_yes(assume_yes)
        .with_assume_yes_policy(policy)
        .with_targets(targets);

    match request_approval_at(&ctx.home, &req) {
        Ok(approval) => {
            let payload = ConsentSuccessJson {
                approved: true,
                tier: approval.tier().as_u8(),
                action: approval.action(),
                method: approval.method().as_str(),
            };
            match serde_json::to_string(&payload) {
                Ok(line) => {
                    let _ = writeln!(stdout, "{line}");
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "_consent 직렬화 실패: {err}");
                    3
                }
            }
        }
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            if err.is_argument_or_tier_violation() {
                2
            } else {
                3
            }
        }
    }
}
