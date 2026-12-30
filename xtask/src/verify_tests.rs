use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

use super::{
    build_isolated_child_env, cargo_lock_args_from_env, discover_pack_python_tests,
    git_env_keys_to_scrub, parse_verify_args, workspace_scope_args, VerifyArgs,
};

#[test]
fn parses_verify_cli_options_and_rejects_bad_inputs() {
    let def = parse_verify_args(&[]).unwrap();
    assert!(def.jobs >= 1);
    assert!(!def.with_tc);
    assert!(!def.skip_python);

    assert_eq!(
        parse_verify_args(&[
            "-j".into(),
            "4".into(),
            "--with-tc".into(),
            "--skip-python".into()
        ]),
        Ok(VerifyArgs {
            jobs: 4,
            with_tc: true,
            skip_python: true,
        })
    );
    assert_eq!(parse_verify_args(&["--jobs=2".into()]).unwrap().jobs, 2);

    assert!(parse_verify_args(&["--jobs".into(), "0".into()]).is_err());
    assert!(parse_verify_args(&["--jobs=abc".into()]).is_err());
    assert!(parse_verify_args(&["-j".into()]).is_err());
    assert!(parse_verify_args(&["--unknown".into()]).is_err());
}

#[test]
fn selects_cargo_lock_and_platform_workspace_flags() {
    assert_eq!(
        cargo_lock_args_from_env(Some("true"), Some("true")),
        vec!["--locked", "--offline"]
    );
    assert_eq!(
        cargo_lock_args_from_env(None, None),
        vec!["--locked", "--offline"]
    );
    assert_eq!(
        cargo_lock_args_from_env(None, Some("true")),
        vec!["--locked"]
    );

    assert_eq!(workspace_scope_args(true), vec!["--workspace"]);
    assert_eq!(
        workspace_scope_args(false),
        vec!["--workspace", "--exclude", "clew-sh"]
    );
}

#[test]
fn discovers_remaining_pack_python_tests_in_sorted_order() {
    let base = env::temp_dir().join(format!("clew-xtask-verify-disc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("tests")).unwrap();
    fs::write(base.join("tests/test_assay.py"), "# assay\n").unwrap();
    fs::write(base.join("tests/test_stem.py"), "# stem\n").unwrap();
    fs::write(base.join("tests/test_new_pack.py"), "# pack\n").unwrap();
    fs::write(base.join("tests/home.py"), "# helper\n").unwrap();

    assert_eq!(
        discover_pack_python_tests(&base),
        vec![
            "tests/test_assay.py".to_string(),
            "tests/test_new_pack.py".to_string(),
            "tests/test_stem.py".to_string()
        ]
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn builds_isolated_env_preserving_existing_cargo_target_dir() {
    let os_tmp = Path::new("D:/Temp/os-temp");
    let appdata = Path::new("D:/Temp/os-temp/appdata-1");
    let existing = OsString::from("D:/Temp/clew-verify/ws-target-v5w3a");

    let preserved: BTreeMap<_, _> = build_isolated_child_env(os_tmp, appdata, Some(&existing))
        .into_iter()
        .collect();
    assert_eq!(
        preserved.get(OsString::from("CLEW_NO_WINDOW").as_os_str()),
        Some(&OsString::from("1"))
    );
    assert_eq!(
        preserved.get(OsString::from("TEMP").as_os_str()),
        Some(&os_tmp.as_os_str().to_os_string())
    );
    assert_eq!(
        preserved.get(OsString::from("LOCALAPPDATA").as_os_str()),
        Some(&appdata.as_os_str().to_os_string())
    );
    assert!(
        !preserved.contains_key(OsString::from("CARGO_TARGET_DIR").as_os_str()),
        "기존 CARGO_TARGET_DIR이 있으면 덮어쓰지 않아야 한다"
    );

    let fallback: BTreeMap<_, _> = build_isolated_child_env(os_tmp, appdata, None)
        .into_iter()
        .collect();
    assert!(fallback.contains_key(OsString::from("CARGO_TARGET_DIR").as_os_str()));
}

#[test]
fn scrubs_all_git_prefixed_env_keys_case_insensitively() {
    let sample = vec![
        (OsString::from("GIT_DIR"), OsString::from("/bad/.git")),
        (OsString::from("GIT_WORK_TREE"), OsString::from("/bad")),
        (
            OsString::from("GIT_INDEX_FILE"),
            OsString::from("/bad/.git/index"),
        ),
        (
            OsString::from("git_common_dir"),
            OsString::from("/bad/.git"),
        ),
        (OsString::from("PATH"), OsString::from("/usr/bin")),
        (OsString::from("GITHUB_ACTIONS"), OsString::from("true")),
    ];
    let scrubbed = git_env_keys_to_scrub(sample);
    assert_eq!(
        scrubbed,
        vec![
            OsString::from("GIT_DIR"),
            OsString::from("GIT_WORK_TREE"),
            OsString::from("GIT_INDEX_FILE"),
            OsString::from("git_common_dir"),
        ]
    );
}
