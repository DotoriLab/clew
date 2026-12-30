use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

const TOKEN_GATE_CORPUS: &str = include_str!("../../../tests/contract/token_gate_corpus.json");
static COUNTER: AtomicU64 = AtomicU64::new(0);

struct IsolatedHome {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
}

impl IsolatedHome {
    fn new() -> Self {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base =
            std::env::temp_dir().join(format!("clew-hook-tg-{}-{seq}-{nanos}", std::process::id()));
        let home = base.join("home");
        let local = base.join("local");
        let roaming = home.join("AppData").join("Roaming");
        let profile_dir = home.join(".clew").join("profile");
        fs::create_dir_all(&roaming).expect("roaming");
        fs::create_dir_all(&local).expect("local");
        fs::create_dir_all(&profile_dir).expect("profile");
        // safety 간섭 없이 token_gate 판정만 대조하도록 off로 둔다.
        fs::write(
            profile_dir.join("profile.json"),
            r#"{"safety_gate_mode":"off","extras":["token-gate-claude","token-gate-codex","token-gate-antigravity"]}"#,
        )
        .expect("write profile");
        Self {
            base,
            home,
            local,
            roaming,
        }
    }

    fn run(&self, agent: &str, payload: &Value) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew-hook");
        let bytes = serde_json::to_vec(payload).expect("json vec");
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
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("CLEW_SAFETY_MODE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(&bytes);
        }
        child.wait_with_output().expect("wait")
    }
}

impl Drop for IsolatedHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn extract_deny_reason(agent: &str, out: &Output) -> Option<String> {
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    if out.stdout.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    if agent == "antigravity" {
        assert_eq!(val["decision"], "deny");
        Some(val["reason"].as_str().expect("reason").to_string())
    } else {
        assert_eq!(val["hookSpecificOutput"]["permissionDecision"], "deny");
        Some(
            val["hookSpecificOutput"]["permissionDecisionReason"]
                .as_str()
                .expect("reason")
                .to_string(),
        )
    }
}

fn classify(reason: Option<&str>) -> &'static str {
    match reason {
        None => "allow",
        Some(r) if r.contains("워커 모델") => "deny_worker_model",
        Some(r) if r.contains("모델") => "deny_model",
        Some(_) => "deny_sleep",
    }
}

#[test]
fn cli_binary_matches_token_gate_corpus_and_bypass_lists() {
    let env_home = IsolatedHome::new();
    let doc: Value = serde_json::from_str(TOKEN_GATE_CORPUS).expect("corpus");
    for case in doc["cases"].as_array().expect("cases") {
        let id = case["id"].as_str().unwrap();
        let agent = case["agent"].as_str().unwrap();
        let expect = case["expect"].as_str().unwrap();
        let out = env_home.run(agent, &case["input"]);
        let reason = extract_deny_reason(agent, &out);
        assert_eq!(classify(reason.as_deref()), expect, "{id}: {reason:?}");
    }

    let deny_sleep = [
        r#"bash -lc "sleep 60""#,
        "sh -c 'sleep 60'",
        r#"pwsh -Command "Start-Sleep 45""#,
        "timeout 120 sleep 60",
        "time sleep 60",
        "env sleep 60",
        "FOO=1 sleep 60",
        "nohup sleep 60",
        "/bin/sleep 60",
        "{ sleep 60; }",
        "`sleep 60`",
        "! sleep 60",
        "sleep 20 20",
        "sleep 20 && sleep 20",
        "sleep .5m",
        "sleep +60",
        "sleep -- 60",
        "sleep infinity",
        "sleep 1e2",
        "sleep -Seconds 60",
        "sleep -Milliseconds 40000",
        "Start-Sleep -Seconds:60",
        "Start-Sleep -Sec 60",
        "Start-Sleep -m 40000",
        "Start-Sleep -Milliseconds:40000",
        "timeout /t 60",
        "sleep 30",
        "sleep 0.5m",
        "sleep 1d",
        "Start-Sleep -s 30",
        "Start-Sleep -ms 40000",
        "echo a; sleep 60",
        "echo a | sleep 60",
        "echo a\nsleep 60",
        "if true; then sleep 60; fi",
        "if false; then echo a; else sleep 60; fi",
        "(sleep 60)",
        "sleep 5 && sleep 60",
        "echo $(sleep 60)",
        "cat <<EOF\nx\nEOF\nsleep 60",
    ];
    for cmd in deny_sleep {
        let payload = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": cmd }
        });
        let out = env_home.run("claude", &payload);
        assert!(
            extract_deny_reason("claude", &out).is_some(),
            "차단되어야 함: {cmd}"
        );
    }

    let pass_sleep = [
        "sleep 5",
        "sleep 0.5",
        "sleep 29.9",
        "Start-Sleep -Milliseconds 29999",
        "sleep $N",
        "echo sleep 60",
        r#"grep "sleep 60" f"#,
        r#"git commit -m "sleep 60""#,
        r#"git commit -m "fix timeout (sleep 60)""#,
        "git commit -m \"fix bug\nsleep 60 removed\"",
        r#"echo "(sleep 60)""#,
        "cat << 'EOF' > notes.md\nsleep 60\nEOF",
        "echo ok # (sleep 60)",
        "echo ok #; sleep 60",
        "# do sleep 60 later\necho ok",
        r#"python -c "assert decide('a; sleep 60')\""#,
        r#"bash -c 'echo "a; sleep 60"'"#,
        "timeout 120 echo hi",
        "sleep 60 &",
        "(sleep 60 && notify) &",
        "a; sleep 60 &",
        "sleep 60 && x &",
        "timeout 5 sleep 100",
    ];
    for cmd in pass_sleep {
        let payload = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": cmd }
        });
        let out = env_home.run("claude", &payload);
        assert_eq!(
            extract_deny_reason("claude", &out),
            None,
            "통과되어야 함: {cmd}"
        );
    }

    let worker = "orca orchestration worker-start ";
    let deny_worker = [
        format!("{worker}--model claude-fable-5-2"),
        format!("{worker}--model=fable"),
        format!(r#"{worker}--model "fable""#),
        format!("{worker}--model 'FABLE'"),
        format!("{worker}--model=CLAUDE-FABLE-5-2"),
        format!("{worker}--model='Claude-Fable-5-2'"),
        format!("{worker}--spec 'do not use --model sonnet' --model claude-fable-5-2"),
        format!("{worker}--model sonnet && {worker}--model fable"),
        format!("{worker}--MODEL claude-fable-5-2"),
        "orca orchestration WORKER-START --model claude-fable-5-2".to_string(),
        format!(r#"{worker}--model "cl""aude-fable""#),
        format!("{worker}--model anthropic:claude-fable-5-2"),
        format!(r#"bash -c "{worker}--model fable""#),
    ];
    for cmd in deny_worker {
        let payload = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": cmd }
        });
        let out = env_home.run("claude", &payload);
        let reason = extract_deny_reason("claude", &out).unwrap_or_default();
        assert!(reason.contains("워커 모델 fable"), "{cmd} -> {reason}");
    }
}

#[test]
fn powershell_blocks_do_not_disable_token_gate() {
    let env_home = IsolatedHome::new();
    let ps_cases = [
        ("if ($true) { Start-Sleep 60 }", "deny_sleep"),
        ("while ($true) { Start-Sleep -Seconds 60 }", "deny_sleep"),
        ("foreach ($i in 1..3) { Start-Sleep 60 }", "deny_sleep"),
        ("& { Start-Sleep 60 }", "deny_sleep"),
        ("Start-Sleep 60; if ($x) { echo 1 }", "deny_sleep"),
        (
            "if ($x) { orca worker-start --model fable }",
            "deny_worker_model",
        ),
    ];

    for (cmd, expected) in ps_cases {
        // 1) Claude PowerShell 도구 (`Shell::PowerShell`)
        let claude_ps = serde_json::json!({
            "tool_name": "PowerShell",
            "tool_input": { "command": cmd }
        });
        let out_ps = env_home.run("claude", &claude_ps);
        let reason_ps = extract_deny_reason("claude", &out_ps);
        assert_eq!(
            classify(reason_ps.as_deref()),
            expected,
            "Claude PowerShell 차단 누락 ({cmd}): {reason_ps:?}"
        );

        // 2) Antigravity run_command (`Shell::Unknown` 폴백)
        let agy = serde_json::json!({
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": cmd }
            }
        });
        let out_agy = env_home.run("antigravity", &agy);
        let reason_agy = extract_deny_reason("antigravity", &out_agy);
        assert_eq!(
            classify(reason_agy.as_deref()),
            expected,
            "Antigravity Unknown 폴백 차단 누락 ({cmd}): {reason_agy:?}"
        );
    }

    for pass_cmd in [
        "if ($true) { Start-Sleep 5 }",
        "if ($x) { orca worker-start --model sonnet }",
        r#"Write-Output "if ($true) { Start-Sleep 60 }""#,
    ] {
        let claude_ps = serde_json::json!({
            "tool_name": "PowerShell",
            "tool_input": { "command": pass_cmd }
        });
        let out = env_home.run("claude", &claude_ps);
        assert_eq!(
            extract_deny_reason("claude", &out),
            None,
            "통과되어야 함: {pass_cmd}"
        );
    }
}
