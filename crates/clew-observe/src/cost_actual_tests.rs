use std::fs::{self, File};
use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[test]
fn extracts_first_usage_without_storing_messages_and_reflects_codex_cached_input() {
    let base = std::env::temp_dir().join(format!("clew-obs-actual-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let local = base.join("local");
    let cwd = base.join("work");
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".claude").join("projects").join("proj-a")).unwrap();
    fs::create_dir_all(home.join(".codex").join("sessions").join("2026")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&cwd).unwrap();

    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"agents":["claude","codex"]}"#,
    )
    .unwrap();
    fs::write(
        home.join(".claude").join("CLAUDE.md"),
        "<!-- BEGIN CLEW -->\n12345678\n<!-- END CLEW -->\nextra123\n",
    )
    .unwrap();
    fs::write(
        home.join(".codex").join("AGENTS.md"),
        "<!-- BEGIN CLEW -->\n1234\n<!-- END CLEW -->\n",
    )
    .unwrap();

    let claude_jsonl = home
        .join(".claude")
        .join("projects")
        .join("proj-a")
        .join("s1.jsonl");
    fs::write(
        &claude_jsonl,
        concat!(
            "{\"type\":\"user\",\"message\":{\"content\":\"절대 저장되면 안 되는 비밀 원문\"}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":100,\"cache_creation_input_tokens\":18000,\"cache_read_input_tokens\":23070}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":99999}}}\n"
        ),
    )
    .unwrap();

    let codex_jsonl = home
        .join(".codex")
        .join("sessions")
        .join("2026")
        .join("rollout-1.jsonl");
    fs::write(
        &codex_jsonl,
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":8500,\"cached_input_tokens\":4000}}}}\n",
    )
    .unwrap();

    let rows = actual_costs_at(&home, &local, &cwd).unwrap();
    assert_eq!(rows.len(), 2);
    let claude = &rows[0];
    let sample = claude.actual_usage.as_ref().expect("claude usage");
    assert_eq!(sample.input_tokens, 41_170);
    assert_eq!(
        claude.controllable_tokens + claude.uncontrollable_tokens.unwrap(),
        41_170
    );
    assert!(!claude.estimated_exceeded_actual);

    // 경미 2-8: Codex `cached_input_tokens` 캐시 읽기 반영 및 전체 입력 합계 보존 확인
    let codex = &rows[1];
    let codex_sample = codex.actual_usage.as_ref().expect("codex usage");
    assert_eq!(codex_sample.input_tokens, 8_500);
    assert_eq!(codex_sample.cache_read_tokens, 4_000);
    assert_eq!(codex_sample.uncached_input_tokens, 4_500);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn skips_subagents_prefers_cwd_excludes_compact_only_hooks_and_flags_excess_or_no_usage() {
    let base = std::env::temp_dir().join(format!("clew-obs-act-reg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let local = base.join("local");
    let cwd = base.join("current_proj");
    let other_cwd = base.join("other_proj");
    fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(home.join(".codex").join("sessions")).unwrap();
    fs::create_dir_all(home.join(".gemini").join("sessions")).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&other_cwd).unwrap();

    fs::write(
        home.join(".clew").join("profile").join("profile.json"),
        r#"{"agents":["claude","codex","antigravity"],"extras":["compact-handoff"]}"#,
    )
    .unwrap();
    fs::write(
        home.join(".claude").join("CLAUDE.md"),
        "<!-- BEGIN CLEW -->\n1234\n<!-- END CLEW -->\n",
    )
    .unwrap();
    fs::write(
        home.join(".codex").join("AGENTS.md"),
        format!(
            "<!-- BEGIN CLEW -->\n{}\n<!-- END CLEW -->\n",
            "a".repeat(800)
        ),
    )
    .unwrap();
    fs::write(
        home.join(".gemini").join("config").join("GEMINI.md"),
        "<!-- BEGIN CLEW -->\n1234\n<!-- END CLEW -->\n",
    )
    .unwrap_or_else(|_| {
        fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
        fs::write(
            home.join(".gemini").join("config").join("GEMINI.md"),
            "<!-- BEGIN CLEW -->\n1234\n<!-- END CLEW -->\n",
        )
        .unwrap();
    });

    // 중대 2-4: compact 전용 훅(compact-handoff + matcher=compact 사용자 훅)과 startup 훅 분리 확인
    fs::write(cwd.join("HANDOFF.md"), "h".repeat(400)).unwrap();
    fs::write(cwd.join("startup_note.txt"), "12345678").unwrap();
    fs::write(cwd.join("compact_note.txt"), "c".repeat(200)).unwrap();
    fs::write(
        home.join(".claude").join("settings.json"),
        serde_json::json!({
            "hooks": {
                "SessionStart": [
                    {
                        "matcher": "compact",
                        "hooks": [
                            { "type": "command", "command": "\"/bin/clew-hook\" claude compact_handoff" },
                            { "type": "command", "command": "cat compact_note.txt" }
                        ]
                    },
                    {
                        "matcher": "startup",
                        "hooks": [
                            { "type": "command", "command": "cat startup_note.txt" }
                        ]
                    }
                ]
            }
        })
        .to_string(),
    )
    .unwrap();

    // 중대 2-3 + 경미 2-7: 더 최신인 subagents/agent-*.jsonl 및 다른 프로젝트 세션보다 현재 cwd 본 세션을 우선 선택
    let proj_dir = home.join(".claude").join("projects").join("mixed");
    let sub_dir = proj_dir.join("sess-1").join("subagents");
    fs::create_dir_all(&sub_dir).unwrap();

    let cur_main = proj_dir.join("main-cur.jsonl");
    let other_main = proj_dir.join("main-other.jsonl");
    let top_agent = proj_dir.join("agent-helper.jsonl");
    let nested_sub = sub_dir.join("sub-1.jsonl");

    fs::write(
        &cur_main,
        format!(
            "{{\"type\":\"user\",\"cwd\":{}}}\n{{\"type\":\"assistant\",\"message\":{{\"usage\":{{\"input_tokens\":5000}}}}}}\n",
            serde_json::to_string(&cwd.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    fs::write(
        &other_main,
        format!(
            "{{\"type\":\"user\",\"cwd\":{}}}\n{{\"type\":\"assistant\",\"message\":{{\"usage\":{{\"input_tokens\":99000}}}}}}\n",
            serde_json::to_string(&other_cwd.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    fs::write(
        &top_agent,
        "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":111}}}\n",
    )
    .unwrap();
    fs::write(
        &nested_sub,
        "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":222}}}\n",
    )
    .unwrap();

    let t_old = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let t_newer = UNIX_EPOCH + Duration::from_secs(1_700_000_100);
    let t_newest = UNIX_EPOCH + Duration::from_secs(1_700_000_200);
    File::options()
        .write(true)
        .open(&cur_main)
        .unwrap()
        .set_modified(t_old)
        .unwrap();
    File::options()
        .write(true)
        .open(&other_main)
        .unwrap()
        .set_modified(t_newer)
        .unwrap();
    File::options()
        .write(true)
        .open(&top_agent)
        .unwrap()
        .set_modified(t_newest)
        .unwrap();
    File::options()
        .write(true)
        .open(&nested_sub)
        .unwrap()
        .set_modified(t_newest)
        .unwrap();

    // 경미 2-5: 추정 통제 가능 토큰(~210)이 실제 첫 usage(50)를 초과하는 경우
    fs::write(
        home.join(".codex").join("sessions").join("small.jsonl"),
        "{\"usage\":{\"input_tokens\":50}}\n",
    )
    .unwrap();

    // 경미 2-6: 세션 파일은 있으나 앞 2,000줄에 usage가 없는 경우
    fs::write(
        home.join(".gemini").join("sessions").join("no_usage.jsonl"),
        "{\"type\":\"meta\",\"note\":\"no usage yet\"}\n",
    )
    .unwrap();

    let rows = actual_costs_at(&home, &local, &cwd).unwrap();
    let claude = &rows[0];
    assert_eq!(claude.actual_usage.as_ref().unwrap().input_tokens, 5_000);
    // startup_note.txt ("12345678" = 2토큰)만 합산되고 compact 전용 훅 2개는 제외되어야 함
    assert_eq!(claude.session_start_tokens, 2);

    let codex = &rows[1];
    assert!(codex.estimated_exceeded_actual);
    assert_eq!(codex.controllable_tokens, 50);
    assert_eq!(codex.uncontrollable_tokens, Some(0));

    let agy = &rows[2];
    assert_eq!(
        agy.usage_status,
        ActualUsageStatus::NoUsageInWindow { scanned_files: 1 }
    );

    let _ = fs::remove_dir_all(&base);
}
