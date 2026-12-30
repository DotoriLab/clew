use serde_json::json;

use crate::consent::{
    parse_approval_audit_record, validate_approval_audit_json, Approval, ApprovalAuditRecord,
    ApprovalMethod, ApprovalTier, AuditRecordKind, AUDIT_LOG_MAX_BYTES,
};
use crate::file_contracts::parse_jsonl_records;
use crate::schemas::{parse_file_schema, AUDIT_SCHEMA_JSON};

#[test]
fn audit_schema_metadata_matches_contract_constants() {
    let schema = parse_file_schema(AUDIT_SCHEMA_JSON).expect("audit.json 스키마 해석");
    assert_eq!(schema.contract_id, "audit");
    assert_eq!(schema.path_pattern, "~/.clew/audit/approvals.jsonl");
    assert_eq!(schema.format, "jsonl");
    assert!(!schema.preserve_unknown_fields);
    assert_eq!(schema.max_bytes, Some(AUDIT_LOG_MAX_BYTES));
}

#[test]
fn approval_mint_enforces_tier_method_and_field_invariants() {
    let t0 = Approval::__mint_from_consent(
        ApprovalTier::Tier0,
        "safety_upgrade",
        ApprovalMethod::Immediate,
        "2026-12-28T01:00:00Z",
    )
    .expect("등급 0 즉시 발급");
    assert_eq!(t0.tier(), ApprovalTier::Tier0);
    assert!(t0.satisfies(ApprovalTier::Tier0));
    assert!(!t0.satisfies(ApprovalTier::Tier1));
    assert!(t0.require_tier(ApprovalTier::Tier1).is_err());

    // 등급 1은 immediate 불가, assume_yes · test_auto · dialog · random_code 허용
    assert!(Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "sync",
        ApprovalMethod::Immediate,
        "2026-12-28T01:00:00Z",
    )
    .is_err());
    let t1 = Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "sync",
        ApprovalMethod::AssumeYes,
        "2026-12-28T01:00:00Z",
    )
    .expect("등급 1 --yes 발급");
    assert!(t1.satisfies(ApprovalTier::Tier0));
    assert!(t1.satisfies(ApprovalTier::Tier1));
    assert!(!t1.satisfies(ApprovalTier::Tier2));

    // 등급 2는 immediate · assume_yes · test_auto 모두 거부되고 사람 확인 수단만 허용
    for non_human in [
        ApprovalMethod::Immediate,
        ApprovalMethod::AssumeYes,
        ApprovalMethod::TestAuto,
    ] {
        assert!(
            Approval::__mint_from_consent(
                ApprovalTier::Tier2,
                "uninstall",
                non_human,
                "2026-12-28T01:00:00Z",
            )
            .is_err(),
            "등급 2가 비사람 수단({non_human:?})을 허용함"
        );
    }

    for human in [
        ApprovalMethod::Dialog,
        ApprovalMethod::OsAuth,
        ApprovalMethod::RandomCode,
    ] {
        let t2 = Approval::__mint_from_consent(
            ApprovalTier::Tier2,
            "uninstall",
            human,
            "2026-12-28T01:00:00Z",
        )
        .expect("등급 2 사람 확인 발급");
        assert!(t2.require_tier(ApprovalTier::Tier2).is_ok());
        assert_eq!(t2.method(), human);
    }

    // 잘못된 시각, 빈 action, 개행/양방향 문자 거부
    assert!(Approval::__mint_from_consent(
        ApprovalTier::Tier0,
        "",
        ApprovalMethod::Immediate,
        "2026-12-28T01:00:00Z",
    )
    .is_err());
    assert!(Approval::__mint_from_consent(
        ApprovalTier::Tier0,
        "bad\naction",
        ApprovalMethod::Immediate,
        "2026-12-28T01:00:00Z",
    )
    .is_err());
    assert!(Approval::__mint_from_consent(
        ApprovalTier::Tier0,
        "read",
        ApprovalMethod::Immediate,
        "not-a-timestamp",
    )
    .is_err());
}

#[test]
fn approval_audit_records_validate_against_schema_and_kind_rules() {
    let sha = "a".repeat(40);
    let baseline_line = json!({
        "v": 1,
        "ts": "2026-12-28T01:00:00Z",
        "kind": "baseline",
        "tier": 2,
        "action": "baseline_init",
        "method": "os_auth",
        "commit": sha,
        "summary": "V5 초기 기준선 기록"
    })
    .to_string();
    let commit_line = json!({
        "v": 1,
        "ts": "2026-12-28T01:05:00Z",
        "kind": "commit",
        "tier": 1,
        "action": "init_profile",
        "commit": "0123456789abcdef0123456789abcdef01234567"
    })
    .to_string();
    let approval_line = json!({
        "v": 1,
        "ts": "2026-12-28T01:10:00Z",
        "kind": "approval",
        "tier": 2,
        "action": "uninstall",
        "method": "os_auth",
        "summary": "clew 제거 승인"
    })
    .to_string();

    let combined = format!("{baseline_line}\n{commit_line}\n{approval_line}\n");
    let records =
        parse_jsonl_records(&combined, parse_approval_audit_record).expect("유효한 감사 JSONL 3줄");
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].kind, AuditRecordKind::Baseline);
    assert_eq!(records[1].kind, AuditRecordKind::Commit);
    assert_eq!(records[2].kind, AuditRecordKind::Approval);

    // roundtrip 검증
    for rec in &records {
        let encoded = serde_json::to_string(rec).unwrap();
        let reparsed = validate_approval_audit_json(&encoded).unwrap();
        assert_eq!(&reparsed, rec);
    }

    // 거부 사례 1: baseline인데 등급 1이거나 비사람 수단 또는 commit 누락
    let bad_baseline_tier = json!({
        "v": 1, "ts": "2026-12-28T01:00:00Z", "kind": "baseline",
        "tier": 1, "action": "baseline_init", "method": "os_auth", "commit": sha
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_baseline_tier).is_err());

    let bad_baseline_method = json!({
        "v": 1, "ts": "2026-12-28T01:00:00Z", "kind": "baseline",
        "tier": 2, "action": "baseline_init", "method": "assume_yes", "commit": sha
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_baseline_method).is_err());

    let bad_baseline_no_commit = json!({
        "v": 1, "ts": "2026-12-28T01:00:00Z", "kind": "baseline",
        "tier": 2, "action": "baseline_init", "method": "os_auth"
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_baseline_no_commit).is_err());

    // 거부 사례 2: commit 기록인데 40자 소문자 해시가 아님
    let bad_commit_sha = json!({
        "v": 1, "ts": "2026-12-28T01:05:00Z", "kind": "commit",
        "tier": 1, "action": "init_profile", "commit": "ABCDEF"
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_commit_sha).is_err());

    // 거부 사례 3: approval 기록인데 등급 2 + assume_yes 또는 method 누락
    let bad_t2_yes = json!({
        "v": 1, "ts": "2026-12-28T01:10:00Z", "kind": "approval",
        "tier": 2, "action": "uninstall", "method": "assume_yes"
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_t2_yes).is_err());

    let bad_unknown_field = json!({
        "v": 1, "ts": "2026-12-28T01:10:00Z", "kind": "approval",
        "tier": 0, "action": "read", "method": "immediate", "extra": 1
    })
    .to_string();
    assert!(parse_approval_audit_record(&bad_unknown_field).is_err());

    // 거부 사례 4: 구조체 직접 생성 후 validate() 호출 시에도 동일 불변식 강제
    let bad_struct = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T01:10:00Z".to_string(),
        kind: AuditRecordKind::Approval,
        tier: ApprovalTier::Tier2,
        action: "uninstall".to_string(),
        method: None,
        commit: None,
        summary: Some("개행\n포함".to_string()),
    };
    assert!(bad_struct.validate().is_err());
}
