//! 숨김 내부 감사 기록 하위 명령 `clew _audit-commit` (`V5-09` ② · ③).
//! - 31개 공개 명령 수와 최상위 도움말을 바꾸지 않고 Python 잔여 커밋 경로 5곳 및 초기 기준선 기록을
//!   `clew-consent` 단일 감사 함수(`record_profile_commit_cli_at` · `ensure_initial_baseline_once_at`)로 연결한다.

use std::io::Write;

use clew_consent::{
    ensure_initial_baseline_once_at, read_audit_records_at, record_current_head_baseline_at,
    record_profile_commit_cli_at, request_approval_at, ApprovalMethod, ApprovalTier,
    AuditRecordKind, ConsentAction, ConsentRequest,
};
use clew_kernel::profile_git::run_profile_git_at;
use serde::Serialize;

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value};

#[derive(Serialize)]
struct AuditCommitJson<'a> {
    recorded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    already_exists: Option<bool>,
    kind: &'a str,
    tier: u8,
    action: &'a str,
    commit: &'a str,
}

fn parse_method(raw: &str) -> Option<ApprovalMethod> {
    match raw.trim() {
        "immediate" => Some(ApprovalMethod::Immediate),
        "assume_yes" => Some(ApprovalMethod::AssumeYes),
        "test_auto" => Some(ApprovalMethod::TestAuto),
        "dialog" => Some(ApprovalMethod::Dialog),
        "os_auth" => Some(ApprovalMethod::OsAuth),
        "random_code" => Some(ApprovalMethod::RandomCode),
        _ => None,
    }
}

pub fn run_internal_audit_commit<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut baseline_mode = false;
    let mut reset_baseline = false;
    let mut parent_locked = false;
    let mut tier: Option<ApprovalTier> = None;
    let mut action: Option<String> = None;
    let mut commit_sha: Option<String> = None;
    let mut method: Option<ApprovalMethod> = None;
    let mut summary: Option<String> = None;

    let mut idx = 0usize;
    while idx < args.len() {
        let cur = args[idx].as_str();
        if is_help_token(cur) {
            let _ = writeln!(stderr, "_audit-commit: 내부 전용 하위 명령이다");
            return 2;
        }
        if cur == "--baseline" {
            baseline_mode = true;
            idx += 1;
            continue;
        }
        if cur == "--reset" {
            reset_baseline = true;
            idx += 1;
            continue;
        }
        if cur == "--parent-locked" {
            parent_locked = true;
            idx += 1;
            continue;
        }
        match match_opt_with_value(args, idx, "--tier") {
            Ok(Some((val, consumed))) => {
                if tier.is_some() {
                    let _ = writeln!(stderr, "_audit-commit: --tier 옵션이 중복되었다");
                    return 2;
                }
                let Some(parsed) = val.parse::<u8>().ok().and_then(ApprovalTier::from_u8) else {
                    let _ = writeln!(
                        stderr,
                        "_audit-commit: 유효하지 않은 --tier 값이다 (0 | 1 | 2): {val}"
                    );
                    return 2;
                };
                tier = Some(parsed);
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_audit-commit: --tier 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--action") {
            Ok(Some((val, consumed))) => {
                if action.is_some() {
                    let _ = writeln!(stderr, "_audit-commit: --action 옵션이 중복되었다");
                    return 2;
                }
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    let _ = writeln!(stderr, "_audit-commit: --action 값은 비어 있을 수 없다");
                    return 2;
                }
                action = Some(trimmed.to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_audit-commit: --action 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--commit") {
            Ok(Some((val, consumed))) => {
                if commit_sha.is_some() {
                    let _ = writeln!(stderr, "_audit-commit: --commit 옵션이 중복되었다");
                    return 2;
                }
                commit_sha = Some(val.trim().to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_audit-commit: --commit 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--method") {
            Ok(Some((val, consumed))) => {
                let Some(m) = parse_method(val) else {
                    let _ = writeln!(
                        stderr,
                        "_audit-commit: 유효하지 않은 --method 값이다: {val}"
                    );
                    return 2;
                };
                method = Some(m);
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_audit-commit: --method 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--summary") {
            Ok(Some((val, consumed))) => {
                summary = Some(val.to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                let _ = writeln!(stderr, "_audit-commit: --summary 값이 누락되었다");
                return 2;
            }
            Ok(None) => {}
        }

        let _ = writeln!(stderr, "_audit-commit: 알 수 없는 인자다: {cur}");
        return 2;
    }

    if baseline_mode {
        if !reset_baseline {
            match read_audit_records_at(&ctx.home) {
                Ok(records) => {
                    if let Some(existing) = records
                        .into_iter()
                        .rev()
                        .find(|r| r.kind == AuditRecordKind::Baseline)
                    {
                        let sha = existing.commit.as_deref().unwrap_or("");
                        let out = AuditCommitJson {
                            recorded: false,
                            already_exists: Some(true),
                            kind: "baseline",
                            tier: existing.tier.as_u8(),
                            action: &existing.action,
                            commit: sha,
                        };
                        if let Ok(line) = serde_json::to_string(&out) {
                            let _ = writeln!(stdout, "{line}");
                        }
                        return 0;
                    }
                }
                Err(err) => {
                    let _ = writeln!(stderr, "{err}");
                    return 1;
                }
            }
        }

        let body = summary.as_deref().unwrap_or(
            "현재 ~/.clew/profile 저장소의 HEAD 커밋을 승인된 초기 기준선(baseline)으로 기록합니다.",
        );
        let req = ConsentRequest::for_action(
            &ConsentAction::BaselineInitOrReset,
            "clew 감사 기준선 기록",
            body,
        );
        let approval = match request_approval_at(&ctx.home, &req) {
            Ok(app) => app,
            Err(err) => {
                let _ = writeln!(stderr, "{err}");
                return if err.is_argument_or_tier_violation() {
                    2
                } else {
                    3
                };
            }
        };

        let result = if reset_baseline {
            record_current_head_baseline_at(&ctx.home, &approval, summary.as_deref())
                .map(|r| (r, true))
        } else {
            ensure_initial_baseline_once_at(&ctx.home, &approval, summary.as_deref())
        };
        return match result {
            Ok((rec, created)) => {
                let sha = rec.commit.as_deref().unwrap_or("");
                let out = AuditCommitJson {
                    recorded: created,
                    already_exists: (!created).then_some(true),
                    kind: "baseline",
                    tier: rec.tier.as_u8(),
                    action: &rec.action,
                    commit: sha,
                };
                if let Ok(line) = serde_json::to_string(&out) {
                    let _ = writeln!(stdout, "{line}");
                }
                0
            }
            Err(err) => {
                let _ = writeln!(stderr, "{err}");
                1
            }
        };
    }

    let Some(req_tier) = tier else {
        let _ = writeln!(
            stderr,
            "_audit-commit: 필수 인자 --tier <0|1|2>가 누락되었다"
        );
        return 2;
    };
    let Some(req_action) = action else {
        let _ = writeln!(
            stderr,
            "_audit-commit: 필수 인자 --action <id>가 누락되었다"
        );
        return 2;
    };

    let resolved_sha = match commit_sha {
        Some(raw) => raw,
        None => {
            let profile_root = ctx.home.join(".clew").join("profile");
            match run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None) {
                Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
                Err(err) => {
                    let _ = writeln!(stderr, "{err}");
                    return 1;
                }
            }
        }
    };

    match record_profile_commit_cli_at(
        &ctx.home,
        req_tier,
        &req_action,
        &resolved_sha,
        method,
        summary.as_deref(),
        parent_locked,
    ) {
        Ok(rec) => {
            let sha = rec.commit.as_deref().unwrap_or("");
            let out = AuditCommitJson {
                recorded: true,
                already_exists: None,
                kind: "commit",
                tier: rec.tier.as_u8(),
                action: &rec.action,
                commit: sha,
            };
            if let Ok(line) = serde_json::to_string(&out) {
                let _ = writeln!(stdout, "{line}");
            }
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            if err.is_argument_or_tier_violation() {
                2
            } else {
                1
            }
        }
    }
}
