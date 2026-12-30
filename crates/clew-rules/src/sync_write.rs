//! 에이전트 전역 파일 및 Orca 볼트 관리 구간 원자 반영 · 일괄 제거 (`clew/core/sync.py:sync_all` · `remove_all`, V5-05).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, global_instruction_file_at};
use clew_contracts::{AgentId, Approval, ApprovalTier};
use clew_kernel::atomic::{check_writable, clew_backup_path, write_atomic_bytes};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_audit::inspect_unapproved_profile_commits_at;
use clew_kernel::region::{delete_if_created_by_region, region_body, remove_region};
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};
use clew_kernel::txn::with_transaction;

use crate::sync::{no_regions_at, plan_at, recorded_vaults_at, SyncPlanError};

#[derive(Debug)]
pub enum SyncWriteError {
    ConfirmRequired { count: usize },
    InsufficientTier { have: u8, need: u8 },
    Plan(SyncPlanError),
    Audit(String),
    Io(String),
}

impl fmt::Display for SyncWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfirmRequired { count } => write!(
                f,
                "바뀔 파일이 {count}개 있다. 사람이 `--yes` 없이 `clew sync`를 실행한다."
            ),
            Self::InsufficientTier { have, need } => write!(
                f,
                "관리 구간 반영에는 등급 {need} 이상의 승인이 필요하다 (전달됨: 등급 {have})"
            ),
            Self::Plan(err) => write!(f, "{err}"),
            Self::Audit(msg) | Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for SyncWriteError {}

impl From<SyncPlanError> for SyncWriteError {
    fn from(err: SyncPlanError) -> Self {
        Self::Plan(err)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRemoveError {
    pub errors: Vec<String>,
    pub changed: Vec<PathBuf>,
}

impl fmt::Display for SyncRemoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let joined = self.errors.join("; ");
        if self.changed.is_empty() {
            f.write_str(&joined)
        } else {
            let done: Vec<String> = self
                .changed
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            write!(f, "{joined} (다른 파일은 지웠다: {})", done.join(", "))
        }
    }
}

impl std::error::Error for SyncRemoveError {}

/// `runtime.json`의 `vault_files` 목록을 갱신한다 (`sync.py:_save_record`).
pub fn save_recorded_vaults_at(home: &Path, paths: &[String]) -> Result<(), String> {
    let rt_path = home.join(".clew").join("runtime.json");
    let mut rt = read_runtime_at(&rt_path);
    let current = rt.vault_files.as_deref().unwrap_or(&[]);
    if current == paths {
        return Ok(());
    }
    rt.vault_files = if paths.is_empty() {
        None
    } else {
        Some(paths.to_vec())
    };
    save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())
}

fn release_vault_file(path: &Path) {
    let _ = delete_if_created_by_region(path);
    let _ = fs::remove_file(clew_backup_path(path));
}

/// 등급 1 이상의 `Approval` 증표를 명시적으로 요구하는 `sync` 반영 진입점 (`V5-05` · `V5-09`).
///
/// 미승인 `profile/` 커밋이 `rules/`를 건드린 상태에서 변경 계획이 있으면 등급 2 `Approval`을 요구한다.
pub fn sync_approved_at(
    home: &Path,
    dev_repo_root: Option<&Path>,
    approval: &Approval,
) -> Result<(Vec<PathBuf>, Vec<String>), SyncWriteError> {
    if approval.tier() < ApprovalTier::Tier1 {
        let found = plan_at(home, dev_repo_root)?;
        let need = if !found.plans.is_empty()
            && inspect_unapproved_profile_commits_at(home)
                .map_err(|e| SyncWriteError::Audit(e.to_string()))?
                .touches_rules
        {
            ApprovalTier::Tier2.as_u8()
        } else {
            ApprovalTier::Tier1.as_u8()
        };
        return Err(SyncWriteError::InsufficientTier {
            have: approval.tier().as_u8(),
            need,
        });
    }
    sync_all_at(home, dev_repo_root, Some(approval), false)
}

fn truly_no_existing_regions(home: &Path, planned: &[(PathBuf, Vec<u8>)]) -> bool {
    if !no_regions_at(home) {
        return false;
    }
    for (path, _) in planned {
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            return false;
        };
        if !matches!(region_body(&bytes), Ok(None)) {
            return false;
        }
    }
    true
}

/// `profile`의 에이전트 전역 파일과 볼트 파일마다 관리 구간을 원자적으로 반영한다 (`sync.py:sync_all`).
///
/// - 미승인 `profile/` 커밋이 `rules/`를 건드렸고 변경 계획이 1건 이상이면 임시 HOME이나 `first_install`
///   여부와 무관하게 등급 2 `Approval`이 필수다 (`V5-09` ③, `PLAN_v2.md` 4.8절).
/// - 그 밖의 변경 계획이 1건 이상인데 등급 1+ `Approval`도 없고, 실제 디스크에 관리 구간이 0개인 진짜 최초 설치도 아니며,
///   임시 HOME도 아니면 `SyncWriteError::ConfirmRequired`를 반환해 무인 보호 약화를 구조적으로 차단한다.
pub fn sync_all_at(
    home: &Path,
    dev_repo_root: Option<&Path>,
    approval: Option<&Approval>,
    first_install: bool,
) -> Result<(Vec<PathBuf>, Vec<String>), SyncWriteError> {
    let found = plan_at(home, dev_repo_root)?;
    if !found.plans.is_empty() {
        let audit_report = inspect_unapproved_profile_commits_at(home)
            .map_err(|e| SyncWriteError::Audit(e.to_string()))?;
        if audit_report.touches_rules {
            let have = approval.map_or(0, |a| a.tier().as_u8());
            if !approval.is_some_and(|a| a.tier() >= ApprovalTier::Tier2) {
                return Err(SyncWriteError::InsufficientTier {
                    have,
                    need: ApprovalTier::Tier2.as_u8(),
                });
            }
        } else {
            let confirmed = approval.is_some_and(|a| a.tier() >= ApprovalTier::Tier1);
            let effective_first_install =
                first_install && truly_no_existing_regions(home, &found.plans);
            if !confirmed && !effective_first_install {
                let clew_dir = home.join(".clew");
                let mut target_refs: Vec<&Path> =
                    found.plans.iter().map(|(p, _)| p.as_path()).collect();
                target_refs.push(clew_dir.as_path());
                if !is_temp_home_for(home, &target_refs) {
                    return Err(SyncWriteError::ConfirmRequired {
                        count: found.plans.len(),
                    });
                }
            }
        }
    }

    for (path, _) in &found.plans {
        check_writable(path).map_err(|e| SyncWriteError::Io(e.to_string()))?;
    }

    let before: Vec<String> = recorded_vaults_at(home)
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut widened = before;
    for rec in &found.record {
        if !widened.contains(rec) {
            widened.push(rec.clone());
        }
    }
    if !found.plans.is_empty() || widened != found.record {
        save_recorded_vaults_at(home, &widened).map_err(SyncWriteError::Io)?;
    }

    with_transaction(|tx| {
        for (path, data) in &found.plans {
            tx.write(path, data, true)?;
        }
        Ok::<(), std::io::Error>(())
    })
    .map_err(|e| SyncWriteError::Io(e.to_string()))?;

    if !found.plans.is_empty() || widened != found.record {
        save_recorded_vaults_at(home, &found.record).map_err(SyncWriteError::Io)?;
    }

    for path in &found.released {
        release_vault_file(path);
    }

    let changed = found.plans.into_iter().map(|(p, _)| p).collect();
    Ok((changed, found.warnings))
}

/// 모든 에이전트 파일과 기록된 볼트 파일에서 관리 구간을 개별 제거한다 (`sync.py:remove_all`).
pub fn remove_all_regions_at(
    home: &Path,
    warnings: &mut Vec<String>,
) -> Result<Vec<PathBuf>, SyncRemoveError> {
    let mut changed = Vec::new();
    let mut errors = Vec::new();
    let mut targets: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| global_instruction_file_at(home, a))
        .collect();

    for old in recorded_vaults_at(home) {
        if old.parent().is_some_and(Path::is_dir) {
            targets.push(old);
        } else {
            warnings.push(format!(
                "볼트 폴더를 찾지 못해 관리 구간을 지우지 못했다: {}",
                old.display()
            ));
        }
    }

    for path in dedupe_paths(targets) {
        let old_bytes = if path.exists() {
            match fs::read(&path) {
                Ok(b) => b,
                Err(err) => {
                    errors.push(format!("{}: {err}", path.display()));
                    continue;
                }
            }
        } else {
            Vec::new()
        };

        let new_bytes = match remove_region(&old_bytes) {
            Ok(b) => b,
            Err(err) => {
                errors.push(format!("{}: {err}", path.display()));
                continue;
            }
        };

        if new_bytes != old_bytes {
            match write_atomic_bytes(&path, &new_bytes, true) {
                Ok(()) => changed.push(path),
                Err(err) => errors.push(err.to_string()),
            }
        }
    }

    if errors.is_empty() {
        Ok(changed)
    } else {
        Err(SyncRemoveError { errors, changed })
    }
}
