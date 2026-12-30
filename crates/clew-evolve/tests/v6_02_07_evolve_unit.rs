//! V6-02 · V6-07 `clew-evolve` 단위 및 보안 회귀 시험:
//! - V6-07: `evolve --deep` 외부 전송 전 등급 2 `Approval` 필수 (무인·등급 0/1 거부 및 외부 호출 0회 보장)
//! - V6-02: `evolve --rewrite` 등급 2 `Approval` 필수 (V0-27 / D18 계승)
//! - V6-02: `approve` · `edit` · `rollback` · `evolve --prepare/--submit/--auto` 핵심 경로 검증.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use clew_contracts::{
    validate_approval_audit_json, AgentId, Approval, ApprovalAuditRecord, ApprovalMethod,
    ApprovalTier, AuditRecordKind,
};
use clew_evolve::{
    approve_with_audit_at, auto_propose_locked_at, deep_propose_at, deep_propose_checked_at,
    edit_approve_locked_with_audit_at, last_approval_at, prepare_evolve_at, review_proposal_at,
    rewrite_pending_text_locked_at, rollback_with_audit_at, submit_evolve_at, ApproveError,
    AuditCommitInfo, DeepCliError, DeepCliRunner, EvolveError, FnDeepCliRunner, RollbackError,
};
use clew_kernel::clock::parse_iso8601_utc;
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_audit::approvals_file_at;
use clew_kernel::profile_repo::{init_profile_at, run_profile_git_at};
use clew_queue::{count_queue_at, list_queue_at, prepare_edit_with_text_at, write_raw_entry_at};
use serde_json::json;

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn os_default_temp_base() -> PathBuf {
    #[cfg(windows)]
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let cand = PathBuf::from(up).join("AppData").join("Local").join("Temp");
        if cand.is_dir() {
            return cand;
        }
    }
    std::env::temp_dir()
}

fn make_sandbox(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = os_default_temp_base().join(format!("clew-v602-ev-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let local = root.join("local");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(&local).unwrap();
    assert!(is_temp_home_for(&home, &[home.as_path()]));
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    seed_baseline_audit(&home);
    (root, home, local)
}

fn head_sha(home: &Path) -> String {
    let prof = home.join(".clew").join("profile");
    let out = run_profile_git_at(&prof, &["rev-parse", "HEAD"], None).unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn append_audit_info(home: &Path, info: &AuditCommitInfo) {
    let path = approvals_file_at(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T00:00:00Z".to_string(),
        kind: AuditRecordKind::Commit,
        tier: info.tier,
        action: info.action.to_string(),
        method: Some(info.method),
        commit: Some(info.commit_sha.clone()),
        summary: Some(info.summary.clone()),
    };
    let line = serde_json::to_string(&rec).unwrap();
    validate_approval_audit_json(&line).unwrap();
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    existing.push_str(&line);
    existing.push('\n');
    fs::write(&path, existing).unwrap();
}

fn seed_baseline_audit(home: &Path) {
    let sha = head_sha(home);
    let path = approvals_file_at(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T00:00:00Z".to_string(),
        kind: AuditRecordKind::Baseline,
        tier: ApprovalTier::Tier2,
        action: "baseline".to_string(),
        method: Some(ApprovalMethod::OsAuth),
        commit: Some(sha),
        summary: Some("init baseline".to_string()),
    };
    let line = serde_json::to_string(&rec).unwrap();
    validate_approval_audit_json(&line).unwrap();
    fs::write(&path, format!("{line}\n")).unwrap();
}

fn queue_append(home: &Path, id: &str, summary: &str, text: &str) {
    let pending = home.join(".clew").join("pending");
    let doc = json!({
        "v": 1,
        "id": id,
        "created": "2026-12-04T08:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": summary,
        "preview": "+ 새 규칙",
        "payload": {
            "target": format!("rules/{id}.md"),
            "op": "append",
            "text": text,
        }
    });
    write_raw_entry_at(&pending, doc.as_object().unwrap()).unwrap();
}

#[test]
fn v6_07_evolve_deep_and_review_reject_unattended_or_low_tier_before_external_send() {
    let (root, home, local) = make_sandbox("v607");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
    let pending = home.join(".clew").join("pending");

    // 비사람 수단(AssumeYes, TestAuto, Immediate)으로는 등급 2 Approval 발급 자체가 계약 계층에서 거부된다.
    #[allow(clippy::disallowed_methods)]
    for non_human in [
        ApprovalMethod::Immediate,
        ApprovalMethod::AssumeYes,
        ApprovalMethod::TestAuto,
    ] {
        assert!(Approval::__mint_from_consent(
            ApprovalTier::Tier2,
            "external_send",
            non_human,
            "2026-12-28T00:00:00Z",
        )
        .is_err());
    }

    let tier0 = test_mint(ApprovalTier::Tier0, "read_only", ApprovalMethod::Immediate);
    let tier1_yes = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::AssumeYes);
    let tier1_auto = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::TestAuto);
    let tier1_dlg = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let tier2_os = test_mint(ApprovalTier::Tier2, "external_send", ApprovalMethod::OsAuth);

    let external_calls = AtomicUsize::new(0);
    let mut panic_if_called =
        FnDeepCliRunner(|_prompt: &str| -> Result<(String, String), DeepCliError> {
            external_calls.fetch_add(1, Ordering::SeqCst);
            panic!("등급 2 Approval 없이 외부 모델/프로세스가 호출되면 절대 안 된다!");
        });

    // 1) Approval 없음(None) 무인 호출 거부 — 외부 러너 호출 0회!
    assert!(matches!(
        deep_propose_checked_at(
            &home,
            &local,
            Some(&[AgentId::Claude]),
            &now,
            None,
            Some(&mut panic_if_called as &mut dyn DeepCliRunner),
        ),
        Err(EvolveError::ApprovalRequired {
            action: "external_send",
            need: 2
        })
    ));
    assert_eq!(external_calls.load(Ordering::SeqCst), 0);

    // 2) 등급 0 · 등급 1(AssumeYes / TestAuto / Dialog) 모두 외부 호출 전에 즉시 거부!
    for low in [&tier0, &tier1_yes, &tier1_auto, &tier1_dlg] {
        assert!(matches!(
            deep_propose_at(
                &home,
                &local,
                Some(&[AgentId::Claude]),
                &now,
                low,
                Some(&mut panic_if_called as &mut dyn DeepCliRunner),
            ),
            Err(EvolveError::InsufficientApproval {
                action: "external_send",
                need: 2,
                ..
            })
        ));
    }
    assert_eq!(external_calls.load(Ordering::SeqCst), 0);
    assert_eq!(count_queue_at(&pending), 0);

    // 3) 등급 2(OsAuth) 전달 시에만 외부 러너가 실행되고 제안이 검증·중복 제거되어 저장된다.
    let mut mock_llm = FnDeepCliRunner(|prompt: &str| {
        assert!(prompt.contains("signals_by_agent"));
        external_calls.fetch_add(1, Ordering::SeqCst);
        let raw = "```json\n{\"v\":1,\"agent_proposals\":[{\"agent\":\"claude\",\"op\":\"append\",\"summary\":\"WinError 5 교체 절차\",\"text\":\"잠긴 실행 파일은 임시 이름으로 바꾼 뒤 교체한다.\"}]}\n```";
        Ok(("mock-haiku".to_string(), raw.to_string()))
    });
    let lines1 = deep_propose_at(
        &home,
        &local,
        Some(&[AgentId::Claude]),
        &now,
        &tier2_os,
        Some(&mut mock_llm),
    )
    .unwrap();
    assert_eq!(external_calls.load(Ordering::SeqCst), 1);
    assert!(lines1.iter().any(|l| l.starts_with("저장:")));
    assert_eq!(count_queue_at(&pending), 1);

    // 동일 제안 재실행 시 단어쌍 Jaccard 유사도로 중복 저장 방지
    let lines2 = deep_propose_at(
        &home,
        &local,
        Some(&[AgentId::Claude]),
        &now,
        &tier2_os,
        Some(&mut mock_llm),
    )
    .unwrap();
    assert!(lines2.iter().any(|l| l.contains("중복 없는 새 제안 없음")));
    assert_eq!(count_queue_at(&pending), 1);

    // review_proposal_at 역시 등급 1 이하 거부, 등급 2에서만 실행
    let pid = list_queue_at(&pending, None)[0].id.clone();
    assert!(matches!(
        review_proposal_at(&home, &pid, &tier1_dlg, Some(&mut panic_if_called)),
        Err(EvolveError::InsufficientApproval {
            action: "external_send",
            have: 1,
            need: 2
        })
    ));
    let mut mock_rev = FnDeepCliRunner(|_p: &str| {
        Ok((
            "mock-haiku".to_string(),
            r#"{"verdict":"compress","overlap":"없음","risk":"없음","reason":"압축 권장","compressed_text":"Rename locked binaries before replacing."}"#.to_string(),
        ))
    });
    let rev = review_proposal_at(&home, &pid, &tier2_os, Some(&mut mock_rev)).unwrap();
    assert_eq!(rev.verdict, "compress");
    assert_eq!(
        rev.compressed_text,
        "Rename locked binaries before replacing."
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn v6_02_rewrite_approve_edit_rollback_and_auto_evolve_lifecycle() {
    let (root, home, local) = make_sandbox("v602");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
    let pending = home.join(".clew").join("pending");
    let claude_md = home.join(".claude").join("CLAUDE.md");

    let tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let tier2_rw = test_mint(
        ApprovalTier::Tier2,
        "evolve_rewrite",
        ApprovalMethod::OsAuth,
    );
    let tier2_app = test_mint(ApprovalTier::Tier2, "approve", ApprovalMethod::OsAuth);
    let tier2_rb = test_mint(ApprovalTier::Tier2, "rollback", ApprovalMethod::OsAuth);

    // 1) evolve --rewrite: 등급 1 거부(바이트 불변), 등급 2 승인 시 본문·미리보기 갱신
    let id1 = "20261204T080000Z-aaaaaa";
    queue_append(&home, id1, "시험 우선", "커밋 전에 항상 테스트를 돌린다.");
    let q1_path = pending.join(format!("{id1}.json"));
    let before_bytes = fs::read(&q1_path).unwrap();
    assert!(matches!(
        rewrite_pending_text_locked_at(&home, id1, "Run tests before commit.", &tier1, &now),
        Err(EvolveError::InsufficientApproval {
            action: "evolve_rewrite",
            have: 1,
            need: 2
        })
    ));
    assert_eq!(fs::read(&q1_path).unwrap(), before_bytes);

    let updated =
        rewrite_pending_text_locked_at(&home, id1, "Run tests before commit.", &tier2_rw, &now)
            .unwrap();
    assert_eq!(updated["payload"]["text"], "Run tests before commit.");

    // 2) approve: 등급 1 거부, 등급 2 승인 시 커밋 · 감사 해시 반환 · 큐 삭제 · CLAUDE.md 반영
    assert!(matches!(
        approve_with_audit_at(&home, None, id1, None, &tier1, |_| {
            panic!("등급 부족 시 감사 콜백이 호출되면 안 됨")
        }),
        Err(ApproveError::InsufficientApproval { have: 1, need: 2 })
    ));
    let out1 = approve_with_audit_at(&home, None, id1, None, &tier2_app, |info| {
        assert_eq!(info.commit_sha.len(), 40);
        assert_eq!(info.action, "approve");
        append_audit_info(&home, info);
        Ok(())
    })
    .unwrap();
    assert!(!out1.already_committed);
    assert!(!q1_path.exists());
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .contains("Run tests before commit."));

    // 3) edit + approve: 두 번째 규칙 수정 승인 후 rollback으로 1건씩 역순 되돌리기
    let id2 = "20261204T080100Z-bbbbbb";
    queue_append(&home, id2, "존댓말", "답변은 존댓말로 쓴다.");
    let prep_edit =
        prepare_edit_with_text_at(&home, id2, "답변은 한국어 존댓말로 간결히 쓴다.").unwrap();
    let out2 = edit_approve_locked_with_audit_at(
        &home,
        &local,
        None,
        &prep_edit,
        &tier2_app,
        now.unix_secs,
        |_held, info| {
            append_audit_info(&home, info);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(out2.audit.commit_sha.len(), 40);
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .contains("답변은 한국어 존댓말로 간결히 쓴다."));

    // rollback 등급 1 거부, 등급 2로 최신 승인(id2)만 되돌리고 id1은 유지
    assert!(matches!(
        rollback_with_audit_at(&home, None, None, &tier1, |_| {
            panic!("등급 부족 시 감사 콜백이 호출되면 안 됨")
        }),
        Err(RollbackError::InsufficientApproval { have: 1, need: 2 })
    ));
    let target2 = last_approval_at(&home).unwrap();
    assert!(target2.1.contains(id2));
    let rb2 = rollback_with_audit_at(&home, None, Some(&target2), &tier2_rb, |info| {
        assert_eq!(info.action, "rollback");
        assert!(info.summary.starts_with("revert clew approve "));
        append_audit_info(&home, info);
        Ok(())
    })
    .unwrap();
    assert!(rb2.subject.contains(id2));
    let after_rb2 = fs::read_to_string(&claude_md).unwrap();
    assert!(!after_rb2.contains("답변은 한국어 존댓말로 간결히 쓴다."));
    assert!(after_rb2.contains("Run tests before commit."));

    // 두 번째 rollback으로 id1까지 되돌린 뒤에는 NothingToRollback
    let rb1 = rollback_with_audit_at(&home, None, None, &tier2_rb, |info| {
        append_audit_info(&home, info);
        Ok(())
    })
    .unwrap();
    assert!(rb1.subject.contains(id1));
    assert!(matches!(
        last_approval_at(&home),
        Err(RollbackError::NothingToRollback)
    ));

    // 4) evolve --prepare / --submit / --auto
    let prep_txt = prepare_evolve_at(&home, &local, AgentId::Claude, &now).unwrap();
    assert!(prep_txt.contains("## 입력\n\n{"));

    let inbox_file = pending.join("inbox").join("sub1.json");
    fs::write(
        &inbox_file,
        json!({
            "v": 1,
            "used": [id1],
            "proposals": [{"op": "append", "summary": "단위 시험 추가", "text": "새 기능에는 단위 시험을 함께 쓴다."}]
        })
        .to_string(),
    )
    .unwrap();
    let sub_lines = submit_evolve_at(&home, &local, &inbox_file, AgentId::Claude, &now).unwrap();
    assert!(sub_lines.iter().any(|l| l.starts_with("저장:")));
    assert!(sub_lines.iter().any(|l| l == "대기 1건"));

    let sig_dir = local.join("signals");
    fs::create_dir_all(&sig_dir).unwrap();
    fs::write(
        sig_dir.join("signals.claude.jsonl"),
        concat!(
            r#"{"v":1,"ts":"2026-12-04T07:01:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"file_lock"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:02:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"file_lock"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:03:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"file_lock"}"#, "\n",
        ),
    )
    .unwrap();
    let auto_lines = auto_propose_locked_at(&home, &local, Some(&[AgentId::Claude]), &now).unwrap();
    assert!(auto_lines.iter().any(|l| l.contains("WinError 5/32")));
    assert_eq!(count_queue_at(&pending), 2);

    let _ = fs::remove_dir_all(&root);
}
