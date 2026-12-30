//! V6-02 · V7-02 `clew-queue` 순수 Rust 자기완결 회귀 시험
//! (`build_proposal_at`, `revise_entry_at`, `snooze_unlocked_at`, `bump_stats_at`, `parse_editor_command`, `aggregate_signals_at`).

use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::AgentId;
use clew_kernel::clock::parse_iso8601_utc;
use clew_kernel::profile_repo::{init_profile_at, run_profile_git_at};
use clew_queue::{
    aggregate_signals_at, build_proposal_at, bump_stats_at, parse_editor_command, revise_entry_at,
    snooze_unlocked_at, summarize_signals_for_prompt_at, write_raw_entry_at, StatsKind,
};
use serde_json::{json, Value};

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

fn seed_committed_rule(home: &Path, rule_id: &str, raw_content: &str) {
    let prof = home.join(".clew").join("profile");
    let rel = format!("rules/{rule_id}.md");
    fs::write(prof.join(&rel), raw_content).unwrap();
    run_profile_git_at(&prof, &["add", "--", &rel], None).unwrap();
    run_profile_git_at(&prof, &["commit", "-q", "-m", "seed"], None).unwrap();
}

#[test]
fn queue_proposal_snooze_stats_editor_and_signal_agg_invariants() {
    let sb = os_default_temp_base().join(format!("clew-v602-qdiff-{}", std::process::id()));
    let _ = fs::remove_dir_all(&sb);
    let rs_home = sb.join("rs_home");
    let rs_local = sb.join("rs_local");
    for d in [&rs_home, &rs_local] {
        fs::create_dir_all(d).unwrap();
    }

    let rule1 = "20261201T000000Z-aaaaaa";
    let rule_broken = "20261201T000000Z-bbbbbb";
    let rule_huge = "20261201T000000Z-cccccc";
    let huge_body = "가".repeat(11_000);

    init_profile_at(&rs_home, &[AgentId::Claude]).unwrap();
    seed_committed_rule(
        &rs_home,
        rule1,
        "agents: all\n\n첫째 줄\n둘째 줄\n셋째 줄\n",
    );
    seed_committed_rule(&rs_home, rule_broken, "깨진 헤더지만 remove 가능\n");
    seed_committed_rule(
        &rs_home,
        rule_huge,
        &format!("agents: all\n\n{huge_body}\n"),
    );

    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();

    // 1) 제안 빌드 성공 및 거부 사유 대조
    let built_replace = build_proposal_at(
        &rs_home,
        &json!({
            "op": "replace",
            "rule": rule1,
            "summary": "둘째 줄 수정",
            "text": "첫째 줄\r\n새 둘째 줄\r\n셋째 줄\r\n"
        }),
        "claude",
        &now,
    )
    .unwrap();
    let built_remove_broken = build_proposal_at(
        &rs_home,
        &json!({"op": "remove", "rule": rule_broken, "summary": "깨진 규칙 삭제"}),
        "codex",
        &now,
    )
    .unwrap();

    let reject_items = vec![
        json!("not-a-dict"),
        json!({"op": "merge", "summary": "s", "text": "t"}),
        json!({"op": "append", "summary": "", "text": "t"}),
        json!({"op": "append", "summary": "a\u{2028}b", "text": "t"}),
        json!({"op": "append", "summary": "s", "text": " \n"}),
        json!({"op": "append", "summary": "s", "text": "a\rb"}),
        json!({"op": "append", "summary": "s", "text": "a\u{202e}b"}),
        json!({"op": "remove", "rule": rule1, "summary": "s", "text": "x"}),
        json!({"op": "remove", "rule": "20260101T000000Z-000000", "summary": "s"}),
        json!({"op": "append", "summary": "s", "text": "<!-- BEGIN CLEW -->"}),
        json!({"op": "remove", "rule": rule_huge, "summary": "s"}),
    ];
    let rs_reasons: Vec<String> = reject_items
        .iter()
        .map(|it| build_proposal_at(&rs_home, it, "claude", &now).unwrap_err())
        .collect();

    // 2) revise · snooze · stats.bump · editor_command · 신호 집계
    let mut base_entry = built_replace.clone();
    base_entry.insert(
        "custom_field".to_string(),
        Value::String("keep".to_string()),
    );
    let rs_revised = revise_entry_at(
        &rs_home,
        &base_entry,
        "# 경고 포함 제목\n첫째 줄\n완전히 새로운 줄\n셋째 줄",
    )
    .unwrap();

    let rs_pending = rs_home.join(".clew").join("pending");
    let snooze_id = "20261204T080000Z-123456";
    let mut snooze_doc = rs_revised.clone();
    snooze_doc.insert("id".to_string(), Value::String(snooze_id.to_string()));
    write_raw_entry_at(&rs_pending, &snooze_doc).unwrap();
    let rs_until = snooze_unlocked_at(&rs_pending, snooze_id, 7, &now).unwrap();

    let seed_stats = json!({
        "v": 1,
        "weeks": {
            "2026-W49": {"approve": true, "reject": -3, "edit": 2},
            "2026-W48": {"approve": 5, "reject": 1, "edit": 0},
            "2025-W01": {"approve": 9, "reject": 9, "edit": 9}
        }
    });
    let rs_stats_path = rs_local.join("stats.json");
    fs::write(&rs_stats_path, seed_stats.to_string()).unwrap();
    bump_stats_at(&rs_stats_path, StatsKind::Approve, &now).unwrap();
    let rs_stats_after: Value = serde_json::from_slice(&fs::read(&rs_stats_path).unwrap()).unwrap();

    let editor_inputs = [
        "",
        "   ",
        "code --wait",
        r#""C:\Program Files\ed.exe" -w 'a b'"#,
    ];
    let rs_editors: Vec<Vec<String>> = editor_inputs
        .iter()
        .map(|s| parse_editor_command(Some(s)))
        .collect();

    let sig_lines = concat!(
        r#"{"v":1,"ts":"2026-11-01T00:00:00Z","agent":"claude","kind":"error","proj":"aaaaaaaa","error_class":"timeout"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-03T10:00:00Z","agent":"claude","kind":"turn_end","proj":"11111111","terminationReason":"STOP"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-03T10:00:30Z","agent":"claude","kind":"turn_start","proj":"11111111","permission_mode":"plan"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-03T10:01:00Z","agent":"claude","kind":"turn_end","proj":"11111111"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-03T10:01:31Z","agent":"claude","kind":"turn_start","proj":"11111111","permission_mode":"auto"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-04T01:00:00Z","agent":"claude","kind":"error","proj":"22222222","error_class":"file_lock"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-04T01:01:00Z","agent":"claude","kind":"error","proj":"22222222","error_class":"file_lock"}"#,
        "\n",
        r#"{"v":1,"ts":"2026-12-04T01:02:00Z","agent":"claude","kind":"error","proj":"22222222","error_class":"file_lock"}"#,
        "\n",
    );
    fs::create_dir_all(rs_local.join("signals")).unwrap();
    fs::write(
        rs_local.join("signals").join("signals.claude.jsonl"),
        sig_lines,
    )
    .unwrap();
    let rs_agg = aggregate_signals_at(&rs_local, AgentId::Claude, 14, &now).to_json_value();
    let rs_sum = summarize_signals_for_prompt_at(&rs_local, AgentId::Claude, 14, &now, 5);

    assert_eq!(
        built_replace["payload"],
        json!({
            "op": "replace",
            "target": format!("rules/{rule1}.md"),
            "text": "첫째 줄\n새 둘째 줄\n셋째 줄"
        })
    );
    let rep_preview = built_replace["preview"].as_str().unwrap();
    assert!(rep_preview.contains("-둘째 줄") && rep_preview.contains("+새 둘째 줄"));
    assert!(built_remove_broken["preview"]
        .as_str()
        .unwrap()
        .contains("- 깨진 헤더지만 remove 가능"));
    assert_eq!(rs_reasons.len(), reject_items.len());
    assert!(rs_reasons.iter().all(|r| !r.trim().is_empty()));

    assert_eq!(rs_revised["custom_field"], "keep");
    let rev_preview = rs_revised["preview"].as_str().unwrap();
    assert!(rev_preview.contains("+완전히 새로운 줄"));

    assert_eq!(rs_until, "2026-12-11T08:00:00Z");

    assert_eq!(
        rs_stats_after["weeks"]["2026-W49"],
        json!({"approve": 1, "reject": 0, "edit": 2})
    );
    assert_eq!(
        rs_stats_after["weeks"]["2026-W48"],
        json!({"approve": 5, "reject": 1, "edit": 0})
    );
    assert!(
        rs_stats_after["weeks"].get("2025-W01").is_none(),
        "보관 주수를 넘긴 통계 주는 정리되어야 함: {rs_stats_after}"
    );

    let default_ed = if cfg!(windows) {
        vec!["notepad".to_string()]
    } else {
        vec!["vi".to_string()]
    };
    assert_eq!(
        rs_editors,
        vec![
            default_ed.clone(),
            default_ed,
            vec!["code".to_string(), "--wait".to_string()],
            vec![
                r"C:\Program Files\ed.exe".to_string(),
                "-w".to_string(),
                "a b".to_string(),
            ],
        ]
    );

    assert_eq!(rs_agg["fields"]["error_class"]["file_lock"], 3);
    assert!(
        rs_agg["fields"]["error_class"].get("timeout").is_none(),
        "14일 밖의 오래된 timeout 신호는 제외되어야 함: {rs_agg}"
    );
    assert!(!rs_sum.to_string().is_empty());

    let _ = fs::remove_dir_all(&sb);
}
