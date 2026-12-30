//! V6-03 `clew-packs` 미리보기 요약(`stage_summary`) · 외부 멀티스킬 플러그인 번들 · 업스트림 점검/업그레이드 시험
//! (`tests/test_packs.py` `GitHubPackTest` · `PluginBundleBridgeTest` 대응, 로컬 bare git 전용).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_agents::skills_dir_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::pack_store::{read_mark, MARK};
use clew_kernel::profile_repo::init_profile_at;
use clew_packs::{
    build_unlisted_github_pack_at, check_updates_at, format_pack_list_at, install_unlisted_pack_at,
    installed_external_packs_at, installed_folders_at, remove_pack_approved_at,
    stage_pack_bundle_with_options, stage_summary, PackUpdateStatus, StagedPack, GIT_TIMEOUT,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::json;

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v603-bnd-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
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
    assert!(out.status.success());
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
    run_git(&src, &["commit", "-q", "-m", "init"]);
    let sha = run_git(&src, &["rev-parse", "HEAD"]);
    let bare = sb.join(format!("{name}.git"));
    Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&src)
        .arg(&bare)
        .status()
        .unwrap();
    (src, bare, sha)
}

#[allow(clippy::disallowed_methods)]
fn tier1() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "pack_remove",
        ApprovalMethod::TestAuto,
        "2026-12-29T00:00:00Z",
    )
    .unwrap()
}

#[allow(clippy::disallowed_methods)]
fn tier2() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier2,
        "unlisted_pack",
        ApprovalMethod::OsAuth,
        "2026-12-29T00:00:00Z",
    )
    .unwrap()
}

#[test]
fn stage_summary_secret_flag_control_masking_temp_cleanup_and_plugin_bundle_upgrade() {
    let sb = make_sandbox("bundle");
    let home = sb.join("home");
    for d in [".claude", ".codex", ".gemini/config"] {
        fs::create_dir_all(home.join(d)).unwrap();
    }
    init_profile_at(
        &home,
        &[AgentId::Claude, AgentId::Codex, AgentId::Antigravity],
    )
    .unwrap();

    let fake_ghp = format!("{}_{}", "ghp", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let mut skill_lines = vec![
        "---".to_string(),
        "name: hidden-fm".to_string(),
        "---".to_string(),
        "# 제목\x1b[2J\u{202e}".to_string(),
        fake_ghp,
    ];
    for n in 0..25 {
        skill_lines.push(format!("줄 {n}"));
    }
    let stage_src = sb.join("stage-src");
    fs::create_dir_all(stage_src.join("scripts")).unwrap();
    fs::create_dir_all(stage_src.join("docs")).unwrap();
    fs::write(stage_src.join("SKILL.md"), skill_lines.join("\n")).unwrap();
    fs::write(stage_src.join("scripts/run.py"), "print(1)\n").unwrap();
    fs::write(stage_src.join("scripts/setup.sh"), "echo 1\n").unwrap();
    fs::write(stage_src.join("scripts/check.ps1"), "Write-Host 1\n").unwrap();
    let mut files = vec![
        PathBuf::from("SKILL.md"),
        PathBuf::from("scripts/run.py"),
        PathBuf::from("scripts/setup.sh"),
        PathBuf::from("scripts/check.ps1"),
    ];
    for i in 0..18 {
        let rel = PathBuf::from(format!("docs/doc_{i:02}.md"));
        fs::write(stage_src.join(&rel), "ok").unwrap();
        files.push(rel);
    }
    let summary = stage_summary(&StagedPack {
        source: stage_src.clone(),
        files,
        hashes: Default::default(),
    })
    .unwrap()
    .join("\n");
    assert!(summary.contains("파일: 22개 · "));
    assert!(summary.contains("(실행 파일 3개)"));
    assert!(summary.contains("  - 외 2개"));
    assert!(!summary.contains("hidden-fm"));
    assert!(summary.contains("  | # 제목?[2J?"));
    assert!(!summary.contains('\x1b') && !summary.contains('\u{202e}'));
    assert!(summary.contains("guard.scan 경고: 1건"));
    assert!(summary.contains("SKILL.md:5 토큰"));
    assert!(summary.contains("줄 17") && !summary.contains("줄 18"));

    fs::write(stage_src.join("SKILL.md"), "---\nname: only-fm\n---\n").unwrap();
    let fm_only = stage_summary(&StagedPack {
        source: stage_src,
        files: vec![PathBuf::from("SKILL.md")],
        hashes: Default::default(),
    })
    .unwrap()
    .join("\n");
    assert!(fm_only.contains("  | name: only-fm"));

    let (b_src, b_bare, b_sha1) = make_bare_repo(
        &sb,
        "ponytail",
        &[
            ("README.md", "# ponytail\n"),
            (
                "skills/ponytail/SKILL.md",
                "---\ndescription: v1\n---\n# v1\n",
            ),
            (
                "skills/ponytail-review/SKILL.md",
                "---\ndescription: r1\n---\n# r1\n",
            ),
        ],
    );
    let b_url = file_uri(&b_bare);

    let temp_root = sb.join("stage-temp-root");
    fs::create_dir_all(&temp_root).unwrap();
    {
        let preview_pack = build_unlisted_github_pack_at(
            &home,
            "alice/ponytail",
            Some(&b_sha1),
            None,
            Some(&b_url),
            true,
        )
        .unwrap();
        let staged_bundle = stage_pack_bundle_with_options(
            None,
            &preview_pack,
            true,
            500,
            5 * 1024 * 1024,
            GIT_TIMEOUT,
            Some(&temp_root),
        )
        .unwrap();
        assert_eq!(staged_bundle.items.len(), 2);
        assert!(staged_bundle.temp_dir().unwrap().is_dir());
    }
    assert!(fs::read_dir(&temp_root).unwrap().next().is_none());

    let res = install_unlisted_pack_at(
        &home,
        "alice/ponytail",
        Some(&b_sha1),
        None,
        &tier2(),
        &mut Vec::new(),
        Some(&b_url),
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(res.installed.len(), 6);

    for agent in AgentId::ALL {
        for skill in ["ponytail", "ponytail-review"] {
            let folder = skills_dir_at(&home, agent).join(skill);
            assert!(folder.join("SKILL.md").is_file());
            let mark = read_mark(&folder);
            assert_eq!(mark.get("name").and_then(|v| v.as_str()), Some(skill));
            assert_eq!(
                mark.get("bundle").and_then(|v| v.as_str()),
                Some("ponytail")
            );
            assert_eq!(
                mark.get("commit").and_then(|v| v.as_str()),
                Some(b_sha1.as_str())
            );
        }
    }

    let man_file = sb.join("empty-man.json");
    fs::write(&man_file, json!({"v": 1, "packs": []}).to_string()).unwrap();
    let listed = format_pack_list_at(&home, &man_file, true).unwrap();
    assert_eq!(
        listed,
        vec![format!(
            "ponytail  external  {}  -  설치됨 (외부)",
            &b_sha1[..7]
        )]
    );

    assert_eq!(
        check_updates_at(&home, None, true, GIT_TIMEOUT)[0].status,
        PackUpdateStatus::UpToDate
    );

    fs::write(
        b_src.join("skills/ponytail/SKILL.md"),
        "---\ndescription: v2\n---\n# v2\n",
    )
    .unwrap();
    run_git(&b_src, &["add", "-A"]);
    run_git(&b_src, &["commit", "-q", "-m", "v2"]);
    run_git(&b_src, &["push", "-q", &b_bare.to_string_lossy(), "HEAD"]);
    let b_sha2 = run_git(&b_src, &["rev-parse", "HEAD"]);

    let chk2 = check_updates_at(&home, Some(&["ponytail".into()]), true, GIT_TIMEOUT);
    assert_eq!(chk2[0].status, PackUpdateStatus::UpdateAvailable);
    assert_eq!(chk2[0].latest, b_sha2);

    install_unlisted_pack_at(
        &home,
        "alice/ponytail",
        Some(&chk2[0].latest),
        None,
        &tier2(),
        &mut Vec::new(),
        Some(&b_url),
        true,
        Some("2026-12-29T00:05:00Z"),
    )
    .unwrap();
    assert!(
        fs::read_to_string(skills_dir_at(&home, AgentId::Claude).join("ponytail/SKILL.md"))
            .unwrap()
            .contains("# v2")
    );
    assert_eq!(
        check_updates_at(&home, None, true, GIT_TIMEOUT)[0].status,
        PackUpdateStatus::UpToDate
    );

    assert_eq!(installed_folders_at(&home, "ponytail").len(), 6);
    remove_pack_approved_at(
        &home,
        "ponytail",
        &tier1(),
        &mut Vec::new(),
        Some("2026-12-29T00:06:00Z"),
    )
    .unwrap();
    for agent in AgentId::ALL {
        for skill in ["ponytail", "ponytail-review"] {
            assert!(!skills_dir_at(&home, agent).join(skill).exists());
        }
    }

    let pool = home.join(".clew/skills");
    fs::create_dir_all(pool.join("demo-ext")).unwrap();
    fs::write(pool.join("demo-ext/SKILL.md"), "# ext\n").unwrap();
    fs::write(
        pool.join("demo-ext").join(MARK),
        json!({
            "name": "demo-ext", "bundle": "demo-bundle",
            "source": "https://github.com/example/demo.git", "commit": "a".repeat(40),
        })
        .to_string(),
    )
    .unwrap();
    fs::create_dir_all(pool.join("demo-synced")).unwrap();
    fs::write(
        pool.join("demo-synced").join(MARK),
        json!({"name": "demo-synced", "source": "synced", "commit": ""}).to_string(),
    )
    .unwrap();
    let ext_packs = installed_external_packs_at(&home);
    assert_eq!(ext_packs.len(), 1);
    assert_eq!(ext_packs[0].name, "demo-bundle");

    let _ = fs::remove_dir_all(&sb);
}
