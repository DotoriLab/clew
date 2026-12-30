//! V5-09 `clew-rules::sync_write` 무인 보호 약화 차단 · `plan()` 검사 · 미승인 `rules/` 커밋 등급 2 강제 회귀 시험.

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::global_instruction_file_at;
use clew_contracts::{
    validate_approval_audit_json, AgentId, Approval, ApprovalAuditRecord, ApprovalMethod,
    ApprovalTier, AuditRecordKind,
};
use clew_kernel::profile_audit::{approvals_file_at, inspect_unapproved_profile_commits_at};
use clew_kernel::profile_git::{run_profile_git_at, PROFILE_GIT_TIMEOUT};
use clew_kernel::profile_repo::{git_at_raw, init_profile_at, set_orca_at};
use clew_platform::{os_temp_candidates, real_account_home};
use clew_rules::{plan_sync_at, sync_all_at, sync_approved_at, SyncWriteError};

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v509-rules-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn head_sha(home: &Path) -> String {
    let prof = home.join(".clew").join("profile");
    let out = run_profile_git_at(&prof, &["rev-parse", "HEAD"], None).unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn append_audit_line(home: &Path, rec: &ApprovalAuditRecord) {
    let path = approvals_file_at(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let line = serde_json::to_string(rec).unwrap();
    validate_approval_audit_json(&line).unwrap();
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    existing.push_str(&line);
    existing.push('\n');
    fs::write(&path, existing).unwrap();
}

#[test]
fn empty_plan_passes_and_unapproved_rules_commit_requires_tier2_even_in_temp_home() {
    let sb = make_temp_sandbox("unapproved");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let init_sha = head_sha(&home);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:00:00Z".to_string(),
            kind: AuditRecordKind::Commit,
            tier: ApprovalTier::Tier1,
            action: "init_first_install".to_string(),
            method: None,
            commit: Some(init_sha),
            summary: Some("clew init".to_string()),
        },
    );

    let tier0 = test_mint(
        ApprovalTier::Tier0,
        "enable_extra",
        ApprovalMethod::Immediate,
    );
    let tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let tier2 = test_mint(
        ApprovalTier::Tier2,
        "sync_unapproved",
        ApprovalMethod::OsAuth,
    );

    // 1) 초기 승인된 상태에서 첫 반영 후 plan()이 비어 있으면 승인 없이도 즉시 통과한다.
    let (first_changed, _) = sync_approved_at(&home, None, &tier1).unwrap();
    assert_eq!(first_changed.len(), 1);
    assert!(plan_sync_at(&home, None).unwrap().is_empty());
    let (noop_changed, _) = sync_all_at(&home, None, None, false).unwrap();
    assert!(noop_changed.is_empty());

    let claude_md = global_instruction_file_at(&home, AgentId::Claude);
    let claude_before = fs::read(&claude_md).unwrap();

    // 2) 감사 기록에 없는 직접 `rules/` 커밋을 만들고, 그 위에 승인된 `profile.json` 커밋을 얹어도(중간 미승인 커밋!)
    //    `touches_rules == true`로 탐지되어 `None`, `first_install=true`, `Tier0`, `Tier1` 모두 등급 2 부족으로 거부되어야 한다.
    let prof = home.join(".clew").join("profile");
    let rule_rel = "rules/20261228T000000Z-a1b2c3.md";
    fs::write(prof.join(rule_rel), "agents: all\n\n- 미승인 직접 규칙\n").unwrap();
    run_profile_git_at(&prof, &["add", "--", rule_rel], None).unwrap();
    run_profile_git_at(
        &prof,
        &["commit", "-q", "-m", "direct rule", "--", rule_rel],
        None,
    )
    .unwrap();
    let sneaky_sha = head_sha(&home);

    // 중간 커밋 은폐 시도: 뒤이어 `profile.json` 커밋을 만들고 그 HEAD만 감사 기록에 등록
    let vault_dir = sb.join("vault");
    fs::create_dir_all(&vault_dir).unwrap();
    set_orca_at(&home, Some(&vault_dir.to_string_lossy())).unwrap();
    let orca_sha = head_sha(&home);
    assert_ne!(sneaky_sha, orca_sha);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:01:00Z".to_string(),
            kind: AuditRecordKind::Commit,
            tier: ApprovalTier::Tier1,
            action: "init".to_string(),
            method: None,
            commit: Some(orca_sha),
            summary: Some("set orca".to_string()),
        },
    );

    assert!(matches!(
        sync_all_at(&home, None, None, false),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 2 })
    ));
    assert!(matches!(
        sync_all_at(&home, None, None, true),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 2 })
    ));
    assert!(matches!(
        sync_approved_at(&home, None, &tier0),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 2 })
    ));
    assert!(matches!(
        sync_approved_at(&home, None, &tier1),
        Err(SyncWriteError::InsufficientTier { have: 1, need: 2 })
    ));
    assert_eq!(
        fs::read(&claude_md).unwrap(),
        claude_before,
        "거부 시 대상 지시 파일이 1바이트도 바뀌면 안 된다"
    );

    // 3) 등급 2 Approval을 전달하면 반영이 허용된다.
    let (tier2_changed, _) = sync_approved_at(&home, None, &tier2).unwrap();
    assert!(!tier2_changed.is_empty());
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .contains("미승인 직접 규칙"));

    // 4) 기준선(baseline)으로 현재 HEAD를 등급 2 감사 기록에 남기면 이후 일반 변경은 등급 1로 정상 반영된다.
    let cur_head = head_sha(&home);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:02:00Z".to_string(),
            kind: AuditRecordKind::Baseline,
            tier: ApprovalTier::Tier2,
            action: "baseline".to_string(),
            method: Some(ApprovalMethod::OsAuth),
            commit: Some(cur_head),
            summary: Some("초기 기준선".to_string()),
        },
    );
    let vault2 = sb.join("vault2");
    fs::create_dir_all(&vault2).unwrap();
    set_orca_at(&home, Some(&vault2.to_string_lossy())).unwrap();
    let v2_sha = head_sha(&home);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:03:00Z".to_string(),
            kind: AuditRecordKind::Commit,
            tier: ApprovalTier::Tier1,
            action: "init".to_string(),
            method: None,
            commit: Some(v2_sha),
            summary: Some("vault2".to_string()),
        },
    );
    let (after_base_changed, _) = sync_approved_at(&home, None, &tier1).unwrap();
    assert!(!after_base_changed.is_empty());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn missing_audit_log_or_merge_commit_touching_rules_also_requires_tier2() {
    let sb = make_temp_sandbox("merge");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let prof = home.join(".clew").join("profile");
    let base_sha = head_sha(&home);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:00:00Z".to_string(),
            kind: AuditRecordKind::Baseline,
            tier: ApprovalTier::Tier2,
            action: "baseline".to_string(),
            method: Some(ApprovalMethod::OsAuth),
            commit: Some(base_sha),
            summary: None,
        },
    );

    // 분기에서 규칙 커밋(승인 기록에 있는 것처럼 위장하지 않은 병합 커밋 시나리오) 생성 후 --no-ff 병합
    git_at_raw(
        &prof,
        &["checkout", "-q", "-b", "side"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let merged_rel = "rules/20261228T000100Z-d4e5f6.md";
    fs::write(prof.join(merged_rel), "agents: all\n\n- 병합 규칙\n").unwrap();
    run_profile_git_at(&prof, &["add", "--", merged_rel], None).unwrap();
    run_profile_git_at(&prof, &["commit", "-q", "-m", "side rule"], None).unwrap();

    git_at_raw(&prof, &["checkout", "-q", "-"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &prof,
        &["merge", "--no-ff", "-q", "-m", "merge side", "side"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    let tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    assert!(matches!(
        sync_approved_at(&home, None, &tier1),
        Err(SyncWriteError::InsufficientTier { have: 1, need: 2 })
    ));

    // 감사 파일 자체가 없는데 `rules/` 커밋이 있을 때도 등급 2를 요구해야 한다.
    fs::remove_file(approvals_file_at(&home)).unwrap();
    assert!(matches!(
        sync_approved_at(&home, None, &tier1),
        Err(SyncWriteError::InsufficientTier { have: 1, need: 2 })
    ));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn rules_commit_recorded_only_at_tier0_or_tier1_in_approvals_jsonl_is_rejected_until_tier2_recorded(
) {
    let sb = make_temp_sandbox("tier2-only");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let init_sha = head_sha(&home);
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:00:00Z".to_string(),
            kind: AuditRecordKind::Commit,
            tier: ApprovalTier::Tier1,
            action: "init_first_install".to_string(),
            method: None,
            commit: Some(init_sha),
            summary: Some("clew init".to_string()),
        },
    );

    let tier0 = test_mint(
        ApprovalTier::Tier0,
        "enable_extra",
        ApprovalMethod::Immediate,
    );
    let tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let _ = sync_approved_at(&home, None, &tier1).unwrap();
    let claude_md = global_instruction_file_at(&home, AgentId::Claude);
    let before_bytes = fs::read(&claude_md).unwrap();

    // `rules/`를 변경한 커밋을 만든 뒤, `approvals.jsonl`에 등급 0 및 등급 1 커밋 기록만 넣어 우회를 시도한다.
    let prof = home.join(".clew").join("profile");
    let rule_rel = "rules/20261228T000500Z-b1c2d3.md";
    fs::write(
        prof.join(rule_rel),
        "agents: all\n\n- 낮은 등급 위장 규칙\n",
    )
    .unwrap();
    run_profile_git_at(&prof, &["add", "--", rule_rel], None).unwrap();
    run_profile_git_at(
        &prof,
        &["commit", "-q", "-m", "forged low tier rule", "--", rule_rel],
        None,
    )
    .unwrap();
    let rule_sha = head_sha(&home);

    for low_tier in [ApprovalTier::Tier0, ApprovalTier::Tier1] {
        append_audit_line(
            &home,
            &ApprovalAuditRecord {
                v: 1,
                ts: "2026-12-28T00:05:00Z".to_string(),
                kind: AuditRecordKind::Commit,
                tier: low_tier,
                action: "init".to_string(),
                method: None,
                commit: Some(rule_sha.clone()),
                summary: Some("low-tier audit record".to_string()),
            },
        );
    }

    let report_low = inspect_unapproved_profile_commits_at(&home).unwrap();
    assert!(
        report_low.has_unapproved(),
        "등급 0/1 기록만 있는 rules/ 커밋은 미승인으로 판정되어야 함"
    );
    assert!(report_low.touches_rules);
    assert_eq!(report_low.unapproved_commits, vec![rule_sha.clone()]);

    assert!(matches!(
        sync_all_at(&home, None, None, false),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 2 })
    ));
    assert!(matches!(
        sync_approved_at(&home, None, &tier0),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 2 })
    ));
    assert!(matches!(
        sync_approved_at(&home, None, &tier1),
        Err(SyncWriteError::InsufficientTier { have: 1, need: 2 })
    ));
    assert_eq!(fs::read(&claude_md).unwrap(), before_bytes);

    // 같은 커밋 해시에 대해 등급 2 기록이 추가되면 비로소 승인된 커밋으로 인정되어야 한다.
    append_audit_line(
        &home,
        &ApprovalAuditRecord {
            v: 1,
            ts: "2026-12-28T00:06:00Z".to_string(),
            kind: AuditRecordKind::Commit,
            tier: ApprovalTier::Tier2,
            action: "approve".to_string(),
            method: Some(ApprovalMethod::OsAuth),
            commit: Some(rule_sha),
            summary: Some("tier2 approved rule".to_string()),
        },
    );
    let report_ok = inspect_unapproved_profile_commits_at(&home).unwrap();
    assert!(!report_ok.has_unapproved());
    assert!(!report_ok.touches_rules);

    let (changed, _) = sync_approved_at(&home, None, &tier1).unwrap();
    assert!(!changed.is_empty());
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .contains("낮은 등급 위장 규칙"));

    let _ = fs::remove_dir_all(&sb);
}
