use std::fs;
use std::path::Path;

use super::*;

fn create_test_dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

#[test]
fn parses_yaml_frontmatter_variants_and_rejects_malformed_frontmatter() {
    let literal = "---\nname: s1\ndescription: |\n  첫째 줄\n  둘째 줄\n---\n본문\n";
    assert_eq!(
        extract_yaml_description(literal).as_deref(),
        Some("첫째 줄\n둘째 줄")
    );

    let folded = "---\nname: s2\ndescription: >-\n  first\n  second\n\n  para2\n---\n";
    assert_eq!(
        extract_yaml_description(folded).as_deref(),
        Some("first second\n\npara2")
    );

    let dquoted = "---\ndescription: \"hello \\\"world\\\"\"\n---\n";
    assert_eq!(
        extract_yaml_description(dquoted).as_deref(),
        Some("hello \"world\"")
    );

    let squoted = "---\ndescription: 'it''s fine'\n---\n";
    assert_eq!(
        extract_yaml_description(squoted).as_deref(),
        Some("it's fine")
    );

    let fullwidth_blank = "---\ndescription: |\n  text\n\u{3000}\n---";
    assert_eq!(
        extract_yaml_description(fullwidth_blank).as_deref(),
        Some("text")
    );
    let fullwidth_folded = "---\ndescription: >\n  text\n\u{3000}\n  more\n---";
    assert_eq!(
        extract_yaml_description(fullwidth_folded).as_deref(),
        Some("text\n\nmore")
    );

    assert_eq!(extract_yaml_description("---\ndescription: nope\n"), None);
    assert_eq!(
        extract_yaml_description("---\ndescription: \"unclosed\n---\n"),
        None
    );
    assert_eq!(
        extract_yaml_description("---\ndescription: ok\n: [bad\n---\n"),
        None
    );
    assert_eq!(
        extract_yaml_description("---\ndescription:\n  - a\n  - b\n---\n"),
        None
    );
}

#[test]
fn counts_valid_linked_skill_folder_and_skips_broken_link() {
    let base = std::env::temp_dir().join(format!("clew-obs-link-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let skills_root = home.join(".claude").join("skills");
    let ext = home.join("ext-orca-skill");
    fs::create_dir_all(skills_root.join("normal")).unwrap();
    fs::create_dir_all(&ext).unwrap();

    fs::write(
        skills_root.join("normal").join("SKILL.md"),
        "---\nname: normal\ndescription: normal skill\n---\n",
    )
    .unwrap();
    fs::write(
        ext.join("SKILL.md"),
        "---\nname: orca-cli\ndescription: linked orca skill\n---\n",
    )
    .unwrap();

    let linked = skills_root.join("orca-cli");
    assert!(create_test_dir_link(&ext, &linked));

    // 깨진 대상 정션/심볼릭 링크는 건너뛰어야 한다.
    let missing_target = home.join("missing-target");
    fs::create_dir_all(&missing_target).unwrap();
    let broken = skills_root.join("broken-link");
    if create_test_dir_link(&missing_target, &broken) {
        let _ = fs::remove_dir_all(&missing_target);
    }

    let cost = skill_description_cost_at(&home, AgentId::Claude);
    let names: Vec<&str> = cost.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["normal", "orca-cli"]);
    assert_eq!(cost.skill_count, 2);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn assay_and_stem_two_pack_static_token_cost_under_120() {
    // V7-02 ④ (`tests/test_assay.py:562-573` · C4 F-03 이관): `assay` · `stem` 두 팩의 상시 노출 설명 토큰 합계가 120 미만이어야 한다.
    const ASSAY_SKILL_MD: &str = include_str!("../../../packs/assay/SKILL.md");
    const STEM_SKILL_MD: &str = include_str!("../../../packs/stem/SKILL.md");

    let desc_a =
        extract_yaml_description(ASSAY_SKILL_MD).expect("packs/assay/SKILL.md description");
    let desc_s = extract_yaml_description(STEM_SKILL_MD).expect("packs/stem/SKILL.md description");
    assert!(!desc_a.is_empty() && !desc_s.is_empty());

    let total = clew_kernel::tokens::estimate_tokens(&desc_a)
        + clew_kernel::tokens::estimate_tokens(&desc_s);
    assert!(
        total < 120,
        "assay + stem 2팩 상시 토큰 합계가 120 미만이어야 함: {total}"
    );
}
