//! V6-06 · V7-02 `clew-agents::project_rules` 도메인 쓰기(등급 2 `Approval` · SHA-256 매니페스트 · 원자 쓰기)
//! 순수 Rust 자기완결 회귀 시험.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_agents::{
    add_rule_at, approve_rule_at, approved_rules_at, format_list_output, list_rule_statuses_at,
    list_rules_at, prepare_add_rule_at, prepare_remove_rule_at, project_id, project_rules_dir_at,
    read_rule_at, remove_rule_at, render_project_rules_at, run_session_start_hook_at,
    unapproved_rules_summary_at, validate_body, validate_slug, ProjectRulesError, MAX_RULE_BYTES,
    MAX_TOTAL_BYTES,
};
use clew_contracts::{sha256_hex, Approval, ApprovalMethod, ApprovalTier};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v606-proj-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[allow(clippy::disallowed_methods)]
fn mint_approval(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-29T00:00:00Z").unwrap()
}

fn create_dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return true;
        }
        Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

#[test]
fn enforces_tier2_approval_slug_guard_size_limits_links_and_reapprove() {
    let sb = make_sandbox("unit");
    let local = sb.join("local");
    let repo_a = sb.join("repo-alpha");
    let repo_b = sb.join("repo-beta");
    for d in [&local, &repo_a, &repo_b] {
        fs::create_dir_all(d).unwrap();
    }

    let tier0 = mint_approval(ApprovalTier::Tier0, "read_only", ApprovalMethod::Immediate);
    let tier1 = mint_approval(ApprovalTier::Tier1, "sync", ApprovalMethod::AssumeYes);
    let tier2 = mint_approval(
        ApprovalTier::Tier2,
        "project_approve",
        ApprovalMethod::OsAuth,
    );

    // 1. 등급 0 · 등급 1(--yes) 승인은 add / approve / remove 모두에서 구조적으로 거부되어야 한다.
    assert!(matches!(
        add_rule_at(&local, &repo_a, "style", "스페이스 4칸", &tier0),
        Err(ProjectRulesError::InsufficientApproval { have: 0, need: 2 })
    ));
    assert!(matches!(
        add_rule_at(&local, &repo_a, "style", "스페이스 4칸", &tier1),
        Err(ProjectRulesError::InsufficientApproval { have: 1, need: 2 })
    ));
    assert!(list_rules_at(&local, &repo_a).unwrap().is_empty());

    // 2. 잘못된 규칙 이름 거부 및 Python repr 동일 오류 문구 검증
    for bad in [
        "../evil",
        "..\\evil",
        "a/b",
        "UPPER",
        "-leading",
        "",
        &"a".repeat(41),
        "name.md",
        "space name",
    ] {
        let err = validate_slug(bad).unwrap_err();
        assert!(matches!(err, ProjectRulesError::InvalidSlug(_)));
        assert!(err.to_string().contains("첫 글자는 영소문자 · 숫자"));
        assert!(add_rule_at(&local, &repo_a, bad, "정상 본문", &tier2).is_err());
    }

    // 3. 빈 본문 및 민감 정보(토큰 · 개인키 · 비밀 대입 · 개인 경로) 거부
    assert!(matches!(
        validate_body("   \r\n\t "),
        Err(ProjectRulesError::EmptyBody)
    ));
    let fake_token = format!("{}{}{}", "sk-", "proj-", "1234567890abcdef1234567890");
    let fake_privkey = format!("{}{}", "-----BEGIN ", "PRIVATE KEY-----");
    let fake_assign = format!("{}{}{}", "api_", "key=", "AbCdEf1234567890XyZ");
    let fake_home = format!("{}{}", "C:\\Us", "ers\\alice\\secret.txt");
    for secret in [
        format!("키: {fake_token}"),
        fake_privkey,
        fake_assign,
        format!("경로: {fake_home}"),
    ] {
        let err = add_rule_at(&local, &repo_a, "bad-rule", &secret, &tier2).unwrap_err();
        assert!(matches!(err, ProjectRulesError::SecretDetected(_)));
        assert!(err.to_string().contains("민감 정보"));
    }

    // 4. 파일 단일 상한(4096B) 및 프로젝트 누적 상한(16384B) + 동일 이름 덮어쓰기 크기 차감
    let over_one = "A".repeat(MAX_RULE_BYTES); // + '\n' -> 4097B
    assert!(matches!(
        add_rule_at(&local, &repo_a, "too-big", &over_one, &tier2),
        Err(ProjectRulesError::RuleTooLarge {
            size: 4097,
            max: MAX_RULE_BYTES
        })
    ));

    let exact_chunk = "B".repeat(MAX_RULE_BYTES - 1); // + '\n' -> 4096B
    let slots = MAX_TOTAL_BYTES / MAX_RULE_BYTES;
    for i in 0..slots {
        add_rule_at(&local, &repo_a, &format!("part-{i}"), &exact_chunk, &tier2).unwrap();
    }
    assert!(matches!(
        add_rule_at(&local, &repo_a, "overflow", "C", &tier2),
        Err(ProjectRulesError::TotalTooLarge { .. })
    ));
    // 같은 이름 덮어쓰기는 기존 크기를 제외하고 합산한다.
    add_rule_at(&local, &repo_a, "part-0", "짧게 갱신\r\n\r\n", &tier2).unwrap();
    assert_eq!(
        read_rule_at(&local, &repo_a, "part-0").unwrap(),
        "짧게 갱신\n"
    );

    // 프로젝트 저장소 자체에는 어떤 파일도 생성되지 않아야 한다.
    assert_eq!(fs::read_dir(&repo_a).unwrap().count(), 0);

    // 5. 직접 쓴 파일 · 변조 파일 탐지(`list_rule_statuses_at`, `unapproved_rules_summary_at`) 및 재승인(`approve_rule_at`)
    let rules_dir_b = project_rules_dir_at(&local, &repo_b).unwrap();
    let prep = prepare_add_rule_at(&local, &repo_b, "api-style", "JSON 응답을 쓴다.").unwrap();
    assert!(prep.preview_text.contains("규칙 이름: api-style"));
    add_rule_at(&local, &repo_b, "api-style", "JSON 응답을 쓴다.", &tier2).unwrap();

    fs::write(rules_dir_b.join("unapproved.md"), "직접 작성한 규칙\n").unwrap();
    let statuses = list_rule_statuses_at(&local, &repo_b).unwrap();
    assert_eq!(
        statuses,
        vec![
            ("api-style".to_string(), true),
            ("unapproved".to_string(), false),
        ]
    );
    let list_out = format_list_output(&statuses);
    assert!(list_out.contains("api-style\n"));
    assert!(list_out.contains("unapproved (미승인 · 주입 안 함)\n"));

    let pid_b = project_id(&repo_b).unwrap();
    assert_eq!(
        unapproved_rules_summary_at(&local),
        vec![(pid_b.clone(), "unapproved".to_string(), "해시")]
    );

    // 등급 1로 재승인 시도 -> 거부, 등급 2로 재승인 -> 승인 완료
    assert!(approve_rule_at(&local, &repo_b, "unapproved", &tier1).is_err());
    approve_rule_at(&local, &repo_b, "unapproved", &tier2).unwrap();
    assert!(unapproved_rules_summary_at(&local).is_empty());
    assert_eq!(approved_rules_at(&local, &repo_b).unwrap().len(), 2);

    // 6. 삭제 미리보기 · 등급 검증 · 매니페스트 선제거 및 없는 규칙 오류
    let rm_prep = prepare_remove_rule_at(&local, &repo_b, "unapproved").unwrap();
    assert!(rm_prep.preview_text.contains("삭제 대상:"));
    assert!(remove_rule_at(&local, &repo_b, "unapproved", &tier1).is_err());
    remove_rule_at(&local, &repo_b, "unapproved", &tier2).unwrap();
    assert!(matches!(
        read_rule_at(&local, &repo_b, "unapproved"),
        Err(ProjectRulesError::RuleNotFound(_))
    ));
    assert!(matches!(
        remove_rule_at(&local, &repo_b, "unapproved", &tier2),
        Err(ProjectRulesError::RuleNotFound(_))
    ));

    // 7. 링크/정션 격리 폴더 거부
    let linked_local = sb.join("linked_local");
    assert!(create_dir_link(&local, &linked_local));
    assert!(matches!(
        add_rule_at(&linked_local, &repo_b, "safe", "본문", &tier2),
        Err(ProjectRulesError::LinkedPath(_))
    ));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn project_rules_git_subdir_manifest_hook_and_unapproved_summary() {
    let sb = make_sandbox("git-subdir");
    let rs_local = sb.join("rs_local").join("clew");
    let git_repo = sb.join("git-project");
    let subdir = git_repo.join("crates").join("sub");
    fs::create_dir_all(&rs_local).unwrap();
    fs::create_dir_all(&subdir).unwrap();

    let git_init = Command::new("git")
        .args(["init"])
        .current_dir(&git_repo)
        .output()
        .expect("git init");
    assert!(git_init.status.success());

    let tier2 = mint_approval(
        ApprovalTier::Tier2,
        "project_approve",
        ApprovalMethod::Dialog,
    );

    add_rule_at(
        &rs_local,
        &git_repo,
        "01-style",
        "한글 규칙 본문 첫 줄\r\n둘째 줄\r\n\n",
        &tier2,
    )
    .unwrap();
    add_rule_at(&rs_local, &git_repo, "02-drop", "지울 규칙", &tier2).unwrap();
    add_rule_at(
        &rs_local,
        &subdir,
        "03-test",
        "하위 폴더에서 추가한 규칙",
        &tier2,
    )
    .unwrap();
    remove_rule_at(&rs_local, &subdir, "02-drop", &tier2).unwrap();

    // 1. git 루트와 하위 폴더 project_id 일치 (12자 소문자 16진수)
    let rs_pid_root = project_id(&git_repo).unwrap();
    let rs_pid_sub = project_id(&subdir).unwrap();
    assert_eq!(rs_pid_root, rs_pid_sub);
    assert_eq!(rs_pid_root.len(), 12);

    // 2. 저장된 마크다운 파일 및 .approved.json SHA-256 매니페스트 검증
    let rs_rdir = project_rules_dir_at(&rs_local, &git_repo).unwrap();
    let f01 = fs::read(rs_rdir.join("01-style.md")).unwrap();
    let f03 = fs::read(rs_rdir.join("03-test.md")).unwrap();
    assert_eq!(f01, "한글 규칙 본문 첫 줄\n둘째 줄\n".as_bytes());
    assert_eq!(f03, "하위 폴더에서 추가한 규칙\n".as_bytes());
    assert!(!rs_rdir.join("02-drop.md").exists());

    let manifest_val: Value =
        serde_json::from_slice(&fs::read(rs_rdir.join(".approved.json")).unwrap()).unwrap();
    assert_eq!(
        manifest_val,
        json!({
            "01-style": sha256_hex(&f01),
            "03-test": sha256_hex(&f03),
        })
    );

    // 3. 렌더링 본문 및 SessionStart 훅 JSON 검증
    let rs_rendered = render_project_rules_at(&rs_local, &subdir).unwrap();
    assert!(rs_rendered.contains("01-style") && rs_rendered.contains("한글 규칙 본문 첫 줄"));
    assert!(rs_rendered.contains("03-test") && rs_rendered.contains("하위 폴더에서 추가한 규칙"));

    let rs_hook = run_session_start_hook_at(
        &rs_local,
        &json!({ "cwd": subdir.to_string_lossy() }).to_string(),
        &subdir,
    )
    .unwrap()
    .unwrap();
    let rs_hook_val: Value = serde_json::from_str(&rs_hook).unwrap();
    assert_eq!(
        rs_hook_val["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    assert_eq!(
        rs_hook_val["hookSpecificOutput"]["additionalContext"],
        format!("# 프로젝트 규칙 (clew project)\n\n{rs_rendered}")
    );

    // 4. 미승인·크기초과 변조 주입 후 unapproved_rules_summary_at 검출 검증
    fs::write(rs_rdir.join("04-raw.md"), "미승인\n").unwrap();
    fs::write(rs_rdir.join("05-big.md"), vec![b'X'; 5000]).unwrap();
    let mut tampered = manifest_val.as_object().unwrap().clone();
    tampered.insert("05-big".to_string(), Value::String("0".repeat(64)));
    fs::write(
        rs_rdir.join(".approved.json"),
        serde_json::to_string_pretty(&tampered).unwrap() + "\n",
    )
    .unwrap();

    let rs_summary = unapproved_rules_summary_at(&rs_local);
    assert_eq!(rs_summary.len(), 2, "summary={rs_summary:?}");
    assert!(rs_summary
        .iter()
        .any(|(pid, slug, _)| pid == &rs_pid_root && slug == "04-raw"));
    assert!(rs_summary
        .iter()
        .any(|(pid, slug, _)| pid == &rs_pid_root && slug == "05-big"));

    let _ = fs::remove_dir_all(&sb);
}
