//! 2단계 변이 적용(`Apply`): TOCTOU 지문 재검증 + `clew-consent` 승인 통과 뒤 인프로세스 도메인 크레이트를 실행한다 (V7-04 · V7-05).

use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_consent::{
    profile_head_sha_at, record_new_profile_commits_at, record_profile_commit_locked, ApprovalTier,
};
use clew_evolve::{
    approve_locked_with_audit_at, approve_with_audit_at, deep_propose_at, find_deep_cli_in_path,
    review_proposal_at, rewrite_pending_text_at, run_deep_cli_spec, FnDeepCliRunner,
    DEEP_CLI_TIMEOUT_SECS,
};
use clew_install::detect_checkout_root_at;
use clew_kernel::acquire_lock;
use clew_kernel::clock::resolve_now_for;
use clew_packs::{
    apply_modes_at, migrate_legacy_lenses_and_disabled_skills_at, DISABLED_SKILLS_DIR,
};
use clew_queue::{
    apply_reject_at, bump_stats_at, cleanup_unlocked_at, cleanup_with_lock_at, count_queue_at,
    list_raw_v1_at, prune_signals_at, snooze_unlocked_at, FileFingerprint, QueueTransitionError,
    StatsKind, QUEUE_CAP,
};
use serde_json::Value;

use crate::model::resolve_local_app_data;
use crate::toggler::apply_toggle_approved;

use super::actions::{compute_target_fingerprint, ExecutionKind, PendingMutation};
use super::consent_gate::{acquire_consent_at, ConsentRuntimeOptions};
use super::packs_ops::apply_staged_pack_bundles;

pub(super) enum ExecutionOutput {
    Banner(String),
    Review(Value),
}

fn verify_fingerprint_pair(expected_fp: Option<&(PathBuf, FileFingerprint)>) -> Result<(), String> {
    let Some((path, expected)) = expected_fp else {
        return Ok(());
    };
    let actual = compute_target_fingerprint(path).map_err(|_| {
        "ChangedDuringConfirm: 확인하는 동안 제안 파일이 사라졌거나 링크로 바뀌었다. 다시 미리보기한다.".to_string()
    })?;
    if &actual != expected {
        return Err(
            "ChangedDuringConfirm: 확인하는 동안 제안 파일이 바뀌었다. 다시 미리보기한다."
                .to_string(),
        );
    }
    Ok(())
}

pub(super) fn execute_pending_mutation(
    home: &Path,
    local_app_data: Option<&Path>,
    pending: &mut PendingMutation,
    consent_opts: &ConsentRuntimeOptions,
) -> Result<ExecutionOutput, String> {
    // 승인 창 전·후 양쪽에서 Preview 시점의 SHA-256 파일 지문을 대조해 TOCTOU를 차단한다.
    verify_fingerprint_pair(pending.expected_fp.as_ref())?;
    let approval = acquire_consent_at(home, &pending.consent, consent_opts)?;
    verify_fingerprint_pair(pending.expected_fp.as_ref())?;

    let test_now = consent_opts.test_now.as_deref();
    let now = resolve_now_for(home, test_now);
    let local_clew = local_app_data
        .map(|d| d.join("clew"))
        .unwrap_or_else(|| resolve_local_app_data(home).join("clew"));
    let dev_repo_root = detect_checkout_root_at(home);
    let expected_fp = pending.expected_fp.clone();

    match &mut pending.kind {
        ExecutionKind::Toggle(item) => {
            apply_toggle_approved(home, local_app_data, item, &approval, test_now)?;
            Ok(ExecutionOutput::Banner(format!(
                "{} — 완료: {}",
                item.name, pending.preview
            )))
        }
        ExecutionKind::ApproveProposal { id, prepared } => {
            let outcome = approve_locked_with_audit_at(
                home,
                &local_clew,
                dev_repo_root.as_deref(),
                prepared,
                &approval,
                now.unix_secs,
                |held, info| {
                    record_profile_commit_locked(
                        home,
                        held,
                        info.tier,
                        info.action,
                        &info.commit_sha,
                        Some(info.method),
                        Some(&info.summary),
                        test_now,
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                },
            )
            .map_err(|e| {
                let msg = e.to_string();
                if msg.contains("바뀌었다") {
                    format!("ChangedDuringConfirm: {msg}")
                } else {
                    format!("approve 실패: {msg}")
                }
            })?;
            let _ = bump_stats_at(&local_clew.join("stats.json"), StatsKind::Approve, &now);
            Ok(ExecutionOutput::Banner(format!(
                "제안 승인: {id} (반영 {}개)",
                outcome.changed.len()
            )))
        }
        ExecutionKind::RejectProposal { id, prepared } => {
            apply_reject_at(home, &local_clew, prepared, &approval, &now).map_err(|e| match e {
                QueueTransitionError::ChangedDuringConfirm(msg) => {
                    format!("ChangedDuringConfirm: {msg}")
                }
                other => format!("reject 실패: {other}"),
            })?;
            let _ = bump_stats_at(&local_clew.join("stats.json"), StatsKind::Reject, &now);
            Ok(ExecutionOutput::Banner(format!("제안 거절: {id}")))
        }
        ExecutionKind::SnoozeProposal { id, days } => {
            let clew_root = home.join(".clew");
            let held = acquire_lock(Some(&clew_root.join("clew.lock")))
                .map_err(|e| format!("later 실패: {e}"))?;
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let _ = cleanup_with_lock_at(&held, &clew_root.join("pending"), now.unix_secs);
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let _ = prune_signals_at(&local_clew, now.unix_secs);
            let until = snooze_unlocked_at(&clew_root.join("pending"), id, u32::from(*days), &now)
                .map_err(|e| format!("later 실패: {e}"))?;
            Ok(ExecutionOutput::Banner(format!(
                "제안 보류: {id} (~{})",
                &until[..until.len().min(10)]
            )))
        }
        ExecutionKind::ReviewProposal { id } => {
            let _ = cleanup_unlocked_at(&home.join(".clew/pending"), now.unix_secs);
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let entries = list_raw_v1_at(&home.join(".clew/pending"))
                .map(|(v, _)| v)
                .map_err(|e| format!("evolve 실패: {e}"))?;
            if !entries
                .iter()
                .any(|e| e.map.get("id").and_then(Value::as_str) == Some(id.as_str()))
            {
                return Err(format!("대기 제안을 찾지 못했다: {id}"));
            }
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let Some(cli_spec) = find_deep_cli_in_path(
                std::env::var_os("PATH").as_deref(),
                std::env::var_os("PATHEXT").as_deref(),
                Some(&cwd),
            ) else {
                return Err("로컬 claude/codex CLI 없음".into());
            };
            let mut runner = FnDeepCliRunner(|prompt: &str| {
                run_deep_cli_spec(
                    &cli_spec,
                    prompt,
                    Duration::from_secs(DEEP_CLI_TIMEOUT_SECS),
                )
            });
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let review = review_proposal_at(home, id, &approval, Some(&mut runner))
                .map_err(|e| format!("리뷰 실패: {e}"))?;
            Ok(ExecutionOutput::Review(review.to_json_value()))
        }
        ExecutionKind::ApplyCompressedProposal { id, text } => {
            let clew_root = home.join(".clew");
            let held = acquire_lock(Some(&clew_root.join("clew.lock")))
                .map_err(|e| format!("압축 재작성 실패: {e}"))?;
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let _ = cleanup_with_lock_at(&held, &clew_root.join("pending"), now.unix_secs);
            verify_fingerprint_pair(expected_fp.as_ref())?;
            let entry = rewrite_pending_text_at(home, id, text, &approval, &now)
                .map_err(|e| format!("압축 재작성 실패: {e}"))?;
            let _ = prune_signals_at(&local_clew, now.unix_secs);
            approve_with_audit_at(
                home,
                dev_repo_root.as_deref(),
                id,
                entry.get("payload"),
                &approval,
                |info| {
                    record_profile_commit_locked(
                        home,
                        &held,
                        info.tier,
                        info.action,
                        &info.commit_sha,
                        Some(info.method),
                        Some(&info.summary),
                        test_now,
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                },
            )
            .map_err(|e| format!("approve 실패: {e}"))?;
            let _ = bump_stats_at(&local_clew.join("stats.json"), StatsKind::Approve, &now);
            Ok(ExecutionOutput::Banner(format!("압축본 승인 완료: {id}")))
        }
        ExecutionKind::EvolveAuto => {
            let _ = prune_signals_at(&local_clew, now.unix_secs);
            let pending_dir = home.join(".clew/pending");
            let q_now = count_queue_at(&pending_dir);
            if q_now >= QUEUE_CAP {
                return Ok(ExecutionOutput::Banner(format!(
                    "큐 가득: 대기 {q_now}건. 기존 제안을 먼저 처리하세요."
                )));
            }
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let Some(cli_spec) = find_deep_cli_in_path(
                std::env::var_os("PATH").as_deref(),
                std::env::var_os("PATHEXT").as_deref(),
                Some(&cwd),
            ) else {
                return Ok(ExecutionOutput::Banner(
                    "AI 심화 분석 불가: 로컬 claude/codex CLI 없음".into(),
                ));
            };
            let mut runner = FnDeepCliRunner(|prompt: &str| {
                run_deep_cli_spec(
                    &cli_spec,
                    prompt,
                    Duration::from_secs(DEEP_CLI_TIMEOUT_SECS),
                )
            });
            let lines =
                deep_propose_at(home, &local_clew, None, &now, &approval, Some(&mut runner))
                    .map_err(|e| format!("AI 심화 분석 실패: {e}"))?;
            let first = lines.first().map(String::as_str).unwrap_or("완료");
            Ok(ExecutionOutput::Banner(format!("AI 심화 분석: {first}")))
        }
        ExecutionKind::ApplyMode { mode } => {
            maybe_migrate_lenses_in_process(home, test_now)?;
            let res = apply_modes_at(
                home,
                std::slice::from_ref(mode),
                Some(&approval),
                dev_repo_root.as_deref(),
                test_now,
            )?;
            Ok(ExecutionOutput::Banner(format!(
                "모드 전환: 활성 {} (켜짐 {}개 · 꺼짐 {}개)",
                res.active.join(", "),
                res.activated.len(),
                res.deactivated.len()
            )))
        }
        ExecutionKind::UpgradePacks { bundles } => {
            apply_staged_pack_bundles(home, bundles, &approval, test_now)
        }
    }
}

fn maybe_migrate_lenses_in_process(home: &Path, test_now: Option<&str>) -> Result<(), String> {
    let has_legacy = home.join(".clew/lenses.json").is_file()
        || clew_contracts::AgentId::ALL.into_iter().any(|a| {
            clew_agents::skills_dir_at(home, a)
                .join(DISABLED_SKILLS_DIR)
                .is_dir()
        });
    if !has_legacy || !home.join(".clew/profile/profile.json").is_file() {
        return Ok(());
    }
    let head_before = profile_head_sha_at(home);
    migrate_legacy_lenses_and_disabled_skills_at(home, test_now)?;
    record_new_profile_commits_at(
        home,
        head_before.as_deref(),
        ApprovalTier::Tier1,
        "mode_switch",
        None,
        test_now,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
