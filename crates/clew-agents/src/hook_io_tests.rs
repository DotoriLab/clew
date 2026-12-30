use super::*;

#[test]
fn parses_cwd_source_and_tool_fields_for_all_three_agents() {
    // 1) Claude SessionStart(compact)
    let ss = parse_hook_stdin(
        AgentId::Claude,
        br#"{"hook_event_name":"SessionStart","source":"compact","cwd":"D:/w/proj","session_id":"s1","transcript_path":"D:/w/t.jsonl"}"#,
    );
    let HookStdinOutcome::Parsed(parsed_ss) = ss else {
        panic!("expected Parsed");
    };
    assert!(parsed_ss.is_compact_source());
    assert_eq!(parsed_ss.cwd.as_deref(), Some("D:/w/proj"));
    assert_eq!(parsed_ss.session_id.as_deref(), Some("s1"));
    assert_eq!(parsed_ss.transcript_path.as_deref(), Some("D:/w/t.jsonl"));

    // 2) Codex spawn_agent
    let codex = parse_hook_stdin(
        AgentId::Codex,
        br#"{"tool_name":"spawn_agent","cwd":"D:/w/proj","permission_mode":"auto","tool_input":{"model":"fable"}}"#,
    );
    let HookStdinOutcome::Parsed(parsed_codex) = codex else {
        panic!("expected Parsed");
    };
    assert_eq!(parsed_codex.model.as_deref(), Some("fable"));
    assert_eq!(parsed_codex.permission_mode.as_deref(), Some("auto"));

    // 3) Antigravity run_command & turn_end fields
    let agy = parse_hook_stdin(
        AgentId::Antigravity,
        br#"{"cwd":"D:/w/proj","terminationReason":"model_stop","executionNum":7,"error":"permission denied","toolCall":{"name":"run_command","args":{"CommandLine":"git status"}}}"#,
    );
    let HookStdinOutcome::Parsed(parsed_agy) = agy else {
        panic!("expected Parsed");
    };
    assert_eq!(parsed_agy.command.as_deref(), Some("git status"));
    assert_eq!(parsed_agy.shell, Shell::Unknown);
    assert_eq!(parsed_agy.termination_reason.as_deref(), Some("model_stop"));
    assert_eq!(parsed_agy.execution_num, Some(7));
    assert_eq!(parsed_agy.error_text.as_deref(), Some("permission denied"));
}

#[test]
fn renders_outputs_including_ver2_14_antigravity_warn_zero_bytes() {
    assert_eq!(
        render_pre_tool_output(AgentId::Antigravity, &PreToolDecision::Warn("경고".into())),
        None
    );
    let claude_warn =
        render_pre_tool_output(AgentId::Claude, &PreToolDecision::Warn("경고".into()))
            .expect("claude warn json");
    let v: Value = serde_json::from_str(&claude_warn).unwrap();
    assert_eq!(v["hookSpecificOutput"]["additionalContext"], "경고");

    let agy_deny =
        render_pre_tool_output(AgentId::Antigravity, &PreToolDecision::Deny("차단".into()))
            .expect("agy deny json");
    let v_deny: Value = serde_json::from_str(&agy_deny).unwrap();
    assert_eq!(v_deny["decision"], "deny");

    let stop_merged = render_stop_output(&StopDecision::Block {
        reason: "구문 오류".into(),
        system_message: Some("20개 상한".into()),
    })
    .unwrap();
    let v_stop: Value = serde_json::from_str(&stop_merged).unwrap();
    assert_eq!(v_stop["decision"], "block");
    assert_eq!(v_stop["systemMessage"], "20개 상한");
}
