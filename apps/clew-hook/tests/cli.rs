use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempHome {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
}

fn resolve_os_temp_root() -> PathBuf {
    let default_tmp = std::env::temp_dir();
    if cfg!(windows) {
        let lower = default_tmp.to_string_lossy().to_lowercase();
        if lower.contains(r"\appdata\roaming\") || lower.contains("/appdata/roaming/") {
            if let Ok(profile) = std::env::var("USERPROFILE") {
                let candidate = PathBuf::from(profile)
                    .join("AppData")
                    .join("Local")
                    .join("Temp");
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    default_tmp
}

impl TempHome {
    fn new(tag: &str) -> Self {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = resolve_os_temp_root().join(format!(
            "clew-hook-test-{}-{tag}-{seq}-{nanos}",
            std::process::id()
        ));
        let home = base.join("home");
        let local = base.join("local");
        let roaming = home.join("AppData").join("Roaming");
        fs::create_dir_all(&roaming).expect("create temp home");
        fs::create_dir_all(&local).expect("create temp local");
        Self {
            base,
            home,
            local,
            roaming,
        }
    }

    fn write_profile(&self, content: &str) {
        let dir = self.home.join(".clew").join("profile");
        fs::create_dir_all(&dir).expect("create profile dir");
        fs::write(dir.join("profile.json"), content).expect("write profile.json");
    }

    fn local_clew(&self) -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            self.home
                .join("Library")
                .join("Application Support")
                .join("clew")
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.local.join("clew")
        }
    }

    fn run_hook(&self, args: &[&str], stdin_bytes: &[u8], env_mode: Option<&str>) -> Output {
        self.run_hook_with_panic(args, stdin_bytes, env_mode, None)
    }

    fn run_hook_with_panic(
        &self,
        args: &[&str],
        stdin_bytes: &[u8],
        env_mode: Option<&str>,
        force_panic: Option<&str>,
    ) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew-hook");
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(&self.base)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", &self.roaming)
            .env("CLEW_NO_WINDOW", "1")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match env_mode {
            Some(m) => {
                cmd.env("CLEW_SAFETY_MODE", m);
            }
            None => {
                cmd.env_remove("CLEW_SAFETY_MODE");
            }
        }
        match force_panic {
            Some(p) => {
                cmd.env("CLEW_TEST_HOOK_PANIC", p);
            }
            None => {
                cmd.env_remove("CLEW_TEST_HOOK_PANIC");
            }
        }
        let mut child = cmd.spawn().expect("spawn clew-hook");
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(stdin_bytes);
        }
        child.wait_with_output().expect("wait clew-hook")
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn payload_for_agent(agent: &str, command: &str, cwd: Option<&str>) -> Vec<u8> {
    if agent == "antigravity" {
        let mut root = serde_json::json!({
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": command }
            }
        });
        if let Some(c) = cwd {
            root["cwd"] = Value::String(c.to_string());
        }
        serde_json::to_vec(&root).expect("serialize agy")
    } else {
        let mut root = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": command }
        });
        if let Some(c) = cwd {
            root["cwd"] = Value::String(c.to_string());
        }
        serde_json::to_vec(&root).expect("serialize claude/codex")
    }
}

fn assert_allow_zero_bytes(out: &Output) {
    assert!(out.status.success(), "exit={:?}", out.status);
    assert!(
        out.stdout.is_empty(),
        "통과는 stdout이 0바이트여야 함: {:?}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        out.stderr.is_empty(),
        "정상 통과는 stderr가 비어야 함: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn assert_warn_json(agent: &str, out: &Output, expected_substr: &str) {
    assert!(out.status.success(), "exit={:?}", out.status);
    assert!(out.stderr.is_empty());
    if agent == "antigravity" {
        // VER2-14: Antigravity는 warn 모드에서 `"decision":"allow"`를 출력하지 않는다(0B).
        assert!(
            out.stdout.is_empty(),
            "VER2-14: Antigravity warn은 0B여야 함: {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
    } else {
        let val: Value = serde_json::from_slice(&out.stdout).expect("warn stdout valid json");
        assert_eq!(val["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert!(val["hookSpecificOutput"]
            .get("permissionDecision")
            .is_none());
        let ctx = val["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .expect("additionalContext str");
        assert!(
            ctx.starts_with("경고 모드(실행 허용): ") || ctx.starts_with("경고(실행 허용): "),
            "경고 문구에는 실행 허용 접두어가 있어야 함: {ctx}"
        );
        assert!(ctx.contains(expected_substr), "{ctx}");
    }
}

fn assert_deny_json(agent: &str, out: &Output, expected_substr: &str) {
    assert!(out.status.success(), "exit={:?}", out.status);
    assert!(out.stderr.is_empty());
    let val: Value = serde_json::from_slice(&out.stdout).expect("deny stdout valid json");
    if agent == "antigravity" {
        assert_eq!(val["decision"], "deny");
        let reason = val["reason"].as_str().expect("reason str");
        assert!(reason.contains(expected_substr), "{reason}");
    } else {
        assert_eq!(val["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(val["hookSpecificOutput"]["permissionDecision"], "deny");
        let reason = val["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .expect("permissionDecisionReason str");
        assert!(reason.contains(expected_substr), "{reason}");
    }
}

#[test]
fn matrix_three_agents_times_verdicts_times_three_modes() {
    for (idx, mode) in ["off", "warn", "deny"].iter().enumerate() {
        let th = TempHome::new(&format!("matrix-{idx}"));
        th.write_profile(&format!(
            r#"{{"safety_gate_mode":"{mode}","extras":["token-gate-claude","token-gate-codex","token-gate-antigravity"]}}"#
        ));

        for agent in ["claude", "codex", "antigravity"] {
            // 1) 통과 명령
            let pass_in = payload_for_agent(agent, "git status --short", Some("D:/w/proj"));
            let pass_out = th.run_hook(&[agent, "pre_tool"], &pass_in, None);
            assert_allow_zero_bytes(&pass_out);

            // 2) `warn` 등급 명령 (작업 폴더 밖 깊은 경로 삭제)
            let warn_in =
                payload_for_agent(agent, "rm -rf D:/outside/deep/sub/dir", Some("D:/w/proj"));
            let warn_out = th.run_hook(&[agent, "pre_tool"], &warn_in, None);
            if *mode == "off" {
                assert_allow_zero_bytes(&warn_out);
            } else {
                assert_warn_json(agent, &warn_out, "[clew-guard:rm-recursive-force]");
            }

            // 3) `block` 등급 명령 (비밀 파일 읽기): warn에서는 경고(Antigravity는 0B)+기록, deny에서는 차단+기록
            let block_in = payload_for_agent(agent, "cat .env", Some("D:/w/proj"));
            let block_out = th.run_hook(&[agent, "pre_tool"], &block_in, None);
            match *mode {
                "off" => assert_allow_zero_bytes(&block_out),
                "warn" => {
                    assert_warn_json(agent, &block_out, "[clew-guard:secret-read]");
                    assert!(
                        th.local_clew()
                            .join(format!("safety_warns.{agent}.jsonl"))
                            .is_file(),
                        "{agent} warn 모드에서 safety_warns 기록이 남아야 함"
                    );
                }
                "deny" => assert_deny_json(agent, &block_out, "[clew-guard:secret-read]"),
                _ => unreachable!(),
            }

            // 4) 합치기 우선순위: safety 차단 > token_gate 차단 > safety 경고
            let both_in = payload_for_agent(agent, "cat .env && sleep 60", Some("D:/w/proj"));
            let both_out = th.run_hook(&[agent, "pre_tool"], &both_in, None);
            if *mode == "deny" {
                assert_deny_json(agent, &both_out, "[clew-guard:secret-read]");
            } else {
                assert_deny_json(agent, &both_out, "토큰 절약 관문: 60초 sleep은 막는다.");
            }
        }
    }
}

#[test]
fn pre_tool_runs_safety_deny_by_default_even_without_token_gate_extra() {
    let th = TempHome::new("default-safety");
    th.write_profile(r#"{"extras":[]}"#);

    for agent in ["claude", "codex", "antigravity"] {
        let reset_in = payload_for_agent(agent, "git reset --hard HEAD~1", Some("D:/w/proj"));
        let out = th.run_hook(&[agent, "pre_tool"], &reset_in, None);
        assert_deny_json(agent, &out, "[clew-guard:git-reset-hard]");

        let warn_file = th.local_clew().join(format!("safety_warns.{agent}.jsonl"));
        let content = fs::read_to_string(&warn_file).expect("safety_warns.jsonl 기록");
        let rec: Value = serde_json::from_str(content.lines().next().unwrap()).unwrap();
        assert_eq!(rec["v"], 1);
        assert_eq!(rec["agent"], agent);
        assert_eq!(rec["verdict"], "ask");
        assert_eq!(rec["rule_id"], "git-reset-hard");
        assert_eq!(rec["mode"], "deny");

        // token-gate는 extras에 없으므로 sleep 60은 차단되지 않아야 한다.
        let sleep_in = payload_for_agent(agent, "sleep 60", Some("D:/w/proj"));
        let sleep_out = th.run_hook(&[agent, "pre_tool"], &sleep_in, None);
        assert_allow_zero_bytes(&sleep_out);
    }
}

#[test]
fn handles_malformed_oversized_non_shell_and_unknown_invocations_with_exit_zero() {
    let th = TempHome::new("edges");
    th.write_profile(r#"{"safety_gate_mode":"deny"}"#);

    // 모르는 에이전트 · 빈 이벤트 · 인자 부족
    for args in [
        &["unknown", "pre_tool"][..],
        &["claude", "PostToolUse"][..],
        &["claude", "post_tool"][..],
        &["claude"][..],
        &[][..],
    ] {
        let out = th.run_hook(args, b"{broken", None);
        assert_allow_zero_bytes(&out);
    }

    // 깨진 JSON · 빈 stdin · 잘못된 UTF-8 → deny 모드에서는 차단(deny JSON) + hook_errors 기록 + 종료 코드 0 (PLAN_v2.md 5.5절 · P4)
    for bad in [
        &b""[..],
        &b"   "[..],
        &b"{not json"[..],
        &b"\xff\xfe\xfd"[..],
    ] {
        let out = th.run_hook(&["claude", "pre_tool"], bad, None);
        assert_deny_json("claude", &out, "[clew-guard:input-error]");
    }
    let err_log = fs::read_to_string(th.local_clew().join("hook_errors.claude.jsonl"))
        .expect("hook_errors 기록");
    assert!(err_log.lines().count() >= 4);

    // 비-셸 도구는 통과(0B), 셸 도구의 비문자열 command는 deny 모드에서 차단 + hook_errors 기록
    let write_out = th.run_hook(
        &["claude", "pre_tool"],
        br#"{"tool_name":"Write","tool_input":{"file_path":".env","content":"x"}}"#,
        None,
    );
    assert_allow_zero_bytes(&write_out);
    for bad_shell in [
        br#"{"tool_name":"Bash","tool_input":{"command":123}}"#.as_slice(),
        br#"{"tool_name":"Bash","tool_input":{"command":["cat",".env"]}}"#.as_slice(),
    ] {
        let out = th.run_hook(&["claude", "pre_tool"], bad_shell, None);
        assert_deny_json("claude", &out, "[clew-guard:input-error]");
    }
    let agy_view = th.run_hook(
        &["antigravity", "pre_tool"],
        br#"{"toolCall":{"name":"view_file","args":{"Path":".env"}}}"#,
        None,
    );
    assert_allow_zero_bytes(&agy_view);
    let agy_bad_shell = th.run_hook(
        &["antigravity", "pre_tool"],
        br#"{"toolCall":{"name":"run_command","args":{"CommandLine":999}}}"#,
        None,
    );
    assert_deny_json("antigravity", &agy_bad_shell, "[clew-guard:input-error]");

    // UTF-8 BOM 입력 정상 처리
    let mut bom_payload = vec![0xef, 0xbb, 0xbf];
    bom_payload.extend_from_slice(&payload_for_agent("claude", "cat .env", None));
    let bom_out = th.run_hook(&["claude", "pre_tool"], &bom_payload, None);
    assert_deny_json("claude", &bom_out, "[clew-guard:secret-read]");

    // 1MB 초과 3갈래: 셸 도구(too-large 차단), 비-셸 도구(통과 0B), 도구 미상 깨진 입력(deny 모드 input-error 차단 + hook_errors)
    let pad = "x".repeat(1024 * 1024 + 64);
    let over_shell = format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"{pad}"}}}}"#);
    let over_shell_out = th.run_hook(&["claude", "pre_tool"], over_shell.as_bytes(), None);
    assert_deny_json("claude", &over_shell_out, "[clew-guard:too-large]");

    let over_write = format!(r#"{{"tool_name":"Write","tool_input":{{"content":"{pad}"}}}}"#);
    let over_write_out = th.run_hook(&["claude", "pre_tool"], over_write.as_bytes(), None);
    assert_allow_zero_bytes(&over_write_out);

    let over_unknown = pad.into_bytes();
    let over_unknown_out = th.run_hook(&["claude", "pre_tool"], &over_unknown, None);
    assert_deny_json("claude", &over_unknown_out, "[clew-guard:input-error]");
}

#[test]
fn mode_file_missing_corrupt_unknown_and_env_direction_in_temp_home() {
    let secret_in = payload_for_agent("claude", "cat .env", Some("D:/w/proj"));

    // 1) 파일 없음 → default_mode (deny, V5-16)
    let th_missing = TempHome::new("mode-missing");
    assert!(!Path::new(&th_missing.home).join(".clew").exists());
    let out_missing = th_missing.run_hook(&["claude", "pre_tool"], &secret_in, None);
    assert_deny_json("claude", &out_missing, "[clew-guard:secret-read]");

    // 2) 깨진 파일 → default_mode (deny, V5-16)
    let th_corrupt = TempHome::new("mode-corrupt");
    th_corrupt.write_profile("{not-valid-json");
    let out_corrupt = th_corrupt.run_hook(&["claude", "pre_tool"], &secret_in, None);
    assert_deny_json("claude", &out_corrupt, "[clew-guard:secret-read]");

    // 3) 모르는 값 → default_mode (deny, V5-16)
    let th_unknown = TempHome::new("mode-unknown");
    th_unknown.write_profile(r#"{"safety_gate_mode":"paranoid"}"#);
    let out_unknown = th_unknown.run_hook(&["claude", "pre_tool"], &secret_in, None);
    assert_deny_json("claude", &out_unknown, "[clew-guard:secret-read]");

    // 4) 명시 warn 설정 후 환경 변수로 올림 (warn → deny)
    let th_warn = TempHome::new("mode-warn-raise");
    th_warn.write_profile(r#"{"safety_gate_mode":"warn"}"#);
    let out_warn = th_warn.run_hook(&["claude", "pre_tool"], &secret_in, None);
    assert_warn_json("claude", &out_warn, "[clew-guard:secret-read]");
    let out_raised = th_warn.run_hook(&["claude", "pre_tool"], &secret_in, Some("deny"));
    assert_deny_json("claude", &out_raised, "[clew-guard:secret-read]");

    // 5) 환경 변수로 내림 (deny → off/warn 무시)
    let th_deny = TempHome::new("mode-deny");
    th_deny.write_profile(r#"{"safety_gate_mode":"deny"}"#);
    let out_lowered = th_deny.run_hook(&["claude", "pre_tool"], &secret_in, Some("off"));
    assert_deny_json("claude", &out_lowered, "[clew-guard:secret-read]");
}

#[test]
fn non_guard_panic_fails_open_with_error_log_while_safety_panic_is_closed() {
    let th = TempHome::new("panic-policy");
    th.write_profile(r#"{"safety_gate_mode":"deny","extras":["token-gate-claude"]}"#);

    // token_gate(open)가 panic해도 안전 명령은 통과(0B)하고 hook_errors에만 기록된다.
    let safe_in = payload_for_agent("claude", "sleep 60", Some("D:/w/proj"));
    let tg_panic =
        th.run_hook_with_panic(&["claude", "pre_tool"], &safe_in, None, Some("token_gate"));
    assert_allow_zero_bytes(&tg_panic);

    let err_log = fs::read_to_string(th.local_clew().join("hook_errors.claude.jsonl"))
        .expect("token_gate panic hook_errors");
    assert!(err_log.contains("\"handler\":\"token_gate\""));
    assert!(err_log.contains("\"error\":\"PanicError\""));

    // safety(closed)가 panic하면 deny 모드에서는 차단 응답을 내야 한다.
    let ok_in = payload_for_agent("claude", "echo ok", Some("D:/w/proj"));
    let safety_panic =
        th.run_hook_with_panic(&["claude", "pre_tool"], &ok_in, None, Some("safety"));
    assert_deny_json("claude", &safety_panic, "[clew-guard:internal-error]");
}

#[test]
fn open_stdin_pipe_times_out_cleanly_with_exit_zero_and_logs_hook_error() {
    let th = TempHome::new("stdin-timeout");
    th.write_profile(r#"{"safety_gate_mode":"deny"}"#);

    let exe = env!("CARGO_BIN_EXE_clew-hook");
    let mut child = Command::new(exe)
        .args(["claude", "pre_tool"])
        .current_dir(&th.base)
        .env("HOME", &th.home)
        .env("USERPROFILE", &th.home)
        .env("XDG_CONFIG_HOME", &th.home)
        .env("LOCALAPPDATA", &th.local)
        .env("XDG_DATA_HOME", &th.local)
        .env("APPDATA", &th.roaming)
        .env("CLEW_NO_WINDOW", "1")
        .env("CLEW_TEST_STDIN_TIMEOUT_MS", "60")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn clew-hook with open stdin");

    // stdin 핸들을 닫지 않은 채 기다려도 CLEW_TEST_STDIN_TIMEOUT_MS 안에 스스로 종료(0)해야 한다.
    let held_stdin = child.stdin.take().expect("piped stdin");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let status = loop {
        if let Some(st) = child.try_wait().expect("try_wait") {
            break st;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "stdin이 닫히지 않았을 때 clew-hook이 타임아웃 안에 종료하지 않음"
        );
        std::thread::sleep(std::time::Duration::from_millis(15));
    };
    drop(held_stdin);
    let out = child.wait_with_output().expect("collect stdout/stderr");
    assert!(status.success() && out.status.success(), "exit={status:?}");
    assert_deny_json("claude", &out, "[clew-guard:input-error]");

    let err_log = fs::read_to_string(th.local_clew().join("hook_errors.claude.jsonl"))
        .expect("stdin timeout hook_errors");
    assert!(err_log.contains("\"error\":\"TimeoutError\""), "{err_log}");
}
