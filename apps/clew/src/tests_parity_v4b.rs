//! `apps/clew` V4b 공통 샌드박스(`TwinSandbox`) 및 `pending` 명령 순수 Rust 자기완결 회귀 시험 (V4-10 · V7-02).

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use clew_kernel::acquire_lock;
use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

use crate::cli::{dispatch_cli, CliContext};
use crate::tests::make_os_temp_sandbox;

#[path = "tests_parity_seed.rs"]
mod tests_parity_seed;
use tests_parity_seed::seed_initialized_home_pure_rust;

pub(super) const TEST_NOW: &str = "2026-12-04T09:00:00Z";

pub(super) struct TwinSandbox {
    pub(super) base: PathBuf,
    pub(super) repo_root: PathBuf,
    pub(super) self_exe: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RunCapture {
    pub(super) code: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

impl TwinSandbox {
    pub(super) fn new(tag: &str) -> Self {
        let base = make_os_temp_sandbox(tag);
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        let exe_fname = if cfg!(windows) { "clew.exe" } else { "clew" };
        let self_exe = std::env::var_os("CARGO_TARGET_DIR")
            .map(|d| PathBuf::from(d).join("debug").join(exe_fname))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::current_exe().ok().and_then(|p| {
                    p.ancestors()
                        .map(|dir| dir.join(exe_fname))
                        .find(|cand| cand.is_file())
                })
            })
            .or_else(|| {
                let p = repo_root.join("target").join("debug").join(exe_fname);
                p.is_file().then_some(p)
            });

        Self {
            base,
            repo_root,
            self_exe,
        }
    }

    pub(super) fn slot_paths(&self, slot: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = self.base.join(slot);
        let home = root.join("home");
        let local = root.join("appdata_local").join("clew");
        let cwd = root.join("proj");
        (home, local, cwd)
    }

    pub(super) fn seed_minimal_slot(&self, slot: &str) {
        let (home, local, cwd) = self.slot_paths(slot);
        let _ = fs::remove_dir_all(self.base.join(slot));
        fs::create_dir_all(home.join(".clew")).unwrap();
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&cwd).unwrap();
    }

    pub(super) fn seed_initialized_slot(&self, slot: &str) {
        let (home, local, cwd) = self.slot_paths(slot);
        let _ = fs::remove_dir_all(self.base.join(slot));
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(home.join(".gemini").join("config")).unwrap();
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&cwd).unwrap();

        let bin_src = self.base.join("fake-bins");
        seed_initialized_home_pure_rust(&home, &local, &bin_src, &self.repo_root, TEST_NOW);
    }

    pub(super) fn normalize_slot_output(&self, slot: &str, text: &str) -> String {
        let root_native = self.base.join(slot).to_string_lossy().into_owned();
        let root_posix = root_native.replace('\\', "/");
        text.replace("\r\n", "\n")
            .replace(&root_native, "<SLOT>")
            .replace(&root_posix, "<SLOT>")
    }

    pub(super) fn run_rust(
        &self,
        slot: &str,
        argv: &[&str],
        lang: &str,
        path_override: Option<OsString>,
    ) -> RunCapture {
        let (home, local, cwd) = self.slot_paths(slot);
        let ctx = CliContext {
            home,
            local_root: local,
            cwd,
            env_lang: Some(lang.to_string()),
            test_now: Some(TEST_NOW.to_string()),
            self_exe: self.self_exe.clone(),
            path_override,
            no_window: true,
            stdin_is_tty: Some(false),
        };
        let args_vec: Vec<String> = argv.iter().map(|s| (*s).to_string()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = dispatch_cli(&args_vec, &ctx, &mut out, &mut err);
        RunCapture {
            code,
            stdout: self.normalize_slot_output(slot, &String::from_utf8_lossy(&out)),
            stderr: self.normalize_slot_output(slot, &String::from_utf8_lossy(&err)),
        }
    }

    pub(super) fn run_seeded_rust(
        &self,
        full_init: bool,
        argv: &[&str],
        lang: &str,
        path_override: Option<OsString>,
        setup: impl Fn(&Path, &Path, &Path),
    ) -> RunCapture {
        if full_init {
            self.seed_initialized_slot("rs");
        } else {
            self.seed_minimal_slot("rs");
        }
        let (home, local, cwd) = self.slot_paths("rs");
        setup(&home, &local, &cwd);
        self.run_rust("rs", argv, lang, path_override)
    }
}

impl Drop for TwinSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn pending_prunes_expired_displays_active_and_handles_show_and_lock_contention() {
    let sb = TwinSandbox::new("v4b-pend-probe");

    for lang in ["ko", "en"] {
        assert_eq!(
            sb.run_seeded_rust(false, &["pending"], lang, None, |_, _, _| {})
                .code,
            1
        );
        assert_eq!(
            sb.run_seeded_rust(false, &["pending", "--bad"], lang, None, |_, _, _| {})
                .code,
            2
        );
    }

    let active_id = "20261203T100000Z-111111";
    let snoozed_id = "20261203T110000Z-222222";
    let remove_id = "20261203T120000Z-333333";
    let expired_id = "20261001T000000Z-444444";
    let rule_id = "20261201T000000Z-aaaaaa";

    let populate = |home: &Path, local: &Path, _cwd: &Path| {
        let prof = home.join(".clew").join("profile");
        fs::create_dir_all(prof.join("rules")).unwrap();
        let rule_rel = format!("rules/{rule_id}.md");
        fs::write(
            prof.join(&rule_rel),
            "agents: all\n\n- 첫째 줄 유지\n- 둘째 줄 수정 전\n",
        )
        .unwrap();
        git_at_raw(&prof, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &prof,
            &["config", "--local", "user.name", "clew"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &prof,
            &["config", "--local", "user.email", "clew@localhost"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(&prof, &["add", "--", &rule_rel], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &prof,
            &["commit", "-q", "-m", "r"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let pdir = home.join(".clew").join("pending");
        fs::create_dir_all(pdir.join("inbox")).unwrap();
        fs::write(
            pdir.join(format!("{active_id}.json")),
            serde_json::json!({
                "v": 1, "id": active_id, "created": "2026-12-03T10:00:00Z",
                "agent": "claude", "kind": "append",
                "summary": "제어\x1b[2J문자 요약",
                "payload": {
                    "op": "append",
                    "target": format!("rules/{active_id}.md"),
                    "text": "# 핵심 규칙 경고 검증\n- 새 규칙 본문"
                }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            pdir.join(format!("{snoozed_id}.json")),
            serde_json::json!({
                "v": 1, "id": snoozed_id, "created": "2026-12-03T11:00:00Z",
                "snoozed_until": "2026-12-06T00:00:00Z",
                "agent": "codex", "kind": "replace", "summary": "교체 제안",
                "payload": {
                    "op": "replace",
                    "target": rule_rel,
                    "text": "- 첫째 줄 유지\n- 둘째 줄 수정 후"
                }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            pdir.join(format!("{remove_id}.json")),
            serde_json::json!({
                "v": 1, "id": remove_id, "created": "2026-12-03T12:00:00Z",
                "agent": "antigravity", "kind": "remove", "summary": "삭제 제안",
                "payload": { "op": "remove", "target": format!("rules/{rule_id}.md") }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            pdir.join(format!("{expired_id}.json")),
            serde_json::json!({
                "v": 1, "id": expired_id, "created": "2026-10-01T00:00:00Z",
                "agent": "claude", "kind": "append", "summary": "만료됨",
                "payload": { "op": "append", "target": format!("rules/{expired_id}.md"), "text": "x" }
            })
            .to_string(),
        )
        .unwrap();
        fs::write(pdir.join("corrupt.json"), b"{not-json").unwrap();

        let old_tmp = pdir.join(format!("{active_id}.json.9999.tmp"));
        let old_in = pdir.join("inbox").join("stale.json");
        fs::write(&old_tmp, b"t").unwrap();
        fs::write(&old_in, b"{}").unwrap();
        let past = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        File::options()
            .write(true)
            .open(&old_tmp)
            .unwrap()
            .set_modified(past)
            .unwrap();
        File::options()
            .write(true)
            .open(&old_in)
            .unwrap()
            .set_modified(past)
            .unwrap();

        fs::create_dir_all(local.join("signals")).unwrap();
        fs::write(
            local.join("signals").join("signals.claude.jsonl"),
            "{\"v\":1,\"ts\":\"2026-09-01T00:00:00Z\",\"agent\":\"claude\",\"kind\":\"turn_end\",\"proj\":\"0092cdce\"}\n\
             {\"v\":1,\"ts\":\"2026-12-03T12:00:00Z\",\"agent\":\"claude\",\"kind\":\"turn_end\",\"proj\":\"0092cdce\"}\n",
        )
        .unwrap();
    };

    for lang in ["ko", "en"] {
        let cap = sb.run_seeded_rust(false, &["pending"], lang, None, populate);
        assert_eq!(cap.code, 0);
        assert!(!cap.stdout.contains('\x1b'));
        assert!(cap.stdout.contains(active_id) && cap.stdout.contains(remove_id));

        let (hp, _, _) = sb.slot_paths("rs");
        assert!(!hp
            .join(".clew")
            .join("pending")
            .join(format!("{expired_id}.json"))
            .exists());
        assert!(!hp
            .join(".clew")
            .join("pending")
            .join(format!("{active_id}.json.9999.tmp"))
            .exists());
        assert!(!hp
            .join(".clew")
            .join("pending")
            .join("inbox")
            .join("stale.json")
            .exists());

        for valid_id in [active_id, snoozed_id, remove_id] {
            let show_cap = sb.run_seeded_rust(
                false,
                &["pending", "--show", valid_id],
                lang,
                None,
                populate,
            );
            assert_eq!(show_cap.code, 0, "valid_id={valid_id}");
        }
        for bad_id in ["20261203T999999Z-999999", "../bad"] {
            let show_bad =
                sb.run_seeded_rust(false, &["pending", "--show", bad_id], lang, None, populate);
            assert_eq!(show_bad.code, 1, "bad_id={bad_id}");
        }
    }

    sb.seed_minimal_slot("rs");
    let (home_rs, local_rs, cwd_rs) = sb.slot_paths("rs");
    populate(&home_rs, &local_rs, &cwd_rs);
    let _held = acquire_lock(Some(&home_rs.join(".clew").join("clew.lock"))).unwrap();
    assert_eq!(sb.run_rust("rs", &["pending"], "ko", None).code, 0);
}
