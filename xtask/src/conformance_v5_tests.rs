use std::fs;
use std::path::Path;
use std::process::Command;

use clew_platform::read_system_user_path;

use super::resolve_python_exe;
use super::tests::locate_or_build_test_bin;
use crate::conformance_case::{load_and_run_case, CaseKind, CaseOutcome, ImplRunner};
use crate::conformance_norm::{normalize_output, NormContext};
use crate::conformance_sandbox::{sha256_hex, Sandbox};
use crate::layers_input::workspace_root;

fn read_hkcu_path_digest() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    let (val, kind) = read_system_user_path().unwrap_or_else(|_| (String::new(), 0));
    sha256_hex(format!("{kind}:{val}").as_bytes())
}

#[test]
fn isolates_hkcu_user_path_and_normalizes_python_and_b64_snapshot() {
    let root = workspace_root().expect("workspace root");
    let py_exe = resolve_python_exe(&root).unwrap_or_else(|_| root.join("python"));
    let hkcu_before = read_hkcu_path_digest();

    let fake_home = if cfg!(windows) {
        Path::new(r"D:\Temp\clew-v5-norm\home")
    } else {
        Path::new("/tmp/clew-v5-norm/home")
    };
    let named = [(&*py_exe, "<PYTHON>"), (&*root, "<REPO_ROOT>")];
    let ctx = NormContext::with_named_roots(fake_home, &[], &named, None);

    // Base64("sys.path.insert(0, '<REPO_ROOT>')\n") == "c3lzLnBhdGguaW5zZXJ0KDAsICc8UkVQT19ST09UPicpCg=="
    let sample_json = format!(
        r#"{{"python":{:?},"run_py":{{"content_b64":"c3lzLnBhdGguaW5zZXJ0KDAsICc8UkVQT19ST09UPicpCg=="}}}}"#,
        py_exe.to_string_lossy()
    );
    let norm = normalize_output(&sample_json, &ctx);
    assert!(norm.contains(r#""python":"<PYTHON>""#), "{norm}");
    assert!(
        norm.contains(r#""content_b64":"<B64:sys.path.insert(0, '<REPO_ROOT>')\n>""#),
        "{norm}"
    );

    // 실제 CLI init --yes 및 uninstall --yes를 샌드박스에서 실행해도 HKCU\Environment\Path가 100% 불변이어야 한다.
    if cfg!(windows) {
        let sb = Sandbox::create().expect("sandbox");
        let case_dir = sb.base.join("v5_init_iso");
        fs::create_dir_all(case_dir.join("setup").join(".claude")).unwrap();
        let setup_bin = case_dir.join("setup").join(".clew").join("bin");
        fs::create_dir_all(&setup_bin).unwrap();
        fs::write(setup_bin.join("__EXE_clew__"), b"stub").unwrap();
        fs::write(setup_bin.join("__EXE_clew-hook__"), b"stub").unwrap();
        fs::create_dir_all(case_dir.join("expect")).unwrap();
        fs::write(
            case_dir.join("cmd.json"),
            r#"{"argv":["init","--yes"],"env":{},"now":"2026-01-15T00:00:00Z","kind":"cli"}"#,
        )
        .unwrap();
        fs::write(
            case_dir.join("meta.json"),
            r#"{"intended_change":null,"decision":null,"note":"HKCU 격리 단위 시험","ignore_files":["**",".clew/**","_local_clew/**",".claude/**"]}"#,
        )
        .unwrap();
        fs::write(case_dir.join("expect").join("exit_code"), "0\n").unwrap();
        fs::write(case_dir.join("expect").join("stdout.txt"), "").unwrap();
        fs::write(case_dir.join("expect").join("stderr.txt"), "").unwrap();

        let clew_exe = locate_or_build_test_bin(&root, "clew");
        let runner = ImplRunner {
            exe: clew_exe,
            only_kind: Some(CaseKind::Cli),
            repo_root: root,
            py_exe: None,
        };
        let res = load_and_run_case("init/iso_probe", &case_dir, &runner).unwrap();
        // stdout은 빈 문자열로 두었으므로 stdout 불일치만 나고 프로세스는 끝까지 실행됨.
        match res {
            CaseOutcome::Failed(diffs) => {
                assert!(
                    diffs.iter().all(|d| d.contains("stdout 불일치")),
                    "{diffs:?}"
                );
            }
            other => panic!("예상 밖 결과: {other:?}"),
        }
        let hkcu_after = read_hkcu_path_digest();
        assert_eq!(
            hkcu_after, hkcu_before,
            "HKCU\\Environment\\Path가 변경되어서는 안 됨!"
        );
    }
}

#[test]
fn supports_local_bare_upstream_and_clew_fixture_in_expect_files() {
    let sb = Sandbox::create().expect("sandbox");
    let root = workspace_root().expect("workspace root");
    let clew_exe = locate_or_build_test_bin(&root, "clew");
    let runner = ImplRunner {
        exe: clew_exe,
        only_kind: Some(CaseKind::Cli),
        repo_root: root,
        py_exe: None,
    };

    let case_dir = sb.base.join("v5_update_up_to_date");
    fs::create_dir_all(case_dir.join("setup").join("work").join("repo")).unwrap();
    fs::create_dir_all(case_dir.join("setup").join(".gemini").join("config")).unwrap();
    fs::create_dir_all(
        case_dir
            .join("expect")
            .join("files")
            .join(".gemini")
            .join("config"),
    )
    .unwrap();

    fs::write(
        case_dir
            .join("setup")
            .join("work")
            .join("repo")
            .join("README.md"),
        "v1\n",
    )
    .unwrap();
    fs::write(
        case_dir
            .join("setup")
            .join(".gemini")
            .join("config")
            .join("mcp_config.json.clew-fixture"),
        "{}\n",
    )
    .unwrap();
    fs::write(
        case_dir
            .join("expect")
            .join("files")
            .join(".gemini")
            .join("config")
            .join("mcp_config.json.clew-fixture"),
        "{}\n",
    )
    .unwrap();
    fs::write(
        case_dir.join("cmd.json"),
        r#"{
            "argv": ["update"],
            "env": {"CLEW_TEST_UPDATE_REPO": "<HOME>/work/repo"},
            "kind": "cli",
            "git_init": [{
                "dir": "work/repo",
                "commit_files": ["README.md"],
                "upstream_name": "up1.git"
            }]
        }"#,
    )
    .unwrap();
    fs::write(
        case_dir.join("meta.json"),
        r#"{"intended_change":null,"decision":null,"note":"V5-06 전환 예정 메모"}"#,
    )
    .unwrap();
    fs::write(case_dir.join("expect").join("exit_code"), "0\n").unwrap();
    fs::write(case_dir.join("expect").join("stdout.txt"), "최신이다\n").unwrap();
    fs::write(case_dir.join("expect").join("stderr.txt"), "").unwrap();

    let outcome = load_and_run_case("update/synthetic_up_to_date", &case_dir, &runner)
        .expect("run synthetic update");
    assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
}

#[test]
fn rejects_sandbox_overrides_outside_temp_home_and_isolates_global_gitconfig() {
    let root = workspace_root().expect("workspace root");
    assert!(
        !clew_kernel::paths::is_temp_home_for(&root, &[&root]),
        "저장소 루트는 절대 임시 HOME으로 판정되어서는 안 됨"
    );

    let clew_exe = locate_or_build_test_bin(&root, "clew");
    let forbidden_path_file = root.join("_must_not_be_used.txt");
    let forbidden_repo = root.join("_must_not_be_used_repo");
    let out = Command::new(&clew_exe)
        .args(["status"])
        .current_dir(&root)
        .env("HOME", &root)
        .env("USERPROFILE", &root)
        .env("CLEW_NO_WINDOW", "1")
        .env("CLEW_TEST_USER_PATH_FILE", &forbidden_path_file)
        .env("CLEW_TEST_UPDATE_REPO", &forbidden_repo)
        .output()
        .expect("non-temp home status probe");
    assert!(out.status.success());
    assert!(!forbidden_path_file.exists());
    assert!(!forbidden_repo.exists());

    // 2. run_git_cmd가 호스트 전역 gitconfig(user.name/hooksPath 등)를 완전히 격리하는지 확인한다.
    let sb = Sandbox::create().expect("sandbox");
    let repo = sb.home.join("git_iso_repo");
    crate::conformance_sandbox::run_git_cmd(&repo, &["init", "-b", "main"]).unwrap();
    fs::write(repo.join("a.txt"), "ok\n").unwrap();
    crate::conformance_sandbox::run_git_cmd(&repo, &["add", "--", "a.txt"]).unwrap();
    assert!(
        crate::conformance_sandbox::run_git_cmd(
            &repo,
            &["commit", "-m", "must_fail_without_local"]
        )
        .is_err(),
        "전역 gitconfig가 격리되었다면 로컬 identity 설정 전 커밋은 거부되어야 한다"
    );
    crate::conformance_sandbox::run_git_cmd(&repo, &["config", "user.name", "Test"]).unwrap();
    crate::conformance_sandbox::run_git_cmd(
        &repo,
        &["config", "user.email", "noreply@example.invalid"],
    )
    .unwrap();
    crate::conformance_sandbox::run_git_cmd(&repo, &["commit", "-m", "init"]).unwrap();
}

#[test]
fn obsolete_expect_files_requires_intended_change_and_enforces_strict_tree_diff() {
    let sb = Sandbox::create().expect("sandbox");
    let root = workspace_root().expect("workspace root");
    let clew_exe = locate_or_build_test_bin(&root, "clew");
    let runner = ImplRunner {
        exe: clew_exe,
        only_kind: Some(CaseKind::Cli),
        repo_root: root,
        py_exe: None,
    };

    let case_dir = sb.base.join("v5_obsolete_expect");
    fs::create_dir_all(case_dir.join("setup")).unwrap();
    fs::create_dir_all(case_dir.join("expect").join("files")).unwrap();
    fs::write(case_dir.join("setup").join("kept.txt"), "before\n").unwrap();
    fs::write(
        case_dir.join("expect").join("files").join("kept.txt"),
        "old-after\n",
    )
    .unwrap();
    fs::write(
        case_dir.join("expect").join("files").join("never.txt"),
        "old-created\n",
    )
    .unwrap();
    fs::write(
        case_dir.join("cmd.json"),
        r#"{"argv":["mode","--help"],"env":{},"kind":"cli"}"#,
    )
    .unwrap();
    fs::write(case_dir.join("expect").join("exit_code"), "0\n").unwrap();
    fs::write(
        case_dir.join("expect").join("stdout.txt"),
        "사용법: clew mode [collect [--include-synced] | safety [warn|deny|off] | <모드> [+모드] [-모드] | all]\n",
    )
    .unwrap();
    fs::write(case_dir.join("expect").join("stderr.txt"), "").unwrap();

    // intended_change 없이 obsolete_expect_files만 지정하면 즉시 거부되어야 한다.
    fs::write(
        case_dir.join("meta.json"),
        r#"{"intended_change":null,"decision":null,"obsolete_expect_files":["kept.txt","never.txt"]}"#,
    )
    .unwrap();
    let err = load_and_run_case("mode/bad_obsolete", &case_dir, &runner).unwrap_err();
    assert!(err.contains("obsolete_expect_files"), "{err}");

    // intended_change + decision과 함께 지정하면 setup 불변(kept.txt == before, never.txt 미생성)을 엄격히 검증한다.
    fs::write(
        case_dir.join("meta.json"),
        r#"{"intended_change":"V5-14 등급제 전환","decision":"VER2-19","obsolete_expect_files":["kept.txt","never.txt"]}"#,
    )
    .unwrap();
    let ok = load_and_run_case("mode/good_obsolete", &case_dir, &runner).unwrap();
    assert!(matches!(ok, CaseOutcome::Passed), "{ok:?}");
}

#[test]
fn v6_placeholders_argv_hex_and_normalizations_work_end_to_end() {
    let sb = Sandbox::create().expect("sandbox");
    let fake_home = sb.home.as_path();
    let ctx = NormContext::new(fake_home, &[&sb.base], Some("2026-01-15T12:00:00Z"));

    let raw = concat!(
        "inbox=<HOME>/.clew/pending/inbox/0123456789abcdef.json\n",
        "proj=<HOME>/AppData/Local/clew/projects/a1b2c3d4e5f6/rules\n",
        "new=20260115T120000Z-f0e1d2 old=20260110T000000Z-abcdef\n",
        "stage=<HOME>/tmp/clew-pack-xy9_z1/repo\n",
        "uri=file://<HOME>/remotes/demo.git\n",
    );
    let norm = normalize_output(raw, &ctx);
    assert!(norm.contains("/pending/inbox/<INBOX_HEX>.json"), "{norm}");
    assert!(norm.contains("/clew/projects/<PROJECT_ID>/rules"), "{norm}");
    assert!(norm.contains("new=20260115T120000Z-<NEW_ID>"), "{norm}");
    assert!(norm.contains("old=20260110T000000Z-abcdef"), "{norm}");
    assert!(norm.contains("/clew-pack-<STAGE>/repo"), "{norm}");
    assert!(
        norm.contains("uri=file:///<HOME>/remotes/demo.git"),
        "{norm}"
    );

    let proof_json = r#"{"0123456789abcdef":{"at":"2026-01-15T12:00:00Z","changed_during_run":false,"cmd":"echo ok","files":1,"hash":"abcd","returncode":0}}"#;
    let norm_proof = normalize_output(proof_json, &ctx);
    assert!(norm_proof.contains("\"<PROOF_KEY_16HEX>\""), "{norm_proof}");

    let expanded = crate::conformance::conformance_v6::expand_argv_tokens(
        &["<HOME>/dir".to_string(), "tok={{HEX:6f6b}}".to_string()],
        "/tmp/h",
    )
    .unwrap();
    assert_eq!(expanded, vec!["/tmp/h/dir", "tok=ok"]);
}
