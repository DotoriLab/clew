//! `toggler` 인프로세스 도메인 실행부: 외부 `clew.exe` 프로세스를 띄우지 않고
//! `clew-install` · `clew-rules` · `clew-consent` 도메인 크레이트를 직접 호출한다 (V7-04 · V7-05).

use std::env;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::global_instruction_file_at;
use clew_consent::{
    inspect_unapproved_commits_at, profile_head_sha_at, record_new_profile_commits_at, Approval,
    ApprovalTier, ConsentAction,
};
use clew_contracts::{is_known_extra_name, AgentId};
use clew_install::{
    detect_checkout_root_at, install_with_warnings_at, pause_collection_at, planned_agents_at,
    read_path_shim_snapshot_at, resolve_user_path_backend_for, resume_collection_at,
    InstallOptions, UserPathBackend, TEST_USER_PATH_FILE_ENV,
};
use clew_rules::no_regions_at;

use crate::model::{resolve_local_app_data, HarnessItem, Origin, ToggleAction};

use super::Result;

/// 사용자 PATH를 절대 수정하지 않고 기존 스냅샷을 보존하는 읽기 전용 백엔드.
/// 가짜 기본값(`C:\tools;`)이 실제 `~/.clew/backup/shim/path_shim_snapshot.json`에 기록되는 것을 차단한다.
struct ReadOnlyUserPathBackend {
    home: PathBuf,
    inner: Box<dyn UserPathBackend>,
}

impl ReadOnlyUserPathBackend {
    fn for_home(home: &Path) -> Self {
        let env_test = env::var(TEST_USER_PATH_FILE_ENV).ok();
        Self {
            home: home.to_path_buf(),
            inner: resolve_user_path_backend_for(home, env_test.as_deref()),
        }
    }
}

impl UserPathBackend for ReadOnlyUserPathBackend {
    fn read_user_path(&self) -> io::Result<(String, u32)> {
        if let Some(snap) = read_path_shim_snapshot_at(&self.home, None) {
            return Ok((snap.user_path, snap.user_path_kind));
        }
        self.inner.read_user_path()
    }

    fn write_user_path(&mut self, _value: &str, _kind: u32) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "clew-ui 토글러는 사용자 PATH 쓰기를 수행하지 않는다",
        ))
    }
}

/// 토글 항목에 요구되는 `clew-consent` 동작 분류와 임시 HOME 검증 대상 경로를 돌려준다.
pub fn toggle_consent_spec(
    home: &Path,
    item: &HarnessItem,
) -> Result<(ConsentAction, Vec<PathBuf>)> {
    if !item.toggleable {
        return Err(format!("{}: 여기서 바꿀 수 없는 항목이다", item.name));
    }
    let mut targets: Vec<PathBuf> = vec![home.join(".clew"), item.source_path.clone()];
    match &item.action {
        ToggleAction::ClewExtra { name } => {
            if !is_known_extra_name(name) {
                return Err(format!("알 수 없는 선택 기능이다: {name}"));
            }
            for agent in AgentId::ALL {
                targets.push(global_instruction_file_at(home, agent));
            }
            let action = if item.enabled {
                ConsentAction::DisableExtra
            } else {
                let unapproved_rules = inspect_unapproved_commits_at(home)
                    .map(|r| r.touches_rules)
                    .unwrap_or(false);
                if unapproved_rules {
                    ConsentAction::SyncUnapprovedRules
                } else if no_regions_at(home) {
                    ConsentAction::InitFirstInstall
                } else {
                    ConsentAction::InitStandard
                }
            };
            Ok((action, targets))
        }
        ToggleAction::Hook { .. } => {
            let action = if item.enabled {
                ConsentAction::DisableExtra
            } else {
                ConsentAction::NoOp
            };
            Ok((action, targets))
        }
        ToggleAction::ClaudePlugin { id } => {
            let is_guard_plugin = item.origin == Origin::ClewManaged
                || id.starts_with("clew-")
                || id.contains("guard");
            let action = if item.enabled && is_guard_plugin {
                ConsentAction::DisableExtra
            } else {
                ConsentAction::NoOp
            };
            Ok((action, targets))
        }
        ToggleAction::Folder { parent, name, .. } => {
            targets.push(parent.clone());
            let is_guard = item.origin == Origin::ClewManaged
                || name.starts_with("clew-")
                || name.contains("guard");
            let action = if item.enabled && is_guard {
                ConsentAction::DisableExtra
            } else {
                ConsentAction::NoOp
            };
            Ok((action, targets))
        }
        ToggleAction::JsonMcp { .. } | ToggleAction::TomlMcp { .. } => {
            let action = if item.enabled && item.origin == Origin::ClewManaged {
                ConsentAction::DisableExtra
            } else if !item.enabled && item.origin == Origin::UserAdded {
                ConsentAction::ExternalMcpRegister
            } else {
                ConsentAction::NoOp
            };
            Ok((action, targets))
        }
        ToggleAction::Privacy { consented: true } => Ok((ConsentAction::NoOp, targets)),
        ToggleAction::Privacy { consented: false } => {
            Err("터미널에서 `clew privacy consent`를 직접 실행한다".into())
        }
        ToggleAction::None => Err("동작이 없는 항목이다".into()),
    }
}

pub(super) fn apply_clew_extra_in_process(
    home: &Path,
    local_app_data: Option<&Path>,
    extra_name: &str,
    currently_enabled: bool,
    approval: &Approval,
    test_now: Option<&str>,
) -> Result {
    if !is_known_extra_name(extra_name) {
        return Err(format!("알 수 없는 선택 기능이다: {extra_name}"));
    }
    if currently_enabled && approval.tier() < ApprovalTier::Tier2 {
        return Err(format!(
            "선택 기능 해제({extra_name})에는 등급 2 승인이 필요하다 (실제 등급: {})",
            approval.tier().as_u8()
        ));
    }

    let local_clew = local_app_data
        .map(|d| d.join("clew"))
        .unwrap_or_else(|| resolve_local_app_data(home).join("clew"));
    let dev_repo_root = detect_checkout_root_at(home);

    let first_install = no_regions_at(home);
    let (agents, _) = planned_agents_at(home, dev_repo_root.as_deref())?;
    let (with_extras, without_extras) = if currently_enabled {
        (Vec::new(), vec![extra_name.to_string()])
    } else {
        (vec![extra_name.to_string()], Vec::new())
    };

    let head_before = profile_head_sha_at(home);
    let opts = InstallOptions {
        agents,
        orca: false,
        orca_vault: None,
        with_extras,
        without_extras,
        allow_write_dirs: Vec::new(),
        approval: Some(approval),
        first_install,
        bin_src_dir: None,
        env_bin_src_dir: env::var("CLEW_BIN_SRC_DIR").ok(),
        dev_repo_root,
        cmd_prefix_override: None,
        orca_profiles_override: None,
        local_data_dir: local_clew,
        test_now: test_now.map(str::to_string),
    };

    let mut readonly_path = ReadOnlyUserPathBackend::for_home(home);
    let mut warnings = Vec::new();
    let apply_res = install_with_warnings_at(home, &opts, &mut readonly_path, &mut warnings);
    let audit_res = record_new_profile_commits_at(
        home,
        head_before.as_deref(),
        approval.tier(),
        approval.action(),
        Some(approval.method()),
        test_now,
    )
    .map(|_| ())
    .map_err(|e| e.to_string());

    let outcome = apply_res?;
    audit_res?;
    if outcome.sync_deferred {
        return Err("규칙 반영 보류: 사람이 `clew sync`를 실행한다".into());
    }
    Ok(())
}

pub(super) fn apply_privacy_in_process(
    home: &Path,
    local_app_data: Option<&Path>,
    currently_enabled: bool,
) -> Result {
    let local_clew = local_app_data
        .map(|d| d.join("clew"))
        .unwrap_or_else(|| resolve_local_app_data(home).join("clew"));
    if currently_enabled {
        pause_collection_at(&local_clew).map_err(|e| format!("privacy pause 실패: {e}"))
    } else {
        resume_collection_at(&local_clew).map_err(|e| format!("privacy resume 실패: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_consent::{request_approval_with_options_at, ConsentRequest};
    use clew_install::{save_path_shim_snapshot_at, shim_snapshot_file_at};
    use clew_platform::{os_temp_candidates, real_account_home};
    use std::fs;

    #[test]
    fn readonly_path_backend_never_writes_fake_ctools_into_shim_snapshot() {
        let base = real_account_home()
            .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(env::temp_dir);
        let sb = base.join(format!("clew-ui-ro-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sb);
        let home = sb.join("home");
        let local_base = sb.join("local");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(&local_base).unwrap();

        let mut backend = ReadOnlyUserPathBackend::for_home(&home);
        assert!(backend.write_user_path("X", 1).is_err());
        let initial = backend.read_user_path().unwrap();
        assert!(!initial.0.contains(r"C:\tools"));

        // 기존 스냅샷이 있는 상태에서 선택 기능 켜기를 실행해도 기존 user_path가 보존되고 C:\tools;가 끼어들지 않는다.
        save_path_shim_snapshot_at(&home, (r"D:\KeepMyPath", 2), true, true, None).unwrap();
        let req =
            ConsentRequest::for_action(&ConsentAction::InitFirstInstall, "init", "enable extra")
                .with_assume_yes(true)
                .with_targets(vec![home.join(".clew")]);
        let approval =
            request_approval_with_options_at(&home, &req, true, true, Some("2026-12-29T00:00:00Z"))
                .unwrap();
        let err_no_bins = apply_clew_extra_in_process(
            &home,
            Some(&local_base),
            "verify-gate",
            false,
            &approval,
            Some("2026-12-29T00:00:00Z"),
        )
        .expect_err("네이티브 실행 파일 부재 시 GUI 토글도 거부되어야 함");
        assert!(err_no_bins.contains("cargo xtask install"), "{err_no_bins}");

        let bin_dir = home.join(".clew").join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        for stem in ["clew", "clew-hook"] {
            let fname = if cfg!(windows) {
                format!("{stem}.exe")
            } else {
                stem.to_string()
            };
            fs::write(bin_dir.join(fname), b"stub-bin").unwrap();
        }

        apply_clew_extra_in_process(
            &home,
            Some(&local_base),
            "verify-gate",
            false,
            &approval,
            Some("2026-12-29T00:00:00Z"),
        )
        .unwrap();

        let snap_raw = fs::read_to_string(shim_snapshot_file_at(&home)).unwrap();
        assert!(
            snap_raw.contains(r"D:\\KeepMyPath") || snap_raw.contains("D:/KeepMyPath"),
            "기존 스냅샷 user_path가 보존되어야 함: {snap_raw}"
        );
        assert!(
            !snap_raw.contains(r"C:\tools") && !snap_raw.contains(r"C:\\tools"),
            "가짜 기본값 C:\\tools;가 스냅샷에 기록되면 안 됨: {snap_raw}"
        );
        let _ = fs::remove_dir_all(&sb);
    }
}
