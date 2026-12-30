//! V6-02 · V7-02 `clew-evolve` 순수 Rust 자기완결 회귀 시험
//! (`prepare`, `submit`, `auto_propose`, `deep_propose`, `review_proposal`, `rewrite_pending_text`, `approve_with_audit`, `rollback_with_audit`).

use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{
    validate_approval_audit_json, AgentId, Approval, ApprovalAuditRecord, ApprovalMethod,
    ApprovalTier, AuditRecordKind,
};
use clew_evolve::{
    approve_with_audit_at, auto_propose_at, deep_propose_at, last_approval_at, prepare_evolve_at,
    review_proposal_at, rewrite_pending_text_at, rollback_with_audit_at, submit_evolve_at,
    AuditCommitInfo, FnDeepCliRunner,
};
use clew_kernel::clock::parse_iso8601_utc;
use clew_kernel::profile_audit::approvals_file_at;
use clew_kernel::profile_repo::{init_profile_at, run_profile_git_at};
use clew_queue::{list_queue_at, write_raw_entry_at};
use serde_json::{json, Value};

#[allow(clippy::disallowed_methods)]
fn test_mint_tier2(action: &str) -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier2,
        action,
        ApprovalMethod::OsAuth,
        "2026-12-28T00:00:00Z",
    )
    .unwrap()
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

fn write_audit(home: &Path, kind: AuditRecordKind, action: &str, commit: &str, summary: &str) {
    let path = approvals_file_at(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T00:00:00Z".to_string(),
        kind,
        tier: ApprovalTier::Tier2,
        action: action.to_string(),
        method: Some(ApprovalMethod::OsAuth),
        commit: Some(commit.to_string()),
        summary: Some(summary.to_string()),
    };
    let line = serde_json::to_string(&rec).unwrap();
    validate_approval_audit_json(&line).unwrap();
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    existing.push_str(&line);
    existing.push('\n');
    fs::write(&path, existing).unwrap();
}

fn record_audit(home: &Path, info: &AuditCommitInfo) {
    write_audit(
        home,
        AuditRecordKind::Commit,
        info.action,
        &info.commit_sha,
        &info.summary,
    );
}

fn seed_baseline(home: &Path) {
    let prof = home.join(".clew").join("profile");
    let sha = run_profile_git_at(&prof, &["rev-parse", "HEAD"], None)
        .unwrap()
        .stdout_utf8_lossy()
        .trim()
        .to_string();
    write_audit(
        home,
        AuditRecordKind::Baseline,
        "baseline",
        &sha,
        "baseline",
    );
}

fn queue_entry(pending: &Path, id: &str, op: &str, summary: &str, target: &str, text: &str) {
    let val = json!({
        "v": 1, "id": id, "created": "2026-12-04T08:00:00Z", "agent": "claude",
        "kind": op, "summary": summary, "preview": "diff",
        "payload": {"target": target, "op": op, "text": text}
    });
    write_raw_entry_at(pending, val.as_object().unwrap()).unwrap();
}

#[test]
fn evolve_approve_rollback_submit_auto_deep_review_and_rewrite_end_to_end() {
    let sb = os_default_temp_base().join(format!("clew-v602-evdiff-{}", std::process::id()));
    let _ = fs::remove_dir_all(&sb);
    let rs_home = sb.join("rs_home");
    let rs_local = sb.join("rs_local");
    fs::create_dir_all(rs_home.join(".claude")).unwrap();
    fs::create_dir_all(&rs_local).unwrap();

    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
    let old_rule = "20261001T000000Z-abcdef";
    let app_id = "20261204T080000Z-111111";
    let rep_id = "20261204T080100Z-222222";

    // Rust 쪽 초기 상태 구성
    init_profile_at(&rs_home, &[AgentId::Claude]).unwrap();
    let rs_prof = rs_home.join(".clew").join("profile");
    fs::write(
        rs_prof.join("rules").join(format!("{old_rule}.md")),
        "\u{feff}agents: claude\r\n\r\n오래된 규칙 본문\r\n",
    )
    .unwrap();
    run_profile_git_at(
        &rs_prof,
        &["add", "--", &format!("rules/{old_rule}.md")],
        None,
    )
    .unwrap();
    run_profile_git_at(&rs_prof, &["commit", "-q", "-m", "seed old"], None).unwrap();
    seed_baseline(&rs_home);

    fs::write(
        rs_local.join("rule_use.json"),
        r#"{"v":1,"evolve_days":["2026-11-01","2026-11-15","2026-12-01"],"used":{}}"#,
    )
    .unwrap();
    let sig_lines = [
        ("01:00", "rate_limit"),
        ("01:01", "rate_limit"),
        ("01:02", "rate_limit"),
        ("02:00", "timeout"),
        ("02:01", "timeout"),
        ("02:02", "timeout"),
        ("03:00", "other"),
    ]
    .iter()
    .map(|(hm, cls)| format!(
        r#"{{"v":1,"ts":"2026-12-04T{hm}:00Z","agent":"claude","kind":"error","proj":"11111111","error_class":"{cls}"}}"#
    ))
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::create_dir_all(rs_local.join("signals")).unwrap();
    fs::write(
        rs_local.join("signals").join("signals.claude.jsonl"),
        &sig_lines,
    )
    .unwrap();

    // 1) prepare JSON 입력 블록 대조
    let rs_prep = prepare_evolve_at(&rs_home, &rs_local, AgentId::Claude, &now).unwrap();
    let rs_prep_json_str = rs_prep.split("## 입력\n\n").nth(1).unwrap();
    let rs_prep_json: Value = serde_json::from_str(rs_prep_json_str).unwrap();

    // 2) auto_propose (rate_limit 1건 + 장기 미사용 old_rule 은퇴 1건 = 2건)
    let rs_auto1 = auto_propose_at(&rs_home, &rs_local, Some(&[AgentId::Claude]), &now).unwrap();
    let rs_auto2 = auto_propose_at(&rs_home, &rs_local, Some(&[AgentId::Claude]), &now).unwrap();
    let rs_auto_q = list_queue_at(&rs_home.join(".clew").join("pending"), None);
    assert_eq!(rs_auto_q.len(), 2);

    // 3) submit + rule_use.json 갱신
    let rs_sub_path = rs_home
        .join(".clew")
        .join("pending")
        .join("inbox")
        .join("s1.json");
    let sub_doc = json!({
        "v": 1,
        "used": [old_rule, "20260101T000000Z-000000"],
        "proposals": [
            {"op": "append", "summary": "단위 시험 작성", "text": "기능 추가 시 단위 시험을 작성한다."},
            {"op": "bad", "summary": "무시", "text": "무시"}
        ]
    });
    fs::write(&rs_sub_path, sub_doc.to_string()).unwrap();
    let rs_sub_lines =
        submit_evolve_at(&rs_home, &rs_local, &rs_sub_path, AgentId::Claude, &now).unwrap();
    let rs_rule_use: Value =
        serde_json::from_slice(&fs::read(rs_local.join("rule_use.json")).unwrap()).unwrap();

    // 4) deep_propose + review_proposal + rewrite_pending_text (등급 2 Approval)
    let tier2_ext = test_mint_tier2("external_send");
    let tier2_rw = test_mint_tier2("evolve_rewrite");
    let tier2_app = test_mint_tier2("approve");
    let tier2_rb = test_mint_tier2("rollback");

    let mut deep_runner = FnDeepCliRunner(|_p: &str| {
        Ok((
            "mock-haiku".to_string(),
            "```json\n{\"v\":1,\"agent_proposals\":[{\"agent\":\"claude\",\"op\":\"append\",\"summary\":\"짧은 함수 유지\",\"text\":\"함수는 한 가지 역할만 맡도록 짧게 유지한다.\"}]}\n```".to_string(),
        ))
    });
    let rs_deep = deep_propose_at(
        &rs_home,
        &rs_local,
        Some(&[AgentId::Claude]),
        &now,
        &tier2_ext,
        Some(&mut deep_runner),
    )
    .unwrap();
    assert!(rs_deep.iter().any(|l| l.contains("1건 생성")));

    // 고정 ID 제안 2건(append + replace) 승인 후 rollback 바이트 대조
    let rs_pending = rs_home.join(".clew").join("pending");
    queue_entry(
        &rs_pending,
        app_id,
        "append",
        "명확한 오류 문구",
        &format!("rules/{app_id}.md"),
        "오류 문구에는 원인과 복구 방법을 적는다.",
    );

    let mut rev_runner = FnDeepCliRunner(|_p: &str| {
        Ok((
            "mock-haiku".to_string(),
            r#"{"verdict":"compress","overlap":"없음","risk":"낮음","reason":"1줄 영문 압축","compressed_text":"Include cause and recovery in error messages."}"#.to_string(),
        ))
    });
    let rs_rev = review_proposal_at(&rs_home, app_id, &tier2_ext, Some(&mut rev_runner))
        .unwrap()
        .to_json_value();
    let rs_rewritten = rewrite_pending_text_at(
        &rs_home,
        app_id,
        "Include cause and recovery in error messages.",
        &tier2_rw,
        &now,
    )
    .unwrap();

    approve_with_audit_at(&rs_home, None, app_id, None, &tier2_app, |info| {
        record_audit(&rs_home, info);
        Ok(())
    })
    .unwrap();

    queue_entry(
        &rs_pending,
        rep_id,
        "replace",
        "오래된 규칙 갱신",
        &format!("rules/{old_rule}.md"),
        "갱신된 규칙 본문",
    );
    approve_with_audit_at(&rs_home, None, rep_id, None, &tier2_app, |info| {
        record_audit(&rs_home, info);
        Ok(())
    })
    .unwrap();
    let rs_claude_after_approve = fs::read(rs_home.join(".claude").join("CLAUDE.md")).unwrap();
    let rs_head_replaced = run_profile_git_at(
        &rs_prof,
        &["show", &format!("HEAD:rules/{old_rule}.md")],
        None,
    )
    .unwrap()
    .stdout;

    let rs_last = last_approval_at(&rs_home).unwrap();
    rollback_with_audit_at(&rs_home, None, Some(&rs_last), &tier2_rb, |info| {
        record_audit(&rs_home, info);
        Ok(())
    })
    .unwrap();
    let rs_claude_after_rb = fs::read(rs_home.join(".claude").join("CLAUDE.md")).unwrap();

    assert!(rs_prep.starts_with("# clew 규칙 진화 제안"));
    assert_eq!(rs_prep_json["cleanup"]["unused"], json!([old_rule]));
    assert_eq!(rs_auto1.len(), 3);
    assert!(
        rs_auto2.iter().any(|l| l.contains("새 제안 없음:")),
        "auto_propose 재실행 멱등성: {rs_auto2:?}"
    );
    assert!(rs_sub_lines[0].starts_with("저장: "));
    assert!(rs_sub_lines[1].starts_with("거부: 2 "));
    assert_eq!(rs_sub_lines[2], "사용 기록: 규칙 1개");
    assert_eq!(rs_sub_lines[3], "대기 3건");
    assert_eq!(rs_rule_use["used"][old_rule], "2026-12-04");
    assert_eq!(rs_rev["verdict"], "compress");
    assert_eq!(
        rs_rewritten["payload"]["text"],
        "Include cause and recovery in error messages."
    );
    let (rs_p1, _) = rs_rewritten["preview"]
        .as_str()
        .unwrap()
        .split_once('\n')
        .unwrap();
    assert!(clew_kernel::rule_file::is_valid_rule_id(
        rs_p1.strip_prefix("+ 새 규칙 ").unwrap()
    ));

    let claude_after_app_txt = String::from_utf8(rs_claude_after_approve).unwrap();
    assert!(claude_after_app_txt.contains("Include cause and recovery in error messages."));
    assert!(claude_after_app_txt.contains("갱신된 규칙 본문"));
    assert!(String::from_utf8(rs_head_replaced)
        .unwrap()
        .contains("갱신된 규칙 본문"));
    assert!(rs_last.1.contains("approve"));

    let claude_after_rb_txt = String::from_utf8(rs_claude_after_rb).unwrap();
    assert!(claude_after_rb_txt.contains("Include cause and recovery in error messages."));
    assert!(!claude_after_rb_txt.contains("갱신된 규칙 본문"));
    assert!(claude_after_rb_txt.contains("오래된 규칙 본문"));

    let _ = fs::remove_dir_all(&sb);
}
