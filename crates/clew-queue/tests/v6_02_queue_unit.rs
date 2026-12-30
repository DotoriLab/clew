//! V6-02 `clew-queue` 단위 시험: `approve` · `edit` · `reject` · `later` 상태 전이,
//! 원자 교체, `clew.lock` 경합 방어, 만료·중복·손상·TOCTOU 방어 및 `inbox/` 제출 검증.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::acquire_lock;
use clew_kernel::clock::parse_iso8601_utc;
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_repo::{init_profile_at, run_profile_git_at};
use clew_queue::{
    active_count_at, aggregate_signals_at, apply_reject_at, build_proposal_with_users_at,
    bump_stats_at, count_all_json_files_at, later_at, parse_editor_command, prepare_approve_at,
    prepare_edit_with_editor_at, prepare_edit_with_text_at, prepare_reject_at, read_submission_at,
    summarize_signals_for_prompt_at, verify_approve_unchanged_at, write_raw_entry_at,
    write_verified_edit_locked_at, QueueTransitionError, QueueWriteError, StatsKind, QUEUE_CAP,
};
use serde_json::{json, Map, Value};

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
    let root = os_default_temp_base().join(format!("clew-v602-q-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let local = root.join("local");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();
    assert!(is_temp_home_for(&home, &[home.as_path()]));
    (root, home, local)
}

fn seed_entry(pending_dir: &Path, id: &str, summary: &str, text: &str) -> Map<String, Value> {
    let val = json!({
        "v": 1,
        "id": id,
        "created": "2026-12-04T08:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": summary,
        "preview": "저장된 미리보기",
        "extra_keep": "보존",
        "payload": {
            "target": format!("rules/{id}.md"),
            "op": "append",
            "text": text,
        }
    });
    let map = val.as_object().unwrap().clone();
    write_raw_entry_at(pending_dir, &map).unwrap();
    map
}

#[test]
fn atomic_write_enforces_queue_cap_allows_in_place_update_and_bumps_stats() {
    let (root, home, local) = make_sandbox("cap");
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let pending = home.join(".clew").join("pending");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();

    let mut ids = Vec::new();
    for idx in 0..QUEUE_CAP {
        let id = format!("20261204T0800{:02}Z-{:06x}", idx, idx + 1);
        seed_entry(&pending, &id, "요약", "규칙 본문");
        ids.push(id);
    }
    assert_eq!(count_all_json_files_at(&pending).unwrap(), QUEUE_CAP);

    let overflow_id = "20261204T090000Z-ffffff";
    let overflow = json!({
        "v": 1,
        "id": overflow_id,
        "created": "2026-12-04T09:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": "초과",
        "preview": "+ x",
        "payload": { "target": format!("rules/{overflow_id}.md"), "op": "append", "text": "초과" }
    });
    assert!(matches!(
        write_raw_entry_at(&pending, overflow.as_object().unwrap()),
        Err(QueueWriteError::QueueFull)
    ));

    // 큐가 가득 차 있어도 기존 건의 snooze(제자리 원자 교체)는 통과하고 모르는 필드를 보존해야 한다.
    let until = later_at(&home, &local, &ids[0], 30, &now).unwrap();
    assert_eq!(until, "2027-01-03T08:00:00Z");
    let raw: Value =
        serde_json::from_slice(&fs::read(pending.join(format!("{}.json", ids[0]))).unwrap())
            .unwrap();
    assert_eq!(raw["extra_keep"], "보존");
    assert_eq!(raw["snoozed_until"], "2027-01-03T08:00:00Z");

    let stats_path = local.join("stats.json");
    bump_stats_at(&stats_path, StatsKind::Approve, &now).unwrap();
    bump_stats_at(&stats_path, StatsKind::Edit, &now).unwrap();
    bump_stats_at(&stats_path, StatsKind::Approve, &now).unwrap();
    let stats_doc: Value = serde_json::from_slice(&fs::read(&stats_path).unwrap()).unwrap();
    assert_eq!(stats_doc["weeks"]["2026-W49"]["approve"], 2);
    assert_eq!(stats_doc["weeks"]["2026-W49"]["edit"], 1);
    assert_eq!(stats_doc["weeks"]["2026-W49"]["reject"], 0);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn later_honors_clew_lock_validates_bounds_and_suppresses_active_notice() {
    let (root, home, local) = make_sandbox("later");
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let pending = home.join(".clew").join("pending");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
    let pid = "20261204T080000Z-111111";
    seed_entry(&pending, pid, "요약", "존댓말로 답한다.");
    assert_eq!(active_count_at(&pending, now.unix_secs), 1);

    let lock_path = home.join(".clew").join("clew.lock");
    let held = acquire_lock(Some(&lock_path)).unwrap();
    assert!(matches!(
        later_at(&home, &local, pid, 1, &now),
        Err(QueueTransitionError::Busy(_))
    ));
    drop(held);

    for bad_days in [0u32, 31u32] {
        assert!(matches!(
            later_at(&home, &local, pid, bad_days, &now),
            Err(QueueTransitionError::Value(_))
        ));
    }

    let until = later_at(&home, &local, pid, 1, &now).unwrap();
    assert_eq!(until, "2026-12-05T08:00:00Z");
    assert_eq!(active_count_at(&pending, now.unix_secs), 0);
    assert_eq!(active_count_at(&pending, now.unix_secs + 86_400), 1);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn reject_handles_corrupt_oversized_files_blocks_bad_ids_toctou_and_low_tier() {
    let (root, home, local) = make_sandbox("reject");
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let pending = home.join(".clew").join("pending");
    fs::create_dir_all(&pending).unwrap();
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();

    let tier0 = test_mint(ApprovalTier::Tier0, "read_only", ApprovalMethod::Immediate);
    let tier1 = test_mint(ApprovalTier::Tier1, "reject", ApprovalMethod::Dialog);

    // 경로 탈출 및 잘못된 ID 거부
    let outside = home.join(".clew").join("y.json");
    fs::write(&outside, b"{broken").unwrap();
    for bad in ["x", "../y", "20261204T080000Z-GGGGGG"] {
        assert!(prepare_reject_at(&home, bad).is_err());
    }
    assert!(outside.exists());

    // 손상된 파일(깨진 JSON, UTF-16 BOM, 비객체, 100KB 초과)도 안전하게 거절·삭제 가능해야 한다.
    let pid = "20261204T080000Z-222222";
    let q_file = pending.join(format!("{pid}.json"));
    for corrupt in [
        b"{broken".as_slice(),
        b"\xff\xfe".as_slice(),
        b"[]".as_slice(),
        &vec![b'['; 100_000],
    ] {
        fs::write(&q_file, corrupt).unwrap();
        let prep = prepare_reject_at(&home, pid).unwrap();
        assert!(prep.corrupt);
        assert_eq!(prep.summary, "읽을 수 없는 제안 파일이다. 지운다.");
        assert!(matches!(
            apply_reject_at(&home, &local, &prep, &tier0, &now),
            Err(QueueTransitionError::InsufficientApproval { have: 0, need: 1 })
        ));
        assert!(q_file.exists());
        apply_reject_at(&home, &local, &prep, &tier1, &now).unwrap();
        assert!(!q_file.exists());
    }

    // 확인 도중 제안 파일이 바뀌면(TOCTOU) 삭제를 거부해야 한다.
    seed_entry(&pending, pid, "원래 요약", "원래 본문");
    let prep = prepare_reject_at(&home, pid).unwrap();
    assert_eq!(prep.summary, "원래 요약");
    seed_entry(&pending, pid, "바뀐 요약", "바뀐 본문");
    assert!(matches!(
        apply_reject_at(&home, &local, &prep, &tier1, &now),
        Err(QueueTransitionError::ChangedDuringConfirm(_))
    ));
    assert!(q_file.exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn approve_and_edit_prepare_detect_toctou_and_validate_editor_and_inbox() {
    let (root, home, local) = make_sandbox("edit");
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let pending = home.join(".clew").join("pending");
    let profile_root = home.join(".clew").join("profile");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();

    // 커밋된 규칙 1건 준비
    let rule_id = "20261201T000000Z-abcdef";
    fs::write(
        profile_root.join("rules").join(format!("{rule_id}.md")),
        "agents: all\n\n옛 본문\n",
    )
    .unwrap();
    run_profile_git_at(
        &profile_root,
        &["add", "--", &format!("rules/{rule_id}.md")],
        None,
    )
    .unwrap();
    run_profile_git_at(&profile_root, &["commit", "-q", "-m", "seed rule"], None).unwrap();

    // EDITOR 파싱 검증
    let default_ed = if cfg!(windows) { "notepad" } else { "vi" };
    assert_eq!(parse_editor_command(None), vec![default_ed]);
    assert_eq!(parse_editor_command(Some("  ")), vec![default_ed]);
    assert_eq!(
        parse_editor_command(Some(r#""C:\a b\ed.exe" -n"#)),
        vec![r"C:\a b\ed.exe", "-n"]
    );

    // 제안 빌드 검증: bidi 거부, ZWJ 허용, 개인정보·마커 거부
    let ok_zwj = build_proposal_with_users_at(
        &home,
        &json!({"op": "append", "summary": "요약", "text": "a\u{200d}b"}),
        "claude",
        &now,
        Some(&[]),
    )
    .unwrap();
    assert_eq!(ok_zwj["payload"]["text"], "a\u{200d}b");

    assert_eq!(
        build_proposal_with_users_at(
            &home,
            &json!({"op": "append", "summary": "a\u{2028}b", "text": "본문"}),
            "claude",
            &now,
            Some(&[]),
        )
        .unwrap_err(),
        "summary 오류"
    );
    assert_eq!(
        build_proposal_with_users_at(
            &home,
            &json!({"op": "append", "summary": "요약", "text": "a\u{202e}b"}),
            "claude",
            &now,
            Some(&[]),
        )
        .unwrap_err(),
        "text 오류"
    );
    let priv_path = concat!("열어 ", "D:", "/work/secret.txt");
    assert!(build_proposal_with_users_at(
        &home,
        &json!({"op": "append", "summary": "요약", "text": priv_path}),
        "claude",
        &now,
        Some(&[]),
    )
    .unwrap_err()
    .starts_with("개인정보:"));

    // approve TOCTOU 감지
    let pid = "20261204T080000Z-333333";
    seed_entry(&pending, pid, "존댓말", "답변은 존댓말로 쓴다.");
    let prep_app = prepare_approve_at(&home, pid).unwrap();
    assert!(prep_app.preview.contains("+ 답변은 존댓말로 쓴다."));
    verify_approve_unchanged_at(&pending, &prep_app).unwrap();
    seed_entry(&pending, pid, "존댓말", "몰래 바꾼 본문");
    assert!(matches!(
        verify_approve_unchanged_at(&pending, &prep_app),
        Err(QueueTransitionError::ChangedDuringConfirm(_))
    ));

    // edit: 무변경 거부, 빠른 종료 거부, 가짜 편집기 BOM+CRLF 정상 반영
    seed_entry(&pending, pid, "존댓말", "답변은 존댓말로 쓴다.");
    assert!(matches!(
        prepare_edit_with_text_at(&home, pid, "답변은 존댓말로 쓴다.\n"),
        Err(QueueTransitionError::Editor(_))
    ));
    assert!(matches!(
        prepare_edit_with_editor_at(&home, pid, Some("fake-ed"), |_cmd, _path| Ok((0, 0.3))),
        Err(QueueTransitionError::Editor(_))
    ));
    let prep_ed = prepare_edit_with_editor_at(&home, pid, Some("fake-ed"), |_cmd, path| {
        fs::write(path, "\u{feff}답변은 한국어 존댓말로 쓴다.\r\n")?;
        Ok((0, 2.5))
    })
    .unwrap();
    assert_eq!(
        prep_ed.revised_entry["payload"]["text"],
        "답변은 한국어 존댓말로 쓴다."
    );
    write_verified_edit_locked_at(&pending, &local, &prep_ed, now.unix_secs).unwrap();

    // inbox 밖 파일은 삭제하지 않고 거부, inbox 안 깨진 파일은 삭제 후 거부
    let inbox = pending.join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    let outside = home.join("outside.json");
    fs::write(&outside, r#"{"v":1,"proposals":[]}"#).unwrap();
    assert!(read_submission_at(&pending, &outside).is_err());
    assert!(outside.exists());

    let bad_in = inbox.join("bad.json");
    fs::write(&bad_in, b"{corrupt").unwrap();
    assert!(read_submission_at(&pending, &bad_in).is_err());
    assert!(!bad_in.exists());

    let good_in = inbox.join("good.json");
    fs::write(
        &good_in,
        json!({"v": 1, "proposals": [{"op": "remove", "rule": rule_id, "summary": "삭제"}], "used": [rule_id, "../bad", 123]}).to_string(),
    )
    .unwrap();
    let (items, used) = read_submission_at(&pending, &good_in).unwrap();
    assert!(!good_in.exists());
    assert_eq!(items.len(), 1);
    assert_eq!(used, vec![rule_id.to_string()]);

    // 신호 집계 검증
    let sig_dir = local.join("signals");
    fs::create_dir_all(&sig_dir).unwrap();
    fs::write(
        sig_dir.join("signals.claude.jsonl"),
        concat!(
            r#"{"v":1,"ts":"2026-12-04T07:00:00Z","agent":"claude","kind":"turn_end","proj":"00112233"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:00:10Z","agent":"claude","kind":"turn_start","proj":"00112233","permission_mode":"plan"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:01:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"rate_limit"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:02:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"rate_limit"}"#, "\n",
            r#"{"v":1,"ts":"2026-12-04T07:03:00Z","agent":"claude","kind":"error","proj":"00112233","error_class":"rate_limit"}"#, "\n",
        ),
    )
    .unwrap();
    let agg = aggregate_signals_at(&local, AgentId::Claude, 14, &now);
    assert_eq!(agg.daily.len(), 1);
    assert_eq!(agg.daily[0].quick_retry, 1);
    assert_eq!(agg.repeated_errors.len(), 1);
    let summary = summarize_signals_for_prompt_at(&local, AgentId::Claude, 14, &now, 5);
    assert_eq!(summary["totals"]["error"], 3);
    assert_eq!(summary["repeated_errors"], 1);

    let _ = io::Result::Ok(());
    let _ = fs::remove_dir_all(&root);
}
