//! V5-05 · V7-02 `clew-install::update_privacy` (`check_update_at` · `apply_update_at` · `privacy` 상태/동의/`wipe_at`)
//! 임시 HOME 순수 Rust 자기완결 회귀 시험.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_contracts::{Approval, ApprovalMethod, ApprovalTier, ConsentValue};
use clew_install::{
    apply_update_at, check_update_at, consent_notice_at, consent_text_at, pause_collection_at,
    record_consent_at, resume_collection_at, wipe_at, wipe_plan_at,
};
use clew_kernel::state::{ensure_salt_at, read_pause_at, read_salt_at};
use clew_platform::{os_temp_candidates, real_account_home};

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v505-updpriv-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_git(cwd: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@localhost",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn update_fast_forward_and_privacy_wipe_cover_all_eight_categories() {
    let sb = make_temp_sandbox("all");

    // 1) 로컬 bare upstream 기반 update fast-forward 검증 (외부 네트워크 접속 0건)
    let seed = sb.join("seed");
    let bare = sb.join("upstream.git");
    let rs_clone = sb.join("rs_clone");
    fs::create_dir_all(&seed).unwrap();
    run_git(&seed, &["init", "-q", "-b", "main"]);
    fs::write(seed.join("README.md"), "v1\n").unwrap();
    run_git(&seed, &["add", "-A"]);
    run_git(&seed, &["commit", "-q", "-m", "init"]);
    run_git(
        &sb,
        &[
            "clone",
            "--bare",
            "-q",
            &seed.to_string_lossy(),
            &bare.to_string_lossy(),
        ],
    );
    run_git(
        &sb,
        &[
            "clone",
            "-q",
            &bare.to_string_lossy(),
            &rs_clone.to_string_lossy(),
        ],
    );

    // 업스트림에 새 커밋(조각 + 에이전트 정의 포함) 푸시
    fs::create_dir_all(seed.join("clew/core/fragments")).unwrap();
    fs::create_dir_all(seed.join("clew/agents")).unwrap();
    fs::write(seed.join("clew/core/fragments/10_core.md"), "# core\n").unwrap();
    fs::write(seed.join("clew/agents/demo.md"), "# demo\n").unwrap();
    run_git(&seed, &["add", "-A"]);
    run_git(
        &seed,
        &["commit", "-q", "-m", "feat: update fragments and agents"],
    );
    run_git(&seed, &["push", "-q", &bare.to_string_lossy(), "HEAD:main"]);

    let preview = check_update_at(&rs_clone).unwrap();
    assert_ne!(preview.old_head, preview.new_head);
    assert!(preview.fragments);
    assert!(preview.skills);
    assert_eq!(preview.log.len(), 1);

    let tier0 = test_mint(ApprovalTier::Tier0, "noop", ApprovalMethod::Immediate);
    assert!(apply_update_at(&preview, &tier0).is_err());

    let tier1 = test_mint(ApprovalTier::Tier1, "update", ApprovalMethod::Dialog);
    apply_update_at(&preview, &tier1).unwrap();
    assert!(rs_clone.join("clew/core/fragments/10_core.md").is_file());

    // 2) privacy 상태 · 동의 · wipe 8개 범주 및 salt 회전 검증
    let rs_home = sb.join("rs_priv_home");
    let rs_local = sb.join("rs_priv_local").join("clew");
    fs::create_dir_all(rs_local.join("signals")).unwrap();
    fs::create_dir_all(rs_home.join(".clew/pending/inbox")).unwrap();
    ensure_salt_at(&rs_local.join("state.json")).unwrap();
    fs::write(rs_local.join("signals/signals.claude.jsonl"), "{}\n").unwrap();
    fs::write(rs_local.join("signals/signals.codex.jsonl.9.tmp"), "{}\n").unwrap();
    fs::write(
        rs_home.join(".clew/pending/20261228T000000Z-aaaaaa.json"),
        "{}",
    )
    .unwrap();
    fs::write(rs_home.join(".clew/pending/inbox/sub.json"), "{}").unwrap();
    fs::write(rs_local.join("notified.claude.json"), "{}").unwrap();
    fs::write(rs_local.join("stats.json"), "{}").unwrap();
    fs::write(rs_local.join("stats.json.9.tmp"), "{}").unwrap();
    fs::write(rs_local.join("rule_use.json"), "{}").unwrap();
    fs::write(rs_local.join("vault_index.sqlite3"), "db").unwrap();
    fs::write(rs_local.join("vault_index.sqlite3-wal"), "wal").unwrap();
    fs::write(rs_local.join("hook_errors.claude.jsonl"), "{}\n").unwrap();
    fs::write(rs_local.join("safety_warns.codex.jsonl.1"), "{}\n").unwrap();

    let old_salt = read_salt_at(&rs_local.join("state.json")).unwrap();
    pause_collection_at(&rs_local).unwrap();
    assert!(read_pause_at(&rs_local.join("state.json")));
    resume_collection_at(&rs_local).unwrap();
    assert!(!read_pause_at(&rs_local.join("state.json")));
    record_consent_at(&rs_local, ConsentValue::Yes, Some("2026-12-28T00:00:00Z")).unwrap();
    assert_eq!(consent_text_at(&rs_local), "예 (2026-12-28T00:00:00Z)");
    assert!(consent_notice_at(&rs_local).contains("60일"));

    let rs_plan: Vec<(String, usize)> = wipe_plan_at(&rs_home, &rs_local)
        .into_iter()
        .map(|(k, v)| (k, v.len()))
        .collect();
    assert_eq!(
        rs_plan.len(),
        8,
        "8개 삭제 범주가 모두 탐지되어야 함: {rs_plan:?}"
    );
    assert!(
        rs_plan.iter().all(|(_, n)| *n > 0),
        "삭제 전 8개 범주 모두 파일이 있어야 함: {rs_plan:?}"
    );
    let (rs_removed, rs_errs) = wipe_at(&rs_home, &rs_local, &tier1).unwrap();
    assert!(rs_errs.is_empty());
    assert_eq!(rs_plan, rs_removed);
    assert!(
        wipe_plan_at(&rs_home, &rs_local)
            .iter()
            .all(|(_, files)| files.is_empty()),
        "wipe_at 이후 8개 범주의 파일 목록이 모두 비워져야 함"
    );
    let new_salt = read_salt_at(&rs_local.join("state.json")).unwrap();
    assert_ne!(old_salt, new_salt);

    let _ = fs::remove_dir_all(&sb);
}
