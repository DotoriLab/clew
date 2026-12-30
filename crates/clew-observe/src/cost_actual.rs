//! V4-12 `clew cost --actual`: 최근 세션 기록의 첫 `usage` 기준 실제 입력 토큰 계산 및
//! `통제 가능`(관리 구간 · 비관리 전역 · 스킬/에이전트 description · `startup` `SessionStart` 출력) vs
//! `통제 불가`(하네스) 분리. 대화 원문·프롬프트 본문은 저장하거나 출력하지 않는다 (`PLAN_v2.md` 4.9절).

use std::path::Path;

use clew_contracts::AgentId;
use clew_kernel::atomic::is_link;
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_rules::{turn_costs_at, TurnCostError};

use crate::cost::{project_rules_cost_at, skill_description_cost_at};
use crate::session_start_cost::session_start_costs_at;

#[path = "cost_actual_scan.rs"]
mod cost_actual_scan;
use cost_actual_scan::{
    claude_project_slug, collect_transcript_files, inspect_transcript, normalize_cwd_path,
    session_roots_for_agent,
};

const MAX_CANDIDATE_FILES_TO_INSPECT: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActualUsageSample {
    pub agent: AgentId,
    pub input_tokens: usize,
    pub uncached_input_tokens: usize,
    pub cache_creation_tokens: usize,
    pub cache_read_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActualUsageStatus {
    /// 첫 `usage` 레코드를 찾음.
    Found(ActualUsageSample),
    /// 세션 기록 파일 자체가 없음.
    NoSessionLog,
    /// 세션 기록 파일은 있으나 스캔 구간(앞 2,000줄 · 8MB) 안에 `usage`가 없음 (경미 2-6).
    NoUsageInWindow { scanned_files: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentActualCostRow {
    pub agent: AgentId,
    pub actual_usage: Option<ActualUsageSample>,
    pub usage_status: ActualUsageStatus,
    pub managed_tokens: usize,
    pub unmanaged_tokens: usize,
    pub description_tokens: usize,
    pub session_start_tokens: usize,
    pub estimated_controllable_tokens: usize,
    /// 추정 통제 가능 토큰이 실제 첫 `usage` 입력 토큰을 초과해 상한이 적용되었는지 여부 (경미 2-5).
    pub estimated_exceeded_actual: bool,
    pub controllable_tokens: usize,
    pub uncontrollable_tokens: Option<usize>,
}

/// 단일 세션 기록 파일(`.jsonl` 또는 `.json`)에서 첫 `usage` 값을 읽어 돌려준다. 대화 원문은 버린다.
pub fn first_usage_in_transcript(agent: AgentId, path: &Path) -> Option<ActualUsageSample> {
    inspect_transcript(agent, path, None, None).1
}

/// 현재 작업 폴더(`cwd`)에 해당하는 세션 기록이 있으면 우선 선택하고, 없으면 최신 본 세션 기록으로 폴백한다 (경미 2-6 · 2-7).
pub fn latest_first_usage_status_at(
    home: &Path,
    agent: AgentId,
    cwd: Option<&Path>,
) -> ActualUsageStatus {
    if is_link(home) {
        return ActualUsageStatus::NoSessionLog;
    }
    let (roots, allow_json) = session_roots_for_agent(home, agent);
    let mut candidates = Vec::new();
    for root in roots {
        collect_transcript_files(&root, 0, allow_json, &mut candidates);
    }
    if candidates.is_empty() {
        return ActualUsageStatus::NoSessionLog;
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let norm_cwd = cwd.map(normalize_cwd_path);
    let slug = cwd.map(claude_project_slug);
    let mut fallback_sample: Option<ActualUsageSample> = None;
    let mut scanned_files = 0usize;

    for (_, path) in candidates.into_iter().take(MAX_CANDIDATE_FILES_TO_INSPECT) {
        scanned_files += 1;
        let (matches_cwd, sample_opt) =
            inspect_transcript(agent, &path, norm_cwd.as_deref(), slug.as_deref());
        if matches_cwd {
            if let Some(sample) = sample_opt {
                return ActualUsageStatus::Found(sample);
            }
        } else if fallback_sample.is_none() {
            fallback_sample = sample_opt;
            if norm_cwd.is_none() && fallback_sample.is_some() {
                break;
            }
        }
    }

    match fallback_sample {
        Some(sample) => ActualUsageStatus::Found(sample),
        None => ActualUsageStatus::NoUsageInWindow { scanned_files },
    }
}

/// 지정한 에이전트의 최근 세션 기록에서 첫 `usage` 표본을 찾는다.
pub fn latest_first_usage_at(home: &Path, agent: AgentId) -> Option<ActualUsageSample> {
    match latest_first_usage_status_at(home, agent, None) {
        ActualUsageStatus::Found(sample) => Some(sample),
        ActualUsageStatus::NoSessionLog | ActualUsageStatus::NoUsageInWindow { .. } => None,
    }
}

/// 프로필 대상 에이전트별 실제 첫 `usage` 토큰과 통제 가능·불가 분해 행을 계산한다.
pub fn actual_costs_at(
    home: &Path,
    local_root: &Path,
    cwd: &Path,
) -> Result<Vec<AgentActualCostRow>, TurnCostError> {
    let turn_rows = turn_costs_at(home)?;
    let proj_rules = project_rules_cost_at(local_root, cwd);
    let profile_has_proj_rules_extra = read_profile_repo_at(home)
        .map(|p| p.known_extras().iter().any(|x| x == "project-rules"))
        .unwrap_or(false);
    let mut out = Vec::with_capacity(turn_rows.len());

    for item in turn_rows {
        let agent = item.agent;
        let desc = skill_description_cost_at(home, agent);
        let ss_entries = session_start_costs_at(home, local_root, cwd, &[agent]);
        let has_any_ss_proj_rule = ss_entries.iter().any(|e| e.label == "clew:project-rules");
        // 중대 2-4: 첫 턴(`startup`)에 실행되는 SessionStart 훅만 통제 가능 비용에 합산한다 (`compact` 전용 제외).
        let ss_sum: usize = ss_entries
            .iter()
            .filter(|e| e.fires_on_startup)
            .map(|e| e.tokens)
            .sum();
        let session_start_tokens =
            if agent == AgentId::Claude && !has_any_ss_proj_rule && profile_has_proj_rules_extra {
                ss_sum.saturating_add(proj_rules.tokens)
            } else {
                ss_sum
            };

        let managed_tokens = item.region_tokens;
        let unmanaged_tokens = if item.synced {
            item.file_tokens.saturating_sub(item.region_tokens)
        } else {
            item.file_tokens
        };
        let description_tokens = desc.skill_tokens.saturating_add(desc.agent_tokens);
        let estimated_controllable_tokens = managed_tokens
            .saturating_add(unmanaged_tokens)
            .saturating_add(description_tokens)
            .saturating_add(session_start_tokens);

        let usage_status = latest_first_usage_status_at(home, agent, Some(cwd));
        let (actual_usage, estimated_exceeded_actual, controllable_tokens, uncontrollable_tokens) =
            match &usage_status {
                ActualUsageStatus::Found(sample) => {
                    let exceeded = estimated_controllable_tokens > sample.input_tokens;
                    let ctrl = estimated_controllable_tokens.min(sample.input_tokens);
                    let unctrl = sample.input_tokens.saturating_sub(ctrl);
                    (Some(sample.clone()), exceeded, ctrl, Some(unctrl))
                }
                ActualUsageStatus::NoSessionLog | ActualUsageStatus::NoUsageInWindow { .. } => {
                    (None, false, estimated_controllable_tokens, None)
                }
            };

        out.push(AgentActualCostRow {
            agent,
            actual_usage,
            usage_status,
            managed_tokens,
            unmanaged_tokens,
            description_tokens,
            session_start_tokens,
            estimated_controllable_tokens,
            estimated_exceeded_actual,
            controllable_tokens,
            uncontrollable_tokens,
        });
    }
    Ok(out)
}

pub fn actual_costs(cwd: &Path) -> Result<Vec<AgentActualCostRow>, TurnCostError> {
    actual_costs_at(&home_dir(), &local_dir(), cwd)
}

#[cfg(test)]
#[path = "cost_actual_tests.rs"]
mod tests;
