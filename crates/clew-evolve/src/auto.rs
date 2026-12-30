//! 로컬 신호 기반 결정론적 자동 규칙 후보 생성(`clew evolve --auto`) (`clew/core/evolve.py:109-212` 대응, V6-02).

use std::collections::HashSet;
use std::path::Path;

use clew_contracts::AgentId;
use clew_kernel::acquire_lock;
use clew_kernel::clock::UtcDateTime;
use clew_queue::{
    aggregate_signals_at, build_proposal_at, cleanup_with_lock_at, count_queue_at, list_raw_v1_at,
    write_raw_entry_at, SignalAggregate, QUEUE_CAP,
};
use serde_json::{json, Value};

use crate::evolve_prep::{build_cleanup_json_at, map_evolve_lock_err};
pub use crate::evolve_prep::{
    current_personal_rules_at, over_budget_agents_at, prepare_evolve_at, record_rule_use_at,
    submit_evolve_at, EvolveError,
};

const AUTO_MAX_ITEMS: usize = 5;
const AUTO_MAX_UNUSED_REMOVALS: usize = 2;
const ERROR_THRESHOLD: usize = 3;

const ERROR_TEMPLATES: &[(&str, &str, &str)] = &[
    (
        "rate_limit",
        "{agent}: 한도 오류 반복 시 작업 분할·릴레이 안내",
        "사용 한도 오류(rate_limit)가 반복되면 작업을 작은 단계로 나누고 필요 시 `clew relay`로 다른 에이전트에 인계한다.",
    ),
    (
        "permission",
        "{agent}: 권한 오류 반복 방지를 위한 사전 확인",
        "권한 오류(permission)가 반복된 경로·명령은 실행 전에 대상 경로와 권한 범위를 먼저 확인한다.",
    ),
    (
        "timeout",
        "{agent}: 시간 초과 반복 방지를 위한 명령 분할",
        "시간 초과(timeout)가 잦은 명령은 범위를 줄이거나 백그라운드 작업으로 나눠 실행한다.",
    ),
    (
        "file_lock",
        "{agent}: 파일 잠금(WinError 5/32) 재시도·분리 처리",
        "파일 잠금 오류(file_lock)가 반복되면 실행 중인 프로세스 확인 또는 임시 이름 변경 후 교체로 처리한다.",
    ),
    (
        "shell_syntax",
        "{agent}: 셸 문법 오류 방지 (PowerShell 5.1 기준)",
        "셸 문법 오류(shell_syntax)가 반복되면 `&&`/`||` 대신 `;`와 `$LASTEXITCODE`를 쓰고 POSIX 플래그를 피한다.",
    ),
    (
        "missing_path",
        "{agent}: 경로·모듈 누락 사전 확인",
        "경로·모듈 누락(missing_path)이 반복되면 실행 전 대상 파일 존재 여부와 작업 디렉터리를 먼저 확인한다.",
    ),
    (
        "encoding",
        "{agent}: UTF-8 인코딩 명시",
        "인코딩 오류(encoding)가 반복되면 파일 입출력과 셸 출력에 UTF-8을 명시한다.",
    ),
    (
        "git_conflict",
        "{agent}: 원격 반영 전 fetch·rebase 확인",
        "git 충돌(git_conflict)이 반복되면 푸시 전 원격 최신 커밋을 먼저 fetch·rebase로 동기화한다.",
    ),
];

fn auto_candidates_for_agent(
    agent: AgentId,
    agg: &SignalAggregate,
    over_budget: &HashSet<AgentId>,
) -> Vec<Value> {
    let mut items = Vec::new();
    let top_err = agg.error_class.iter().rev().max_by_key(|(_, cnt)| *cnt);
    if let Some((cls, cnt)) = top_err {
        if *cnt >= ERROR_THRESHOLD {
            if let Some((_, sum_tpl, body_tpl)) =
                ERROR_TEMPLATES.iter().find(|(k, _, _)| k == &cls.as_str())
            {
                let summary = sum_tpl.replace("{agent}", agent.as_str());
                let text = format!("{body_tpl} (최근 14일 {cls} {cnt}회 관측)");
                items.push(json!({
                    "op": "append",
                    "summary": summary,
                    "text": text,
                }));
            }
        }
    }
    if over_budget.contains(&agent) {
        items.push(json!({
            "op": "append",
            "summary": format!("{}: 턴당 지시 파일 토큰 예산 초과 경고 대응", agent.as_str()),
            "text": "지시 파일과 스킬 설명의 턴당 고정 토큰이 권장 상한을 넘었다. 중복 문구와 장황한 설명을 주기적으로 압축해 컨텍스트 부담을 줄인다.",
        }));
    }
    items
}

/// 최근 14일 로컬 신호에서 LLM 호출 없이 결정론적으로 규칙 제안을 생성한다 (`evolve.py:auto_propose`).
pub fn auto_propose_at(
    home: &Path,
    local_root: &Path,
    agents: Option<&[AgentId]>,
    now: &UtcDateTime,
) -> Result<Vec<String>, EvolveError> {
    let pending_dir = home.join(".clew").join("pending");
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
    let queued = list_raw_v1_at(&pending_dir)
        .map(|(v, _)| v)
        .map_err(|e| EvolveError::Io(e.to_string()))?;

    let mut existing_summaries: HashSet<(String, String)> = HashSet::new();
    let mut existing_targets: HashSet<String> = HashSet::new();
    let mut existing_texts: Vec<String> =
        current_personal_rules_at(&home.join(".clew").join("profile"))?
            .into_iter()
            .filter_map(|r| r.get("text").and_then(Value::as_str).map(str::to_owned))
            .collect();

    for entry in &queued {
        let a = entry.map.get("agent").and_then(Value::as_str).unwrap_or("");
        let s = entry
            .map
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("");
        existing_summaries.insert((a.to_string(), s.to_string()));
        if let Some(p) = entry.map.get("payload").and_then(Value::as_object) {
            if entry.map.get("kind").and_then(Value::as_str) == Some("remove") {
                if let Some(t) = p.get("target").and_then(Value::as_str) {
                    existing_targets.insert(t.to_string());
                }
            }
            if let Some(txt) = p
                .get("text")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                existing_texts.push(txt.to_string());
            }
        }
    }

    let over_budget: HashSet<AgentId> = over_budget_agents_at(home).into_iter().collect();
    let mut created_lines = Vec::new();
    let mut created_count = 0usize;

    for &agent in target_agents {
        if created_count >= AUTO_MAX_ITEMS || count_queue_at(&pending_dir) >= QUEUE_CAP {
            break;
        }
        let agg = aggregate_signals_at(local_root, agent, 14, now);
        for candidate in auto_candidates_for_agent(agent, &agg, &over_budget) {
            if created_count >= AUTO_MAX_ITEMS || count_queue_at(&pending_dir) >= QUEUE_CAP {
                break;
            }
            let sum = candidate["summary"].as_str().unwrap_or("").to_string();
            let txt = candidate["text"].as_str().unwrap_or("");
            if existing_summaries.contains(&(agent.as_str().to_string(), sum.clone())) {
                continue;
            }
            let core_phrase = txt.split(" (").next().unwrap_or(txt);
            if existing_texts.iter().any(|body| body.contains(core_phrase)) {
                continue;
            }
            let Ok(built) = build_proposal_at(home, &candidate, agent.as_str(), now) else {
                continue;
            };
            if write_raw_entry_at(&pending_dir, &built).is_err() {
                continue;
            }
            let id = built.get("id").and_then(Value::as_str).unwrap_or("");
            existing_summaries.insert((agent.as_str().to_string(), sum.clone()));
            created_count += 1;
            created_lines.push(format!("저장: {id} {sum}"));
        }
    }

    let (unused, _) = build_cleanup_json_at(home, local_root, now)?;
    let mut removed_added = 0usize;
    for rule_id in unused {
        if removed_added >= AUTO_MAX_UNUSED_REMOVALS
            || created_count >= AUTO_MAX_ITEMS
            || count_queue_at(&pending_dir) >= QUEUE_CAP
        {
            break;
        }
        let target = format!("rules/{rule_id}.md");
        if existing_targets.contains(&target) {
            continue;
        }
        let sum = format!("장기 미사용 규칙({rule_id}) 은퇴 제안");
        let candidate = json!({
            "op": "remove",
            "rule": rule_id,
            "summary": sum,
        });
        let Ok(built) = build_proposal_at(home, &candidate, target_agents[0].as_str(), now) else {
            continue;
        };
        if write_raw_entry_at(&pending_dir, &built).is_err() {
            continue;
        }
        let id = built.get("id").and_then(Value::as_str).unwrap_or("");
        existing_targets.insert(target);
        removed_added += 1;
        created_count += 1;
        created_lines.push(format!("저장: {id} {sum}"));
    }

    let final_count = count_queue_at(&pending_dir);
    if created_lines.is_empty() {
        return Ok(vec![format!(
            "새 제안 없음: 최근 14일 신호에서 새 후보가 없다. (대기 {final_count}건)"
        )]);
    }
    created_lines.push(format!("대기 {final_count}건"));
    Ok(created_lines)
}

/// `clew.lock` 잠금 아래 만료 정리를 수행한 뒤 `auto_propose_at`을 실행한다 (`commands/evolve.py:55-58`).
pub fn auto_propose_locked_at(
    home: &Path,
    local_root: &Path,
    agents: Option<&[AgentId]>,
    now: &UtcDateTime,
) -> Result<Vec<String>, EvolveError> {
    let clew_root = home.join(".clew");
    if !clew_root.join("profile").join(".git").is_dir() {
        return Err(EvolveError::NoProfile);
    }
    let held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_evolve_lock_err)?;
    cleanup_with_lock_at(&held, &clew_root.join("pending"), now.unix_secs)
        .map_err(|e| EvolveError::Io(e.to_string()))?;
    auto_propose_at(home, local_root, agents, now)
}
