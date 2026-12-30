//! 매 턴 관리 구간 고정 비용(`turn_costs`) 및 파일 크기 경고(`size_warnings`) 계산
//! (`clew/core/cost.py:32-55, 69-81` 대응, `PLAN_v2.md` 4.3절에 따라 `clew-rules`에 배치).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::global_instruction_file_at;
use clew_contracts::AgentId;
use clew_kernel::paths::home_dir;
use clew_kernel::profile_repo::{read_profile_repo_at, ProfileRepoError};
use clew_kernel::region::region_body;
use clew_kernel::tokens::estimate_tokens_bytes;

use crate::render::{render_at, RenderError};
use crate::rules::committed_rules_at;

pub const WARN_BYTES: usize = 18_000;
pub const FILE_LIMIT: usize = 24_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnCostItem {
    pub agent: AgentId,
    pub region_bytes: usize,
    pub region_tokens: usize,
    pub file_bytes: usize,
    pub file_tokens: usize,
    pub synced: bool,
}

#[derive(Debug)]
pub enum TurnCostError {
    MissingProfileFile(PathBuf),
    Other(String),
}

impl fmt::Display for TurnCostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingProfileFile(p) => write!(
                f,
                "파일이 없다 ({}). `clew init`을 먼저 실행한다.",
                p.display()
            ),
            Self::Other(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for TurnCostError {}

impl From<ProfileRepoError> for TurnCostError {
    fn from(err: ProfileRepoError) -> Self {
        match err {
            ProfileRepoError::MissingFile(p) => Self::MissingProfileFile(p),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<RenderError> for TurnCostError {
    fn from(err: RenderError) -> Self {
        Self::Other(err.to_string())
    }
}

/// `profile.json`의 에이전트마다 관리 구간 · 전체 파일의 바이트 및 토큰 근사치를 계산한다 (`cost.py:turn_costs`).
pub fn turn_costs_at(home: &Path) -> Result<Vec<TurnCostItem>, TurnCostError> {
    let profile = read_profile_repo_at(home)?;
    let profile_root = home.join(".clew").join("profile");
    let mut cached_rules: Option<Vec<(String, String)>> = None;
    let mut costs = Vec::with_capacity(profile.agents.len());

    for agent in &profile.agents {
        let path = global_instruction_file_at(home, *agent);
        let data = if path.exists() {
            fs::read(&path).map_err(|e| TurnCostError::Other(format!("{}: {e}", path.display())))?
        } else {
            Vec::new()
        };
        let extracted = region_body(&data)
            .map_err(|err| TurnCostError::Other(format!("{}: {err}", path.display())))?;

        let (synced, region_bytes, region_tokens) = match extracted {
            Some(slice) => (true, slice.len(), estimate_tokens_bytes(slice)),
            None => {
                if cached_rules.is_none() {
                    cached_rules = Some(
                        committed_rules_at(&profile_root)
                            .map_err(|e| TurnCostError::Other(e.to_string()))?,
                    );
                }
                let rendered = render_at(
                    home,
                    *agent,
                    &profile.language,
                    cached_rules.as_deref(),
                    Some(&profile.raw),
                    None,
                )?;
                let bytes = rendered.as_bytes();
                (false, bytes.len(), estimate_tokens_bytes(bytes))
            }
        };

        costs.push(TurnCostItem {
            agent: *agent,
            region_bytes,
            region_tokens,
            file_bytes: data.len(),
            file_tokens: estimate_tokens_bytes(&data),
            synced,
        });
    }
    Ok(costs)
}

pub fn turn_costs() -> Result<Vec<TurnCostItem>, TurnCostError> {
    turn_costs_at(&home_dir())
}

/// 관리 구간 18,000B 초과 및 Antigravity 파일 24,000B 초과 경고 문구를 만든다 (`cost.py:size_warnings`).
pub fn size_warnings(costs: &[TurnCostItem]) -> Vec<String> {
    let mut warnings = Vec::new();
    for item in costs {
        if item.region_bytes > WARN_BYTES {
            warnings.push(format!(
                "경고: {} 관리 구간 {}바이트가 18,000바이트(24,000의 75%)를 넘는다. 정리: /evolve 또는 clew rollback",
                item.agent.as_str(),
                item.region_bytes
            ));
        }
        if item.agent == AgentId::Antigravity && item.file_bytes > FILE_LIMIT {
            warnings.push(format!(
                "경고: antigravity 파일 전체 {}바이트가 24,000바이트를 넘는다. 넘는 부분은 읽히지 않는다",
                item.file_bytes
            ));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_size_warning_exact_boundaries() {
        let mk = |agent: AgentId, region_bytes: usize, file_bytes: usize| TurnCostItem {
            agent,
            region_bytes,
            region_tokens: 0,
            file_bytes,
            file_tokens: 0,
            synced: true,
        };
        assert!(size_warnings(&[mk(AgentId::Claude, 18_000, 30_000)]).is_empty());
        assert_eq!(
            size_warnings(&[mk(AgentId::Claude, 18_001, 30_000)]).len(),
            1
        );
        assert!(size_warnings(&[mk(AgentId::Antigravity, 10, 24_000)]).is_empty());
        assert_eq!(
            size_warnings(&[mk(AgentId::Antigravity, 10, 24_001)]).len(),
            1
        );
        assert_eq!(
            size_warnings(&[mk(AgentId::Antigravity, 18_001, 24_001)]).len(),
            2
        );
    }
}
