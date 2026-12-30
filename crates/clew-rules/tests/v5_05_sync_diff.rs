//! V5-05 · V7-02 `clew-rules::sync_write` 임시 HOME 순수 Rust 자기완결 회귀 시험
//! (`Approval` 등급 구조적 차단 · 볼트 회전 · 사용자 바이트 및 CRLF 보존 · `remove_all_regions_at`).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::global_instruction_file_at;
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::profile_repo::{init_profile_at, merge_agents_at, set_orca_at};
use clew_platform::{os_temp_candidates, real_account_home};
use clew_rules::{
    recorded_vaults_at, remove_all_regions_at, sync_all_at, sync_approved_at, SyncWriteError,
};

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v505-sync-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

#[test]
fn sync_write_enforces_approval_tier_rotates_vaults_and_restores_user_bytes() {
    let sb = make_temp_sandbox("diff");
    let rs_home = sb.join("rs_home");
    let rs_v1 = sb.join("rs_vault_1");
    let rs_v2 = sb.join("rs_vault_2");
    for d in [&rs_home, &rs_v1, &rs_v2] {
        fs::create_dir_all(d).unwrap();
    }

    // 기존 사용자 내용이 있는 CLAUDE.md(CRLF) + 빈 GEMINI.md + 없는 AGENTS.md
    let user_claude = "# 내 규칙\r\n- 한글 보존\r\n";
    let claude_md = global_instruction_file_at(&rs_home, AgentId::Claude);
    let agy_md = global_instruction_file_at(&rs_home, AgentId::Antigravity);
    let codex_md = global_instruction_file_at(&rs_home, AgentId::Codex);
    fs::create_dir_all(claude_md.parent().unwrap()).unwrap();
    fs::create_dir_all(agy_md.parent().unwrap()).unwrap();
    fs::create_dir_all(codex_md.parent().unwrap()).unwrap();
    fs::write(&claude_md, user_claude.as_bytes()).unwrap();
    fs::write(&agy_md, b"").unwrap();

    init_profile_at(&rs_home, &AgentId::ALL).unwrap();
    set_orca_at(&rs_home, Some(&rs_v1.to_string_lossy())).unwrap();

    // 등급 0 Approval은 sync_approved_at에서 구조적으로 거부되어야 한다.
    let tier0 = test_mint(
        ApprovalTier::Tier0,
        "enable_extra",
        ApprovalMethod::Immediate,
    );
    assert!(matches!(
        sync_approved_at(&rs_home, None, &tier0),
        Err(SyncWriteError::InsufficientTier { have: 0, need: 1 })
    ));

    // 등급 1 Approval로 첫 반영 -> 볼트 2로 회전(옛 볼트 1 자동 해제·빈 파일 삭제) -> remove_all_regions_at
    let tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let (changed1, warns1) = sync_approved_at(&rs_home, None, &tier1).unwrap();
    assert_eq!(changed1.len(), 4);
    assert!(warns1.is_empty());
    assert!(rs_v1.join("AGENTS.md").is_file());

    // 볼트 경로를 v2로 변경하면 v1/AGENTS.md(clew가 생성한 파일)가 자동 삭제되고 v2에 기록된다.
    set_orca_at(&rs_home, Some(&rs_v2.to_string_lossy())).unwrap();
    let (changed2, warns2) = sync_approved_at(&rs_home, None, &tier1).unwrap();
    assert_eq!(changed2.len(), 2);
    assert!(warns2.is_empty());
    assert!(!rs_v1.join("AGENTS.md").exists());
    assert!(rs_v2.join("AGENTS.md").is_file());
    assert_eq!(recorded_vaults_at(&rs_home), vec![rs_v2.join("AGENTS.md")]);

    for p in [&claude_md, &codex_md, &agy_md, &rs_v2.join("AGENTS.md")] {
        let txt = fs::read_to_string(p).unwrap();
        assert!(txt.contains("<!-- BEGIN CLEW -->") && txt.contains("<!-- END CLEW -->"));
    }
    assert!(fs::read(&claude_md)
        .unwrap()
        .windows(2)
        .any(|w| w == b"\r\n"));

    let mut rm_warns = Vec::new();
    let rm_changed = remove_all_regions_at(&rs_home, &mut rm_warns).unwrap();
    assert_eq!(rm_changed.len(), 4);
    assert!(rm_warns.is_empty());

    assert_eq!(fs::read(&claude_md).unwrap(), user_claude.as_bytes());
    assert!(fs::read(&codex_md).unwrap().is_empty());
    assert!(fs::read(&agy_md).unwrap().is_empty());
    assert!(fs::read(rs_v2.join("AGENTS.md")).unwrap().is_empty());

    // 임시 HOME에서는 승인 없이도 sync_all_at 통과
    let _ = sync_all_at(&rs_home, None, None, false).unwrap();

    // 비임시 격리 폴더(`D:/Temp/clew-verify/...`)에서는 승인 없음 · 등급 0 Approval 모두 ConfirmRequired로 구조적 차단!
    let verify_root = Path::new("D:/Temp/clew-verify");
    if verify_root.is_dir() {
        let nt_home = verify_root.join(format!("v505-nontemp-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&nt_home);
        fs::create_dir_all(nt_home.join(".claude")).unwrap();
        init_profile_at(&nt_home, &[AgentId::Claude]).unwrap();
        assert!(matches!(
            sync_all_at(&nt_home, None, None, false),
            Err(SyncWriteError::ConfirmRequired { count: 1 })
        ));
        assert!(matches!(
            sync_all_at(&nt_home, None, Some(&tier0), false),
            Err(SyncWriteError::ConfirmRequired { count: 1 })
        ));
        let (nt_first, _) = sync_all_at(&nt_home, None, None, true).unwrap();
        assert_eq!(nt_first.len(), 1);

        fs::create_dir_all(nt_home.join(".codex")).unwrap();
        merge_agents_at(&nt_home, &[AgentId::Codex]).unwrap();
        assert!(matches!(
            sync_all_at(&nt_home, None, None, true),
            Err(SyncWriteError::ConfirmRequired { count: 1 })
        ));
        let (nt_changed, _) = sync_all_at(&nt_home, None, Some(&tier1), false).unwrap();
        assert_eq!(nt_changed.len(), 1);
        let _ = fs::remove_dir_all(&nt_home);
    }

    let _ = fs::remove_dir_all(&sb);
}
