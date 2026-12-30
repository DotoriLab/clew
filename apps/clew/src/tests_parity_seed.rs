//! `TwinSandbox`의 순수 Rust `init` 시드 격리 도우미 (치명 0-1 회귀 방지 · V7-02):
//! `FakeUserPathBackend`로 실제 `HKCU\Environment\Path`에 절대 쓰지 않고 격리 임시 HOME을 초기화한다.

use std::fs;
use std::path::Path;

use clew_agents::exe_name;
use clew_contracts::{sha256_hex, Approval, ApprovalMethod, ApprovalTier, ConsentValue};
use clew_install::{
    add_to_path_at, install_at, planned_agents_at, record_consent_at, FakeUserPathBackend,
    InstallOptions, REG_EXPAND_SZ_KIND,
};
use clew_platform::read_system_user_path;

use crate::commands::consent_flow::audit_new_profile_commits;

#[allow(clippy::disallowed_methods)]
fn mint_seed_approval(now_iso: &str) -> Approval {
    Approval::__mint_from_consent(
        ApprovalTier::Tier1,
        "init_first_install",
        ApprovalMethod::AssumeYes,
        now_iso,
    )
    .unwrap()
}

pub(super) fn read_hkcu_user_path_readonly() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    let (val, kind) = read_system_user_path().unwrap_or_else(|_| (String::new(), 0));
    sha256_hex(format!("{kind}:{val}").as_bytes())
}

pub(super) fn seed_initialized_home_pure_rust(
    home: &Path,
    local: &Path,
    bin_src: &Path,
    repo_root: &Path,
    test_now: &str,
) {
    fs::create_dir_all(bin_src).unwrap();
    for stem in ["clew-hook", "clew-sh", "clew"] {
        fs::write(
            bin_src.join(exe_name(stem)),
            format!("fake-{stem}-bin").as_bytes(),
        )
        .unwrap();
    }

    let hkcu_before = read_hkcu_user_path_readonly();
    let (agents, _) = planned_agents_at(home, Some(repo_root)).unwrap();
    let approval = mint_seed_approval(test_now);
    let mut fake_path = FakeUserPathBackend::new(String::new(), REG_EXPAND_SZ_KIND);

    let opts = InstallOptions {
        agents,
        orca: false,
        orca_vault: None,
        with_extras: Vec::new(),
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&approval),
        first_install: true,
        bin_src_dir: Some(bin_src.to_path_buf()),
        env_bin_src_dir: None,
        dev_repo_root: Some(repo_root.to_path_buf()),
        cmd_prefix_override: None,
        orca_profiles_override: Some(Vec::new()),
        local_data_dir: local.to_path_buf(),
        test_now: Some(test_now.to_string()),
    };
    install_at(home, &opts, &mut fake_path).expect("순수 Rust init 시드");
    let _ = add_to_path_at(home, &mut fake_path).unwrap();
    audit_new_profile_commits(
        home,
        None,
        approval.tier(),
        approval.action(),
        Some(approval.method()),
        Some(test_now),
    )
    .unwrap();
    record_consent_at(local, ConsentValue::Yes, Some(test_now)).unwrap();

    let hkcu_after = read_hkcu_user_path_readonly();
    assert_eq!(
        hkcu_before, hkcu_after,
        "init 시드가 실제 HKCU\\Environment\\Path를 변경해서는 안 됨"
    );
}
