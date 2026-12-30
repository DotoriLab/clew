//! V5-05 · V7-02 `clew-packs` (`modes_apply` · `store_write` · `lenses.json`/`.clew-disabled-skills/` 백업 이관)
//! 임시 HOME 순수 Rust 자기완결 회귀 시험.

use std::fs;
use std::path::PathBuf;

use clew_agents::skills_dir_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::profile_repo::{init_profile_at, read_profile_repo_at};
use clew_packs::{
    apply_modes_at, collect_to_pool_at, install_staged_pack_at,
    migrate_legacy_lenses_and_disabled_skills_at, remove_all_packs_at, remove_pack_at,
    PackManifestItem, DISABLED_SKILLS_DIR,
};
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v505-packs-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[allow(clippy::disallowed_methods)]
fn test_mint_tier1() -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "mode_switch",
        ApprovalMethod::Dialog,
        "2026-12-28T00:00:00Z",
    )
    .unwrap()
}

#[test]
fn packs_store_write_modes_apply_and_legacy_lens_migration_work_end_to_end() {
    let sb = make_temp_sandbox("diff");
    let rs_home = sb.join("rs_home");
    let staged_spec = sb.join("staged_spec");
    let staged_clash = sb.join("staged_clash");
    for d in [&rs_home, &staged_spec, &staged_clash] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(staged_spec.join("SKILL.md"), "# spec 스킬\n본문\n").unwrap();
    fs::write(staged_clash.join("SKILL.md"), "# clash 디자인 스킬\n본문\n").unwrap();

    fs::create_dir_all(rs_home.join(".claude")).unwrap();
    fs::create_dir_all(rs_home.join(".codex")).unwrap();
    init_profile_at(&rs_home, &[AgentId::Claude, AgentId::Codex]).unwrap();

    let spec_pack = PackManifestItem {
        name: "spec".to_string(),
        kind: "skill".to_string(),
        description: "사양 합의".to_string(),
        source: "local".to_string(),
        commit: None,
        path: None,
        license: "MIT".to_string(),
        agents: vec![AgentId::Claude, AgentId::Codex],
        bundle: None,
        bundle_path: None,
    };
    let clash_pack = PackManifestItem {
        name: "clash".to_string(),
        kind: "skill".to_string(),
        description: "UI 리뷰".to_string(),
        source: "local".to_string(),
        commit: None,
        path: None,
        license: "MIT".to_string(),
        agents: vec![AgentId::Claude, AgentId::Codex],
        bundle: None,
        bundle_path: None,
    };

    // 1) 두 팩 설치 -> core 모드 전환(spec 유지, clash 비활성화 + 관리 구간 배정표 자동 sync)
    let r1 = install_staged_pack_at(
        &rs_home,
        &spec_pack,
        &staged_spec,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(r1.installed.len(), 2);
    let r2 = install_staged_pack_at(
        &rs_home,
        &clash_pack,
        &staged_clash,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(r2.installed.len(), 2);

    let collected = collect_to_pool_at(&rs_home, true, Some("2026-12-28T00:00:00Z")).unwrap();
    assert!(collected.warnings.is_empty());

    let tier1 = test_mint_tier1();
    let mode_res = apply_modes_at(
        &rs_home,
        &["core".to_string()],
        Some(&tier1),
        None,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(mode_res.active, vec!["core"]);
    assert_eq!(mode_res.deactivated, vec!["clash"]);
    assert!(skills_dir_at(&rs_home, AgentId::Claude)
        .join("spec")
        .is_dir());
    assert!(!skills_dir_at(&rs_home, AgentId::Claude)
        .join("clash")
        .exists());

    let mode_json: Value =
        serde_json::from_str(&fs::read_to_string(rs_home.join(".clew").join("mode.json")).unwrap())
            .unwrap();
    assert_eq!(mode_json, json!({"v": 1, "active": ["core"]}));
    let claude_md = fs::read_to_string(rs_home.join(".claude").join("CLAUDE.md")).unwrap();
    assert!(claude_md.contains("<!-- BEGIN CLEW -->") && claude_md.contains("<!-- END CLEW -->"));

    // 2) 사용자 수정 스킬 백업 제거 검증 + 옛 lenses.json / .clew-disabled-skills/ 백업 후 이관 검증
    fs::write(
        skills_dir_at(&rs_home, AgentId::Claude)
            .join("spec")
            .join("MY_NOTE.md"),
        "내 수정본",
    )
    .unwrap();
    let mut rm_warns = Vec::new();
    let removed = remove_pack_at(
        &rs_home,
        "spec",
        &mut rm_warns,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(removed.len(), 2);
    assert!(
        !rm_warns.is_empty(),
        "사용자 수정본은 백업 경고가 남아야 한다"
    );

    fs::write(
        rs_home.join(".clew").join("lenses.json"),
        r#"{"my-preset":["anvil","ship"],"all":["*"]}"#,
    )
    .unwrap();
    let stash_skill = skills_dir_at(&rs_home, AgentId::Claude)
        .join(DISABLED_SKILLS_DIR)
        .join("anvil");
    fs::create_dir_all(&stash_skill).unwrap();
    fs::write(stash_skill.join("SKILL.md"), "# anvil\n").unwrap();

    let mig = migrate_legacy_lenses_and_disabled_skills_at(&rs_home, Some("2026-12-28T00:00:00Z"))
        .unwrap();
    assert_eq!(mig.migrated_lenses, vec!["my-preset"]);
    assert!(!rs_home.join(".clew").join("lenses.json").exists());
    let first_bak = rs_home
        .join(".clew")
        .join("backup")
        .join("lens")
        .join("lenses-20261228T000000Z.json");
    assert!(first_bak.is_file());
    assert!(skills_dir_at(&rs_home, AgentId::Claude)
        .join("anvil")
        .is_dir());
    let loaded_prof = read_profile_repo_at(&rs_home).unwrap();
    assert_eq!(
        loaded_prof
            .custom_modes
            .iter()
            .find(|(k, _)| k == "my-preset")
            .map(|(_, v)| v),
        Some(&vec!["anvil".to_string(), "ship".to_string()])
    );

    // 2b) 동일 시각 재실행 시 기존 백업을 덮어쓰지 않고 `-1.json`으로 분리하며,
    //     기존 `modes` 충돌 프리셋과 잘못된 형식 프리셋을 모두 warnings에 남기는지 검증 (경미 8)
    fs::write(
        rs_home.join(".clew").join("lenses.json"),
        r#"{"my-preset":["other"],"bad-preset":"not-an-array","fresh-preset":["ship"]}"#,
    )
    .unwrap();
    let mig2 = migrate_legacy_lenses_and_disabled_skills_at(&rs_home, Some("2026-12-28T00:00:00Z"))
        .unwrap();
    assert_eq!(mig2.migrated_lenses, vec!["fresh-preset"]);
    assert!(mig2.warnings.iter().any(|w| w.contains("my-preset")));
    assert!(mig2.warnings.iter().any(|w| w.contains("bad-preset")));
    let second_bak = rs_home
        .join(".clew")
        .join("backup")
        .join("lens")
        .join("lenses-20261228T000000Z-1.json");
    assert!(first_bak.is_file());
    assert!(second_bak.is_file());
    assert_ne!(
        fs::read(&first_bak).unwrap(),
        fs::read(&second_bak).unwrap()
    );

    // 2c) 손상된 lenses.json 또는 profile.json 부재 시 원본을 삭제하지 않고 경고와 함께 남겨야 한다
    fs::write(rs_home.join(".clew").join("lenses.json"), b"{corrupt-json").unwrap();
    let mig_corrupt =
        migrate_legacy_lenses_and_disabled_skills_at(&rs_home, Some("2026-12-28T00:00:00Z"))
            .unwrap();
    assert!(rs_home.join(".clew").join("lenses.json").is_file());
    assert!(mig_corrupt
        .warnings
        .iter()
        .any(|w| w.contains("손상된 JSON")));
    fs::remove_file(rs_home.join(".clew").join("lenses.json")).unwrap();

    let no_prof_home = sb.join("no_prof_home");
    fs::create_dir_all(no_prof_home.join(".clew")).unwrap();
    fs::write(
        no_prof_home.join(".clew").join("lenses.json"),
        r#"{"solo":["spec"]}"#,
    )
    .unwrap();
    let mig_noprof =
        migrate_legacy_lenses_and_disabled_skills_at(&no_prof_home, Some("2026-12-28T00:00:00Z"))
            .unwrap();
    assert!(no_prof_home.join(".clew").join("lenses.json").is_file());
    assert!(mig_noprof
        .warnings
        .iter()
        .any(|w| w.contains("profile.json이 없어")));

    let mut all_warns = Vec::new();
    let _ = remove_all_packs_at(&rs_home, &mut all_warns, Some("2026-12-28T00:00:00Z")).unwrap();
    assert!(!rs_home.join(".clew").join("mode.json").exists());

    let _ = fs::remove_dir_all(&sb);
}
