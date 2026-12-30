use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use clew_contracts::{compute_command_hash, AllowOnceToken};
use serde_json::Value;

static SEQ: AtomicU64 = AtomicU64::new(1);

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

struct HookTempEnv {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
    roaming: PathBuf,
}

impl HookTempEnv {
    fn new(tag: &str) -> Self {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = resolve_os_temp_root().join(format!(
            "clew-hook-allowonce-cli-{}-{tag}-{seq}-{nanos}",
            std::process::id()
        ));
        let home = base.join("home");
        let local = base.join("local");
        let roaming = home.join("AppData").join("Roaming");
        let profile_dir = home.join(".clew").join("profile");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&profile_dir).unwrap();
        fs::write(
            profile_dir.join("profile.json"),
            r#"{"agents":["claude","codex","antigravity"],"safety_gate_mode":"deny"}"#,
        )
        .unwrap();
        Self {
            base,
            home,
            local,
            roaming,
        }
    }

    fn token_path(&self) -> PathBuf {
        self.home.join(".clew").join("allow_once.json")
    }

    fn write_token(&self, command: &str, expires_at: &str) {
        let tok = AllowOnceToken {
            command_hash: compute_command_hash(command),
            expires_at: expires_at.to_string(),
        };
        let mut raw = serde_json::to_string(&tok).unwrap();
        raw.push('\n');
        fs::write(self.token_path(), raw).unwrap();
    }

    fn run_pre_tool(&self, agent: &str, stdin_json: &str, now_utc: &str) -> Output {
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
            .env("CLEW_TEST_NOW", now_utc)
            .env_remove("CLEW_SAFETY_MODE")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn clew-hook");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin_json.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}

impl Drop for HookTempEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn cli_e2e_consumes_allow_once_token_strictly_once_and_blocks_expired_mismatched_or_linked() {
    let env = HookTempEnv::new("e2e");
    let claude_reset = r#"{"tool_name":"Bash","tool_input":{"command":"git reset --hard HEAD~1"}}"#;

    // 1. 표식 쓰기 -> 1회 허용 및 삭제 확인 -> 2회차 재사용 즉시 차단
    env.write_token("git reset --hard HEAD~1", "2026-12-28T06:05:00Z");
    assert!(env.token_path().is_file());

    let first = env.run_pre_tool("claude", claude_reset, "2026-12-28T06:04:00Z");
    assert!(first.status.success());
    assert!(
        first.stdout.is_empty(),
        "1회차 유효 표식은 통과(빈 stdout)여야 함: {}",
        String::from_utf8_lossy(&first.stdout)
    );
    assert!(!env.token_path().exists(), "읽는 즉시 삭제되어야 함");

    let second = env.run_pre_tool("claude", claude_reset, "2026-12-28T06:04:00Z");
    assert!(second.status.success());
    let v2: Value = serde_json::from_slice(&second.stdout).expect("2회차 차단 JSON");
    assert_eq!(v2["hookSpecificOutput"]["permissionDecision"], "deny");
    let reason2 = v2["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(
        reason2.contains(
            "\n1회 허용(등급 2 확인): clew _allow-once --rule git-reset-hard --command <실행할 명령>"
        ),
        "Ask 차단 사유에는 1회 허용 안내가 포함되어야 함: {reason2}"
    );

    // Block 판정(비밀 읽기) 차단 사유에는 1회 허용 안내가 절대 붙지 않아야 한다.
    let claude_secret = r#"{"tool_name":"Bash","tool_input":{"command":"cat .env"}}"#;
    let secret_denied = env.run_pre_tool("claude", claude_secret, "2026-12-28T06:04:00Z");
    let v_sec: Value = serde_json::from_slice(&secret_denied.stdout).expect("비밀 읽기 차단 JSON");
    assert_eq!(v_sec["hookSpecificOutput"]["permissionDecision"], "deny");
    let sec_reason = v_sec["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(
        !sec_reason.contains("_allow-once") && !sec_reason.contains("1회 허용"),
        "Block 차단 사유에는 허용 안내가 붙으면 안 됨: {sec_reason}"
    );

    // 2. 만료 표식 차단
    env.write_token("git reset --hard HEAD~1", "2026-12-28T06:05:00Z");
    let expired = env.run_pre_tool("claude", claude_reset, "2026-12-28T06:05:01Z");
    let v_exp: Value = serde_json::from_slice(&expired.stdout).expect("만료 차단 JSON");
    assert_eq!(v_exp["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(!env.token_path().exists());

    // 3. 해시 불일치 차단
    env.write_token("git clean -fd", "2026-12-28T06:05:00Z");
    let mismatch = env.run_pre_tool("claude", claude_reset, "2026-12-28T06:02:00Z");
    let v_mis: Value = serde_json::from_slice(&mismatch.stdout).expect("불일치 차단 JSON");
    assert_eq!(v_mis["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(!env.token_path().exists());

    // 4. 링크(하드링크) 표식 차단
    env.write_token("git reset --hard HEAD~1", "2026-12-28T06:05:00Z");
    let peer = env.base.join("linked_peer.json");
    fs::hard_link(env.token_path(), &peer).unwrap();
    let linked = env.run_pre_tool("claude", claude_reset, "2026-12-28T06:02:00Z");
    let v_lnk: Value = serde_json::from_slice(&linked.stdout).expect("링크 차단 JSON");
    assert_eq!(v_lnk["hookSpecificOutput"]["permissionDecision"], "deny");
}
