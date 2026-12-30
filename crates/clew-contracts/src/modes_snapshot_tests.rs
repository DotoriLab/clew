use serde_json::json;

use crate::{
    default_modes_spec, parse_file_schema, parse_modes, validate_status_snapshot_json, AgentId,
    ConsentValue, SnapshotAgentSignals, SnapshotCollection, SnapshotTokenCost, StatusSnapshot,
    MODES_JSON, SNAPSHOT_SCHEMA_JSON,
};

#[test]
fn modes_json_parses_all_sixteen_canonical_modes() {
    let contract_modes = default_modes_spec().expect("정본 data/modes.json 검증");
    assert_eq!(contract_modes.modes.len(), 16);
    assert_eq!(contract_modes.modes[0].name, "core");
    assert_eq!(
        contract_modes.modes[0].skills,
        vec![
            "spec",
            "anvil",
            "handoff",
            "ship",
            "maestro",
            "evolve",
            "senior-workflow",
            "loupe",
        ]
    );
    for mode in &contract_modes.modes {
        assert!(!mode.name.is_empty());
        assert!(!mode.label.is_empty());
        assert!(!mode.skills.is_empty());
    }
}

#[test]
fn modes_validation_rejects_reserved_duplicate_and_unknown_fields() {
    let unknown_field = MODES_JSON.replacen('{', "{\"extra\": 1,", 1);
    assert!(parse_modes(&unknown_field).is_err());

    assert!(parse_modes(r#"{"modes":[]}"#).is_err());
    assert!(parse_modes(r#"{"modes":[{"name":"all","label":"전체","skills":["spec"]}]}"#).is_err());
    assert!(
        parse_modes(r#"{"modes":[{"name":"core","label":"기본","skills":["spec","spec"]}]}"#)
            .is_err()
    );
    assert!(
        parse_modes(r#"{"modes":[{"name":"ui","label":"화면","skills":["design"]}]}"#).is_err(),
        "core 모드가 빠지면 거부되어야 함"
    );
}

#[test]
fn snapshot_schema_and_struct_roundtrip_100_percent() {
    let schema = parse_file_schema(SNAPSHOT_SCHEMA_JSON).expect("snapshot.json 메타 스키마");
    assert_eq!(schema.contract_id, "snapshot");
    assert!(!schema.preserve_unknown_fields);

    let snap = StatusSnapshot {
        v: 1,
        pending_count: 2,
        rule_count: Some(5),
        last_signal: Some("2026-12-04T12:00:00Z".to_string()),
        collection: SnapshotCollection {
            enabled: true,
            consent: Some(ConsentValue::Yes),
            paused: false,
            text: "켜짐".to_string(),
        },
        signals: vec![
            SnapshotAgentSignals {
                agent: AgentId::Claude,
                count: 3,
                first_ts: Some("2026-12-01T00:00:00Z".to_string()),
                last_ts: Some("2026-12-04T12:00:00Z".to_string()),
            },
            SnapshotAgentSignals {
                agent: AgentId::Codex,
                count: 0,
                first_ts: None,
                last_ts: None,
            },
            SnapshotAgentSignals {
                agent: AgentId::Antigravity,
                count: 0,
                first_ts: None,
                last_ts: None,
            },
        ],
        active_modes: vec!["core".to_string(), "ui".to_string()],
        available_modes: vec!["core".to_string(), "ui".to_string()],
        pool_skill_count: 14,
        token_costs: vec![SnapshotTokenCost {
            agent: AgentId::Claude,
            region_bytes: 400,
            region_tokens: 120,
            file_bytes: 520,
            file_tokens: 150,
            skill_tokens: 40,
            agent_tokens: 20,
            total_tokens: 210,
            synced: true,
        }],
    };

    let serialized = serde_json::to_string_pretty(&snap).unwrap();
    let validated = validate_status_snapshot_json(&serialized)
        .expect("직렬화 출력이 snapshot.json을 통과해야 함");
    assert_eq!(validated, snap);

    // null rule_count(비-git 폴백) 및 null last_signal도 스키마를 통과한다.
    let mut fallback = snap.clone();
    fallback.rule_count = None;
    fallback.last_signal = None;
    fallback.collection = SnapshotCollection {
        enabled: false,
        consent: None,
        paused: true,
        text: "꺼짐 (동의 미기록 · 멈춤)".to_string(),
    };
    let fb_json = serde_json::to_string(&fallback).unwrap();
    assert_eq!(validate_status_snapshot_json(&fb_json).unwrap(), fallback);

    // 스키마 밖 필드 · 깨진 타임스탬프 · 잘못된 합계 · enabled 불일치는 모두 거부한다.
    let mut extra_val: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    extra_val["unexpected"] = json!(1);
    assert!(validate_status_snapshot_json(&extra_val.to_string()).is_err());

    let mut bad_total = snap.clone();
    bad_total.token_costs[0].total_tokens = 999;
    assert!(validate_status_snapshot_json(&serde_json::to_string(&bad_total).unwrap()).is_err());

    let mut bad_col = snap;
    bad_col.collection.enabled = false;
    assert!(validate_status_snapshot_json(&serde_json::to_string(&bad_col).unwrap()).is_err());
}
