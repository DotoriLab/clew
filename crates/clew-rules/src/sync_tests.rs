//! `crates/clew-rules/src/sync.rs` 읽기 전용 동기화 계획기 단위 시험.

use std::fs;

use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

use crate::sync::{no_regions_at, plan_apply_region_bytes, plan_remove_region_bytes, plan_sync_at};

#[test]
fn plans_region_insert_replace_remove_and_detects_stale_regions() {
    let applied = plan_apply_region_bytes(b"# user\r\n", "line1\nline2").unwrap();
    assert_eq!(
        applied,
        b"# user\r\n<!-- BEGIN CLEW -->\r\nline1\r\nline2\r\n<!-- END CLEW -->\r\n"
    );
    let removed = plan_remove_region_bytes(&applied).unwrap();
    assert_eq!(removed, b"# user\r\n");

    // 개행 없는 원본 끝에 붙인 뒤 제거하면 원본이 바이트 단위로 복원되어야 한다.
    let no_nl = plan_apply_region_bytes(b"hello", "rule").unwrap();
    assert_eq!(plan_remove_region_bytes(&no_nl).unwrap(), b"hello");

    let home = std::env::temp_dir().join(format!("clew-rules-sync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let repo = home.join(".clew").join("profile");
    fs::create_dir_all(repo.join("rules")).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(
        repo.join("profile.json"),
        r#"{"language":"ko","agents":["claude"]}"#,
    )
    .unwrap();
    git_at_raw(&repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
    git_at_raw(
        &repo,
        &["config", "--local", "user.name", "clew"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &repo,
        &["config", "--local", "user.email", "clew@localhost"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &repo,
        &["add", "--", "profile.json"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();
    git_at_raw(
        &repo,
        &["commit", "-q", "-m", "init"],
        None,
        PROFILE_GIT_TIMEOUT,
    )
    .unwrap();

    assert!(no_regions_at(&home));
    let plans = plan_sync_at(&home, None).unwrap();
    assert_eq!(plans.len(), 1);
    fs::write(&plans[0].0, &plans[0].1).unwrap();
    assert!(!no_regions_at(&home));
    assert!(plan_sync_at(&home, None).unwrap().is_empty());

    let _ = fs::remove_dir_all(&home);
}
