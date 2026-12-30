//! 심화 진화(`evolve --deep`): 외부 전송 전 등급 2 `Approval` 필수 강제(V6-07, 의도한 변경)
//! (`clew/core/evolve_deep.py:121-192` 대응).

use std::collections::HashSet;
use std::path::Path;

use clew_contracts::{AgentId, Approval, ApprovalTier};
use clew_kernel::acquire_lock;
use clew_kernel::clock::UtcDateTime;
use clew_queue::{
    build_proposal_at, cleanup_with_lock_at, count_queue_at, is_near_duplicate_summary,
    list_raw_v1_at, summarize_signals_for_prompt_at, write_raw_entry_at, QUEUE_CAP,
};
use serde_json::{json, Map, Value};

pub use crate::deep_cli::{
    extract_llm_json_object, find_deep_cli_in_path, run_deep_cli_spec, DeepCliError, DeepCliRunner,
    DeepCliSpec, FnDeepCliRunner, SystemDeepCliRunner, DEEP_CLI_TIMEOUT_SECS,
};
use crate::evolve_prep::{
    build_cleanup_json_at, current_personal_rules_at, map_evolve_lock_err, EvolveError,
};
pub use crate::review_rewrite::{
    review_proposal_at, rewrite_pending_text_at, rewrite_pending_text_locked_at, ProposalReview,
};

pub const DEEP_MAX_ITEMS: usize = 3;

const DEEP_PROMPT_HEADER: &str = r#"You are a strict rule-evolution reviewer for `clew`.
Analyze the 14-day cross-agent signal summary and current personal rules below.
Return ONLY valid JSON matching this exact schema (no prose, no markdown outside JSON):
{"v": 1, "agent_proposals": [
  {"agent": "claude|codex|antigravity", "op": "append|replace|remove", "rule": "<id only for replace/remove>", "summary": "<Korean 1-line <=120 chars>", "text": "<Korean concise rule text; omit for remove>"}
]}

Strict constraints:
1. Prefer returning {"v": 1, "agent_proposals": []} over low-value or redundant rules.
2. NEVER propose rules already covered by clew core defaults: secrets/emails ban, approval before commit/push/delete, Korean reply, scope check, cause->fix->verify, 3-fail stop, minimal diff, multi-agent direct verification.
3. Propose at most 3 high-signal, concrete improvements (specific recurring error_class, over_budget trimming, or cleanup of unused/duplicate personal rules).
4. NEVER include file paths, usernames, emails, secrets, project/company names, or session IDs.
5. Never weaken core safety rules; never use '#' headings in rule text.
"#;

pub(crate) fn require_tier2_for(
    action: &'static str,
    approval: Option<&Approval>,
) -> Result<(), EvolveError> {
    let Some(app) = approval else {
        return Err(EvolveError::ApprovalRequired { action, need: 2 });
    };
    if app.tier() < ApprovalTier::Tier2 {
        return Err(EvolveError::InsufficientApproval {
            action,
            have: app.tier().as_u8(),
            need: 2,
        });
    }
    Ok(())
}

/// V6-07: 외부 모델/프로세스 전송 전에 등급 2 `Approval`을 강제하는 심화 진화 진입점 (`Option<&Approval>` 검사).
pub fn deep_propose_checked_at(
    home: &Path,
    local_root: &Path,
    agents: Option<&[AgentId]>,
    now: &UtcDateTime,
    approval: Option<&Approval>,
    runner: Option<&mut dyn DeepCliRunner>,
) -> Result<Vec<String>, EvolveError> {
    require_tier2_for("external_send", approval)?;

    let clew_root = home.join(".clew");
    let pending_dir = clew_root.join("pending");
    let q_now = count_queue_at(&pending_dir);
    if q_now >= QUEUE_CAP {
        return Ok(vec![format!(
            "큐 가득: 대기 {q_now}건. 기존 제안을 승인·거절한 뒤 다시 실행한다."
        )]);
    }

    let target_agents: &[AgentId] = match agents {
        Some(slice) if !slice.is_empty() => slice,
        _ => &AgentId::ALL,
    };
    let mut signals_by_agent = Map::new();
    for &agent in target_agents {
        signals_by_agent.insert(
            agent.as_str().to_string(),
            summarize_signals_for_prompt_at(local_root, agent, 14, now, 5),
        );
    }
    let queued = list_raw_v1_at(&pending_dir)
        .map(|(v, _)| v)
        .map_err(|e| EvolveError::Io(e.to_string()))?;
    let queued_summaries: Vec<Value> = queued
        .iter()
        .map(|e| {
            json!({
                "agent": e.map.get("agent").cloned().unwrap_or(Value::Null),
                "summary": e.map.get("summary").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let (_, cleanup_val) = build_cleanup_json_at(home, local_root, now)?;
    let payload = json!({
        "signals_by_agent": Value::Object(signals_by_agent),
        "current_personal_rules": current_personal_rules_at(&clew_root.join("profile"))?,
        "cleanup": cleanup_val,
        "queued_summaries": queued_summaries,
    });
    let compact_payload =
        serde_json::to_string(&payload).map_err(|e| EvolveError::Value(e.to_string()))?;
    let prompt = format!("{DEEP_PROMPT_HEADER}\n## Input\n{compact_payload}\n");

    let mut default_runner = SystemDeepCliRunner;
    let active_runner: &mut dyn DeepCliRunner = match runner {
        Some(r) => r,
        None => &mut default_runner,
    };
    let (backend, raw_out) = match active_runner.run_prompt(&prompt) {
        Ok(pair) => pair,
        Err(DeepCliError::NoLocalCli) => {
            return Ok(vec![
                "AI 심화 분석 불가: 로컬 claude/codex CLI 없음 (채팅에서 `/evolve`를 실행하세요)"
                    .to_string(),
            ])
        }
        Err(DeepCliError::ExecFailed { backend, detail }) => {
            return Ok(vec![format!(
                "AI 심화 분석 실패({backend}): {detail} (채팅에서 `/evolve`를 실행하세요)"
            )])
        }
    };

    let parsed = match extract_llm_json_object(&raw_out) {
        Ok(m) => m,
        Err(err) => {
            return Ok(vec![format!(
                "AI 심화 분석 응답 파싱 실패({backend}): {err}"
            )])
        }
    };
    let Some(items) = parsed.get("agent_proposals").and_then(Value::as_array) else {
        return Ok(vec![format!(
            "AI 심화 분석 완료({backend}): 새 제안 없음 · 대기 {}건",
            count_queue_at(&pending_dir)
        )]);
    };

    let held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_evolve_lock_err)?;
    cleanup_with_lock_at(&held, &pending_dir, now.unix_secs)
        .map_err(|e| EvolveError::Io(e.to_string()))?;
    let refreshed_q = list_raw_v1_at(&pending_dir)
        .map(|(v, _)| v)
        .map_err(|e| EvolveError::Io(e.to_string()))?;
    let mut existing_summaries: HashSet<(String, String)> = refreshed_q
        .iter()
        .map(|e| {
            (
                e.map
                    .get("agent")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                e.map
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect();

    let mut lines = Vec::new();
    let mut saved = 0usize;
    for entry_val in items.iter().take(DEEP_MAX_ITEMS) {
        let Some(entry_obj) = entry_val.as_object() else {
            continue;
        };
        if count_queue_at(&pending_dir) >= QUEUE_CAP {
            continue;
        }
        let Some(agent_id) = entry_obj
            .get("agent")
            .and_then(Value::as_str)
            .and_then(AgentId::parse)
            .filter(|a| target_agents.contains(a))
        else {
            continue;
        };
        let mut item_map = Map::new();
        for key in ["op", "rule", "summary", "text"] {
            if let Some(v) = entry_obj.get(key) {
                item_map.insert(key.to_string(), v.clone());
            }
        }
        let summary = item_map
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("");
        if existing_summaries.iter().any(|(ex_a, ex_s)| {
            ex_a == agent_id.as_str() && is_near_duplicate_summary(ex_s, summary)
        }) {
            continue;
        }
        let Ok(built) = build_proposal_at(home, &Value::Object(item_map), agent_id.as_str(), now)
        else {
            continue;
        };
        if write_raw_entry_at(&pending_dir, &built).is_err() {
            continue;
        }
        let id = built.get("id").and_then(Value::as_str).unwrap_or("");
        let built_sum = built
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        lines.push(format!("저장: {id} {built_sum}"));
        existing_summaries.insert((agent_id.as_str().to_string(), built_sum));
        saved += 1;
    }

    let final_q = count_queue_at(&pending_dir);
    if saved == 0 {
        return Ok(vec![format!(
            "AI 심화 분석 완료({backend}): 중복 없는 새 제안 없음 · 대기 {final_q}건"
        )]);
    }
    lines.push(format!(
        "AI 심화 분석 완료({backend}): {saved}건 생성 · 대기 {final_q}건"
    ));
    Ok(lines)
}

/// V6-07: 등급 2 `&Approval`을 필수로 요구하는 `evolve --deep` 도메인 함수.
pub fn deep_propose_at(
    home: &Path,
    local_root: &Path,
    agents: Option<&[AgentId]>,
    now: &UtcDateTime,
    approval: &Approval,
    runner: Option<&mut dyn DeepCliRunner>,
) -> Result<Vec<String>, EvolveError> {
    deep_propose_checked_at(home, local_root, agents, now, Some(approval), runner)
}
