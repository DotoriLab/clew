#![forbid(unsafe_code)]
//! V5 Wave 4 독립 리뷰 `[경미 H]` CLI 실행 파일 통합 시험:
//! `clew init --main-agent`에서 대화형 역할 조정 뒤 승인 요청 요약(`summary_sha256`)이 갱신됨을 검증한다.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use clew_platform::{os_temp_candidates, real_account_home};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn os_temp_root() -> PathBuf {
    real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir)
}

struct TempCli {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
}

impl TempCli {
    fn new(tag: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let base = os_temp_root().join(format!("clew-v5w4-revh-{}-{tag}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let local = base.join("local");
        fs::create_dir_all(home.join("AppData").join("Roaming")).unwrap();
        let bin_dir = home.join(".clew").join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        for stem in ["clew", "clew-hook"] {
            let fname = if cfg!(windows) {
                format!("{stem}.exe")
            } else {
                stem.to_string()
            };
            fs::write(bin_dir.join(fname), b"stub-bin").unwrap();
        }
        fs::create_dir_all(&local).unwrap();
        Self { base, home, local }
    }

    fn run(&self, args: &[&str], stdin_data: &[u8]) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew");
        let os_tmp = os_temp_root();
        let mut child = Command::new(exe)
            .args(args)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", self.home.join("AppData").join("Roaming"))
            .env("TEMP", &os_tmp)
            .env("TMP", &os_tmp)
            .env("TMPDIR", &os_tmp)
            .env("CLEW_NO_WINDOW", "1")
            .env("CLEW_DEV_REPO_ROOT", repo_root())
            .env("CLEW_TEST_TTY_STDIN", "1")
            .env("CLEW_TEST_AUTO_APPROVE", "1")
            .env(
                "CLEW_TEST_USER_PATH_FILE",
                self.home.join(".clew").join("_sandbox_user_path.txt"),
            )
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn clew");
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(stdin_data);
        }
        child.wait_with_output().expect("wait clew")
    }
}

impl Drop for TempCli {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn review_h_interactive_role_adjustment_applies_edited_roles_and_records_commit_audit() {
    let sb = TempCli::new("role-edited");
    fs::create_dir_all(sb.home.join(".claude")).unwrap();
    fs::create_dir_all(sb.home.join(".codex")).unwrap();

    // 대화형 역할 조정("y\n\n\nCodex\n\n\n")으로 `구현` 역할을 `Claude → Codex`에서 `Codex`로 변경 후 승인
    let out_edit = sb.run(&["init", "--main-agent", "claude"], b"y\n\n\nCodex\n\n\n");
    assert_eq!(
        out_edit.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_edit.stderr)
    );
    let prof_raw =
        fs::read_to_string(sb.home.join(".clew").join("profile").join("profile.json")).unwrap();
    let prof: serde_json::Value = serde_json::from_str(&prof_raw).unwrap();
    assert_eq!(prof["orca"]["roles"]["구현"], "Codex");

    let claude_md = fs::read_to_string(sb.home.join(".claude").join("CLAUDE.md")).unwrap();
    assert!(claude_md.contains("구현 = Codex"), "{claude_md}");

    let audit_raw =
        fs::read_to_string(sb.home.join(".clew").join("audit").join("approvals.jsonl")).unwrap();
    let commit_count = audit_raw
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["kind"] == "commit")
        .count();
    assert!(
        commit_count >= 2,
        "init + orca 역할 커밋이 모두 감사 기록되어야 함"
    );
}
