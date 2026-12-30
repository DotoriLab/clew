//! `apps/clew` V4b `probe` · `weekly` · `doctor`(`--snapshot`/`--watch`/`--fix` 포함)
//! 순수 Rust 자기완결 회귀 시험 (V4-10 · V7-02).

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};
use clew_platform::resolve_in_path;
use clew_probe::PYTHON_NO_INSTALL_NOTICE;

use crate::tests_parity_v4b::TwinSandbox;

#[test]
fn probe_weekly_and_doctor_work_end_to_end_including_fix_and_deep_execution() {
    let sb = TwinSandbox::new("v4b-wk-doc");

    // 0) probe (argparse / ui / diff T0·T2 / pack·verify·D10)
    for bad in [
        &["probe"][..],
        &["probe", "bad"][..],
        &["probe", "pack"][..],
    ] {
        assert_eq!(
            sb.run_seeded_rust(false, bad, "ko", None, |_, _, _| {})
                .code,
            2
        );
    }
    let ui_js = sb.run_seeded_rust(
        false,
        &["probe", "ui", "--print-js"],
        "ko",
        None,
        |_, _, _| {},
    );
    assert_eq!(ui_js.code, 0);
    assert!(!ui_js.stdout.trim().is_empty());

    for risky in [false, true] {
        let diff_cap =
            sb.run_seeded_rust(false, &["probe", "diff"], "ko", None, |_, _, cwd| {
                git_at_raw(cwd, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
                git_at_raw(
                    cwd,
                    &["config", "--local", "user.name", "clew"],
                    None,
                    PROFILE_GIT_TIMEOUT,
                )
                .unwrap();
                git_at_raw(
                    cwd,
                    &["config", "--local", "user.email", "clew@localhost"],
                    None,
                    PROFILE_GIT_TIMEOUT,
                )
                .unwrap();
                fs::create_dir_all(cwd.join("tests")).unwrap();
                fs::write(
                    cwd.join("tests").join("test_a.py"),
                    "def test_ok(self):\n    self.assertEqual(1, 1)\n",
                )
                .unwrap();
                git_at_raw(cwd, &["add", "-A"], None, PROFILE_GIT_TIMEOUT).unwrap();
                git_at_raw(cwd, &["commit", "-q", "-m", "base"], None, PROFILE_GIT_TIMEOUT)
                    .unwrap();
                let next = if risky {
                    let tok = format!("ghp_{}", "a".repeat(36));
                    format!(
                        "@unittest.skip('later')\ndef test_ok(self):\n    x = '{tok}'\n    try:\n        pass\n    except Exception:\n        pass\n"
                    )
                } else {
                    "def test_ok(self):\n    self.assertEqual(1, 1)\n    self.assertEqual(2, 2)\n"
                        .to_string()
                };
                fs::write(cwd.join("tests").join("test_a.py"), next).unwrap();
            });
        if risky {
            assert_eq!(diff_cap.code, 1);
        } else {
            assert_eq!(diff_cap.code, 0);
        }
    }

    // D10: .py 구문/심볼 검사는 표준 Python 인터프리터만 사용한다.
    let seed_py = |_: &Path, _: &Path, cwd: &Path| {
        fs::write(
            cwd.join("z_mod.py"),
            "class Z:\n    def keep(self): pass\n    async def drop(self): pass\n",
        )
        .unwrap();
        fs::write(cwd.join("a_mod.py"), "def alpha():\n    return 1\n").unwrap();
    };
    let pack_cap = sb.run_seeded_rust(
        false,
        &[
            "probe",
            "pack",
            "z_mod.py",
            "a_mod.py",
            "--out",
            "snap.json",
        ],
        "ko",
        None,
        seed_py,
    );
    assert_eq!(pack_cap.code, 0);
    assert!(sb.slot_paths("rs").2.join("snap.json").is_file());

    let ver_miss = sb.run_seeded_rust(
        false,
        &["probe", "pack", "--verify", "snap.json"],
        "ko",
        None,
        |h, l, cwd| {
            seed_py(h, l, cwd);
            let snap = serde_json::json!({
                "v": 1,
                "files": {
                    "z_mod.py": [
                        {"kind": "class", "name": "Z", "line": 1},
                        {"kind": "method", "name": "Z.missing_fn", "line": 9}
                    ]
                }
            });
            fs::write(cwd.join("snap.json"), snap.to_string()).unwrap();
        },
    );
    assert_eq!(ver_miss.code, 1);

    let ver_corrupt = sb.run_seeded_rust(
        false,
        &["probe", "pack", "--verify", "corrupt.json"],
        "ko",
        None,
        |_, _, cwd| {
            fs::write(cwd.join("corrupt.json"), "{bad").unwrap();
        },
    );
    assert_eq!(ver_corrupt.code, 1);

    let no_py = sb.run_rust(
        "rs",
        &["probe", "pack", "z_mod.py"],
        "ko",
        Some(OsString::from("")),
    );
    assert_eq!(no_py.code, 0);
    assert_eq!(no_py.stdout.trim(), PYTHON_NO_INSTALL_NOTICE);

    let (_, _, rs_cwd) = sb.slot_paths("rs");
    fs::write(rs_cwd.join("bad_shape.json"), "[]").unwrap();
    let bad_shape_cap = sb.run_rust(
        "rs",
        &["probe", "pack", "--verify", "bad_shape.json"],
        "ko",
        None,
    );
    assert_eq!(bad_shape_cap.code, 1);

    fs::write(
        rs_cwd.join("gone_snap.json"),
        r#"{"v":1,"files":{"deleted_mod.py":[{"kind":"func","name":"f","line":1}]}}"#,
    )
    .unwrap();
    let gone_no_py = sb.run_rust(
        "rs",
        &["probe", "pack", "--verify", "gone_snap.json"],
        "ko",
        Some(OsString::from("")),
    );
    assert_eq!(gone_no_py.code, 1);
    assert!(gone_no_py.stdout.contains("deleted_mod.py: 파일 사라짐"));

    // 도움말 종료 코드 0 확인
    for help_argv in [
        &["doctor", "-h"][..],
        &["pending", "-h"][..],
        &["probe", "-h"][..],
        &["probe", "diff", "-h"][..],
        &["probe", "pack", "-h"][..],
        &["probe", "ui", "-h"][..],
    ] {
        assert_eq!(
            sb.run_seeded_rust(false, help_argv, "ko", None, |_, _, _| {})
                .code,
            0
        );
    }

    // 1) weekly (argparse, 고정 진입점 --schedule-cmd, 볼트 위생 + --deep)
    assert_eq!(
        sb.run_seeded_rust(
            false,
            &["weekly", "--stale-days", "abc"],
            "ko",
            None,
            |_, _, _| {}
        )
        .code,
        2
    );
    let sched_cap = sb.run_rust("rs", &["weekly", "--schedule-cmd"], "ko", None);
    assert_eq!(sched_cap.code, 0);
    assert_eq!(
        sched_cap.stdout.trim_end_matches('\n'),
        clew_evolve::schedule_hint()
    );
    assert_eq!(
        sb.run_seeded_rust(true, &["weekly"], "ko", None, |_, _, _| {})
            .code,
        0
    );

    let mut path_parts: Vec<PathBuf> = Vec::new();
    if let Some(git_dir) = resolve_in_path("git").and_then(|g| g.parent().map(Path::to_path_buf)) {
        path_parts.push(git_dir);
    }
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        path_parts.push(PathBuf::from(sys_root).join("System32"));
    }
    let git_only_path = std::env::join_paths(&path_parts).unwrap_or_default();

    let wk_deep = sb.run_seeded_rust(
        true,
        &["weekly", "--deep"],
        "ko",
        Some(git_only_path),
        |home, _, _| {
            let vault = home.join("vault");
            fs::create_dir_all(&vault).unwrap();
            fs::write(vault.join("index.md"), "[[linked]]\n").unwrap();
            fs::write(vault.join("linked.md"), "# Linked\n").unwrap();
            let orphan = vault.join("orphan.md");
            fs::write(&orphan, "# Orphan\n").unwrap();
            let old = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
            File::options()
                .write(true)
                .open(&orphan)
                .unwrap()
                .set_modified(old)
                .unwrap();
            let pfile = home.join(".clew").join("profile").join("profile.json");
            let mut val: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&pfile).unwrap()).unwrap();
            val["orca"] = serde_json::json!({ "vault": vault.to_string_lossy() });
            fs::write(&pfile, val.to_string()).unwrap();
        },
    );
    assert_eq!(wk_deep.code, 0);
    assert!(wk_deep.stdout.contains("orphan.md"));

    // 2) doctor 정상 상태(KO / EN) + --snapshot + --watch 변경 감지
    sb.seed_initialized_slot("rs");
    let doc_ko = sb.run_rust("rs", &["doctor"], "ko", None);
    assert_eq!(doc_ko.code, 0, "stdout={}", doc_ko.stdout);
    assert!(doc_ko.stdout.contains("문제 없음"));
    let doc_en = sb.run_rust("rs", &["doctor"], "en", None);
    assert_eq!(doc_en.code, 0, "stdout={}", doc_en.stdout);
    assert!(doc_en.stdout.contains("No issues"));

    let snap_cap = sb.run_rust("rs", &["doctor", "--snapshot"], "ko", None);
    assert_eq!(snap_cap.code, 0);
    assert!(sb
        .slot_paths("rs")
        .0
        .join(".clew")
        .join("snapshots.json")
        .is_file());

    let watch_cap = sb.run_seeded_rust(true, &["doctor", "--watch"], "ko", None, |home, _, _| {
        let _ = clew_install::save_snapshot_at(home).unwrap();
        fs::write(home.join(".claude").join("CLAUDE.md"), "# external edit\n").unwrap();
    });
    assert_eq!(watch_cap.code, 1);

    // 3) doctor 복합 문제·경고 + --fix 취소(비대화형) + --fix --yes 인프로세스 복구
    let seed_fixable = |home: &Path, local: &Path, _cwd: &Path| {
        fs::write(home.join(".claude").join("CLAUDE.md"), "# manual\n").unwrap();
        fs::write(
            local.join("state.json"),
            r#"{"consent":{"value":"yes","at":"2026-12-01T00:00:00Z"}}"#,
        )
        .unwrap();
        fs::create_dir_all(local.join("signals")).unwrap();
        fs::write(
            local.join("signals").join("signals.claude.jsonl"),
            "{\"v\":1,\"ts\":\"2026-09-01T00:00:00Z\",\"agent\":\"claude\",\"kind\":\"turn_end\",\"proj\":\"p1a2b3c4\"}\n",
        )
        .unwrap();
    };
    assert_eq!(
        sb.run_seeded_rust(true, &["doctor"], "ko", None, seed_fixable)
            .code,
        1
    );
    assert_eq!(
        sb.run_seeded_rust(true, &["doctor", "--fix"], "ko", None, seed_fixable)
            .code,
        1
    );
    assert_eq!(
        sb.run_seeded_rust(
            true,
            &["doctor", "--fix", "--yes"],
            "ko",
            None,
            seed_fixable
        )
        .code,
        0
    );

    // 4) runtime.json 내 bin_hashes 비사전순("clew-hook" -> "clew-sh" -> "clew") 기재 순서 보존 검증
    let ord_cap = sb.run_seeded_rust(true, &["doctor"], "ko", None, |home, _, _| {
        let rt_path = home.join(".clew").join("runtime.json");
        let raw = fs::read_to_string(&rt_path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let dev = serde_json::to_string(val["dev_repo_root"].as_str().unwrap()).unwrap();
        let ordered_rt = format!(
            "{{\n  \"dev_repo_root\": {dev},\n  \"bin_hashes\": {{\n    \"clew-hook\": \"not-64-hex\",\n    \"clew-sh\": \"{}\",\n    \"clew\": \"{}\"\n  }}\n}}\n",
            "0".repeat(64),
            "1".repeat(64)
        );
        fs::write(&rt_path, ordered_rt).unwrap();
    });
    assert_eq!(ord_cap.code, 1);
    let idx_hook = ord_cap.stdout.find("clew-hook").unwrap();
    let idx_sh = ord_cap.stdout.find("clew-sh").unwrap();
    assert!(idx_hook < idx_sh, "bin_hashes 기재 순서가 보존되어야 함");
}
