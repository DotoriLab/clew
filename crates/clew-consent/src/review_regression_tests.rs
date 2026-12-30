use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{
    Approval, ApprovalAuditRecord, ApprovalMethod, ApprovalTier, AuditRecordKind,
    AUDIT_LOG_MAX_BYTES,
};
use clew_kernel::profile_git::{git_at_raw, PROFILE_GIT_TIMEOUT};
use clew_platform::{
    os_temp_candidates, real_account_home, AuthOutcome, ChallengeOutcome, DialogOutcome,
};

use crate::engine::{request_approval_with_prompter, ConsentPrompter};
use crate::{
    append_audit_record_at, approvals_file_at, audit_dir_at, inspect_unapproved_commits_at,
    issue_allow_once_at, read_audit_records_at, record_baseline_at,
    record_current_head_baseline_at, record_profile_commit_at, ConsentAction, ConsentError,
    ConsentRequest,
};

struct AlwaysOsAuthPrompter;

impl ConsentPrompter for AlwaysOsAuthPrompter {
    fn is_headless(&self) -> bool {
        false
    }
    fn confirm_dialog(&mut self, _title: &str, _body: &str) -> DialogOutcome {
        DialogOutcome::Approved
    }
    fn os_authenticate(&mut self, _caption: &str, _message: &str) -> AuthOutcome {
        AuthOutcome::Approved
    }
    fn random_code_challenge(&mut self, _summary: &str) -> Result<ChallengeOutcome, String> {
        Ok(ChallengeOutcome::Approved)
    }
}

fn make_os_temp_home(tag: &str) -> PathBuf {
    let real = real_account_home().expect("OS 실제 홈");
    let root = os_temp_candidates(&real)
        .into_iter()
        .find(|p| p.is_dir())
        .expect("OS 임시 루트");
    let dir = root.join(format!("clew-consent-rev-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn init_profile_git(repo: &Path) {
    fs::create_dir_all(repo.join("rules")).unwrap();
    git_at_raw(repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        repo,
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        repo,
        &["config", "--local", "user.email", "clew@localhost"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
}

fn git_commit_file(repo: &Path, rel: &str, body: &str, msg: &str) -> String {
    let full = repo.join(rel);
    if let Some(p) = full.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(&full, body).unwrap();
    git_at_raw(repo, &["add", "--", rel], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        repo,
        &["commit", "-q", "-m", msg],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let out = git_at_raw(repo, &["rev-parse", "HEAD"], None, PROFILE_GIT_TIMEOUT).unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .to_ascii_lowercase()
}

fn mint_tier2(home: &Path, action: &ConsentAction) -> Approval {
    let req =
        ConsentRequest::for_action(action, "등급 2", action.action_id()).with_tier2_audit(false);
    request_approval_with_prompter(
        home,
        &req,
        None,
        Some("2026-12-28T09:00:00Z"),
        None,
        &mut AlwaysOsAuthPrompter,
    )
    .unwrap()
}

#[test]
fn corrupted_git_config_fails_closed_while_healthy_unborn_repo_returns_zero() {
    let home = make_os_temp_home("giterr");
    let repo = home.join(".clew").join("profile");
    init_profile_git(&repo);

    // 정상 unborn HEAD(아직 첫 커밋 없음)는 0건으로 통과해야 한다.
    let unborn_ok = inspect_unapproved_commits_at(&home).expect("정상 unborn 저장소");
    assert!(!unborn_ok.has_unapproved());

    // unborn 상태에서 .git/config가 손상된 경우에도 0건으로 삼키지 않고 Err(Git)를 내야 한다 (1B-3).
    let cfg_path = repo.join(".git").join("config");
    let saved_cfg = fs::read_to_string(&cfg_path).unwrap();
    fs::write(&cfg_path, "[broken\n").unwrap();
    let err_unborn = inspect_unapproved_commits_at(&home).unwrap_err();
    assert!(
        matches!(err_unborn, ConsentError::Git(_)),
        "손상된 unborn .git/config를 삼키면 안 됨: {err_unborn:?}"
    );

    // 커밋이 있는 상태에서 .git/config가 손상된 경우에도 Err(Git)로 실패해야 한다 (1B-3).
    fs::write(&cfg_path, &saved_cfg).unwrap();
    let _c1 = git_commit_file(
        &repo,
        "rules/20261228T090000Z-aaaaaa.md",
        "agents: all\n\n규칙\n",
        "seed",
    );
    fs::write(&cfg_path, "[broken\n").unwrap();
    let err_seeded = inspect_unapproved_commits_at(&home).unwrap_err();
    assert!(
        matches!(err_seeded, ConsentError::Git(_)),
        "손상된 .git/config에서 미승인 커밋 0건으로 은폐되면 안 됨: {err_seeded:?}"
    );

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn merge_commit_touching_rules_sets_touches_rules_true() {
    let home = make_os_temp_home("merge");
    let repo = home.join(".clew").join("profile");
    init_profile_git(&repo);

    let base_sha = git_commit_file(&repo, "profile.json", "{\"agents\":[\"claude\"]}\n", "base");
    let base_app = mint_tier2(&home, &ConsentAction::BaselineInitOrReset);
    record_baseline_at(&home, &base_app, &base_sha, Some("기준선")).unwrap();

    // 현재 브랜치 이름을 읽고, 양쪽 부모 커밋은 모두 profile.json만 고쳐 감사 기록에 승인 등록한다.
    let br_out = git_at_raw(
        &repo,
        &["symbolic-ref", "--short", "HEAD"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let main_branch = String::from_utf8_lossy(&br_out.stdout).trim().to_string();

    git_at_raw(
        &repo,
        &["checkout", "-q", "-b", "side"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let side_sha = git_commit_file(&repo, "note_side.txt", "side\n", "side-approved");
    record_profile_commit_at(
        &home,
        ApprovalTier::Tier1,
        "init",
        &side_sha,
        Some(ApprovalMethod::Dialog),
        None,
    )
    .unwrap();

    git_at_raw(
        &repo,
        &["checkout", "-q", &main_branch],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let main_sha = git_commit_file(&repo, "note_main.txt", "main\n", "main-approved");
    record_profile_commit_at(
        &home,
        ApprovalTier::Tier1,
        "init",
        &main_sha,
        Some(ApprovalMethod::Dialog),
        None,
    )
    .unwrap();

    // 두 승인된 부모를 병합하면서 병합 커밋 자체에 rules/ 변경을 심는다 (git diff-tree -m 필수 탐지 사례, 1B-4).
    git_at_raw(
        &repo,
        &["merge", "--no-commit", "--no-ff", "side"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    let evil_rule = "rules/20261228T090500Z-cccccc.md";
    fs::write(repo.join(evil_rule), "agents: all\n\n병합 삽입 규칙\n").unwrap();
    git_at_raw(&repo, &["add", "--", evil_rule], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &repo,
        &["commit", "-q", "-m", "merge-with-rule"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    let report = inspect_unapproved_commits_at(&home).expect("병합 커밋 점검");
    assert_eq!(report.unapproved_commits.len(), 1);
    assert!(
        report.touches_rules,
        "병합 커밋이 rules/를 변경했을 때 touches_rules == true 여야 함 (1B-4)"
    );

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn allow_once_and_baseline_reject_mismatched_approval_action() {
    let home = make_os_temp_home("actmatch");
    let repo = home.join(".clew").join("profile");
    init_profile_git(&repo);
    let head = git_commit_file(&repo, "profile.json", "{\"agents\":[\"claude\"]}\n", "init");

    let uninstall_app = mint_tier2(&home, &ConsentAction::Uninstall);
    assert_eq!(uninstall_app.action(), "uninstall");

    // uninstall용 등급 2 Approval로 1회 허용 표식이나 감사 기준선을 발급하려 하면 거부되어야 한다 (1B-6).
    assert!(
        issue_allow_once_at(&home, &uninstall_app, "git reset --hard", None).is_err(),
        "action=uninstall 승인으로 allow_once 발급이 허용되면 안 됨"
    );
    assert!(
        record_baseline_at(&home, &uninstall_app, &head, None).is_err(),
        "action=uninstall 승인으로 baseline 기록이 허용되면 안 됨"
    );
    assert!(
        record_current_head_baseline_at(&home, &uninstall_app, None).is_err(),
        "action=uninstall 승인으로 HEAD baseline 기록이 허용되면 안 됨"
    );

    let allow_app = mint_tier2(&home, &ConsentAction::IssueAllowOnce);
    assert!(record_baseline_at(&home, &allow_app, &head, None).is_err());
    assert!(issue_allow_once_at(&home, &allow_app, "git reset --hard", None).is_ok());

    let base_app = mint_tier2(&home, &ConsentAction::BaselineInitOrReset);
    assert!(issue_allow_once_at(&home, &base_app, "git reset --hard", None).is_err());
    assert!(record_baseline_at(&home, &base_app, &head, None).is_ok());

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn audit_log_overflow_error_contains_safe_recovery_guidance() {
    let home = make_os_temp_home("overflow");
    fs::create_dir_all(audit_dir_at(&home)).unwrap();
    fs::write(
        approvals_file_at(&home),
        vec![b' '; AUDIT_LOG_MAX_BYTES + 16],
    )
    .unwrap();

    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T09:10:00Z".to_string(),
        kind: AuditRecordKind::Approval,
        tier: ApprovalTier::Tier0,
        action: "read_only".to_string(),
        method: Some(ApprovalMethod::Immediate),
        commit: None,
        summary: None,
    };
    let write_err = append_audit_record_at(&home, &rec).unwrap_err().to_string();
    assert!(
        write_err.contains("보관") && write_err.contains("기준선"),
        "1MB 초과 오류에 보관 및 기준선 재설정 복구 안내가 포함되어야 함: {write_err}"
    );

    let read_err = read_audit_records_at(&home).unwrap_err().to_string();
    assert!(
        read_err.contains("보관") && read_err.contains("기준선"),
        "1MB 초과 읽기 오류에도 복구 안내가 포함되어야 함: {read_err}"
    );

    let _ = fs::remove_dir_all(&home);
}
