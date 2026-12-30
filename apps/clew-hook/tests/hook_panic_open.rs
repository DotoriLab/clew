#![forbid(unsafe_code)]
//! V3-03 · V7-02 핸들러별 오류 정책(open 8종 vs closed 1종) 순수 Rust E2E 회귀 시험 (`test_hook_panic_open.py` 이관).
//!
//! 임시 HOME에서만 활성되는 `CLEW_TEST_HOOK_PANIC`으로 각 핸들러에 강제 panic을 주입해:
//! 1. 비가드 핸들러 8종(`signal`/`turn_start`, `notice`, `session_length`, `token_gate`, `reply_guard`,
//!    `verify_gate`, `compact_handoff`, `project_rules`)이 `warn`·`deny` 모드 모두에서
//!    종료 코드 0 · stderr 0B로 열림 통과하고 `hook_errors.claude.jsonl`에 `PanicError`를 남기며
//!    같은 이벤트의 형제 핸들러 결과를 보존하는지 검증한다.
//! 2. 가드 핸들러 `safety`(`closed`)가 panic 시 `warn` 모드에서는 경고(Antigravity는 VER2-14 0B + 기록),
//!    `deny` 모드에서는 차단 JSON을 돌려주는지 검증한다.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use clew_agents::project_rules_dir_at;
use clew_contracts::sha256_hex;
use clew_kernel::paths::is_temp_home_for;
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

struct PanicSandbox {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    work: PathBuf,
}

impl PanicSandbox {
    fn new(tag: &str) -> Self {
        let root = real_account_home()
            .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let base = root.join(format!("clew-hook-panic-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let local = base.join("local");
        let work = base.join("work");
        for d in [&home, &local, &work] {
            fs::create_dir_all(d).unwrap();
        }
        assert!(
            is_temp_home_for(&home, &[&home]),
            "임시 HOME 판정 실패: {}",
            home.display()
        );
        Self {
            base,
            home,
            local,
            work,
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

    fn write_profile(&self, mode: &str, extras: &[&str]) {
        let prof_dir = self.home.join(".clew").join("profile");
        fs::create_dir_all(&prof_dir).unwrap();
        fs::write(
            prof_dir.join("profile.json"),
            json!({
                "language": "ko",
                "agents": ["claude", "codex", "antigravity"],
                "safety_gate_mode": mode,
                "extras": extras,
            })
            .to_string(),
        )
        .unwrap();
    }

    fn enable_signal_collection(&self) {
        let lc = self.local_clew();
        fs::create_dir_all(&lc).unwrap();
        fs::write(
            lc.join("state.json"),
            json!({
                "salt": "0123456789abcdef0123456789abcdef",
                "pause": false,
                "consent": {"value": "yes", "at": "2026-01-01T00:00:00Z"},
            })
            .to_string(),
        )
        .unwrap();
    }

    fn seed_pending_proposal(&self) {
        let q_dir = self.home.join(".clew").join("pending");
        fs::create_dir_all(&q_dir).unwrap();
        let pid = "20260104T120000Z-a1b2c3";
        fs::write(
            q_dir.join(format!("{pid}.json")),
            json!({
                "v": 1,
                "id": pid,
                "created": "2026-01-04T12:00:00Z",
                "agent": "claude",
                "kind": "append",
                "summary": "테스트 제안",
                "preview": "+ 새 규칙",
                "payload": {
                    "op": "append",
                    "target": format!("rules/{pid}.md"),
                    "text": "항상 단위 시험을 먼저 실행한다.",
                },
            })
            .to_string(),
        )
        .unwrap();
    }

    fn run_hook(&self, agent: &str, event: &str, payload: &Value, panic_handler: &str) -> Output {
        let hook_exe = env!("CARGO_BIN_EXE_clew-hook");
        let mut child = Command::new(hook_exe)
            .args([agent, event])
            .current_dir(&self.work)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", self.home.join("AppData").join("Roaming"))
            .env("CLEW_NO_WINDOW", "1")
            .env("CLEW_TEST_NOW", "2026-01-05T00:00:00Z")
            .env("CLEW_TEST_HOOK_PANIC", panic_handler)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("CLEW_SAFETY_MODE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("clew-hook 실행");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn read_logged_panic_handlers(&self, agent: &str) -> BTreeSet<String> {
        let path = self.local_clew().join(format!("hook_errors.{agent}.jsonl"));
        let Ok(raw) = fs::read_to_string(path) else {
            return BTreeSet::new();
        };
        raw.lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["error"] == "PanicError")
            .filter_map(|v| v["handler"].as_str().map(str::to_owned))
            .collect()
    }
}

impl Drop for PanicSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn all_eight_non_guard_handlers_fail_open_on_panic_and_preserve_siblings() {
    let sb = PanicSandbox::new("open8");
    let all_extras = [
        "token-gate-claude",
        "session-length-claude",
        "reply-guard",
        "verify-gate",
        "compact-handoff",
        "project-rules",
    ];
    sb.enable_signal_collection();
    sb.seed_pending_proposal();

    fs::write(sb.work.join("HANDOFF.compact.md"), "컴팩트 인계 데이터").unwrap();
    let rules_dir = project_rules_dir_at(&sb.local_clew(), &sb.work).unwrap();
    fs::create_dir_all(&rules_dir).unwrap();
    let rule_bytes = "프로젝트 전용 규칙 본문.\n".as_bytes();
    fs::write(rules_dir.join("01-local.md"), rule_bytes).unwrap();
    fs::write(
        rules_dir.join(".approved.json"),
        json!({"01-local": sha256_hex(rule_bytes)}).to_string(),
    )
    .unwrap();

    let transcript = sb.work.join("t.jsonl");
    fs::write(&transcript, vec![b'x'; 1_800_000]).unwrap();

    for mode in ["warn", "deny"] {
        sb.write_profile(mode, &all_extras);

        // 1) token_gate panic: 안전 명령은 0B 통과하고, deny 모드의 safety 차단은 그대로 보존된다.
        let safe_res = sb.run_hook(
            "claude",
            "pre_tool",
            &json!({"tool_name": "Bash", "tool_input": {"command": "sleep 60"}}),
            "token_gate",
        );
        assert!(safe_res.status.success());
        assert!(safe_res.stderr.is_empty());
        assert!(safe_res.stdout.is_empty());

        if mode == "deny" {
            let guard_res = sb.run_hook(
                "claude",
                "pre_tool",
                &json!({"tool_name": "Bash", "tool_input": {"command": "cat .env && sleep 60"}}),
                "token_gate",
            );
            assert!(guard_res.status.success());
            assert!(guard_res.stderr.is_empty());
            let parsed: Value = serde_json::from_slice(&guard_res.stdout).unwrap();
            assert_eq!(parsed["hookSpecificOutput"]["permissionDecision"], "deny");
        }

        // 2) signal / notice / session_length panic (user_prompt_submit)
        for h_name in ["signal", "notice", "session_length"] {
            let _ = fs::remove_file(sb.local_clew().join("notified.claude.json"));
            let res = sb.run_hook(
                "claude",
                "user_prompt_submit",
                &json!({
                    "cwd": sb.work.to_string_lossy(),
                    "transcript_path": transcript.to_string_lossy(),
                    "session_id": format!("s-{mode}-{h_name}"),
                }),
                h_name,
            );
            assert!(res.status.success());
            assert!(res.stderr.is_empty());
            if h_name != "notice" {
                assert!(String::from_utf8_lossy(&res.stdout).contains("규칙 제안 1건 대기"));
            }
        }

        // 3) reply_guard / verify_gate panic (stop)
        for h_name in ["reply_guard", "verify_gate"] {
            let res = sb.run_hook(
                "claude",
                "stop",
                &json!({
                    "cwd": sb.work.to_string_lossy(),
                    "transcript_path": transcript.to_string_lossy(),
                }),
                h_name,
            );
            assert!(res.status.success());
            assert!(res.stderr.is_empty());
            assert!(res.stdout.is_empty());
        }

        // 4) compact_handoff / project_rules panic (session_start, source=compact)
        let ch_res = sb.run_hook(
            "claude",
            "session_start",
            &json!({"source": "compact", "cwd": sb.work.to_string_lossy()}),
            "compact_handoff",
        );
        assert!(ch_res.status.success());
        assert!(ch_res.stderr.is_empty());
        let ch_val: Value = serde_json::from_slice(&ch_res.stdout).unwrap();
        assert!(ch_val["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("## 01-local"));

        let pr_res = sb.run_hook(
            "claude",
            "session_start",
            &json!({"source": "compact", "cwd": sb.work.to_string_lossy()}),
            "project_rules",
        );
        assert!(pr_res.status.success());
        assert!(pr_res.stderr.is_empty());
        let pr_val: Value = serde_json::from_slice(&pr_res.stdout).unwrap();
        assert!(pr_val["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("컴팩트 인계 데이터"));
    }

    let logged = sb.read_logged_panic_handlers("claude");
    for expected in [
        "token_gate",
        "turn_start",
        "notice",
        "session_length",
        "reply_guard",
        "verify_gate",
        "compact_handoff",
        "project_rules",
    ] {
        assert!(
            logged.contains(expected),
            "비가드 핸들러 `{expected}`의 PanicError가 기록되어야 함: {logged:?}"
        );
    }
}

#[test]
fn safety_closed_policy_warns_or_blocks_on_panic_and_honors_ver2_14() {
    let sb = PanicSandbox::new("safety-closed");

    sb.write_profile("warn", &[]);
    let c_warn = sb.run_hook(
        "claude",
        "pre_tool",
        &json!({"tool_name": "Bash", "tool_input": {"command": "echo hi"}}),
        "safety",
    );
    assert!(c_warn.status.success());
    assert!(c_warn.stderr.is_empty());
    let cw_val: Value = serde_json::from_slice(&c_warn.stdout).unwrap();
    assert!(cw_val["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .contains("internal-error"));

    let a_warn = sb.run_hook(
        "antigravity",
        "pre_tool",
        &json!({"toolCall": {"name": "run_command", "args": {"CommandLine": "echo hi"}}}),
        "safety",
    );
    assert!(a_warn.status.success());
    assert!(a_warn.stderr.is_empty());
    assert!(
        a_warn.stdout.is_empty(),
        "VER2-14: Antigravity warn 모드에서는 stdout 0B여야 함"
    );
    assert!(sb
        .local_clew()
        .join("safety_warns.antigravity.jsonl")
        .is_file());

    sb.write_profile("deny", &[]);
    let c_deny = sb.run_hook(
        "claude",
        "pre_tool",
        &json!({"tool_name": "Bash", "tool_input": {"command": "echo hi"}}),
        "safety",
    );
    assert!(c_deny.status.success());
    let cd_val: Value = serde_json::from_slice(&c_deny.stdout).unwrap();
    assert_eq!(cd_val["hookSpecificOutput"]["permissionDecision"], "deny");

    let a_deny = sb.run_hook(
        "antigravity",
        "pre_tool",
        &json!({"toolCall": {"name": "run_command", "args": {"CommandLine": "echo hi"}}}),
        "safety",
    );
    assert!(a_deny.status.success());
    let ad_val: Value = serde_json::from_slice(&a_deny.stdout).unwrap();
    assert_eq!(ad_val["decision"], "deny");
}
