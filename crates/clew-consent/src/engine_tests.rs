use std::fs;
use std::path::PathBuf;

use clew_contracts::{ApprovalMethod, ApprovalTier, SafetyMode};
use clew_platform::{
    os_temp_candidates, real_account_home, AuthOutcome, ChallengeOutcome, DialogOutcome,
};

use crate::engine::{request_approval_with_prompter, ConsentPrompter};
use crate::{
    approvals_file_at, classify_init_tier, classify_safety_mode_change, classify_sync_tier,
    classify_tier, enforce_action_tier_floor, is_test_auto_approve_active, read_audit_records_at,
    AssumeYesPolicy, ConsentAction, ConsentError, ConsentRequest,
};

struct MockPrompter {
    windows: bool,
    headless: bool,
    dialog: DialogOutcome,
    os_auth: AuthOutcome,
    challenge: Result<ChallengeOutcome, String>,
    dialog_calls: usize,
    os_auth_calls: usize,
    challenge_calls: usize,
}

impl MockPrompter {
    fn unattended_unavailable() -> Self {
        Self {
            windows: true,
            headless: true,
            dialog: DialogOutcome::Unavailable,
            os_auth: AuthOutcome::Unavailable,
            challenge: Ok(ChallengeOutcome::NotInteractive),
            dialog_calls: 0,
            os_auth_calls: 0,
            challenge_calls: 0,
        }
    }
}

impl ConsentPrompter for MockPrompter {
    fn is_windows_platform(&self) -> bool {
        self.windows
    }

    fn is_headless(&self) -> bool {
        self.headless
    }

    fn confirm_dialog(&mut self, _title: &str, _body: &str) -> DialogOutcome {
        self.dialog_calls += 1;
        self.dialog
    }

    fn os_authenticate(&mut self, _caption: &str, _message: &str) -> AuthOutcome {
        self.os_auth_calls += 1;
        self.os_auth
    }

    fn random_code_challenge(&mut self, _summary: &str) -> Result<ChallengeOutcome, String> {
        self.challenge_calls += 1;
        self.challenge.clone()
    }
}

fn make_os_temp_home(tag: &str) -> PathBuf {
    let real = real_account_home().expect("OS 실제 홈");
    let root = os_temp_candidates(&real)
        .into_iter()
        .find(|p| p.is_dir())
        .expect("OS 임시 루트");
    let dir = root.join(format!("clew-consent-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn tier_classification_covers_tier0_tier1_tier2_and_blocks_downgrade_spoofing() {
    // 등급 0: 읽기 · 보호 강화(warn -> deny) · 무변경
    assert_eq!(classify_tier(&ConsentAction::ReadOnly), ApprovalTier::Tier0);
    assert_eq!(classify_tier(&ConsentAction::NoOp), ApprovalTier::Tier0);
    assert_eq!(
        classify_safety_mode_change(SafetyMode::Warn, SafetyMode::Deny),
        ApprovalTier::Tier0
    );
    assert_eq!(
        classify_safety_mode_change(SafetyMode::Deny, SafetyMode::Deny),
        ApprovalTier::Tier0
    );
    assert_eq!(classify_sync_tier(false, true), ApprovalTier::Tier0);

    // 등급 1: 보호 약화 없는 일반 설정 반영
    assert_eq!(
        classify_tier(&ConsentAction::InitStandard),
        ApprovalTier::Tier1
    );
    assert_eq!(
        classify_tier(&ConsentAction::SyncApproved),
        ApprovalTier::Tier1
    );
    assert_eq!(classify_sync_tier(true, false), ApprovalTier::Tier1);
    assert_eq!(classify_init_tier(false, true, false), ApprovalTier::Tier1);

    // 등급 2: 보호 약화 · uninstall · allow-write · install --dev · safety 내림/off · 미승인 커밋 반영 · 1회 표식
    assert_eq!(
        classify_safety_mode_change(SafetyMode::Deny, SafetyMode::Warn),
        ApprovalTier::Tier2
    );
    assert_eq!(
        classify_safety_mode_change(SafetyMode::Deny, SafetyMode::Off),
        ApprovalTier::Tier2
    );
    assert_eq!(
        classify_safety_mode_change(SafetyMode::Warn, SafetyMode::Off),
        ApprovalTier::Tier2
    );
    assert_eq!(classify_sync_tier(true, true), ApprovalTier::Tier2);
    assert_eq!(classify_init_tier(true, false, false), ApprovalTier::Tier2);
    for act in [
        ConsentAction::DisableExtra,
        ConsentAction::Uninstall,
        ConsentAction::AllowWritePath,
        ConsentAction::InstallDevMode,
        ConsentAction::SyncUnapprovedRules,
        ConsentAction::IssueAllowOnce,
        ConsentAction::BaselineInitOrReset,
    ] {
        assert_eq!(classify_tier(&act), ApprovalTier::Tier2, "{act:?}");
    }

    // 등급 2 동작 ID에 낮은 등급을 요청하면 TierViolation(exit 2 대상)으로 거부되어야 한다.
    let err = enforce_action_tier_floor(ApprovalTier::Tier1, "uninstall").unwrap_err();
    assert!(err.is_argument_or_tier_violation());
}

#[test]
fn tier0_issues_immediately_and_tier1_supports_yes_dialog_and_tty_fallback() {
    let temp_home = make_os_temp_home("t01");
    let mut prompter = MockPrompter::unattended_unavailable();

    // 등급 0: 프롬프터 호출 0회로 즉시 발급
    let req0 = ConsentRequest::for_action(&ConsentAction::ReadOnly, "조회", "상태 조회");
    let app0 = request_approval_with_prompter(
        &temp_home,
        &req0,
        None,
        Some("2026-12-28T02:00:00Z"),
        None,
        &mut prompter,
    )
    .expect("등급 0 즉시 승인");
    assert_eq!(app0.tier(), ApprovalTier::Tier0);
    assert_eq!(app0.method(), ApprovalMethod::Immediate);
    assert_eq!(app0.issued_at(), "2026-12-28T02:00:00Z");
    assert_eq!(
        prompter.dialog_calls + prompter.os_auth_calls + prompter.challenge_calls,
        0
    );

    // 등급 1 + Allowed `--yes`: AssumeYes로 발급
    let req1_yes = ConsentRequest::for_action(&ConsentAction::InitStandard, "초기 설치", "init")
        .with_assume_yes(true);
    let app1_yes =
        request_approval_with_prompter(&temp_home, &req1_yes, None, None, None, &mut prompter)
            .expect("등급 1 --yes 승인");
    assert_eq!(app1_yes.method(), ApprovalMethod::AssumeYes);

    // 등급 1 무인(창 불가 + 파이프 stdin): 거부
    let req1_plain = ConsentRequest::for_action(&ConsentAction::SyncApproved, "규칙 반영", "sync");
    let err_unattended =
        request_approval_with_prompter(&temp_home, &req1_plain, None, None, None, &mut prompter)
            .unwrap_err();
    assert!(err_unattended.is_denied_or_unattended());

    // 등급 1 확인 창 승인
    prompter.dialog = DialogOutcome::Approved;
    let app1_dlg =
        request_approval_with_prompter(&temp_home, &req1_plain, None, None, None, &mut prompter)
            .expect("등급 1 확인 창 승인");
    assert_eq!(app1_dlg.method(), ApprovalMethod::Dialog);

    // 등급 1 헤드리스 폴백 -> 대화형 난수 코드 승인
    prompter.dialog = DialogOutcome::Unavailable;
    prompter.challenge = Ok(ChallengeOutcome::Approved);
    let app1_code =
        request_approval_with_prompter(&temp_home, &req1_plain, None, None, None, &mut prompter)
            .expect("등급 1 난수 코드 폴백 승인");
    assert_eq!(app1_code.method(), ApprovalMethod::RandomCode);

    let _ = fs::remove_dir_all(&temp_home);
}

#[test]
fn test_auto_approve_honored_only_in_temp_home_for_tier1_and_always_ignored_on_real_home() {
    let real_home = real_account_home().expect("실제 계정 홈");
    let temp_home = make_os_temp_home("autohome");

    assert!(!is_test_auto_approve_active(&real_home, &[], Some("1")));
    assert!(is_test_auto_approve_active(&temp_home, &[], Some("1")));
    assert!(!is_test_auto_approve_active(&temp_home, &[], Some("0")));
    // 임시 HOME이라도 대상 파일이 실제 홈 아래에 있으면 즉시 거부해야 한다.
    assert!(!is_test_auto_approve_active(
        &temp_home,
        std::slice::from_ref(&real_home),
        Some("1")
    ));

    let mut prompter = MockPrompter::unattended_unavailable();
    let req1_real = ConsentRequest::for_action(&ConsentAction::SyncApproved, "반영", "sync")
        .with_assume_yes_policy(AssumeYesPolicy::TempHomeOnly);

    // 실제 HOME(디스크에 일절 쓰지 않고 거부만 확인!): CLEW_TEST_AUTO_APPROVE=1 도 무시되고 --yes(TempHomeOnly)도 거부됨
    let err_real_auto = request_approval_with_prompter(
        &real_home,
        &req1_real,
        Some("1"),
        None,
        None,
        &mut prompter,
    )
    .unwrap_err();
    assert!(err_real_auto.is_denied_or_unattended());

    let req1_real_yes = req1_real.clone().with_assume_yes(true);
    let err_real_yes =
        request_approval_with_prompter(&real_home, &req1_real_yes, None, None, None, &mut prompter)
            .unwrap_err();
    assert!(err_real_yes.is_denied_or_unattended());

    // 임시 HOME에서는 CLEW_TEST_AUTO_APPROVE=1로 등급 1이 TestAuto로 발급된다.
    let app_temp = request_approval_with_prompter(
        &temp_home,
        &req1_real,
        Some("1"),
        Some("2026-12-28T03:00:00Z"),
        None,
        &mut prompter,
    )
    .expect("임시 HOME 등급 1 TestAuto");
    assert_eq!(app_temp.method(), ApprovalMethod::TestAuto);

    let _ = fs::remove_dir_all(&temp_home);
}

#[test]
fn tier2_always_rejects_yes_and_test_auto_and_requires_human_auth_plus_audit() {
    let temp_home = make_os_temp_home("t2");
    let mut prompter = MockPrompter::unattended_unavailable();
    prompter.os_auth = AuthOutcome::Approved;

    // 1) 등급 2 + `--yes`: 설령 OS 인증이 Approved 대역이고 임시 HOME + CLEW_TEST_AUTO_APPROVE=1 이어도 즉시 거부!
    let req_t2_yes =
        ConsentRequest::for_action(&ConsentAction::Uninstall, "제거", "clew uninstall")
            .with_assume_yes(true);
    let err_yes = request_approval_with_prompter(
        &temp_home,
        &req_t2_yes,
        Some("1"),
        None,
        None,
        &mut prompter,
    )
    .unwrap_err();
    assert!(matches!(err_yes, ConsentError::AssumeYesForbidden { .. }));
    assert!(err_yes.is_argument_or_tier_violation());
    assert_eq!(
        prompter.os_auth_calls, 0,
        "--yes 위반 시 OS 인증 창조차 띄우지 않고 즉시 거부해야 함"
    );

    // 2) 등급 2 + CLEW_TEST_AUTO_APPROVE=1 (무인 환경): 임시 HOME에서도 등급 2는 절대 자동 승인되지 않음!
    let mut unattended = MockPrompter::unattended_unavailable();
    let req_t2 = ConsentRequest::for_action(&ConsentAction::Uninstall, "제거", "clew uninstall");
    let err_auto =
        request_approval_with_prompter(&temp_home, &req_t2, Some("1"), None, None, &mut unattended)
            .unwrap_err();
    assert!(err_auto.is_denied_or_unattended());
    assert!(!approvals_file_at(&temp_home).exists());

    // 3) 등급 2 + 명시적 OS 인증 대역 승인 -> Approval(Tier2, OsAuth) 발급 + approvals.jsonl 감사 기록 + 소유자 ACL!
    let app_t2 = request_approval_with_prompter(
        &temp_home,
        &req_t2,
        None,
        Some("2026-12-28T04:00:00Z"),
        None,
        &mut prompter,
    )
    .expect("등급 2 OS 인증 승인");
    assert_eq!(app_t2.tier(), ApprovalTier::Tier2);
    assert_eq!(app_t2.method(), ApprovalMethod::OsAuth);

    let records = read_audit_records_at(&temp_home).expect("감사 기록 조회");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].action, "uninstall");
    assert_eq!(records[0].tier, ApprovalTier::Tier2);
    assert_eq!(records[0].method, Some(ApprovalMethod::OsAuth));
    assert_eq!(records[0].ts, "2026-12-28T04:00:00Z");

    #[cfg(windows)]
    assert!(
        clew_platform::verify_owner_only_dacl(&approvals_file_at(&temp_home)).unwrap(),
        "approvals.jsonl에 소유자 전용 DACL이 적용되어야 함"
    );

    // 4) 비-Windows(macOS/Linux) 비헤드리스 대역에서는 OS 인증 Unavailable 시 대화형 난수 코드 폴백 허용, 헤드리스면 거부
    let mut posix_tty = MockPrompter {
        windows: false,
        headless: false,
        dialog: DialogOutcome::Unavailable,
        os_auth: AuthOutcome::Unavailable,
        challenge: Ok(ChallengeOutcome::Approved),
        dialog_calls: 0,
        os_auth_calls: 0,
        challenge_calls: 0,
    };
    let app_posix = request_approval_with_prompter(
        &temp_home,
        &ConsentRequest::for_action(&ConsentAction::InstallDevMode, "개발 직결", "install --dev"),
        None,
        Some("2026-12-28T04:05:00Z"),
        None,
        &mut posix_tty,
    )
    .expect("POSIX 비헤드리스 난수 코드 승인");
    assert_eq!(app_posix.method(), ApprovalMethod::RandomCode);

    posix_tty.headless = true;
    let err_headless_t2 = request_approval_with_prompter(
        &temp_home,
        &ConsentRequest::for_action(&ConsentAction::InstallDevMode, "개발 직결", "install --dev"),
        None,
        None,
        None,
        &mut posix_tty,
    )
    .unwrap_err();
    assert!(err_headless_t2.is_denied_or_unattended());

    let _ = fs::remove_dir_all(&temp_home);
}

#[test]
fn tier1_default_yes_policy_is_temp_home_only_and_allows_first_install_only_on_real_home() {
    let real_home = real_account_home().expect("실제 계정 홈");
    let temp_home = make_os_temp_home("yes-pol");
    let mut prompter = MockPrompter::unattended_unavailable();

    let raw_req = ConsentRequest::new(ApprovalTier::Tier1, "sync", "반영", "sync");
    assert_eq!(raw_req.assume_yes_policy, AssumeYesPolicy::TempHomeOnly);

    // 실제 HOME에서 SyncApproved · InitStandard · PrivacyWipe에 `--yes`를 넘기면 모두 거부되어야 한다 (1B-2).
    for act in [
        ConsentAction::SyncApproved,
        ConsentAction::InitStandard,
        ConsentAction::PrivacyWipe,
    ] {
        let req = ConsentRequest::for_action(&act, "제목", "요약").with_assume_yes(true);
        assert_eq!(req.assume_yes_policy, AssumeYesPolicy::TempHomeOnly);
        let err = request_approval_with_prompter(&real_home, &req, None, None, None, &mut prompter)
            .unwrap_err();
        assert!(
            err.is_denied_or_unattended(),
            "실제 HOME에서 {act:?} --yes가 허용됨: {err:?}"
        );
    }

    // 실제 HOME에서도 최초 설치(InitFirstInstall)는 `--yes`가 명시적으로 허용되어야 한다 (PLAN_v2 4.8절).
    let req_first =
        ConsentRequest::for_action(&ConsentAction::InitFirstInstall, "최초 설치", "init")
            .with_assume_yes(true);
    assert_eq!(req_first.assume_yes_policy, AssumeYesPolicy::Allowed);
    let app_first =
        request_approval_with_prompter(&real_home, &req_first, None, None, None, &mut prompter)
            .expect("최초 설치 --yes 승인");
    assert_eq!(app_first.method(), ApprovalMethod::AssumeYes);

    // 임시 HOME에서는 일반 등급 1 동작의 `--yes`가 허용되어야 한다.
    let req_temp_sync = ConsentRequest::for_action(&ConsentAction::SyncApproved, "반영", "sync")
        .with_assume_yes(true);
    let app_temp_sync = request_approval_with_prompter(
        &temp_home,
        &req_temp_sync,
        None,
        Some("2026-12-28T08:00:00Z"),
        None,
        &mut prompter,
    )
    .expect("임시 HOME sync --yes 승인");
    assert_eq!(app_temp_sync.method(), ApprovalMethod::AssumeYes);

    let _ = fs::remove_dir_all(&temp_home);
}

#[test]
fn visible_windows_real_home_never_downgrades_tier1_to_random_code() {
    let real_home = real_account_home().expect("실제 계정 홈");
    let mut visible_win = MockPrompter {
        windows: true,
        headless: false,
        dialog: DialogOutcome::Unavailable,
        os_auth: AuthOutcome::Unavailable,
        challenge: Ok(ChallengeOutcome::Approved),
        dialog_calls: 0,
        os_auth_calls: 0,
        challenge_calls: 0,
    };

    let req = ConsentRequest::for_action(&ConsentAction::SyncApproved, "반영", "sync");
    let err = request_approval_with_prompter(&real_home, &req, None, None, None, &mut visible_win)
        .unwrap_err();
    assert!(err.is_denied_or_unattended());
    assert_eq!(
        visible_win.challenge_calls, 0,
        "화면이 있는 일반 Windows 실제 HOME 세션에서 난수 코드로 낮추면 안 됨 (1B-9)"
    );
}
