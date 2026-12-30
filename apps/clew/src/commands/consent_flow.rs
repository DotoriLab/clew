//! `apps/clew` 명령 공통 승인 흐름(`clew-consent` 연결) 및 `approvals.jsonl` 감사 기록 도우미 (V5-06 · V5-09 · V6-08).

use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_consent::{
    classify_tier, is_temp_home_with_targets, read_audit_records_at, record_approval_at,
    record_new_profile_commits_at, request_approval_with_options_at, Approval, ApprovalMethod,
    ApprovalTier, AssumeYesPolicy, AuditRecordKind, ConsentAction, ConsentError, ConsentRequest,
    TEST_AUTO_APPROVE_ENV,
};
use clew_kernel::paths::is_temp_home_for;
use clew_platform::is_stdin_interactive_tty;

use crate::cli::CliContext;

const DEFAULT_WINDOW_TIMEOUT_S: u64 = 90;

#[cfg(test)]
thread_local! {
    pub static LAST_CONSENT_SUMMARY: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

pub fn is_real_console_tty(ctx: &CliContext) -> bool {
    match ctx.stdin_is_tty {
        Some(flag) => flag,
        None => is_stdin_interactive_tty(),
    }
}

/// `clew init --main-agent`의 역할 배정표 대화형 미세 조정 프롬프트 전용 TTY 판정.
pub fn is_tty_for_role_prompt(ctx: &CliContext) -> bool {
    if is_real_console_tty(ctx) {
        return true;
    }
    let marker = ctx.home.join(".clew").join("_sandbox_tty_stdin");
    let has_marker = marker.exists()
        || env::var("CLEW_TEST_TTY_STDIN")
            .ok()
            .is_some_and(|v| v == "1");
    has_marker && is_temp_home_for(&ctx.home, &[&ctx.home, marker.as_path()])
}

fn announce_window<WErr: Write>(stderr: &mut WErr) {
    let _ = writeln!(
        stderr,
        "확인 창을 열었다. 사람이 최대 {DEFAULT_WINDOW_TIMEOUT_S}초 안에 `승인` 또는 `취소`를 누른다."
    );
    let _ = stderr.flush();
}

#[allow(clippy::too_many_arguments)]
pub fn confirm_with_tier_action<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    tier: ApprovalTier,
    action_id: &str,
    policy: AssumeYesPolicy,
    assume_yes: bool,
    title: &str,
    body: &str,
    targets: Vec<PathBuf>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Option<Approval> {
    #[cfg(test)]
    LAST_CONSENT_SUMMARY.with(|slot| *slot.borrow_mut() = Some(body.to_string()));

    let effective_targets = if targets.is_empty() {
        vec![ctx.home.join(".clew")]
    } else {
        targets
    };
    let req = ConsentRequest::new(tier, action_id, title, body)
        .with_assume_yes(assume_yes)
        .with_assume_yes_policy(policy)
        .with_targets(effective_targets);
    let in_temp = is_temp_home_with_targets(&ctx.home, &req.targets);
    let real_tty = is_real_console_tty(ctx);

    let immediate_yes_reject = assume_yes
        && (req.tier >= ApprovalTier::Tier2
            || req.assume_yes_policy == AssumeYesPolicy::Forbidden
            || (req.tier == ApprovalTier::Tier1
                && req.assume_yes_policy == AssumeYesPolicy::TempHomeOnly
                && !in_temp));

    let auto_approve = req.tier == ApprovalTier::Tier1
        && in_temp
        && env::var(TEST_AUTO_APPROVE_ENV)
            .ok()
            .is_some_and(|v| v == "1");

    let will_open_ui =
        !immediate_yes_reject && req.tier >= ApprovalTier::Tier1 && !assume_yes && !auto_approve;
    if will_open_ui && !real_tty {
        announce_window(stderr);
    }

    match request_approval_with_options_at(
        &ctx.home,
        &req,
        ctx.no_window,
        ctx.stdin_is_tty == Some(false),
        ctx.test_now.as_deref(),
    ) {
        Ok(approval) => Some(approval),
        Err(err) => {
            let unattended = !real_tty && matches!(err, ConsentError::UnattendedRejected { .. });
            if unattended && !assume_yes {
                let _ = writeln!(
                    stdout,
                    "대화형 터미널이 아니라 진행하지 않는다. 사람이 PowerShell · cmd에서 직접 실행한다."
                );
            } else if assume_yes
                && (err.is_argument_or_tier_violation()
                    || matches!(err, ConsentError::UnattendedRejected { .. }))
            {
                let _ = writeln!(
                    stdout,
                    "무인 `--yes` 승인이 거부되었다 (등급 {}: {}). 사람이 `--yes` 없이 직접 실행한다 (`clew sync` 등).",
                    req.tier.as_u8(),
                    req.action
                );
            }
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn confirm_with_consent<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    action: &ConsentAction,
    assume_yes: bool,
    title: &str,
    body: &str,
    targets: Vec<PathBuf>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Option<Approval> {
    let policy = match action {
        ConsentAction::InitFirstInstall => AssumeYesPolicy::Allowed,
        ConsentAction::PrivacyConsent => AssumeYesPolicy::Forbidden,
        _ => AssumeYesPolicy::TempHomeOnly,
    };
    confirm_with_tier_action(
        ctx,
        classify_tier(action),
        action.action_id(),
        policy,
        assume_yes,
        title,
        body,
        targets,
        stdout,
        stderr,
    )
}

pub fn ask_privacy_consent<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    notice: &str,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Option<Approval> {
    let summary = format!("{notice}\n\n거부 기록: `clew privacy consent --no`");
    let req = ConsentRequest::for_action(&ConsentAction::PrivacyConsent, "clew 수집 동의", summary)
        .with_assume_yes(false)
        .with_targets(vec![ctx.home.join(".clew")]);
    let in_temp = is_temp_home_with_targets(&ctx.home, &req.targets);
    let real_tty = is_real_console_tty(ctx);
    let auto_approve = in_temp
        && env::var(TEST_AUTO_APPROVE_ENV)
            .ok()
            .is_some_and(|v| v == "1");
    if !auto_approve && !real_tty {
        announce_window(stderr);
    }

    match request_approval_with_options_at(
        &ctx.home,
        &req,
        ctx.no_window,
        ctx.stdin_is_tty == Some(false),
        ctx.test_now.as_deref(),
    ) {
        Ok(approval) => Some(approval),
        Err(err) => {
            if !real_tty && matches!(err, ConsentError::UnattendedRejected { .. }) {
                let _ = writeln!(
                    stdout,
                    "대화형 터미널이 아니라 동의를 기록하지 않는다. 사람이 PowerShell · cmd에서 `clew privacy consent`를 직접 실행한다."
                );
            }
            None
        }
    }
}

pub fn audit_new_profile_commits(
    home: &Path,
    head_before: Option<&str>,
    tier: ApprovalTier,
    action: &str,
    method: Option<ApprovalMethod>,
    test_now: Option<&str>,
) -> Result<(), String> {
    record_new_profile_commits_at(home, head_before, tier, action, method, test_now)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// 등급 2 작업(`mcp` 외부 등록·제거 2B-7, `project` 승인 2C-3 등) 실행 시
/// `<home>/.clew/audit/approvals.jsonl`에 해당 `Approval` 감사 기록이 반드시 존재하도록 보장한다(멱등 · 실패 시 닫힘).
pub fn ensure_tier2_approval_audited_at(
    home: &Path,
    approval: &Approval,
    summary: &str,
) -> Result<(), String> {
    if approval.tier() < ApprovalTier::Tier2 {
        return Err(format!(
            "등급 2 이상의 승인이 필요하다 (실제 등급: {})",
            approval.tier().as_u8()
        ));
    }
    let existing = read_audit_records_at(home).map_err(|e| e.to_string())?;
    let already = existing.iter().any(|r| {
        r.kind == AuditRecordKind::Approval
            && r.tier == approval.tier()
            && r.action == approval.action()
            && r.ts == approval.issued_at()
    });
    if !already {
        record_approval_at(home, approval, Some(summary), None).map_err(|e| e.to_string())?;
    }
    Ok(())
}
