//! V6-03 `clew-packs` 원격 팩 생명주기 · 스파스 체크아웃 · 수정본 백업 · 정션 공유 루트 시험
//! (`tests/test_packs.py` `InstallTest` · `RemoveAllTest` · `PycacheIgnoreTest` 대응, 로컬 bare git 전용).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_agents::skills_dir_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::pack_store::{is_pristine, MARK};
use clew_kernel::profile_repo::init_profile_at;
use clew_packs::{
    collect_source_files_with_limits, download_pack_repo, install_manifest_pack_at, pack_state_at,
    remove_pack_approved_at, remove_pack_at, PackInstallState, PackManifestItem, GIT_TIMEOUT,
};
#[cfg(windows)]
use clew_packs::{installed_folders_at, targets_for_pack_at};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::json;

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v603-life-{tag}-{}", std::process::id()));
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
        "pack_install",
        ApprovalMethod::TestAuto,
        "2026-12-29T00:00:00Z",
    )
    .unwrap()
}

fn write_test_manifest(packs_dir: &Path, pack: &PackManifestItem) {
    fs::create_dir_all(packs_dir).unwrap();
    let agents: Vec<&str> = pack.agents.iter().copied().map(AgentId::as_str).collect();
    let mut item = json!({
        "name": pack.name,
        "kind": pack.kind,
        "description": pack.description,
        "source": pack.source,
        "license": pack.license,
        "agents": agents,
    });
    if let Some(c) = &pack.commit {
        item["commit"] = json!(c);
    }
    if let Some(p) = &pack.path {
        item["path"] = json!(p);
    }
    fs::write(
        packs_dir.join("manifest.json"),
        json!({"v": 1, "packs": [item]}).to_string(),
    )
    .unwrap();
}

#[test]
fn remote_install_reinstall_sparse_checkout_backup_recovery_and_foreign_folder() {
    let sb = make_sandbox("lifecycle");
    let home = sb.join("home");
    let packs_dir = sb.join("test-packs");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let (src, bare, sha1) = make_bare_repo(&sb, "demo", &[("SKILL.md", "v1"), ("sub/a.txt", "a")]);
    let url = file_uri(&bare);
    let make_pack = |sha: &str| PackManifestItem {
        name: "demo".into(),
        kind: "skill".into(),
        description: "시험 팩".into(),
        source: url.clone(),
        commit: Some(sha.into()),
        path: None,
        license: "MIT".into(),
        agents: vec![AgentId::Claude],
        bundle: None,
        bundle_path: None,
    };

    let p1 = make_pack(&sha1);
    write_test_manifest(&packs_dir, &p1);
    let mut w = Vec::new();
    let r1 = install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &p1,
        &tier1(),
        &mut w,
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    let target = skills_dir_at(&home, AgentId::Claude).join("demo");
    assert_eq!(r1.installed, vec![target.clone()]);
    assert!(!target.join(".git").exists());
    assert_eq!(pack_state_at(&p1, &target), PackInstallState::Installed);
    assert!(is_pristine(&target));

    let mut w_same = Vec::new();
    let r_same = install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &p1,
        &tier1(),
        &mut w_same,
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    assert!(r_same.installed.is_empty());
    assert_eq!(r_same.up_to_date, vec![target.clone()]);
    assert!(w_same.iter().any(|m| m.contains("이미 최신")));

    fs::write(target.join("memo.md"), "내 메모").unwrap();
    fs::remove_file(src.join("sub/a.txt")).unwrap();
    fs::write(src.join("SKILL.md"), "v2").unwrap();
    run_git(&src, &["add", "-A"]);
    run_git(&src, &["commit", "-q", "-m", "v2"]);
    run_git(&src, &["push", "-q", &bare.to_string_lossy(), "HEAD"]);
    let sha2 = run_git(&src, &["rev-parse", "HEAD"]);
    let p2 = make_pack(&sha2);
    write_test_manifest(&packs_dir, &p2);
    assert_eq!(
        pack_state_at(&p2, &target),
        PackInstallState::DifferentCommit
    );

    let mut w2 = Vec::new();
    install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &p2,
        &tier1(),
        &mut w2,
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(target.join("SKILL.md")).unwrap(), "v2");
    assert!(!target.join("sub").exists());
    assert!(w2.iter().any(|m| m.contains("백업으로 옮겼다")));

    // 손상 표식 · 옛 표식(files 없음) · 대소문자 변경 모두 통째 백업
    fs::write(target.join(MARK), "{corrupted").unwrap();
    fs::write(target.join("note.txt"), "보존").unwrap();
    let mut w_corrupt = Vec::new();
    remove_pack_approved_at(
        &home,
        "demo",
        &tier1(),
        &mut w_corrupt,
        Some("2026-12-29T00:00:30Z"),
    )
    .unwrap();
    assert!(!target.exists());
    assert!(w_corrupt.iter().any(|m| m.contains("백업으로 옮겼다")));

    fs::create_dir_all(&target).unwrap();
    fs::write(
        target.join(MARK),
        json!({"v": 1, "name": "demo", "source": "local", "commit": null, "license": "MIT"})
            .to_string(),
    )
    .unwrap();
    fs::write(target.join("legacy.txt"), "옛 메모").unwrap();
    install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &p2,
        &tier1(),
        &mut Vec::new(),
        true,
        Some("2026-12-29T00:00:45Z"),
    )
    .unwrap();

    // 중단된 .clew-old는 다운로드 실패 전에 원래 자리로 복구되며 .clew-new 경고는 남음
    let old = skills_dir_at(&home, AgentId::Claude).join("demo.clew-old");
    let new_left = skills_dir_at(&home, AgentId::Claude).join("demo.clew-new");
    fs::rename(&target, &old).unwrap();
    fs::create_dir_all(&new_left).unwrap();
    fs::write(new_left.join("partial.txt"), "p").unwrap();
    let mut w_rec = Vec::new();
    let missing_pack = make_pack(&"0".repeat(40));
    write_test_manifest(&packs_dir, &missing_pack);
    assert!(install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &missing_pack,
        &tier1(),
        &mut w_rec,
        true,
        Some("2026-12-29T00:01:00Z")
    )
    .is_err());
    write_test_manifest(&packs_dir, &p2);
    assert!(target.is_dir() && !old.exists() && !new_left.exists());
    assert!(w_rec.iter().any(|m| m.contains("백업으로 옮겼다")));

    #[cfg(windows)]
    {
        // 설치된 팩 내부 정션이 바깥 폴더를 가리켜도 제거 시 바깥 파일은 지워지지 않고 백업으로 이동
        let outside = sb.join("outside-keep");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep.txt"), "바깥 파일").unwrap();
        let inner_j = target.join("linked-dir");
        let mk_res = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&inner_j)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(mk_res.status.success());
        let mut w_j = Vec::new();
        remove_pack_approved_at(
            &home,
            "demo",
            &tier1(),
            &mut w_j,
            Some("2026-12-29T00:02:00Z"),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(outside.join("keep.txt")).unwrap(),
            "바깥 파일"
        );
        assert!(w_j.iter().any(|m| m.contains("백업으로 옮겼다")));
        for b in fs::read_dir(home.join(".clew/backup/packs")).unwrap() {
            let bp = b.unwrap().path().join("linked-dir");
            if bp.exists() {
                let _ = fs::remove_dir(&bp);
            }
        }
    }
    #[cfg(not(windows))]
    {
        remove_pack_approved_at(
            &home,
            "demo",
            &tier1(),
            &mut Vec::new(),
            Some("2026-12-29T00:02:00Z"),
        )
        .unwrap();
    }
    assert!(!target.exists());
    assert!(remove_pack_at(&home, "../x", &mut Vec::new(), None)
        .unwrap()
        .is_empty());

    // 비-clew 폴더 보존
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("SKILL.md"), "내 것").unwrap();
    let mut w_foreign = Vec::new();
    let rf = install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &p2,
        &tier1(),
        &mut w_foreign,
        true,
        Some("2026-12-29T00:03:00Z"),
    )
    .unwrap();
    assert!(rf.installed.is_empty() && w_foreign.iter().any(|m| m.contains("건너뛰었다")));
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md")).unwrap(),
        "내 것"
    );

    // --no-cone sparse-checkout + __pycache__ 무시 검증
    let (_, sp_bare, sp_sha) = make_bare_repo(
        &sb,
        "sparse",
        &[
            ("root-big.txt", "xxxx"),
            ("inner/SKILL.md", "in"),
            ("outside/other.txt", "other"),
        ],
    );
    let sp_pack = PackManifestItem {
        source: file_uri(&sp_bare),
        commit: Some(sp_sha),
        path: Some("inner".into()),
        ..p1
    };
    let dl = sb.join("dl-sparse");
    fs::create_dir_all(&dl).unwrap();
    let checked_repo = download_pack_repo(&sp_pack, &dl, true, GIT_TIMEOUT).unwrap();
    assert!(checked_repo.join("inner/SKILL.md").is_file());
    assert!(!checked_repo.join("root-big.txt").exists());
    assert!(!checked_repo.join("outside/other.txt").exists());

    let py_origin = sb.join("py-origin");
    fs::create_dir_all(py_origin.join("scripts/__pycache__")).unwrap();
    fs::write(py_origin.join("SKILL.md"), "# py\n").unwrap();
    fs::write(py_origin.join("scripts/tool.py"), "x = 1\n").unwrap();
    fs::write(py_origin.join("scripts/__pycache__/tool.pyc"), b"\x00\x01").unwrap();
    let collected =
        collect_source_files_with_limits(&sb, &py_origin, 500, 5 * 1024 * 1024).unwrap();
    assert_eq!(collected.hashes.len(), 2);

    // 정션 공유 스킬 루트 중복 제거
    #[cfg(windows)]
    {
        let jhome = sb.join("jhome");
        let shared = sb.join("shared-skills");
        fs::create_dir_all(jhome.join(".claude")).unwrap();
        fs::create_dir_all(jhome.join(".agents")).unwrap();
        fs::create_dir_all(&shared).unwrap();
        init_profile_at(&jhome, &[AgentId::Claude, AgentId::Codex]).unwrap();
        let c_sk = jhome.join(".claude").join("skills");
        let x_sk = jhome.join(".agents").join("skills");
        for link in [&c_sk, &x_sk] {
            let mk_out = Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link)
                .arg(&shared)
                .output()
                .unwrap();
            assert!(mk_out.status.success());
        }
        let multi = PackManifestItem {
            agents: vec![AgentId::Claude, AgentId::Codex],
            ..p2
        };
        write_test_manifest(&packs_dir, &multi);
        assert_eq!(targets_for_pack_at(&jhome, &multi).len(), 1);
        let rj = install_manifest_pack_at(
            &jhome,
            Some(&packs_dir),
            &multi,
            &tier1(),
            &mut Vec::new(),
            true,
            Some("2026-12-29T00:04:00Z"),
        )
        .unwrap();
        assert_eq!(rj.installed.len(), 1);
        assert_eq!(installed_folders_at(&jhome, "demo").len(), 1);
        assert_eq!(
            remove_pack_approved_at(&jhome, "demo", &tier1(), &mut Vec::new(), None)
                .unwrap()
                .len(),
            1
        );
        let _ = fs::remove_dir(&c_sk);
        let _ = fs::remove_dir(&x_sk);
    }

    let _ = fs::remove_dir_all(&sb);
}
