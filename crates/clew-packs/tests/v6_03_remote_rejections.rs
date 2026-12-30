//! V6-03 `clew-packs` 원격 팩 거부 시나리오 회귀 시험 (`tests/test_packs.py` 거부 사례 전수 + SEC-16).
//! 로컬 bare git 저장소와 OS 기본 `TEMP` 격리 폴더만 사용하며 인터넷 연결을 절대 사용하지 않는다.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clew_agents::skills_dir_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::profile_repo::init_profile_at;
use clew_packs::{
    build_unlisted_github_pack_at, collect_source_files_with_limits, download_pack_repo,
    github_url, install_manifest_pack_at, install_unlisted_pack_at,
    install_unlisted_staged_bundle_at, load_manifest_at, parse_github_spec,
    resolve_isolated_git_exe, run_isolated_git_with_env, stage_pack_bundle_at,
    stage_pack_bundle_with_options, verify_staged_pack, PackManifestItem, GIT_TIMEOUT,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v603-rej-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let clean = raw.strip_prefix("//?/").unwrap_or(&raw);
    if clean.starts_with('/') {
        format!("file://{clean}")
    } else {
        format!("file:///{clean}")
    }
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@localhost",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn make_bare_repo(sb: &Path, name: &str, files: &[(&str, &str)]) -> (PathBuf, PathBuf, String) {
    let src = sb.join(format!("src-{name}"));
    fs::create_dir_all(&src).unwrap();
    run_git(&src, &["init", "-q"]);
    for (rel, content) in files {
        let p = src.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&p, content).unwrap();
    }
    run_git(&src, &["add", "-A"]);
    run_git(&src, &["commit", "-q", "-m", "seed"]);
    let sha = run_git(&src, &["rev-parse", "HEAD"]);
    let bare = sb.join(format!("{name}.git"));
    assert!(Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&src)
        .arg(&bare)
        .status()
        .unwrap()
        .success());
    (src, bare, sha)
}

#[allow(clippy::disallowed_methods)]
fn mint(tier: ApprovalTier, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, "unlisted_pack", method, "2026-12-29T00:00:00Z").unwrap()
}

#[test]
fn shipped_manifest_and_all_22_manifest_rejections_match_python() {
    let root = repo_root();
    let shipped = load_manifest_at(&root.join("packs/manifest.json"), false).unwrap();
    for item in shipped.iter().filter(|p| p.source == "local") {
        let st = collect_source_files_with_limits(
            &root.join("packs"),
            &root.join("packs").join(&item.name),
            500,
            5 * 1024 * 1024,
        )
        .unwrap();
        assert!(st.hashes.contains_key("SKILL.md"));
    }

    let sb = make_sandbox("manifest");
    let base = json!({
        "name": "demo", "kind": "skill", "description": "시험 팩", "license": "MIT",
        "commit": "a".repeat(40), "source": "https://example.invalid/demo.git", "agents": ["claude"]
    });
    let bad_patches: Vec<Value> = vec![
        json!({"name": "Demo"}),
        json!({"name": "../x"}),
        json!({"name": "evolve"}),
        json!({"name": "a".repeat(41)}),
        json!({"kind": "hook"}),
        json!({"description": ""}),
        json!({"description": "a\nb"}),
        json!({"description": "a".repeat(201)}),
        json!({"source": "git@host:x"}),
        json!({"source": "C:/x"}),
        json!({"commit": "a".repeat(39)}),
        json!({"commit": "A".repeat(40)}),
        json!({"commit": Value::Null}),
        json!({"path": "../x"}),
        json!({"path": "a/../b"}),
        json!({"path": "/abs"}),
        json!({"path": "C:/x"}),
        json!({"path": "a\\b"}),
        json!({"license": ""}),
        json!({"agents": []}),
        json!({"agents": ["gpt"]}),
        json!({"source": "local"}),
    ];
    let man_path = sb.join("manifest.json");
    for patch in bad_patches {
        let mut merged = base.as_object().unwrap().clone();
        for (k, v) in patch.as_object().unwrap() {
            merged.insert(k.clone(), v.clone());
        }
        fs::write(&man_path, json!({"v": 1, "packs": [merged]}).to_string()).unwrap();
        assert!(load_manifest_at(&man_path, false).is_err(), "{patch}");
    }
    for raw in [
        "{",
        "[]",
        r#"{"v":2,"packs":[]}"#,
        r#"{"v":true,"packs":[]}"#,
        r#"{"v":1,"packs":{}}"#,
    ] {
        fs::write(&man_path, raw).unwrap();
        assert!(load_manifest_at(&man_path, false).is_err());
    }
    fs::write(
        &man_path,
        json!({"v": 1, "packs": [base, base]}).to_string(),
    )
    .unwrap();
    assert!(load_manifest_at(&man_path, false).is_err());
    assert!(load_manifest_at(&sb.join("missing.json"), false).is_err());

    let mut file_entry = base.as_object().unwrap().clone();
    file_entry.insert("source".into(), Value::String(file_uri(&sb)));
    fs::write(
        &man_path,
        json!({"v": 1, "packs": [file_entry]}).to_string(),
    )
    .unwrap();
    assert!(load_manifest_at(&man_path, false).is_err());
    assert_eq!(load_manifest_at(&man_path, true).unwrap().len(), 1);
    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn github_spec_and_unlisted_commit_and_tier2_approval_rejections() {
    assert_eq!(
        parse_github_spec("Alice/My-Skill", None).unwrap(),
        ("Alice".into(), "My-Skill".into(), "my-skill".into())
    );
    assert_eq!(
        parse_github_spec("alice/monorepo", Some("skills/My-Skill/")).unwrap(),
        ("alice".into(), "monorepo".into(), "my-skill".into())
    );
    assert_eq!(
        github_url("Alice", "My-Skill"),
        "https://github.com/Alice/My-Skill.git"
    );

    let long_repo = format!("alice/{}", "a".repeat(41));
    let csv_specs = concat!(
        "onlyname|a/b/c|../demo|alice/..|alice/a..b|a..b/demo|./demo|alice/.|",
        "-alice/demo|alice/-demo|alice/evolve|alice/EVOLVE|alice/my skill|",
        "alice/bad_name|alice/bad.name|https://github.com/alice/demo|",
        "file:///tmp/demo|git@github.com:a/b"
    );
    for spec in csv_specs
        .split('|')
        .chain(["", "alice/demo\n", "alice/demo\0", long_repo.as_str()])
    {
        assert!(parse_github_spec(spec, None).is_err(), "{spec:?}");
    }
    for sub in "|/|.|../x|a/../b|/abs|a\\b|skills/evolve|skills/bad_name".split('|') {
        assert!(parse_github_spec("alice/monorepo", Some(sub)).is_err());
    }

    let sb = make_sandbox("tier2");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let (_, bare, sha) = make_bare_repo(&sb, "ext", &[("SKILL.md", "# ext\n")]);
    let url = file_uri(&bare);

    let bad_39 = "a".repeat(39);
    let bad_upper = "A".repeat(40);
    for bad_commit in [
        None,
        Some(""),
        Some("HEAD"),
        Some("main"),
        Some(bad_39.as_str()),
        Some(bad_upper.as_str()),
    ] {
        assert!(build_unlisted_github_pack_at(
            &home,
            "alice/demo",
            bad_commit,
            None,
            Some(&url),
            true
        )
        .is_err());
    }
    assert!(build_unlisted_github_pack_at(
        &home,
        "alice/demo",
        Some(&sha),
        None,
        Some(&url),
        false
    )
    .is_err());

    for insufficient in [
        mint(ApprovalTier::Tier0, ApprovalMethod::Immediate),
        mint(ApprovalTier::Tier1, ApprovalMethod::AssumeYes),
        mint(ApprovalTier::Tier1, ApprovalMethod::TestAuto),
        mint(ApprovalTier::Tier1, ApprovalMethod::Dialog),
    ] {
        let err = install_unlisted_pack_at(
            &home,
            "alice/demo",
            Some(&sha),
            None,
            &insufficient,
            &mut Vec::new(),
            Some(&url),
            true,
            Some("2026-12-29T00:00:00Z"),
        )
        .unwrap_err();
        assert!(err.to_string().contains("등급 2"), "{err}");
        assert!(!skills_dir_at(&home, AgentId::Claude).join("demo").exists());
    }
    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn rejects_unknown_sha_tag_limits_missing_skill_symlinks_tampered_hash_and_cwd_git() {
    let sb = make_sandbox("deep-rej");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let (src, bare, sha) = make_bare_repo(&sb, "base", &[("SKILL.md", "v1"), ("sub/a.txt", "a")]);
    let url = file_uri(&bare);
    let tier1 = mint(ApprovalTier::Tier1, ApprovalMethod::TestAuto);
    let tier2 = mint(ApprovalTier::Tier2, ApprovalMethod::OsAuth);
    let make_item = |commit: &str, path: Option<&str>| PackManifestItem {
        name: "demo".into(),
        kind: "skill".into(),
        description: "d".into(),
        source: url.clone(),
        commit: Some(commit.into()),
        path: path.map(str::to_owned),
        license: "MIT".into(),
        agents: vec![AgentId::Claude],
        bundle: None,
        bundle_path: None,
    };

    run_git(&src, &["tag", "-a", "v1", "-m", "annotated"]);
    run_git(&src, &["push", "-q", &bare.to_string_lossy(), "--tags"]);
    let tag_sha = run_git(&src, &["rev-parse", "v1"]);
    for bad_sha in ["0".repeat(40), tag_sha] {
        let dl_tmp = sb.join(format!("dl-{}", &bad_sha[..8]));
        fs::create_dir_all(&dl_tmp).unwrap();
        assert!(
            download_pack_repo(&make_item(&bad_sha, None), &dl_tmp, true, GIT_TIMEOUT).is_err()
        );
    }

    let base_item = make_item(&sha, None);
    assert!(stage_pack_bundle_with_options(
        None,
        &base_item,
        true,
        1,
        5_000_000,
        GIT_TIMEOUT,
        Some(&sb)
    )
    .is_err());
    assert!(
        stage_pack_bundle_with_options(None, &base_item, true, 500, 2, GIT_TIMEOUT, Some(&sb))
            .is_err()
    );

    let packs_dir = sb.join("test-packs");
    fs::create_dir_all(&packs_dir).unwrap();
    let set_man = |p: &PackManifestItem| {
        let mut m = json!({
            "name": p.name, "kind": "skill", "description": p.description,
            "source": p.source, "commit": p.commit, "license": p.license, "agents": ["claude"]
        });
        if let Some(sub) = &p.path {
            m["path"] = json!(sub);
        }
        fs::write(
            packs_dir.join("manifest.json"),
            json!({"v": 1, "packs": [m]}).to_string(),
        )
        .unwrap();
    };
    set_man(&base_item);
    install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &base_item,
        &tier1,
        &mut Vec::new(),
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    let target = skills_dir_at(&home, AgentId::Claude).join("demo");
    fs::write(target.join("memo.md"), "기존 파일").unwrap();
    for bad_sub in ["sub", "없는-폴더"] {
        let bad_item = make_item(&sha, Some(bad_sub));
        set_man(&bad_item);
        assert!(install_manifest_pack_at(
            &home,
            Some(&packs_dir),
            &bad_item,
            &tier1,
            &mut Vec::new(),
            true,
            Some("2026-12-29T00:00:00Z")
        )
        .is_err());
    }
    assert_eq!(fs::read_to_string(target.join("SKILL.md")).unwrap(), "v1");
    assert_eq!(
        fs::read_to_string(target.join("memo.md")).unwrap(),
        "기존 파일"
    );

    let mut bundle = stage_pack_bundle_at(None, &base_item, true).unwrap();
    fs::write(bundle.items[0].1.source.join("SKILL.md"), "tampered!").unwrap();
    assert!(verify_staged_pack(&bundle.items[0].1).is_err());
    assert!(install_unlisted_staged_bundle_at(
        &home,
        &mut bundle,
        &tier2,
        &mut Vec::new(),
        Some("2026-12-29T00:00:00Z")
    )
    .is_err());
    assert_eq!(fs::read_to_string(target.join("SKILL.md")).unwrap(), "v1");

    #[cfg(windows)]
    {
        let local_root = sb.join("local-packs");
        let outside = sb.join("outside-dir");
        fs::create_dir_all(local_root.join("jpack")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(local_root.join("jpack/SKILL.md"), "# jpack\n").unwrap();
        let jlink = local_root.join("jpack").join("linked");
        assert!(Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&jlink)
            .arg(&outside)
            .output()
            .unwrap()
            .status
            .success());
        assert!(collect_source_files_with_limits(
            &local_root,
            &local_root.join("jpack"),
            500,
            5_000_000
        )
        .is_err());
        let _ = fs::remove_dir(&jlink);
    }

    let sym_src = sb.join("sym-src");
    fs::create_dir_all(&sym_src).unwrap();
    run_git(&sym_src, &["init", "-q"]);
    fs::write(sym_src.join("SKILL.md"), "# sym\n").unwrap();
    run_git(&sym_src, &["add", "SKILL.md"]);
    let blob_out = Command::new("git")
        .arg("-C")
        .arg(&sym_src)
        .args(["hash-object", "-w", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin.as_mut().unwrap().write_all(b"../secret").unwrap();
            c.wait_with_output()
        })
        .unwrap();
    let blob_sha = String::from_utf8_lossy(&blob_out.stdout).trim().to_string();
    run_git(
        &sym_src,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{blob_sha},evil-link"),
        ],
    );
    run_git(&sym_src, &["commit", "-q", "-m", "symlink"]);
    let sym_commit = run_git(&sym_src, &["rev-parse", "HEAD"]);
    let sym_bare = sb.join("sym.git");
    Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&sym_src)
        .arg(&sym_bare)
        .status()
        .unwrap();
    let sym_item = PackManifestItem {
        source: file_uri(&sym_bare),
        commit: Some(sym_commit),
        ..base_item
    };
    assert!(stage_pack_bundle_at(None, &sym_item, true).is_err());

    let evil_dir = sb.join("evil-cwd");
    fs::create_dir_all(&evil_dir).unwrap();
    #[cfg(windows)]
    fs::write(evil_dir.join("git.cmd"), "@echo hijacked\r\n").unwrap();
    let poisoned = std::env::join_paths([Path::new("."), evil_dir.as_path()]).unwrap();
    let pathext = OsString::from(".COM;.EXE;.BAT;.CMD");
    assert_eq!(
        resolve_isolated_git_exe(Some(&poisoned), Some(&pathext), Some(&evil_dir)),
        None
    );
    assert!(run_isolated_git_with_env(
        &evil_dir,
        &["--version"],
        GIT_TIMEOUT,
        Some(&poisoned),
        Some(&pathext)
    )
    .is_err());
    let _ = fs::remove_dir_all(&sb);
}
