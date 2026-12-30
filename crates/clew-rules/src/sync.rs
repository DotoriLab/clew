//! 에이전트 전역 파일과 Orca 볼트 파일의 관리 구간 변경 계획 조회 (`clew/core/sync.py:plan` · `plan_sync` 대응, V4-09).
//! 읽기 전용 계획 계산만 수행하며 디스크에는 아무것도 쓰지 않는다 (`sync_all` 쓰기는 V5 범위).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, global_instruction_file_at};
use clew_contracts::AgentId;
use clew_kernel::atomic::{check_writable, is_link};
use clew_kernel::paths::{home_dir, resolve_existing_or_lexical};
use clew_kernel::profile_repo::{
    read_profile_repo_at, vault_conflict_at, GitError, LoadedProfile, ProfileRepoError,
};
use clew_kernel::region::{apply_region, region_body, remove_region, RegionError};
use clew_kernel::runtime::read_runtime_at;

use crate::render::{render_at, render_vault, RenderError};
use crate::rules::{committed_rules_at, RulesReadError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPlan {
    pub plans: Vec<(PathBuf, Vec<u8>)>,
    pub warnings: Vec<String>,
    pub record: Vec<String>,
    pub released: Vec<PathBuf>,
}

#[derive(Debug)]
pub enum SyncPlanError {
    Region(String),
    Git(GitError),
    Other(String),
}

impl fmt::Display for SyncPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Region(msg) | Self::Other(msg) => f.write_str(msg),
            Self::Git(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for SyncPlanError {}

impl From<ProfileRepoError> for SyncPlanError {
    fn from(err: ProfileRepoError) -> Self {
        Self::Other(err.to_string())
    }
}

impl From<RulesReadError> for SyncPlanError {
    fn from(err: RulesReadError) -> Self {
        match err {
            RulesReadError::Git(g) => Self::Git(g),
            RulesReadError::Value(v) => Self::Other(v),
        }
    }
}

impl From<RenderError> for SyncPlanError {
    fn from(err: RenderError) -> Self {
        match err {
            RenderError::Rules(r) => Self::from(r),
            RenderError::InvalidRule(msg) => Self::Other(msg),
        }
    }
}

fn normalized_path_key(path: &Path) -> (PathBuf, String) {
    let real = resolve_existing_or_lexical(path).unwrap_or_else(|| path.to_path_buf());
    let key = if cfg!(windows) {
        real.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    } else {
        real.to_string_lossy().trim_end_matches('/').to_string()
    };
    (real, key)
}

fn same_file(a: &Path, b: &Path) -> bool {
    normalized_path_key(a).1 == normalized_path_key(b).1
}

fn is_subpath_of(child: &Path, root: &Path) -> bool {
    let (_, child_key) = normalized_path_key(child);
    let (_, root_key) = normalized_path_key(root);
    if child_key == root_key {
        return true;
    }
    let sep = if cfg!(windows) { '\\' } else { '/' };
    child_key
        .strip_prefix(&root_key)
        .is_some_and(|rest| rest.starts_with(sep))
}

/// 메모리 안의 바이트 배열에 관리 구간을 입힌 목표 바이트를 계산한다 (`region.py:apply_region`, 디스크 쓰기 없음).
pub fn plan_apply_region_bytes(data: &[u8], body: &str) -> Result<Vec<u8>, RegionError> {
    apply_region(data, body)
}

/// 메모리 안의 바이트 배열에서 관리 구간을 뺀 목표 바이트를 계산한다 (`region.py:remove_region`, 디스크 쓰기 없음).
pub fn plan_remove_region_bytes(data: &[u8]) -> Result<Vec<u8>, RegionError> {
    remove_region(data)
}

/// 같은 실제 파일을 가리키는 계획을 정리하고, 내용이 다르면 오류를 돌려준다 (`atomic.py:dedupe_plans`).
pub fn dedupe_plans(plans: Vec<(PathBuf, Vec<u8>)>) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    let mut seen: Vec<(String, PathBuf, Vec<u8>)> = Vec::new();
    let mut result = Vec::new();
    for (path, data) in plans {
        let (real, key) = normalized_path_key(&path);
        if let Some((_, prev_path, prev_data)) = seen.iter().find(|(k, _, _)| k == &key) {
            if prev_data != &data {
                return Err(format!(
                    "서로 다른 두 경로가 같은 실제 파일을 가리키고 쓸 내용이 다르다: {}, {} (실제 경로: {})",
                    prev_path.display(),
                    path.display(),
                    real.display()
                ));
            }
            continue;
        }
        seen.push((key, path.clone(), data.clone()));
        result.push((path, data));
    }
    Ok(result)
}

fn native_vault_path_buf(raw: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(raw.replace('/', "\\"))
    } else {
        PathBuf::from(raw)
    }
}

/// `runtime.json`의 `vault_files`에 기록된 볼트 `AGENTS.md` 절대 경로 목록 (`sync.py:recorded_vaults`).
pub fn recorded_vaults_at(home: &Path) -> Vec<PathBuf> {
    let rt = read_runtime_at(&home.join(".clew").join("runtime.json"));
    rt.vault_files
        .unwrap_or_default()
        .into_iter()
        .map(|s| native_vault_path_buf(&s))
        .filter(|p| p.is_absolute() && p.file_name().and_then(|n| n.to_str()) == Some("AGENTS.md"))
        .collect()
}

/// 볼트 폴더 유효성 검증 (`profile_repo.py:check_vault_dir`).
pub fn check_vault_dir_at(
    home: &Path,
    dev_repo_root: Option<&Path>,
    text: &str,
) -> Result<(), String> {
    let path = Path::new(text);
    if !path.is_absolute() {
        return Err(format!("볼트 경로는 절대 경로여야 한다: {text}"));
    }
    if !path.is_dir() {
        return Err(format!("볼트 폴더가 없다: {text}"));
    }
    if path.parent().is_none() || path.parent() == Some(path) {
        return Err(format!("드라이브 루트는 볼트가 될 수 없다: {text}"));
    }
    if is_link(path) || is_link(&path.join("AGENTS.md")) {
        return Err(format!(
            "링크(정션 포함)인 볼트 폴더 · AGENTS.md는 쓰지 않는다: {text}"
        ));
    }
    if let Some(conflict) = vault_conflict_at(home, path) {
        return Err(conflict);
    }
    let clew_dir = home.join(".clew");
    if is_subpath_of(path, &clew_dir) || dev_repo_root.is_some_and(|repo| is_subpath_of(path, repo))
    {
        return Err(format!(
            "clew 저장소 · ~/.clew 아래는 볼트가 될 수 없다: {text}"
        ));
    }
    Ok(())
}

fn desired_bytes<F>(path: &Path, change: F) -> Result<(PathBuf, Vec<u8>, Vec<u8>), SyncPlanError>
where
    F: FnOnce(&[u8]) -> Result<Vec<u8>, RegionError>,
{
    let old = if path.exists() {
        fs::read(path).map_err(|e| SyncPlanError::Other(format!("{}: {e}", path.display())))?
    } else {
        Vec::new()
    };
    let new =
        change(&old).map_err(|err| SyncPlanError::Region(format!("{}: {err}", path.display())))?;
    Ok((path.to_path_buf(), old, new))
}

fn plan_vaults_at(home: &Path, dev_repo_root: Option<&Path>, profile: &LoadedProfile) -> SyncPlan {
    let mut plans = Vec::new();
    let mut warnings = Vec::new();
    let mut record = Vec::new();
    let mut released = Vec::new();

    let target = profile
        .orca_vault
        .as_deref()
        .map(|v| native_vault_path_buf(v).join("AGENTS.md"));
    let old_files = recorded_vaults_at(home);

    for old in &old_files {
        if target.as_deref().is_some_and(|t| same_file(old, t)) {
            continue;
        }
        let Some(parent) = old.parent() else {
            continue;
        };
        if !parent.is_dir() {
            warnings.push(format!(
                "옛 볼트 폴더를 찾지 못했다 (관리 구간이 남아 있을 수 있다): {}",
                parent.display()
            ));
            record.push(old.to_string_lossy().into_owned());
            continue;
        }
        let item_res = check_writable(old)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                if !old.exists() {
                    return Ok(None);
                }
                desired_bytes(old, plan_remove_region_bytes)
                    .map(|(p, old_b, new_b)| (new_b != old_b).then_some((p, new_b)))
                    .map_err(|e| e.to_string())
            });
        match item_res {
            Ok(Some(item)) => {
                plans.push(item);
                released.push(old.clone());
            }
            Ok(None) => {}
            Err(err) => {
                warnings.push(format!("옛 볼트 파일의 관리 구간을 지우지 못했다: {err}"));
                record.push(old.to_string_lossy().into_owned());
            }
        }
    }

    if let Some(target_file) = target {
        let was_recorded = old_files.iter().any(|old| same_file(old, &target_file));
        let vault_dir_str = target_file
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let res = check_vault_dir_at(home, dev_repo_root, &vault_dir_str)
            .and_then(|()| check_writable(&target_file).map_err(|e| e.to_string()))
            .and_then(|()| {
                let rendered = render_vault();
                desired_bytes(&target_file, |old| plan_apply_region_bytes(old, &rendered))
                    .map(|(p, old_b, new_b)| (new_b != old_b).then_some((p, new_b)))
                    .map_err(|e| e.to_string())
            });
        match res {
            Ok(opt_item) => {
                record.push(target_file.to_string_lossy().into_owned());
                if let Some(item) = opt_item {
                    plans.push(item);
                }
            }
            Err(err) => {
                warnings.push(format!(
                    "볼트를 건너뛴다 ({err}). 고치기: clew init --orca-vault <새 경로>"
                ));
                if was_recorded {
                    record.push(target_file.to_string_lossy().into_owned());
                }
            }
        }
    }

    SyncPlan {
        plans,
        warnings,
        record,
        released,
    }
}

/// `sync`가 바꿀 전체 계획을 읽기 전용으로 계산한다 (`sync.py:plan`).
pub fn plan_at(home: &Path, dev_repo_root: Option<&Path>) -> Result<SyncPlan, SyncPlanError> {
    let profile = read_profile_repo_at(home)?;
    let profile_root = home.join(".clew").join("profile");
    let rules = committed_rules_at(&profile_root)?;

    let mut agent_desired = Vec::with_capacity(profile.agents.len());
    for &agent in &profile.agents {
        let body = render_at(
            home,
            agent,
            &profile.language,
            Some(&rules),
            Some(&profile.raw),
            None,
        )?;
        let target_path = global_instruction_file_at(home, agent);
        agent_desired.push(desired_bytes(&target_path, |old| {
            plan_apply_region_bytes(old, &body)
        })?);
    }

    let mut vaults = plan_vaults_at(home, dev_repo_root, &profile);

    let mut all_desired: Vec<(PathBuf, Vec<u8>)> = agent_desired
        .iter()
        .map(|(p, _, new_b)| (p.clone(), new_b.clone()))
        .collect();
    all_desired.extend(vaults.plans.clone());
    dedupe_plans(all_desired).map_err(SyncPlanError::Other)?;

    let mut changed: Vec<(PathBuf, Vec<u8>)> = agent_desired
        .into_iter()
        .filter_map(|(p, old_b, new_b)| (new_b != old_b).then_some((p, new_b)))
        .collect();
    changed.extend(vaults.plans);
    vaults.plans = dedupe_plans(changed).map_err(SyncPlanError::Other)?;
    Ok(vaults)
}

/// `sync`가 바꿀 `(파일 경로, 새 바이트)` 목록을 읽기 전용으로 돌려준다 (`sync.py:plan_sync`).
pub fn plan_sync_at(
    home: &Path,
    dev_repo_root: Option<&Path>,
) -> Result<Vec<(PathBuf, Vec<u8>)>, SyncPlanError> {
    Ok(plan_at(home, dev_repo_root)?.plans)
}

pub fn plan_sync() -> Result<Vec<(PathBuf, Vec<u8>)>, SyncPlanError> {
    plan_sync_at(&home_dir(), None)
}

/// 3대 에이전트 전역 파일과 기록된 볼트 파일 중 관리 구간이 있는 파일이 0개인지 판정한다 (`sync.py:no_regions`).
pub fn no_regions_at(home: &Path) -> bool {
    let mut raw_targets: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| global_instruction_file_at(home, a))
        .collect();
    raw_targets.extend(recorded_vaults_at(home));
    for path in dedupe_paths(raw_targets) {
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            return false;
        };
        match region_body(&bytes) {
            Ok(Some(_)) | Err(_) => return false,
            Ok(None) => {}
        }
    }
    true
}
