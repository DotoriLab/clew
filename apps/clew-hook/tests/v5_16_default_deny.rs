#![forbid(unsafe_code)]
//! V5-16 회귀 시험: `safety.json` 기본 `deny` 전환(`mode × verdict` `deny` 칸) 및
//! 강제 오류 주입(`CLEW_TEST_HOOK_PANIC=safety`) 시 `deny` 차단 / `warn` 통과+기록 검증.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::Value;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn resolve_os_temp_root() -> PathBuf {
    real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir)
}

struct HookSandbox {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
}

impl HookSandbox {
    fn new(tag: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let base = resolve_os_temp_root()
            .join(format!("clew-hook-v5-16-{}-{tag}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let local = base.join("local");
        let roaming = home.join("AppData").join("Roaming");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&local).unwrap();
        Self {
            base,
            home,
            local,
            roaming,
        }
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

    fn write_profile(&self, json_text: &str) {
        let dir = self.home.join(".clew").join("profile");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("profile.json"), json_text).unwrap();
    }

    fn run(&self, agent: &str, command: &str, force_panic: Option<&str>) -> Output {
        let payload = if agent == "antigravity" {
            serde_json::json!({
                "cwd": "D:/w/proj",
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": command }
                }
            })
        } else {
            serde_json::json!({
                "cwd": "D:/w/proj",
                "tool_name": "Bash",
                "tool_input": { "command": command }
            })
        };
        let bytes = serde_json::to_vec(&payload).unwrap();
        self.run_raw(agent, &bytes, force_panic)
    }

    fn run_raw(&self, agent: &str, stdin_bytes: &[u8], force_panic: Option<&str>) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew-hook");
        let mut cmd = Command::new(exe);
        cmd.args([agent, "pre_tool"])
            .current_dir(&self.base)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", &self.roaming)
            .env("CLEW_NO_WINDOW", "1")
            .env_remove("CLEW_SAFETY_MODE")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(target) = force_panic {
            cmd.env("CLEW_TEST_HOOK_PANIC", target);
        } else {
            cmd.env_remove("CLEW_TEST_HOOK_PANIC");
        }
        let mut child = cmd.spawn().unwrap();
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(stdin_bytes);
        }
        child.wait_with_output().unwrap()
    }

    fn run_open_stdin_timeout(&self, agent: &str) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew-hook");
        let mut child = Command::new(exe)
            .args([agent, "pre_tool"])
            .current_dir(&self.base)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", &self.roaming)
            .env("CLEW_NO_WINDOW", "1")
            .env("CLEW_TEST_STDIN_TIMEOUT_MS", "50")
            .env_remove("CLEW_SAFETY_MODE")
            .env_remove("CLEW_TEST_HOOK_PANIC")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let held = child.stdin.take().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while child.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < deadline, "stdin timeout hang");
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        drop(held);
        child.wait_with_output().unwrap()
    }
}

impl Drop for HookSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn assert_blocked(agent: &str, out: &Output, needle: &str) -> String {
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&out.stdout).expect("deny json");
    let reason = if agent == "antigravity" {
        assert_eq!(parsed["decision"], "deny");
        parsed["reason"].as_str().unwrap().to_string()
    } else {
        let hso = &parsed["hookSpecificOutput"];
        assert_eq!(hso["hookEventName"], "PreToolUse");
        assert_eq!(hso["permissionDecision"], "deny");
        hso["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(
        reason.contains(needle),
        "reason={reason}, expected={needle}"
    );
    reason
}

#[test]
fn v5_16_default_deny_covers_all_four_verdict_cells_across_three_agents() {
    let sb = HookSandbox::new("matrix");

    for agent in ["claude", "codex", "antigravity"] {
        // 1) Allow -> 0B 통과
        let allow_out = sb.run(agent, "git status", None);
        assert!(allow_out.status.success());
        assert!(allow_out.stdout.is_empty());

        // 2) Warn -> 통과(Claude/Codex는 경고 컨텍스트, Antigravity는 0B) + safety_warns 기록
        let warn_out = sb.run(agent, "rm -rf D:/other/deep/sub/folder", None);
        assert!(warn_out.status.success());
        if agent == "antigravity" {
            assert!(warn_out.stdout.is_empty());
        } else {
            let parsed: Value = serde_json::from_slice(&warn_out.stdout).unwrap();
            let ctx = parsed["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap();
            assert!(ctx.starts_with("경고(실행 허용): "));
            assert!(ctx.contains("[clew-guard:rm-recursive-force]"));
        }

        // 3) Ask -> 차단 + 1회 허용 안내 부착
        let ask_out = sb.run(agent, "git reset --hard HEAD~1", None);
        let ask_reason = assert_blocked(agent, &ask_out, "[clew-guard:git-reset-hard]");
        assert!(ask_reason.contains("clew _allow-once --rule git-reset-hard"));

        // 4) Block -> 차단 + 1회 허용 안내 미부착
        let blk_out = sb.run(agent, "cat .env", None);
        let blk_reason = assert_blocked(agent, &blk_out, "[clew-guard:secret-read]");
        assert!(!blk_reason.contains("_allow-once"));
    }
}

#[test]
fn v5_16_forced_safety_error_blocks_in_deny_and_passes_with_log_in_warn() {
    // 1) 기본 deny 모드에서 safety 강제 오류 주입 -> 3대 에이전트 모두 차단 + hook_errors/safety_warns 기록
    let sb_deny = HookSandbox::new("err-deny");
    for agent in ["claude", "codex", "antigravity"] {
        let out = sb_deny.run(agent, "echo safe", Some("safety"));
        let reason = assert_blocked(agent, &out, "[clew-guard:internal-error]");
        assert!(!reason.contains("_allow-once"));

        let err_log = fs::read_to_string(
            sb_deny
                .local_clew()
                .join(format!("hook_errors.{agent}.jsonl")),
        )
        .unwrap();
        assert!(err_log.contains("\"handler\":\"safety\""));
        assert!(err_log.contains("\"error\":\"PanicError\""));

        let warn_log = fs::read_to_string(
            sb_deny
                .local_clew()
                .join(format!("safety_warns.{agent}.jsonl")),
        )
        .unwrap();
        assert!(warn_log.contains("\"rule_id\":\"internal-error\""));
        assert!(warn_log.contains("\"mode\":\"deny\""));
    }

    // 2) warn 모드에서 safety 강제 오류 주입 -> 차단하지 않고 통과(경고 컨텍스트 또는 0B) + 오류 기록
    let sb_warn = HookSandbox::new("err-warn");
    sb_warn.write_profile(r#"{"safety_gate_mode":"warn"}"#);
    for agent in ["claude", "codex", "antigravity"] {
        let out = sb_warn.run(agent, "echo safe", Some("safety"));
        assert!(out.status.success());
        if agent == "antigravity" {
            assert!(out.stdout.is_empty());
        } else {
            let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert!(parsed["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none());
            let ctx = parsed["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap();
            assert!(ctx.contains("경고 모드(실행 허용): [clew-guard:internal-error]"));
        }

        let err_log = fs::read_to_string(
            sb_warn
                .local_clew()
                .join(format!("hook_errors.{agent}.jsonl")),
        )
        .unwrap();
        assert!(err_log.contains("\"handler\":\"safety\""));
        assert!(err_log.contains("\"error\":\"PanicError\""));
    }
}

#[test]
fn review_k_non_string_shell_command_broken_json_and_stdin_read_error_block_in_deny_and_pass_in_warn(
) {
    // 1) deny 모드: (a) 셸 도구 비문자열 command, (b) 깨진/잘린 JSON, (c) stdin 읽기 실패 모두 차단 + hook_errors 기록
    let sb_deny = HookSandbox::new("rev-k-deny");
    for (agent, bad_shell) in [
        (
            "claude",
            br#"{"tool_name":"Bash","tool_input":{"command":["cat",".env"]}}"#.as_slice(),
        ),
        (
            "codex",
            br#"{"tool_name":"PowerShell","tool_input":{"command":123}}"#.as_slice(),
        ),
        (
            "antigravity",
            br#"{"toolCall":{"name":"run_command","args":{"CommandLine":["cat",".env"]}}}"#
                .as_slice(),
        ),
    ] {
        let out_non_str = sb_deny.run_raw(agent, bad_shell, None);
        let r1 = assert_blocked(agent, &out_non_str, "[clew-guard:input-error]");
        assert!(!r1.contains("_allow-once"));

        let out_trunc = sb_deny.run_raw(agent, br#"{"tool_name":"Bash","tool_input":"#, None);
        assert_blocked(agent, &out_trunc, "[clew-guard:input-error]");

        let out_timeout = sb_deny.run_open_stdin_timeout(agent);
        assert_blocked(agent, &out_timeout, "[clew-guard:input-error]");

        let err_log = fs::read_to_string(
            sb_deny
                .local_clew()
                .join(format!("hook_errors.{agent}.jsonl")),
        )
        .unwrap();
        assert!(err_log.contains("\"error\":\"ValueError\""), "{err_log}");
        assert!(
            err_log.contains("\"error\":\"JSONDecodeError\""),
            "{err_log}"
        );
        assert!(err_log.contains("\"error\":\"TimeoutError\""), "{err_log}");
    }

    // 2) warn 모드: 위 3가지 입력 해석 실패 모두 기존대로 통과(0B) + hook_errors 기록
    let sb_warn = HookSandbox::new("rev-k-warn");
    sb_warn.write_profile(r#"{"safety_gate_mode":"warn"}"#);
    for (agent, bad_shell) in [
        (
            "claude",
            br#"{"tool_name":"Bash","tool_input":{"command":["cat",".env"]}}"#.as_slice(),
        ),
        (
            "codex",
            br#"{"tool_name":"PowerShell","tool_input":{"command":123}}"#.as_slice(),
        ),
        (
            "antigravity",
            br#"{"toolCall":{"name":"run_command","args":{"CommandLine":123}}}"#.as_slice(),
        ),
    ] {
        for out in [
            sb_warn.run_raw(agent, bad_shell, None),
            sb_warn.run_raw(agent, br#"{"tool_name":"Bash","tool_input":"#, None),
            sb_warn.run_open_stdin_timeout(agent),
        ] {
            assert!(out.status.success());
            assert!(
                out.stdout.is_empty(),
                "warn 모드 입력 오류는 0B 통과여야 함"
            );
            assert!(out.stderr.is_empty());
        }
        let err_log = fs::read_to_string(
            sb_warn
                .local_clew()
                .join(format!("hook_errors.{agent}.jsonl")),
        )
        .unwrap();
        assert!(err_log.contains("\"error\":\"ValueError\""), "{err_log}");
        assert!(
            err_log.contains("\"error\":\"JSONDecodeError\""),
            "{err_log}"
        );
        assert!(err_log.contains("\"error\":\"TimeoutError\""), "{err_log}");
    }
}
