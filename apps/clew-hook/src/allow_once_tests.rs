use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use clew_agents::{parse_hook_stdin, HookInput, HookStdinOutcome};
use clew_contracts::{
    compute_command_hash, AgentId, AllowOnceToken, SafetyMode, ALLOW_ONCE_SCHEMA_JSON,
};
use clew_platform::{os_temp_candidates, real_account_home};

use crate::allow_once::{
    allow_once_file_at, consume_allow_once_at, AllowOnceConsume, ALLOW_ONCE_FILE_MAX_BYTES,
};
use crate::handlers::safety::{evaluate_and_record_at, SafetyOutcome};

fn make_isolated_temp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let real = real_account_home().expect("실제 계정 홈");
    let base_temp = os_temp_candidates(&real)
        .into_iter()
        .find(|p| p.is_dir())
        .expect("OS 임시 폴더");
    let dir = base_temp.join(format!(
        "clew-hook-v512-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_token_file(home: &Path, command: &str, expires_at: &str) -> AllowOnceToken {
    let clew_dir = home.join(".clew");
    fs::create_dir_all(&clew_dir).unwrap();
    let tok = AllowOnceToken {
        command_hash: compute_command_hash(command),
        expires_at: expires_at.to_string(),
    };
    let mut raw = serde_json::to_string(&tok).unwrap();
    raw.push('\n');
    fs::write(allow_once_file_at(home), raw).unwrap();
    tok
}

fn sample_bash_input(agent: AgentId, command: &str, cwd: &Path) -> Box<HookInput> {
    let payload = match agent {
        AgentId::Claude | AgentId::Codex => serde_json::json!({
            "session_id": "sess-v512",
            "cwd": cwd.to_string_lossy(),
            "tool_name": "Bash",
            "tool_input": { "command": command }
        }),
        AgentId::Antigravity => serde_json::json!({
            "trajectoryId": "sess-v512",
            "cwd": cwd.to_string_lossy(),
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": command }
            }
        }),
    };
    match parse_hook_stdin(agent, payload.to_string().as_bytes()) {
        HookStdinOutcome::Parsed(inp) => inp,
        other => panic!("expected Parsed HookInput, got {other:?}"),
    }
}

#[test]
fn write_consume_once_allow_delete_and_block_second_reuse_across_agents() {
    // 스키마 정본과 소비자 상수가 정확히 일치하는지 함께 확인한다.
    let schema = clew_contracts::parse_file_schema(ALLOW_ONCE_SCHEMA_JSON).unwrap();
    assert_eq!(schema.path_pattern, "~/.clew/allow_once.json");
    assert_eq!(schema.max_bytes, Some(ALLOW_ONCE_FILE_MAX_BYTES));

    let root = make_isolated_temp_dir("once");
    let home = root.join("home");
    let local = root.join("local");
    let work = root.join("work");
    let tmp = root.join("tmp");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&tmp).unwrap();

    for agent in [AgentId::Claude, AgentId::Codex, AgentId::Antigravity] {
        let cmd = "git reset --hard HEAD~1";
        let _tok = write_token_file(&home, cmd, "2026-12-28T06:05:00Z");
        assert!(allow_once_file_at(&home).is_file());

        // 1회차(공백 · CRLF 변형 포함): 일치하는 표식이 읽는 즉시 삭제되고 Allow로 통과한다.
        let inp1 = sample_bash_input(agent, "  git reset --hard HEAD~1 \r\n", &work);
        let out1 = evaluate_and_record_at(
            SafetyMode::Deny,
            &inp1,
            &home,
            &tmp,
            &local,
            "2026-12-28T06:04:59Z",
        );
        assert_eq!(
            out1,
            SafetyOutcome::Allow,
            "agent={agent:?} first use must allow"
        );
        assert!(
            !allow_once_file_at(&home).exists(),
            "agent={agent:?} token must be deleted immediately on first read"
        );

        // 2회차 재사용: 표식이 이미 삭제되었으므로 즉시 차단(Block)되어야 한다.
        let inp2 = sample_bash_input(agent, cmd, &work);
        let out2 = evaluate_and_record_at(
            SafetyMode::Deny,
            &inp2,
            &home,
            &tmp,
            &local,
            "2026-12-28T06:04:59Z",
        );
        assert!(
            matches!(out2, SafetyOutcome::Block(ref s) if s.contains("git-reset-hard")),
            "agent={agent:?} second reuse must block: {out2:?}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_expired_and_over_900s_ttl_tokens_and_deletes_them() {
    let root = make_isolated_temp_dir("expired");
    let home = root.join("home");
    let local = root.join("local");
    let work = root.join("work");
    let tmp = root.join("tmp");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&tmp).unwrap();

    let cmd = "git clean -fd";
    let inp = sample_bash_input(AgentId::Claude, cmd, &work);

    // 1. 이미 만료된 표식(expires_at < now_utc) -> 차단 유지 및 파일 삭제
    write_token_file(&home, cmd, "2026-12-28T06:05:00Z");
    let expired_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:05:01Z",
    );
    assert!(matches!(expired_out, SafetyOutcome::Block(ref s) if s.contains("git-clean-force")));
    assert!(!allow_once_file_at(&home).exists());

    // 2. 최대 TTL 상한(> 900초)을 초과한 조작 표식 -> 차단 유지 및 파일 삭제
    write_token_file(&home, cmd, "2026-12-28T06:15:01Z");
    let over_ttl = consume_allow_once_at(&home, cmd, "2026-12-28T06:00:00Z");
    assert!(matches!(over_ttl, AllowOnceConsume::ExpiredOrInvalidTtl(_)));
    assert!(!allow_once_file_at(&home).exists());

    write_token_file(&home, cmd, "2026-12-28T06:15:01Z");
    let over_ttl_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:00:00Z",
    );
    assert!(matches!(over_ttl_out, SafetyOutcome::Block(ref s) if s.contains("git-clean-force")));
    assert!(!allow_once_file_at(&home).exists());

    // 정확히 900초 경계값은 유효하다.
    write_token_file(&home, cmd, "2026-12-28T06:15:00Z");
    let exact_900_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:00:00Z",
    );
    assert_eq!(exact_900_out, SafetyOutcome::Allow);
    assert!(!allow_once_file_at(&home).exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_hash_mismatch_and_malformed_or_oversized_tokens() {
    let root = make_isolated_temp_dir("mismatch");
    let home = root.join("home");
    let local = root.join("local");
    let work = root.join("work");
    let tmp = root.join("tmp");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&tmp).unwrap();

    // 1. 명령 해시 불일치: 차단 판정을 유지하며 읽은 즉시 표식이 삭제되어 원래 명령도 재통과하지 못한다.
    write_token_file(&home, "git clean -fd", "2026-12-28T06:05:00Z");
    let wrong_inp = sample_bash_input(AgentId::Claude, "git push --force origin main", &work);
    let wrong_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &wrong_inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(wrong_out, SafetyOutcome::Block(ref s) if s.contains("git-push-force")));
    assert!(!allow_once_file_at(&home).exists());

    let orig_inp = sample_bash_input(AgentId::Claude, "git clean -fd", &work);
    let after_mismatch = evaluate_and_record_at(
        SafetyMode::Deny,
        &orig_inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(after_mismatch, SafetyOutcome::Block(_)));

    // 2. 손상된 JSON · 알 수 없는 필드(deny_unknown_fields) · 4KB 크기 상한 초과 표식 모두 거부 및 차단 유지
    let hash = compute_command_hash("git clean -fd");
    let malformed_payloads = [
        "{broken json".to_string(),
        format!(
            "{{\"command_hash\":\"{hash}\",\"expires_at\":\"2026-12-28T06:05:00Z\",\"extra\":1}}"
        ),
        format!(
            "{{\"command_hash\":\"{}\",\"expires_at\":\"2026-12-28T06:05:00Z\"}}",
            "A".repeat(64)
        ),
        format!(
            "{{\"command_hash\":\"{hash}\",\"expires_at\":\"2026-12-28T06:05:00Z\"}} {}",
            " ".repeat(ALLOW_ONCE_FILE_MAX_BYTES + 10)
        ),
    ];
    for payload in malformed_payloads {
        fs::write(allow_once_file_at(&home), payload).unwrap();
        let out = evaluate_and_record_at(
            SafetyMode::Deny,
            &orig_inp,
            &home,
            &tmp,
            &local,
            "2026-12-28T06:01:00Z",
        );
        assert!(matches!(out, SafetyOutcome::Block(ref s) if s.contains("git-clean-force")));
        assert!(!allow_once_file_at(&home).exists());
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_hardlinked_and_junction_linked_tokens_and_never_applies_to_block_verdicts() {
    let root = make_isolated_temp_dir("links");
    let home = root.join("home");
    let local = root.join("local");
    let work = root.join("work");
    let tmp = root.join("tmp");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&tmp).unwrap();

    let cmd = "git reset --hard";
    let ask_inp = sample_bash_input(AgentId::Claude, cmd, &work);

    // 1. 하드링크 표식(nlink > 1)은 즉시 거부·차단 유지하고 원본 파일을 소비하지 않는다.
    write_token_file(&home, cmd, "2026-12-28T06:05:00Z");
    let hard_peer = root.join("hardlink_peer.json");
    fs::hard_link(allow_once_file_at(&home), &hard_peer).unwrap();
    assert!(matches!(
        consume_allow_once_at(&home, cmd, "2026-12-28T06:01:00Z"),
        AllowOnceConsume::Rejected(_)
    ));
    let hard_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &ask_inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(hard_out, SafetyOutcome::Block(ref s) if s.contains("git-reset-hard")));
    assert!(hard_peer.is_file());
    fs::remove_file(&hard_peer).unwrap();
    fs::remove_file(allow_once_file_at(&home)).unwrap();

    // 2. `.clew` 폴더가 정션/심볼릭 링크로 치환된 경우에도 링크 표식으로 거부·차단하고 대상 원본을 건드리지 않는다.
    let external_clew = root.join("external_clew");
    fs::create_dir_all(&external_clew).unwrap();
    let ext_tok_path = external_clew.join("allow_once.json");
    let tok = AllowOnceToken {
        command_hash: compute_command_hash(cmd),
        expires_at: "2026-12-28T06:05:00Z".to_string(),
    };
    fs::write(&ext_tok_path, serde_json::to_string(&tok).unwrap()).unwrap();

    let home_linked = root.join("home_linked");
    fs::create_dir_all(&home_linked).unwrap();
    let linked_clew = home_linked.join(".clew");
    #[cfg(windows)]
    {
        let st = std::process::Command::new(
            clew_platform::windows_system_dir()
                .expect("System32")
                .join("cmd.exe"),
        )
        .args([
            "/d",
            "/c",
            "mklink",
            "/J",
            &linked_clew.to_string_lossy(),
            &external_clew.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
        assert!(st.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&external_clew, &linked_clew).unwrap();

    let junc_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &ask_inp,
        &home_linked,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(junc_out, SafetyOutcome::Block(ref s) if s.contains("git-reset-hard")));
    assert!(
        ext_tok_path.is_file(),
        "링크 너머 원본 파일이 삭제되면 안 됨"
    );
    #[cfg(windows)]
    let _ = fs::remove_dir(&linked_clew);

    // 3. Verdict::Block(비밀 읽기 `cat .env`)에는 일치하는 표식이 있어도 절대 허용하지 않고 표식도 읽지 않는다.
    let secret_cmd = "cat .env";
    write_token_file(&home, secret_cmd, "2026-12-28T06:05:00Z");
    let secret_inp = sample_bash_input(AgentId::Claude, secret_cmd, &work);
    let secret_out = evaluate_and_record_at(
        SafetyMode::Deny,
        &secret_inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(secret_out, SafetyOutcome::Block(ref s) if s.contains("secret-read")));
    assert!(
        allow_once_file_at(&home).is_file(),
        "Verdict::Block은 표식을 읽지 않아야 함"
    );
    fs::remove_file(allow_once_file_at(&home)).unwrap();

    // 4. Warn 모드에서는 차단 판정이 아니므로 표식을 소비하지 않고 경고로 통과한다.
    write_token_file(&home, cmd, "2026-12-28T06:05:00Z");
    let warn_out = evaluate_and_record_at(
        SafetyMode::Warn,
        &ask_inp,
        &home,
        &tmp,
        &local,
        "2026-12-28T06:01:00Z",
    );
    assert!(matches!(warn_out, SafetyOutcome::Warn(_)));
    assert!(allow_once_file_at(&home).is_file());

    let _ = fs::remove_dir_all(&root);
}
