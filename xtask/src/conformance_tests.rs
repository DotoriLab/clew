use std::fs;
use std::path::{Path, PathBuf};

use super::{
    build_and_locate_bin, discover_cases, parse_args, resolve_python_exe, select_cases,
    ConformanceArgs,
};
use crate::conformance_case::{
    build_invocation, load_and_run_case, CaseKind, CaseOutcome, ImplRunner,
};
use crate::conformance_norm::{normalize_output, parse_iso_utc, NormContext};
use crate::conformance_sandbox::{sha256_hex, Sandbox};
use crate::conformance_tree::snapshot_sandbox_tree;
use crate::layers_input::workspace_root;

pub(crate) fn locate_or_build_test_bin(root: &Path, pkg_and_bin: &str) -> PathBuf {
    let ext = if cfg!(windows) { ".exe" } else { "" };
    if let Some(found) = std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent()?
                .parent()
                .map(|d| d.join(format!("{pkg_and_bin}{ext}")))
        })
        .filter(|p| p.is_file())
    {
        return found;
    }
    build_and_locate_bin(root, pkg_and_bin).expect("build test binary")
}

#[test]
fn parses_cli_flags_and_rejects_invalid_combinations() {
    let args = vec![
        "--impl".to_string(),
        "clew".to_string(),
        "--filter".to_string(),
        "status/".to_string(),
    ];
    assert_eq!(
        parse_args(&args).expect("valid args"),
        ConformanceArgs {
            impl_target: "clew".to_string(),
            filter: Some("status/".to_string()),
        }
    );

    let eq_args = vec!["--impl=clew-hook".to_string(), "--filter=hook/".to_string()];
    assert_eq!(
        parse_args(&eq_args).expect("equals form"),
        ConformanceArgs {
            impl_target: "clew-hook".to_string(),
            filter: Some("hook/".to_string()),
        }
    );

    assert!(parse_args(&[]).is_err());
    assert!(parse_args(&["--impl=python".to_string()]).is_err());
    assert!(parse_args(&["--impl=clew-hook".to_string(), "--coverage".to_string()]).is_err());
    assert!(parse_args(&["--impl=clew".to_string(), "--bad".to_string()]).is_err());
}

#[test]
fn empty_filter_match_returns_error() {
    let cases = vec![
        ("hook/alpha".to_string(), PathBuf::from("cases/hook/alpha")),
        (
            "status/basic".to_string(),
            PathBuf::from("cases/status/basic"),
        ),
        (
            "title/basic".to_string(),
            PathBuf::from("cases/title/basic"),
        ),
    ];
    assert_eq!(select_cases(&cases, Some("hook/")).unwrap().len(), 1);
    assert_eq!(select_cases(&cases, Some("status,title")).unwrap().len(), 2);
    let err = select_cases(&cases, Some("hook/nonexistent_prefix"))
        .expect_err("0-match filter must fail");
    assert!(err.contains("0건"), "{err}");
    assert!(select_cases(&cases, Some(",")).is_err());
    assert!(select_cases(&[], None).is_err());
}

#[test]
fn normalizes_all_five_categories_and_preserves_safe_tokens() {
    let fake_home = if cfg!(windows) {
        Path::new(r"D:\Temp\clew-conf-test\home")
    } else {
        Path::new("/tmp/clew-conf-test/home")
    };
    let ctx_unpinned = NormContext::new(fake_home, &[], None);

    // 1) 줄바꿈(\r\n -> \n) + 2) 임시 HOME -> <HOME> + 3) 경로 구분자(\ -> /)
    let raw_path = if cfg!(windows) {
        "경로: d:\\temp\\clew-conf-test\\home\\work\\HANDOFF.md\r\n보조: sub\\file.py\r\n"
    } else {
        "경로: /tmp/clew-conf-test/home/work/HANDOFF.md\r\n보조: sub\\file.py\r\n"
    };
    let norm = normalize_output(raw_path, &ctx_unpinned);
    assert_eq!(norm, "경로: <HOME>/work/HANDOFF.md\n보조: sub/file.py\n");

    // 4) 비고정 시각 -> <TIMESTAMP>, 고정 시각(CLEW_TEST_NOW)은 보존
    let with_times =
        "pinned=2026-01-01T00:00:00Z other=2026-12-27T12:34:56Z mtime=2026-12-27 12:34";
    assert_eq!(
        normalize_output(with_times, &ctx_unpinned),
        "pinned=<TIMESTAMP> other=<TIMESTAMP> mtime=<TIMESTAMP>"
    );
    let ctx_pinned = NormContext::new(fake_home, &[], Some("2026-01-01T00:00:00Z"));
    assert_eq!(
        normalize_output(with_times, &ctx_pinned),
        "pinned=2026-01-01T00:00:00Z other=<TIMESTAMP> mtime=<TIMESTAMP>"
    );

    // 5) 40자 / 7자 git 커밋 해시 정규화 + 8자(proj) / 7자리 정수 / 영단어 / UUID 보존
    let hashes = "full=0581f9c4a1b2c3d4e5f60718293a4b5c6d7e8f90 short=0efa3ff proj=a1b2c3d4 num=1000000 word=effaced uuid=00000000-0000-0000-0000-000000000001";
    assert_eq!(
        normalize_output(hashes, &ctx_unpinned),
        "full=<GIT_SHA> short=<GIT_SHA> proj=a1b2c3d4 num=1000000 word=effaced uuid=00000000-0000-0000-0000-000000000001"
    );
}

#[test]
fn canonicalizes_json_and_fence_nonces_across_python_and_rust_styles() {
    let fake_home = if cfg!(windows) {
        Path::new(r"D:\Temp\clew-conf-json\home")
    } else {
        Path::new("/tmp/clew-conf-json/home")
    };
    let ctx = NormContext::new(fake_home, &[], Some("2026-01-01T00:00:00Z"));

    // Python ensure_ascii=True + 공백 있는 JSON vs Rust compact UTF-8 JSON
    let py_json = if cfg!(windows) {
        r#"{"hookSpecificOutput": {"additionalContext": "\ud55c\uae00 D:\\Temp\\clew-conf-json\\home\\work\\a.md\n<<<\ud30c\uc77c \uc2dc\uc791 1a2b3c4d>>>\nbody\n<<<\ud30c\uc77c \ub05d 1a2b3c4d>>>", "hookEventName": "SessionStart"}}"#
    } else {
        r#"{"hookSpecificOutput": {"additionalContext": "\ud55c\uae00 /tmp/clew-conf-json/home/work/a.md\n<<<\ud30c\uc77c \uc2dc\uc791 1a2b3c4d>>>\nbody\n<<<\ud30c\uc77c \ub05d 1a2b3c4d>>>", "hookEventName": "SessionStart"}}"#
    };
    let rust_json = r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"한글 <HOME>/work/a.md\n<<<파일 시작 9f8e7d6c>>>\nbody\n<<<파일 끝 9f8e7d6c>>>"}}"#;

    assert_eq!(
        normalize_output(py_json, &ctx),
        normalize_output(rust_json, &ctx)
    );
}

#[test]
fn sha256_matches_fips_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn discovers_and_executes_synthetic_hook_case() {
    let sandbox = Sandbox::create().expect("temp sandbox");
    let cases_root = sandbox.base.join("cases");
    let case_dir = cases_root.join("hook").join("synthetic_pass");
    fs::create_dir_all(case_dir.join("setup").join("_local_clew")).expect("mkdir setup");
    fs::create_dir_all(case_dir.join("expect")).expect("mkdir expect");

    fs::write(
        case_dir.join("cmd.json"),
        r#"{"argv":["claude","unknown_kind"],"stdin":"{}","env":{},"now":"2026-01-01T00:00:00Z","kind":"hook"}"#,
    )
    .expect("write cmd.json");
    fs::write(
        case_dir.join("meta.json"),
        r#"{"intended_change":null,"decision":null}"#,
    )
    .expect("write meta.json");
    fs::write(case_dir.join("expect").join("exit_code"), "0\n").expect("write exit_code");
    fs::write(case_dir.join("expect").join("stdout.txt"), "").expect("write stdout");
    fs::write(case_dir.join("expect").join("stderr.txt"), "").expect("write stderr");

    let discovered = discover_cases(&cases_root).expect("discover");
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].0, "hook/synthetic_pass");

    let root = workspace_root().expect("workspace root");
    let hook_exe = locate_or_build_test_bin(&root, "clew-hook");
    let runner = ImplRunner {
        exe: hook_exe,
        only_kind: Some(CaseKind::Hook),
        repo_root: root,
        py_exe: None,
    };
    let outcome =
        load_and_run_case("hook/synthetic_pass", &case_dir, &runner).expect("run synthetic case");
    assert!(matches!(outcome, CaseOutcome::Passed));
}

#[test]
fn detects_stdout_mismatch_exit_code_mismatch_and_unexpected_file_changes() {
    let sandbox = Sandbox::create().expect("temp sandbox");
    let root = workspace_root().expect("workspace root");
    let hook_exe = locate_or_build_test_bin(&root, "clew-hook");
    let runner = ImplRunner {
        exe: hook_exe,
        only_kind: Some(CaseKind::Hook),
        repo_root: root,
        py_exe: None,
    };

    // 1) stdout 변조 검출
    let stdout_bad = sandbox.base.join("case_stdout_mismatch");
    fs::create_dir_all(stdout_bad.join("expect")).expect("mkdir");
    fs::write(
        stdout_bad.join("cmd.json"),
        r#"{"argv":["claude","unknown_kind"],"stdin":"{}","env":{},"now":"2026-01-01T00:00:00Z","kind":"hook"}"#,
    )
    .unwrap();
    fs::write(
        stdout_bad.join("meta.json"),
        r#"{"intended_change":null,"decision":null}"#,
    )
    .unwrap();
    fs::write(stdout_bad.join("expect").join("exit_code"), "0\n").unwrap();
    fs::write(
        stdout_bad.join("expect").join("stdout.txt"),
        "변조된 기대 출력\n",
    )
    .unwrap();
    fs::write(stdout_bad.join("expect").join("stderr.txt"), "").unwrap();

    match load_and_run_case("hook/stdout_bad", &stdout_bad, &runner).unwrap() {
        CaseOutcome::Failed(diffs) => {
            assert!(
                diffs.iter().any(|d| d.contains("stdout 불일치")),
                "{diffs:?}"
            );
        }
        other => panic!("stdout 불일치는 실패해야 함: {other:?}"),
    }

    // 2) exit_code 변조 검출
    let exit_bad = sandbox.base.join("case_exit_mismatch");
    fs::create_dir_all(exit_bad.join("expect")).expect("mkdir");
    fs::write(
        exit_bad.join("cmd.json"),
        r#"{"argv":["claude","unknown_kind"],"stdin":"{}","env":{},"now":"2026-01-01T00:00:00Z","kind":"hook"}"#,
    )
    .unwrap();
    fs::write(
        exit_bad.join("meta.json"),
        r#"{"intended_change":null,"decision":null}"#,
    )
    .unwrap();
    fs::write(exit_bad.join("expect").join("exit_code"), "1\n").unwrap();
    fs::write(exit_bad.join("expect").join("stdout.txt"), "").unwrap();
    fs::write(exit_bad.join("expect").join("stderr.txt"), "").unwrap();

    match load_and_run_case("hook/exit_bad", &exit_bad, &runner).unwrap() {
        CaseOutcome::Failed(diffs) => {
            assert!(
                diffs.iter().any(|d| d.contains("종료 코드 불일치")),
                "{diffs:?}"
            );
        }
        other => panic!("exit_code 불일치는 실패해야 함: {other:?}"),
    }

    // 3) 기대에 없는 파일 생성 및 변경 검출 (signals.claude.jsonl / notified.claude.json 미선언)
    let file_bad = sandbox.base.join("case_unexpected_file");
    fs::create_dir_all(file_bad.join("setup").join("_local_clew")).unwrap();
    fs::create_dir_all(file_bad.join("setup").join(".clew").join("pending")).unwrap();
    fs::create_dir_all(file_bad.join("expect")).unwrap();
    fs::write(
        file_bad
            .join("setup")
            .join("_local_clew")
            .join("state.json"),
        r#"{"salt":"0123456789abcdef0123456789abcdef","pause":false,"consent":{"value":"yes","at":"2026-01-01T00:00:00Z"}}"#,
    )
    .unwrap();
    fs::write(
        file_bad
            .join("setup")
            .join("_local_clew")
            .join("notified.claude.json"),
        "{broken",
    )
    .unwrap();
    fs::write(
        file_bad
            .join("setup")
            .join(".clew")
            .join("pending")
            .join("20260104T120000Z-a1b2c3.json"),
        r#"{"v":1,"id":"20260104T120000Z-a1b2c3","created":"2026-01-04T12:00:00Z","agent":"claude","kind":"append","summary":"s","preview":"+","payload":{"op":"append","target":"rules/20260104T120000Z-a1b2c3.md","text":"t"}}"#,
    )
    .unwrap();
    fs::write(
        file_bad.join("cmd.json"),
        r#"{"argv":["claude","turn_start"],"stdin":"{\"cwd\":\"D:/fake/p\"}","env":{},"now":"2026-01-05T00:00:00Z","kind":"hook"}"#,
    )
    .unwrap();
    fs::write(
        file_bad.join("meta.json"),
        r#"{"intended_change":null,"decision":null}"#,
    )
    .unwrap();
    fs::write(file_bad.join("expect").join("exit_code"), "0\n").unwrap();
    fs::write(
        file_bad.join("expect").join("stdout.txt"),
        "[clew] 규칙 제안 1건 대기. 확인: clew pending\n",
    )
    .unwrap();
    fs::write(file_bad.join("expect").join("stderr.txt"), "").unwrap();

    match load_and_run_case("hook/file_bad", &file_bad, &runner).unwrap() {
        CaseOutcome::Failed(diffs) => {
            assert!(
                diffs.iter().any(|d| d.contains("기대에 없는 파일 생성")),
                "미선언 생성 파일이 잡혀야 함: {diffs:?}"
            );
            assert!(
                diffs.iter().any(|d| d.contains("기대에 없는 파일 변경")),
                "미선언 변경 파일이 잡혀야 함: {diffs:?}"
            );
        }
        other => panic!("기대 밖 파일 생성·변경은 실패해야 함: {other:?}"),
    }
}

#[test]
fn executes_cli_case_via_clew_binary_and_filters_binary_kind() {
    let sandbox = Sandbox::create().expect("temp sandbox");
    let root = workspace_root().expect("workspace root");
    let py_exe = resolve_python_exe(&root).ok();
    let clew_exe = locate_or_build_test_bin(&root, "clew");

    let bin_runner = ImplRunner {
        exe: clew_exe.clone(),
        only_kind: Some(CaseKind::Cli),
        repo_root: root.clone(),
        py_exe: py_exe.clone(),
    };
    let (bin_prog, bin_args) = build_invocation(&bin_runner, &["status".to_string()]);
    assert_eq!(bin_prog, clew_exe);
    assert_eq!(bin_args, vec!["status".to_string()]);

    let cli_dir = sandbox.base.join("cli_title_pass");
    fs::create_dir_all(cli_dir.join("expect")).unwrap();
    fs::write(
        cli_dir.join("cmd.json"),
        r#"{"argv":["title","런처 점검","--project","clew","--date","26-01-05"],"env":{},"now":"2026-01-05T00:00:00Z","kind":"cli"}"#,
    )
    .unwrap();
    fs::write(
        cli_dir.join("meta.json"),
        r#"{"intended_change":null,"decision":null}"#,
    )
    .unwrap();
    fs::write(cli_dir.join("expect").join("exit_code"), "0\n").unwrap();
    fs::write(
        cli_dir.join("expect").join("stdout.txt"),
        "[clew] 런처 점검 26-01-05\n",
    )
    .unwrap();
    fs::write(cli_dir.join("expect").join("stderr.txt"), "").unwrap();

    let outcome = load_and_run_case("title/launcher_pass", &cli_dir, &bin_runner).unwrap();
    assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");

    let hook_only = ImplRunner {
        exe: clew_exe,
        only_kind: Some(CaseKind::Hook),
        repo_root: root,
        py_exe: None,
    };
    let skipped = load_and_run_case("title/launcher_pass", &cli_dir, &hook_only).unwrap();
    assert!(matches!(skipped, CaseOutcome::Skipped));
}

#[test]
fn sandbox_supports_pinned_mtimes_and_dir_links_in_tree_snapshot() {
    let ts = parse_iso_utc("2026-01-10T00:00:00Z").expect("valid utc");
    assert_eq!(
        ts.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
        1_768_003_200
    );
    assert!(parse_iso_utc("bad-date").is_err());

    let sandbox = Sandbox::create().expect("sandbox");
    let target_dir = sandbox.home.join("ext_skill");
    fs::create_dir_all(&target_dir).unwrap();
    let sample = target_dir.join("SKILL.md");
    fs::write(&sample, "# ext\n").unwrap();

    let mut mtimes = std::collections::BTreeMap::new();
    mtimes.insert(
        "ext_skill/SKILL.md".to_string(),
        "2026-01-10T00:00:00Z".to_string(),
    );
    sandbox.apply_file_mtimes(&mtimes).expect("apply mtimes");
    let got_mtime = fs::metadata(&sample).unwrap().modified().unwrap();
    assert_eq!(got_mtime, ts);

    let mut links = std::collections::BTreeMap::new();
    links.insert(".claude/skills/linked".to_string(), "ext_skill".to_string());
    sandbox.apply_dir_links(&links).expect("apply dir links");
    let snap = snapshot_sandbox_tree(&sandbox).expect("snapshot with link");
    assert!(snap.contains_key("ext_skill/SKILL.md"));
}

#[test]
fn normalizes_json_keys_salt_repo_root_orca_profiles_and_expands_setup() {
    let sb = Sandbox::create().expect("sandbox");
    let fake_repo = sb.base.join("fake_repo");
    let fake_py = sb.base.join("fake_py.exe");
    let setup_dir = sb.base.join("setup_src");
    for d in [
        &fake_repo,
        &setup_dir.join(".clew/bin"),
        &setup_dir.join("_orca_profiles/p1/home"),
    ] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(&fake_py, b"").unwrap();
    fs::write(
        setup_dir.join(".clew/runtime.json"),
        r#"{"python":"<PYTHON>","dev_repo_root":"<REPO_ROOT>","snap":{"{{NATIVE_HOME_JSON:.claude/settings.json}}":"h1"}}"#,
    )
    .unwrap();
    fs::write(setup_dir.join(".clew/bin/__EXE_clew-hook__"), b"stub").unwrap();
    fs::write(
        setup_dir.join("_orca_profiles/p1/home/settings.json"),
        b"{}",
    )
    .unwrap();

    sb.apply_setup_with_vars(&setup_dir, Some(&fake_repo), Some(&fake_py))
        .expect("expand setup");
    let snap = snapshot_sandbox_tree(&sb).expect("tree");
    assert!(snap.contains_key("_orca_profiles/p1/home/settings.json"));
    let exp_bin = if cfg!(windows) {
        ".clew/bin/clew-hook.exe"
    } else {
        ".clew/bin/clew-hook"
    };
    assert!(snap.contains_key(exp_bin));

    let roots = [
        (sb.orca_profiles.as_path(), "<ORCA_PROFILES>"),
        (fake_repo.as_path(), "<REPO_ROOT>"),
    ];
    let ctx = NormContext::with_named_roots(&sb.home, &[&sb.base], &roots, None);
    let norm_rt = normalize_output(
        &fs::read_to_string(sb.home.join(".clew/runtime.json")).unwrap(),
        &ctx,
    );
    assert!(norm_rt.contains("\"<HOME>/.claude/settings.json\":\"h1\""));
    assert!(norm_rt.contains("\"<REPO_ROOT>\""));
    assert_eq!(
        normalize_output(
            r#"{"pause":false,"salt":"0123456789abcdef0123456789abcdef"}"#,
            &ctx
        ),
        r#"{"pause":false,"salt":"<SALT_32HEX>"}"#
    );
    let bin_line = format!(
        "{} {} {}",
        sb.orca_profiles.join("p1/home/settings.json").display(),
        fake_repo.join("install.cmd").display(),
        sb.home.join(".clew/bin/clew-hook.exe").display(),
    );
    assert_eq!(
        normalize_output(&bin_line, &ctx),
        "<ORCA_PROFILES>/p1/home/settings.json <REPO_ROOT>/install.cmd <HOME>/.clew/bin/clew-hook"
    );
}
