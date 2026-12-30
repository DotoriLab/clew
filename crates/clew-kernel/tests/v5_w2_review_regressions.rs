//! V5 Wave 2 독립 리뷰 회귀 시험 (`clew-kernel`, V7-02 순수 Rust 자기완결):
//! 1) 혼합 사용자 훅 + 중복 구 `clew-hook.py` 훅 정리 시 사용자 훅 이중 등록 없음 및 단일 네이티브 훅 통합 (중대 4)
//! 2) 단독 빌드(`clew-ui` 미포함)에서도 비알파벳순 `profile.json` 키 순서가 정확히 보존됨 (중대 5)

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use clew_contracts::AgentId;
use clew_kernel::profile_repo::{
    build_roles_for_main, init_profile_at, merge_agents_at, set_extras_at, set_orca_roles_at,
};
use clew_kernel::settings_edit::plan_rewrite_hook_commands;
use clew_platform::{os_temp_candidates, real_account_home};

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v5w2-rev-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mixed_user_and_duplicate_clew_hooks_preserve_single_user_hook_and_consolidate() {
    let sb = make_sandbox("mixed-dedupe");

    let cases = [
        (
            "same_group_mixed",
            "{\r\n  \"theme\": \"dark\",\r\n  \"hooks\": {\r\n    \"Stop\": [\r\n      {\r\n        \"matcher\": \"*\",\r\n        \"hooks\": [\r\n          {\"type\": \"command\", \"command\": \"my-user-audit --한글\"},\r\n          {\"type\": \"command\", \"command\": \"\\\"C:/py.exe\\\" -I -X utf8 \\\"D:/repo/clew-hook.py\\\" claude turn_end\", \"timeout\": 10},\r\n          {\"type\": \"command\", \"command\": \"\\\"C:/py.exe\\\" -I -X utf8 \\\"D:/repo/clew-hook.py\\\" claude reply_guard\", \"timeout\": 10}\r\n        ]\r\n      }\r\n    ]\r\n  }\r\n}\r\n",
        ),
        (
            "split_group_mixed",
            "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\"type\": \"command\", \"command\": \"custom-stop-guard\"},\n          {\"type\": \"command\", \"command\": \"\\\"C:/py.exe\\\" -I -X utf8 \\\"D:/repo/clew-hook.py\\\" claude turn_end\", \"timeout\": 10}\n        ]\n      },\n      {\n        \"hooks\": [\n          {\"type\": \"command\", \"command\": \"\\\"C:/py.exe\\\" -I -X utf8 \\\"D:/repo/clew-hook.py\\\" claude verify_gate\", \"timeout\": 10}\n        ]\n      }\n    ],\n    \"PreToolUse\": [\n      {\"hooks\": [{\"type\": \"command\", \"command\": \"custom-pre-guard\"}]}\n    ]\n  }\n}\n",
        ),
    ];

    let mut kind_map = BTreeMap::new();
    kind_map.insert("Stop".to_string(), "turn_end".to_string());
    kind_map.insert("PreToolUse".to_string(), "pre_tool".to_string());

    for (label, doc) in cases {
        let rs_p = sb.join(format!("rs_{label}.json"));
        fs::write(&rs_p, doc.as_bytes()).unwrap();
        let rs_bytes = plan_rewrite_hook_commands(
            &rs_p,
            |kind| format!("\"D:/bin/clew-hook.exe\" claude {kind}"),
            Some(&kind_map),
        )
        .unwrap()
        .expect("mixed duplicate hooks should produce rewritten bytes");
        let rs_text = String::from_utf8(rs_bytes.clone()).unwrap();
        assert!(
            !rs_text.contains("clew-hook.py"),
            "{label}: 구 clew-hook.py 항목이 모두 치환·통합되어야 함: {rs_text}"
        );
        assert_eq!(
            rs_text.matches("clew-hook.exe").count(),
            1,
            "{label}: 중복 Stop clew 훅이 정확히 1개의 네이티브 turn_end 훅으로 통합되어야 함: {rs_text}"
        );
        if label == "same_group_mixed" {
            assert!(rs_bytes.windows(2).any(|w| w == b"\r\n"));
            assert!(rs_text.contains("\"theme\": \"dark\""));
            assert_eq!(rs_text.matches("my-user-audit --한글").count(), 1);
        } else {
            assert_eq!(rs_text.matches("custom-stop-guard").count(), 1);
            assert_eq!(rs_text.matches("custom-pre-guard").count(), 1);
        }

        // 재실행 시 멱등(변경 없음 == None) 검증
        fs::write(&rs_p, &rs_bytes).unwrap();
        assert_eq!(
            plan_rewrite_hook_commands(
                &rs_p,
                |kind| format!("\"D:/bin/clew-hook.exe\" claude {kind}"),
                Some(&kind_map),
            )
            .unwrap(),
            None
        );
    }

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn profile_json_preserves_non_alphabetical_key_order() {
    let sb = make_sandbox("key-order");
    let rs_home = sb.join("rs_home");
    fs::create_dir_all(&rs_home).unwrap();

    // 비알파벳순 키 순서: language -> agents -> orca(roles: 총괄 -> 설계 · 조사 -> 구현 -> 리뷰 · 통합 검증 -> 화면 검증) -> extras
    init_profile_at(&rs_home, &[AgentId::Claude]).unwrap();
    merge_agents_at(&rs_home, &[AgentId::Codex, AgentId::Antigravity]).unwrap();
    let roles = build_roles_for_main(
        AgentId::Antigravity,
        &[AgentId::Claude, AgentId::Codex, AgentId::Antigravity],
    );
    set_orca_roles_at(&rs_home, &roles).unwrap();
    set_extras_at(&rs_home, &["agents".to_string()], &[]).unwrap();

    let rs_text =
        fs::read_to_string(rs_home.join(".clew").join("profile").join("profile.json")).unwrap();

    let ordered_tokens = [
        "\"language\"",
        "\"agents\"",
        "\"orca\"",
        "\"총괄\"",
        "\"설계 · 조사\"",
        "\"구현\"",
        "\"리뷰 · 통합 검증\"",
        "\"화면 검증\"",
        "\"extras\"",
    ];
    let mut prev_idx = 0usize;
    for tok in ordered_tokens {
        let pos = rs_text.find(tok).unwrap_or_else(|| {
            panic!("profile.json에 {tok} 키가 없음:\n{rs_text}");
        });
        assert!(
            pos >= prev_idx,
            "비알파벳순 키 삽입 순서({tok})가 보존되어야 함:\n{rs_text}"
        );
        prev_idx = pos + tok.len();
    }

    let _ = fs::remove_dir_all(&sb);
}
