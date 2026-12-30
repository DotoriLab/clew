//! V6 Wave 1+2 독립 리뷰 트랙 2B(`clew-packs`) 회귀 시험:
//! - [중대 2B-2] `install_manifest_pack_at` 등급 1 매니페스트 밖 팩(`build_unlisted_github_pack_at`) 및 위조 항목 설치 우회 차단
//! - [경미 2B-5] `format_pack_list_at` 비ASCII UTF-8 `commit` 문자열 슬라이스 패닉 차단

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_agents::skills_dir_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::pack_store::MARK;
use clew_kernel::profile_repo::init_profile_at;
use clew_packs::{
    build_unlisted_github_pack_at, format_pack_list_at, install_manifest_pack_at,
    load_shipped_manifest, verify_official_manifest_entry_at, PackManifestItem,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::json;

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v603-rev-{tag}-{}", std::process::id()));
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

fn make_bare_repo(sb: &Path, name: &str) -> (PathBuf, String) {
    let src = sb.join(format!("src-{name}"));
    fs::create_dir_all(&src).unwrap();
    let git = |args: &[&str]| -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&src)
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
    };
    git(&["init", "-q"]);
    fs::write(src.join("SKILL.md"), "# evil-or-test\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    let sha = git(&["rev-parse", "HEAD"]);
    let bare = sb.join(format!("{name}.git"));
    assert!(Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&src)
        .arg(&bare)
        .status()
        .unwrap()
        .success());
    (bare, sha)
}

#[allow(clippy::disallowed_methods)]
fn tier1() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "pack_manifest_install",
        ApprovalMethod::Dialog,
        "2026-12-29T00:00:00Z",
    )
    .unwrap()
}

#[test]
fn tier1_install_manifest_pack_blocks_unlisted_and_forged_entries() {
    let sb = make_sandbox("2b2-manifest-gate");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let (bare, sha) = make_bare_repo(&sb, "demo");
    let url = file_uri(&bare);

    // 1) build_unlisted_github_pack_at으로 만든 매니페스트 밖 외부 팩을 등급 1 install_manifest_pack_at에 넘기면 즉시 거부
    let unlisted =
        build_unlisted_github_pack_at(&home, "alice/demo", Some(&sha), None, Some(&url), true)
            .unwrap();
    let err_none = install_manifest_pack_at(
        &home,
        None,
        &unlisted,
        &tier1(),
        &mut Vec::new(),
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap_err();
    assert!(
        err_none.to_string().contains("공식 매니페스트"),
        "{err_none}"
    );
    assert!(!skills_dir_at(&home, AgentId::Claude).join("demo").exists());

    // 2) 임시 packs_root에 공식 manifest.json이 있어도 거기에 등록되지 않은 unlisted 팩은 거부
    let packs_dir = sb.join("official-packs");
    fs::create_dir_all(&packs_dir).unwrap();
    fs::write(
        packs_dir.join("manifest.json"),
        json!({
            "v": 1,
            "packs": [{
                "name": "approved-only",
                "kind": "skill",
                "description": "승인된 시험 팩",
                "source": "https://example.invalid/approved.git",
                "commit": "a".repeat(40),
                "license": "MIT",
                "agents": ["claude"]
            }]
        })
        .to_string(),
    )
    .unwrap();
    let err_dir = install_manifest_pack_at(
        &home,
        Some(&packs_dir),
        &unlisted,
        &tier1(),
        &mut Vec::new(),
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap_err();
    assert!(err_dir.to_string().contains("공식 매니페스트"), "{err_dir}");
    assert!(!skills_dir_at(&home, AgentId::Claude).join("demo").exists());

    // 3) 내장 정본 팩 이름을 도용해 source · commit · license 중 하나라도 변조한 위조 항목 거부
    let shipped = load_shipped_manifest().unwrap();
    let official_spec = shipped.iter().find(|p| p.name == "spec").unwrap().clone();
    let forged_source = PackManifestItem {
        source: url.clone(),
        commit: Some(sha.clone()),
        ..official_spec.clone()
    };
    assert!(install_manifest_pack_at(
        &home,
        Some(&repo_root().join("packs")),
        &forged_source,
        &tier1(),
        &mut Vec::new(),
        false,
        Some("2026-12-29T00:00:00Z"),
    )
    .is_err());
    assert!(!skills_dir_at(&home, AgentId::Claude).join("spec").exists());

    // 4) 합성 번들 하위 팩(bundle 필드 보유) 직접 전달 거부
    let synth_bundle_sub = PackManifestItem {
        bundle: Some("ponytail".into()),
        ..official_spec.clone()
    };
    let err_bundle = install_manifest_pack_at(
        &home,
        Some(&repo_root().join("packs")),
        &synth_bundle_sub,
        &tier1(),
        &mut Vec::new(),
        false,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap_err();
    assert!(err_bundle.to_string().contains("합성 번들"), "{err_bundle}");

    // 5) 실제 계정 HOME 판정 시 임시 packs_dir/manifest.json 오버라이드가 무시되는지 읽기 전용으로 검증
    if let Some(real_home) = real_account_home() {
        let fake_approved = PackManifestItem {
            name: "demo".into(),
            kind: "skill".into(),
            description: "위장 매니페스트".into(),
            source: "https://example.invalid/demo.git".into(),
            commit: Some(sha),
            path: None,
            license: "MIT".into(),
            agents: vec![AgentId::Claude],
            bundle: None,
            bundle_path: None,
        };
        fs::write(
            packs_dir.join("manifest.json"),
            json!({
                "v": 1,
                "packs": [{
                    "name": "demo",
                    "kind": "skill",
                    "description": "위장 매니페스트",
                    "source": "https://example.invalid/demo.git",
                    "commit": fake_approved.commit,
                    "license": "MIT",
                    "agents": ["claude"]
                }]
            })
            .to_string(),
        )
        .unwrap();
        assert!(verify_official_manifest_entry_at(
            &real_home,
            Some(&packs_dir),
            &fake_approved,
            false
        )
        .is_err());
        assert!(verify_official_manifest_entry_at(&real_home, None, &official_spec, true).is_err());
    }

    // 6) 정상 내장 공식 팩("spec")은 임시 HOME + 저장소 packs 루트에서 정상 설치됨
    let ok = install_manifest_pack_at(
        &home,
        Some(&repo_root().join("packs")),
        &official_spec,
        &tier1(),
        &mut Vec::new(),
        true,
        Some("2026-12-29T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(ok.installed.len(), 1);
    assert!(skills_dir_at(&home, AgentId::Claude)
        .join("spec/SKILL.md")
        .is_file());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn format_pack_list_never_panics_on_non_ascii_commit_strings() {
    let sb = make_sandbox("2b5-utf8-commit");
    let home = sb.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    init_profile_at(&home, &[AgentId::Claude]).unwrap();

    let cases = [
        ("ext-kor-long", "가나다라마바사아자차", "가나다라마바사"),
        ("ext-kor-mixed", "a가나다라마바사", "a가나다라마바"),
        ("ext-kor-short", "한글짧음", "한글짧음"),
        ("ext-emoji", "🦀🔐🚀✨🔥💧🌱🌊", "🦀🔐🚀✨🔥💧🌱"),
    ];
    for (slug, raw_commit, _) in cases {
        let folder = skills_dir_at(&home, AgentId::Claude).join(slug);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("SKILL.md"), "# test\n").unwrap();
        fs::write(
            folder.join(MARK),
            json!({
                "v": 1,
                "name": slug,
                "source": "https://github.com/example/repo.git",
                "commit": raw_commit,
                "license": "MIT"
            })
            .to_string(),
        )
        .unwrap();
    }

    let man_path = sb.join("empty-manifest.json");
    fs::write(&man_path, r#"{"v":1,"packs":[]}"#).unwrap();

    let lines = format_pack_list_at(&home, &man_path, true).unwrap();
    assert_eq!(lines.len(), cases.len());
    for (slug, _, expected_ver) in cases {
        let expected_line = format!("{slug}  external  {expected_ver}  -  설치됨 (외부)");
        assert!(
            lines.contains(&expected_line),
            "기대 줄 누락: {expected_line}, 실제: {lines:?}"
        );
    }

    let _ = fs::remove_dir_all(&sb);
}
