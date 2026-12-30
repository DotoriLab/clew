use serde_json::json;

use crate::file_contracts::{
    ensure_no_duplicate_json_keys, parse_allow_once_token, parse_allow_once_token_at,
    parse_hook_error_record, parse_jsonl_records, parse_notified_file, parse_pending_entry,
    parse_profile_file, parse_proposal_submission, parse_runtime_file, parse_signal_record,
    parse_state_file, parse_warn_log_record, ALLOW_ONCE_DEFAULT_TTL_SECS, ALLOW_ONCE_MAX_TTL_SECS,
    HOOK_ERROR_MAX_BYTES, PENDING_EXPIRE_DAYS, PENDING_INBOX_STALE_SECS, PENDING_SNOOZE_MAX_DAYS,
    PENDING_TMP_STALE_SECS, PROPOSAL_MAX_USED, WARN_LOG_MAX_BYTES,
};
use crate::schemas::{
    compute_command_hash, has_region_marker, is_rule_id, is_utc_timestamp, parse_all_file_schemas,
    parse_file_schema, sha256_hex, AgentId, InstallMode, ALLOW_ONCE_SCHEMA_JSON,
    REGION_BEGIN_MARKER, REGION_END_MARKER,
};

const GOLDEN_STATE: &str = include_str!("../../../tests/contract/schemas_golden/state_valid.json");
const GOLDEN_PROFILE: &str =
    include_str!("../../../tests/contract/schemas_golden/profile_valid.json");
const GOLDEN_RUNTIME: &str =
    include_str!("../../../tests/contract/schemas_golden/runtime_valid.json");
const GOLDEN_SIGNALS: &str =
    include_str!("../../../tests/contract/schemas_golden/signals_valid.jsonl");
const GOLDEN_NOTIFIED: &str =
    include_str!("../../../tests/contract/schemas_golden/notified_valid.json");
const GOLDEN_PENDING: &str =
    include_str!("../../../tests/contract/schemas_golden/20261227T030000Z-a1b2c3.json");
const GOLDEN_INBOX: &str =
    include_str!("../../../tests/contract/schemas_golden/proposal_inbox_valid.json");
const GOLDEN_HOOK_ERRORS: &str =
    include_str!("../../../tests/contract/schemas_golden/hook_errors_valid.jsonl");
const GOLDEN_SAFETY_WARNS: &str =
    include_str!("../../../tests/contract/schemas_golden/safety_warns_valid.jsonl");
const GOLDEN_ALLOW_ONCE: &str =
    include_str!("../../../tests/contract/schemas_golden/allow_once_valid.json");
const GOLDEN_REGION_MD: &str =
    include_str!("../../../tests/contract/schemas_golden/region_sample.md");

#[test]
fn all_embedded_file_schemas_parse_and_match_constants() {
    let schemas = parse_all_file_schemas().expect("12종 파일 스키마 해석 실패");
    assert_eq!(schemas.len(), 12);
    assert!(schemas.contains_key("snapshot"));
    assert!(schemas.contains_key("audit"));
    assert_eq!(
        schemas["hook_errors"].rotation_max_bytes,
        Some(HOOK_ERROR_MAX_BYTES)
    );
    assert_eq!(
        schemas["warn_log"].rotation_max_bytes,
        Some(WARN_LOG_MAX_BYTES)
    );
    assert_eq!(schemas["allow_once"].consume_once, Some(true));
    assert_eq!(
        schemas["allow_once"].default_ttl_secs,
        Some(ALLOW_ONCE_DEFAULT_TTL_SECS)
    );
    assert_eq!(
        schemas["allow_once"].max_ttl_secs,
        Some(ALLOW_ONCE_MAX_TTL_SECS)
    );
    let allow_once_fields: std::collections::BTreeSet<&str> = schemas["allow_once"]
        .fields
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        allow_once_fields,
        std::collections::BTreeSet::from(["command_hash", "expires_at"])
    );
    let rt_fields: std::collections::BTreeSet<&str> = schemas["runtime"]
        .fields
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        rt_fields,
        std::collections::BTreeSet::from([
            "path_added",
            "vault_files",
            "made_dirs",
            "bin_hashes",
            "dev_repo_root",
            "install_mode",
        ]),
        "V7-02에서 runtime.json 정본 필드에서 python이 제거되어야 함"
    );
    assert_eq!(
        schemas["notified"].max_bytes,
        Some(crate::NOTIFIED_MAX_BYTES)
    );
    assert_eq!(
        schemas["pending_queue"].queue_cap,
        Some(crate::PENDING_QUEUE_CAP)
    );
    assert_eq!(
        schemas["pending_queue"].expire_days,
        Some(PENDING_EXPIRE_DAYS)
    );
    assert_eq!(
        schemas["pending_queue"].snooze_max_days,
        Some(PENDING_SNOOZE_MAX_DAYS)
    );
    assert_eq!(
        schemas["pending_queue"].tmp_stale_secs,
        Some(PENDING_TMP_STALE_SECS)
    );
    assert_eq!(
        schemas["pending_queue"].inbox_stale_secs,
        Some(PENDING_INBOX_STALE_SECS)
    );
    assert_eq!(
        schemas["signals"].lock_path_pattern.as_deref(),
        Some("<local_dir>/signals.<agent>.lock")
    );
    let region_io = &schemas["region_and_io"];
    let markers = region_io.region_markers.as_ref().expect("region_markers");
    assert_eq!(markers.begin, REGION_BEGIN_MARKER);
    assert_eq!(markers.end, REGION_END_MARKER);
    assert!(
        region_io
            .lock_spec
            .as_ref()
            .expect("lock_spec")
            .refuse_symlink_junction_hardlink
    );
}

#[test]
fn golden_files_parse_and_preserve_unknown_fields_on_roundtrip() {
    let state = parse_state_file(GOLDEN_STATE).expect("state 골든");
    assert_eq!(state.extra.get("future_state_flag"), Some(&json!(true)));
    let state_rt = parse_state_file(&serde_json::to_string(&state).unwrap()).unwrap();
    assert_eq!(state_rt, state);

    let profile = parse_profile_file(GOLDEN_PROFILE).expect("profile 골든");
    assert_eq!(profile.agents.len(), 3);
    assert_eq!(
        profile.extra.get("future_profile_note"),
        Some(&json!("preserve-me"))
    );
    let profile_rt = parse_profile_file(&serde_json::to_string(&profile).unwrap()).unwrap();
    assert_eq!(profile_rt, profile);

    let mut runtime = parse_runtime_file(GOLDEN_RUNTIME).expect("runtime 골든");
    assert_eq!(runtime.install_mode, Some(InstallMode::Local));
    assert_eq!(runtime.extra.get("future_runtime_key"), Some(&json!(42)));
    // 읽고-고치고-쓰기: 한 키만 바꿔도 모르는 키와 나머지 6키가 그대로 남는다.
    runtime.path_added = Some(false);
    let runtime_rt = parse_runtime_file(&serde_json::to_string(&runtime).unwrap()).unwrap();
    assert_eq!(runtime_rt.path_added, Some(false));
    assert_eq!(runtime_rt.extra.get("future_runtime_key"), Some(&json!(42)));
    assert_eq!(runtime_rt.dev_repo_root.as_deref(), Some("/srv/clew-repo"));

    let signals = parse_jsonl_records(GOLDEN_SIGNALS, parse_signal_record).expect("signals 골든");
    assert_eq!(signals.len(), 3);
    assert_eq!(signals[0].agent, AgentId::Claude);
    assert_eq!(signals[1].execution_num, Some(3));

    let notified = parse_notified_file(GOLDEN_NOTIFIED).expect("notified 골든");
    assert_eq!(
        notified.extra.get("future_notified_tag"),
        Some(&json!("v3"))
    );

    let pending = parse_pending_entry(GOLDEN_PENDING).expect("pending 골든");
    assert_eq!(pending.id, "20261227T030000Z-a1b2c3");
    assert_eq!(pending.extra.get("future_queue_meta"), Some(&json!("keep")));

    let inbox = parse_proposal_submission(GOLDEN_INBOX).expect("inbox 골든");
    assert_eq!(inbox.proposals.len(), 1);
    assert_eq!(inbox.used, vec!["20261227T030000Z-a1b2c3"]);

    let hook_errs =
        parse_jsonl_records(GOLDEN_HOOK_ERRORS, parse_hook_error_record).expect("hook_errors 골든");
    assert_eq!(hook_errs.len(), 2);

    let warns =
        parse_jsonl_records(GOLDEN_SAFETY_WARNS, parse_warn_log_record).expect("warn_log 골든");
    assert_eq!(warns.len(), 2);

    let token = parse_allow_once_token(GOLDEN_ALLOW_ONCE).expect("allow_once 골든");
    assert!(token.matches_and_valid("  git reset --hard HEAD~1 \r\n", "2026-12-27T03:09:59Z"));
    assert!(!token.matches_and_valid("git reset --hard HEAD~1", "2026-12-27T03:10:01Z"));
    assert!(!token.matches_and_valid("git clean -fd", "2026-12-27T03:05:00Z"));

    assert!(has_region_marker(GOLDEN_REGION_MD));
}

#[test]
fn sha256_and_timestamp_validators_match_standard_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        compute_command_hash("git reset --hard HEAD~1"),
        "5c6b5f5662f1617231531a0d17d0216d35f8eb3ba533532f2a16d593a23e724f"
    );

    assert!(is_utc_timestamp("2024-02-29T23:59:59Z"));
    assert!(!is_utc_timestamp("2025-02-29T00:00:00Z"));
    assert!(!is_utc_timestamp("2026-13-01T00:00:00Z"));

    assert!(is_rule_id("20261227T030000Z-a1b2c3"));
    assert!(!is_rule_id("20261227T030000Z-A1B2C3"));
    assert!(!is_rule_id("../20261227T030000Z-a1b2c3"));
}

#[test]
fn invalid_file_contracts_are_rejected() {
    // state: 잘못된 salt 길이
    assert!(parse_state_file(r#"{"salt":"1234"}"#).is_err());

    // profile: 모르는 orca 하위 키, 상대 경로 vault, 마커 삽입
    assert!(parse_profile_file(r#"{"agents":["claude"],"orca":{"unknown":1}}"#).is_err());
    assert!(parse_profile_file(r#"{"agents":["claude"],"orca":{"vault":"rel/path"}}"#).is_err());
    assert!(parse_profile_file(
        r#"{"agents":["claude"],"orca":{"roles":{"총괄":"<!-- BEGIN CLEW -->"}}}"#
    )
    .is_err());

    // runtime: 잘못된 SHA-256 길이, 상대 dev_repo_root, 알 수 없는 install_mode 거부 (V8-08에서 slot 허용)
    assert!(parse_runtime_file(r#"{"dev_repo_root":"rel/repo"}"#).is_err());
    assert!(parse_runtime_file(r#"{"bin_hashes":{"clew-hook":"ABCD"}}"#).is_err());
    assert!(parse_runtime_file(r#"{"install_mode":"unknown"}"#).is_err());
    assert_eq!(
        parse_runtime_file(r#"{"install_mode":"slot"}"#)
            .unwrap()
            .install_mode,
        Some(InstallMode::Slot)
    );
    assert_eq!(
        parse_runtime_file(r#"{"install_mode":"dev"}"#)
            .unwrap()
            .install_mode,
        Some(InstallMode::Dev)
    );
    assert_eq!(
        parse_runtime_file(r#"{"install_mode":"local"}"#)
            .unwrap()
            .install_mode,
        Some(InstallMode::Local)
    );

    // signal: 잘못된 proj 해시, 범위 밖 executionNum
    assert!(parse_signal_record(
        r#"{"v":1,"ts":"2026-12-27T03:00:00Z","agent":"claude","kind":"turn_start","proj":"ZZZZZZZZ"}"#
    )
    .is_err());

    // pending: 방향 제어 문자(Bidi), op 불일치
    assert!(parse_pending_entry(
        "{\"v\":1,\"id\":\"20261227T030000Z-a1b2c3\",\"created\":\"2026-12-27T03:00:00Z\",\
         \"agent\":\"claude\",\"kind\":\"append\",\"summary\":\"정상 요약\u{202E}\",\
         \"preview\":\"+ x\",\"payload\":{\"target\":\"rules/20261227T030000Z-a1b2c3.md\",\"op\":\"append\",\"text\":\"x\"}}"
    )
    .is_err());

    // warn_log: allow 판정 기록 금지, off 모드 기록 금지
    assert!(parse_warn_log_record(
        r#"{"v":1,"ts":"2026-12-27T03:05:00Z","agent":"claude","verdict":"allow","rule_id":"x","mode":"warn","masked_command":"ls"}"#
    )
    .is_err());
    assert!(parse_warn_log_record(
        r#"{"v":1,"ts":"2026-12-27T03:05:00Z","agent":"claude","verdict":"warn","rule_id":"x","mode":"off","masked_command":"ls"}"#
    )
    .is_err());

    // allow_once: 모르는 필드 거부 및 짧은 해시 거부
    assert!(parse_allow_once_token(
        r#"{"command_hash":"5c6b5f5662f1617231531a0d17d0216d35f8eb3ba533532f2a16d593a23e724f","expires_at":"2026-12-27T03:10:00Z","extra":1}"#
    )
    .is_err());

    // 스키마 JSON 중복 키 거부(최상위 및 중첩 fields 객체 내부 모두 거부)
    assert!(ensure_no_duplicate_json_keys(r#"{"a": 1, "a": 2}"#).is_err());
    let dup_nested = ALLOW_ONCE_SCHEMA_JSON.replacen(
        "\"expires_at\": {",
        "\"command_hash\": {\"type\":\"string\",\"required\":true,\"description\":\"dup\"}, \"expires_at\": {",
        1,
    );
    assert!(parse_file_schema(&dup_nested).is_err());
}

#[test]
fn allow_once_enforces_900s_max_ttl_and_expiry_boundaries() {
    let token = parse_allow_once_token(GOLDEN_ALLOW_ONCE).expect("allow_once 골든");
    // GOLDEN_ALLOW_ONCE expires_at = 2026-12-27T03:10:00Z
    // 정확히 900초(15분) 전 발급/조회 시각(02:55:00Z)은 허용
    assert!(token.validate_ttl("2026-12-27T02:55:00Z").is_ok());
    assert!(parse_allow_once_token_at(GOLDEN_ALLOW_ONCE, "2026-12-27T02:55:00Z").is_ok());
    assert!(token.matches_and_valid("git reset --hard HEAD~1", "2026-12-27T02:55:00Z"));

    // 901초 전(02:54:59Z, 즉 유효 기간 901초 > 900초 상한)은 거부
    let over_ttl = token.validate_ttl("2026-12-27T02:54:59Z").unwrap_err();
    assert!(over_ttl.to_string().contains("900초"));
    assert!(parse_allow_once_token_at(GOLDEN_ALLOW_ONCE, "2026-12-27T02:54:59Z").is_err());
    assert!(!token.matches_and_valid("git reset --hard HEAD~1", "2026-12-27T02:54:59Z"));

    // 먼 미래 만료 시각(예: 2099년) 표식도 현재 시각 기준 900초 초과로 거부
    let far_future = r#"{"command_hash":"5c6b5f5662f1617231531a0d17d0216d35f8eb3ba533532f2a16d593a23e724f","expires_at":"2099-12-31T23:59:59Z"}"#;
    assert!(parse_allow_once_token_at(far_future, "2026-12-27T03:00:00Z").is_err());
    let far_tok = parse_allow_once_token(far_future).unwrap();
    assert!(!far_tok.matches_and_valid("git reset --hard HEAD~1", "2026-12-27T03:00:00Z"));

    // 연말 자정 경계(2026-12-31T23:50:00Z -> 2027-01-01T00:05:00Z = 정확히 900초)
    let ny_json = r#"{"command_hash":"5c6b5f5662f1617231531a0d17d0216d35f8eb3ba533532f2a16d593a23e724f","expires_at":"2027-01-01T00:05:00Z"}"#;
    assert!(parse_allow_once_token_at(ny_json, "2026-12-31T23:50:00Z").is_ok());
    assert!(parse_allow_once_token_at(ny_json, "2026-12-31T23:49:59Z").is_err());
}

#[test]
fn proposal_submission_used_enforces_cap_200_and_rule_id_format() {
    let valid_200: Vec<String> = (0..PROPOSAL_MAX_USED)
        .map(|i| format!("20261227T030000Z-{i:06x}"))
        .collect();
    let ok_json = json!({
        "v": 1,
        "proposals": [],
        "used": valid_200,
    })
    .to_string();
    let parsed = parse_proposal_submission(&ok_json).expect("200개 유효 rule_id 통과");
    assert_eq!(parsed.used.len(), 200);

    // 201개 초과 시 거부
    let mut over_201 = parsed.used.clone();
    over_201.push("20261227T030000Z-ffffff".to_string());
    let over_json = json!({
        "v": 1,
        "proposals": [],
        "used": over_201,
    })
    .to_string();
    let err_cap = parse_proposal_submission(&over_json).unwrap_err();
    assert!(err_cap.to_string().contains("200"));

    // 잘못된 규칙 ID 형식 거부
    for bad_id in [
        "",
        "not-a-rule-id",
        "20261227T030000Z-ABCDEF",
        "../20261227T030000Z-a1b2c3",
    ] {
        let bad_json = json!({
            "v": 1,
            "proposals": [],
            "used": [bad_id],
        })
        .to_string();
        assert!(
            parse_proposal_submission(&bad_json).is_err(),
            "잘못된 used ID가 통과함: {bad_id}"
        );
    }
}

#[test]
fn slot_manifest_and_version_validators_enforce_invariants() {
    use crate::slot_manifest::{
        is_safe_slot_rel_path, is_valid_slot_version, parse_sha256_sidecar, parse_slot_manifest,
    };

    assert!(is_valid_slot_version("0.8.0"));
    assert!(is_valid_slot_version("v2.0.0-rc1+build.7"));
    assert!(!is_valid_slot_version(""));
    assert!(!is_valid_slot_version("../1.0.0"));
    assert!(!is_valid_slot_version(".hidden"));
    assert!(!is_valid_slot_version("1.0.0.old"));
    assert!(!is_valid_slot_version("1.0.0.new"));
    assert!(!is_valid_slot_version("1.0.0/extra"));
    for reserved in [
        "current.txt",
        "CURRENT.TXT",
        "previous.txt",
        "PREVIOUS.TXT",
        "manifest.json",
        "SHA256SUMS",
        "CON",
        "con.1.0",
        "PRN",
        "AUX",
        "NUL",
        "nul.txt",
        "COM1",
        "com9.0",
        "LPT1",
        "lpt9.txt",
    ] {
        assert!(
            !is_valid_slot_version(reserved),
            "예약 이름은 슬롯 버전으로 거부되어야 함: {reserved}"
        );
    }

    assert!(is_safe_slot_rel_path("bin/clew.exe"));
    assert!(is_safe_slot_rel_path("packs/spec/SKILL.md"));
    assert!(!is_safe_slot_rel_path("../bin/clew"));
    assert!(!is_safe_slot_rel_path("other/file.txt"));
    assert!(!is_safe_slot_rel_path("packs/../secret"));

    let h1 = "a".repeat(64);
    let h2 = "b".repeat(64);
    let h3 = "c".repeat(64);
    let ok_manifest = json!({
        "v": 1,
        "version": "2.0.0",
        "os": "windows",
        "arch": "x86_64",
        "files": {
            "bin/clew-hook.exe": h1,
            "bin/clew.exe": h2,
            "packs/manifest.json": h3
        },
        "bin_hashes": {
            "clew-hook": h1,
            "clew": h2
        }
    })
    .to_string();
    let parsed = parse_slot_manifest(&ok_manifest).expect("유효한 slot manifest");
    assert_eq!(parsed.version, "2.0.0");

    let rogue_bin = json!({
        "v": 1,
        "version": "2.0.0",
        "os": "windows",
        "arch": "x86_64",
        "files": {
            "bin/clew-hook.exe": h1,
            "bin/clew.exe": h2,
            "bin/evil.exe": h3
        },
        "bin_hashes": {
            "clew-hook": h1,
            "clew": h2
        }
    })
    .to_string();
    assert!(parse_slot_manifest(&rogue_bin).is_err());

    assert_eq!(
        parse_sha256_sidecar(&format!("{}  clew-windows-x86_64.zip\n", "A".repeat(64))).as_deref(),
        Some(h1.as_str())
    );
    assert!(parse_sha256_sidecar("not-a-sha256  file.zip\n").is_none());
}
