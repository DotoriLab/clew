use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{
    validate_approval_audit_json, Approval, ApprovalMethod, ApprovalTier, AuditRecordKind,
    ALLOW_ONCE_MAX_TTL_SECS,
};
use clew_kernel::profile_git::{git_at_raw, PROFILE_GIT_TIMEOUT};
use clew_platform::{
    os_temp_candidates, real_account_home, AuthOutcome, ChallengeOutcome, DialogOutcome,
};

use crate::engine::{request_approval_with_prompter, ConsentPrompter};
use crate::{
    allow_once_file_at, approvals_file_at, audit_dir_at, consume_allow_once_at,
    inspect_unapproved_commits_at, issue_allow_once_at, issue_allow_once_locked,
    peek_allow_once_at, read_audit_records_at, record_current_head_baseline_at,
    record_profile_commit_at, AllowOnceConsume, ConsentAction, ConsentRequest,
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
    let dir = root.join(format!("clew-consent-aud-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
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

fn mint_tier2_via_engine(home: &Path, action: &ConsentAction, now: &str) -> Approval {
    let req = ConsentRequest::for_action(action, "등급 2 승인", action.action_id())
        .with_tier2_audit(false);
    request_approval_with_prompter(home, &req, None, Some(now), None, &mut AlwaysOsAuthPrompter)
        .expect("등급 2 대역 승인 발급")
}

#[test]
fn audit_log_records_baseline_and_profile_commits_and_detects_unapproved_rule_commits() {
    let home = make_os_temp_home("git");
    let repo = home.join(".clew").join("profile");
    fs::create_dir_all(repo.join("rules")).unwrap();
    git_at_raw(&repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &repo,
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &repo,
        &["config", "--local", "user.email", "clew@localhost"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    // 기준선 이전 과거 커밋 2개 (초기 기준선 등록 후에는 모두 승인된 조상으로 인정되어야 함)
    let _old_rule = git_commit_file(
        &repo,
        "rules/20261204T010000Z-aaaaaa.md",
        "agents: all\n\n초기 규칙\n",
        "seed-rule",
    );
    let base_sha = git_commit_file(
        &repo,
        "profile.json",
        "{\"agents\":[\"claude\"]}\n",
        "seed-profile",
    );

    // 등급 1 Approval로는 초기 기준선을 기록할 수 없어야 한다.
    let req1 = ConsentRequest::for_action(&ConsentAction::InitStandard, "설치", "init")
        .with_assume_yes(true);
    let app1 = request_approval_with_prompter(
        &home,
        &req1,
        None,
        Some("2026-12-28T05:00:00Z"),
        None,
        &mut AlwaysOsAuthPrompter,
    )
    .unwrap();
    assert!(record_current_head_baseline_at(&home, &app1, Some("등급 부족 시도")).is_err());

    // 등급 2 Approval로 초기 기준선 기록
    let app2 = mint_tier2_via_engine(
        &home,
        &ConsentAction::BaselineInitOrReset,
        "2026-12-28T05:00:00Z",
    );
    let base_rec = record_current_head_baseline_at(&home, &app2, Some("V5 초기 기준선"))
        .expect("초기 기준선 감사 기록");
    assert_eq!(base_rec.kind, AuditRecordKind::Baseline);
    assert_eq!(base_rec.commit.as_deref(), Some(base_sha.as_str()));

    let r0 = inspect_unapproved_commits_at(&home).expect("기준선 직후 점검");
    assert!(!r0.has_unapproved());
    assert!(!r0.touches_rules);
    assert_eq!(r0.baseline_commit.as_deref(), Some(base_sha.as_str()));

    // clew가 정상 기록한 등급 1 profile.json 커밋 -> 미승인 커밋 0건
    let c1 = git_commit_file(
        &repo,
        "profile.json",
        "{\"agents\":[\"claude\",\"codex\"]}\n",
        "update-agents",
    );
    record_profile_commit_at(
        &home,
        ApprovalTier::Tier1,
        "init",
        &c1,
        Some(ApprovalMethod::Dialog),
        Some("에이전트 추가"),
    )
    .expect("정상 커밋 감사 기록");
    let r1 = inspect_unapproved_commits_at(&home).unwrap();
    assert!(!r1.has_unapproved());

    // 감사 기록 없이 profile.json만 직접 커밋 -> 미승인 1건, touches_rules == false
    let direct_prof = git_commit_file(
        &repo,
        "profile.json",
        "{\"agents\":[\"claude\"]}\n",
        "direct-profile-edit",
    );
    let r2 = inspect_unapproved_commits_at(&home).unwrap();
    assert_eq!(r2.unapproved_commits, vec![direct_prof.clone()]);
    assert!(!r2.touches_rules);

    // 감사 기록 없이 rules/ 아래 파일을 직접 커밋(그 뒤 정상 커밋이 덮여도 중간 직접 커밋 탐지!)
    let direct_rule = git_commit_file(
        &repo,
        "rules/20261228T051000Z-bbbbbb.md",
        "agents: all\n\n직접 삽입한 규칙\n",
        "direct-rule-inject",
    );
    let c_after = git_commit_file(
        &repo,
        "profile.json",
        "{\"agents\":[\"claude\",\"antigravity\"]}\n",
        "approved-after-direct",
    );
    record_profile_commit_at(
        &home,
        ApprovalTier::Tier1,
        "mode_switch",
        &c_after,
        Some(ApprovalMethod::Dialog),
        None,
    )
    .unwrap();

    let r3 = inspect_unapproved_commits_at(&home).unwrap();
    assert_eq!(r3.unapproved_commits.len(), 2);
    assert!(r3.unapproved_commits.contains(&direct_prof));
    assert!(r3.unapproved_commits.contains(&direct_rule));
    assert!(r3.touches_rules, "중간에 낀 rules/ 직접 커밋을 탐지해야 함");

    // 기록된 모든 줄이 data/schemas/audit.json 스키마 검증기를 100% 통과하고 소유자 ACL이 유지되는지 검증
    let all_recs = read_audit_records_at(&home).expect("전체 감사 레코드 파싱");
    assert_eq!(all_recs.len(), 3);
    let raw = fs::read_to_string(approvals_file_at(&home)).unwrap();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        validate_approval_audit_json(line).expect("audit.json 스키마 일치");
    }
    #[cfg(windows)]
    {
        assert!(clew_platform::verify_owner_only_dacl(&audit_dir_at(&home)).unwrap());
        assert!(clew_platform::verify_owner_only_dacl(&approvals_file_at(&home)).unwrap());
    }

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn allow_once_token_requires_tier2_enforces_acl_and_consumes_strictly_once() {
    let home = make_os_temp_home("allow");
    fs::create_dir_all(home.join(".clew")).unwrap();

    // 표식이 없을 때는 Missing
    assert_eq!(
        consume_allow_once_at(&home, "git reset --hard HEAD~1", "2026-12-28T06:00:00Z").unwrap(),
        AllowOnceConsume::Missing
    );

    // 등급 1 Approval로는 표식 발급 거부
    let req1 = ConsentRequest::for_action(&ConsentAction::InitStandard, "설치", "init")
        .with_assume_yes(true);
    let app1 = request_approval_with_prompter(
        &home,
        &req1,
        None,
        Some("2026-12-28T06:00:00Z"),
        None,
        &mut AlwaysOsAuthPrompter,
    )
    .unwrap();
    assert!(issue_allow_once_at(&home, &app1, "git reset --hard HEAD~1", None).is_err());

    let app2 = mint_tier2_via_engine(
        &home,
        &ConsentAction::IssueAllowOnce,
        "2026-12-28T06:00:00Z",
    );

    // 빈 명령 및 900초 초과 TTL 거부
    let lock = clew_kernel::acquire_lock(Some(&home.join(".clew").join("clew.lock"))).unwrap();
    assert!(issue_allow_once_locked(
        &home,
        &lock,
        &app2,
        "   ",
        Some(300),
        Some("2026-12-28T06:00:00Z")
    )
    .is_err());
    assert!(issue_allow_once_locked(
        &home,
        &lock,
        &app2,
        "git reset --hard HEAD~1",
        Some(ALLOW_ONCE_MAX_TTL_SECS + 1),
        Some("2026-12-28T06:00:00Z"),
    )
    .is_err());

    // 유효 발급 (기본 300초 TTL: 06:00:00Z -> 06:05:00Z)
    let tok = issue_allow_once_locked(
        &home,
        &lock,
        &app2,
        "git reset --hard HEAD~1",
        None,
        Some("2026-12-28T06:00:00Z"),
    )
    .expect("등급 2 표식 발급");
    drop(lock);
    assert_eq!(tok.expires_at, "2026-12-28T06:05:00Z");

    #[cfg(windows)]
    assert!(
        clew_platform::verify_owner_only_dacl(&allow_once_file_at(&home)).unwrap(),
        "allow_once.json에 소유자 전용 DACL이 설정되어야 함"
    );

    // peek은 파일을 삭제하지 않음
    assert!(peek_allow_once_at(&home, "2026-12-28T06:02:00Z")
        .unwrap()
        .is_some());
    assert!(allow_once_file_at(&home).is_file());

    // 1회 소비(일치, 앞뒤 공백·CRLF 정규화 포함) -> 즉시 삭제됨 -> 재시도 시 Missing
    let consumed = consume_allow_once_at(
        &home,
        "  git reset --hard HEAD~1 \r\n",
        "2026-12-28T06:04:59Z",
    )
    .unwrap();
    assert_eq!(consumed, AllowOnceConsume::Matched(tok));
    assert!(!allow_once_file_at(&home).exists());
    assert_eq!(
        consume_allow_once_at(&home, "git reset --hard HEAD~1", "2026-12-28T06:04:59Z").unwrap(),
        AllowOnceConsume::Missing
    );

    // 명령 해시 불일치 시에도 읽은 즉시 삭제(1회 소비)되어야 한다
    let lock2 = clew_kernel::acquire_lock(Some(&home.join(".clew").join("clew.lock"))).unwrap();
    issue_allow_once_locked(
        &home,
        &lock2,
        &app2,
        "git clean -fd",
        Some(60),
        Some("2026-12-28T06:00:00Z"),
    )
    .unwrap();
    drop(lock2);
    assert_eq!(
        consume_allow_once_at(&home, "git push --force", "2026-12-28T06:00:30Z").unwrap(),
        AllowOnceConsume::HashMismatch
    );
    assert!(!allow_once_file_at(&home).exists());

    // 만료된 표식도 읽은 즉시 삭제되고 ExpiredOrInvalidTtl 반환
    let lock3 = clew_kernel::acquire_lock(Some(&home.join(".clew").join("clew.lock"))).unwrap();
    issue_allow_once_locked(
        &home,
        &lock3,
        &app2,
        "git clean -fd",
        Some(60),
        Some("2026-12-28T06:00:00Z"),
    )
    .unwrap();
    drop(lock3);
    assert!(matches!(
        consume_allow_once_at(&home, "git clean -fd", "2026-12-28T06:01:01Z").unwrap(),
        AllowOnceConsume::ExpiredOrInvalidTtl(_)
    ));
    assert!(!allow_once_file_at(&home).exists());

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn multiline_tier2_summary_normalizes_and_linked_audit_dir_fails_closed() {
    let home = make_os_temp_home("edge");
    let multiline = format!(
        "다중 줄 요약\r\n- 항목 1\t세부\n- 항목 2: {}",
        "가".repeat(260)
    );
    let req = ConsentRequest::for_action(&ConsentAction::Uninstall, "제거", multiline);
    let app = request_approval_with_prompter(
        &home,
        &req,
        None,
        Some("2026-12-28T07:00:00Z"),
        None,
        &mut AlwaysOsAuthPrompter,
    )
    .expect("다중 줄 요약 등급 2 승인");
    assert_eq!(app.tier(), ApprovalTier::Tier2);

    let recs = read_audit_records_at(&home).unwrap();
    assert_eq!(recs.len(), 1);
    let saved_sum = recs[0].summary.as_deref().expect("정규화된 summary");
    assert!(!saved_sum.contains(['\n', '\r', '\t']));
    assert!(saved_sum.chars().count() <= 240);

    // 감사 폴더가 정션/심볼릭 링크로 치환된 경우 등급 2 승인이 fail-closed로 거부되어야 한다.
    let home_bad = make_os_temp_home("linked-audit");
    fs::create_dir_all(home_bad.join(".clew")).unwrap();
    let target_dir = home_bad.join("elsewhere");
    fs::create_dir_all(&target_dir).unwrap();
    let linked_audit = audit_dir_at(&home_bad);

    #[cfg(windows)]
    {
        let st = std::process::Command::new(
            clew_platform::windows_system_dir()
                .expect("System32")
                .join("cmd.exe"),
        )
        .args([
            "/d",
            "/c",
            "mklink",
            "/J",
            &linked_audit.to_string_lossy(),
            &target_dir.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
        assert!(st.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target_dir, &linked_audit).unwrap();

    let res_bad = request_approval_with_prompter(
        &home_bad,
        &ConsentRequest::for_action(&ConsentAction::Uninstall, "제거", "링크 감사 폴더 테스트"),
        None,
        Some("2026-12-28T07:05:00Z"),
        None,
        &mut AlwaysOsAuthPrompter,
    );
    assert!(
        matches!(res_bad, Err(crate::ConsentError::LinkedPath(_))),
        "감사 폴더가 링크일 때 등급 2 Approval이 발급되면 안 됨: {res_bad:?}"
    );

    #[cfg(windows)]
    let _ = fs::remove_dir(&linked_audit);
    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&home_bad);
}
