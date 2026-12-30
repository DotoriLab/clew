//! 대기 제안 제3자 독립 리뷰(`evolve --review` 등급 2) 및 본문 재작성(`evolve --rewrite` 등급 2, V6-02 / D18)
//! (`clew/core/evolve_deep.py:194-279` 대응).

use std::path::Path;

use clew_contracts::Approval;
use clew_kernel::acquire_lock;
use clew_kernel::clock::UtcDateTime;
use clew_kernel::tokens::estimate_tokens;
use clew_queue::{build_proposal_at, cleanup_with_lock_at, list_raw_v1_at, replace_json_at};
use serde_json::{json, Map, Value};

use crate::deep::require_tier2_for;
use crate::deep_cli::{extract_llm_json_object, DeepCliError, DeepCliRunner, SystemDeepCliRunner};
use crate::evolve_prep::{current_personal_rules_at, map_evolve_lock_err, EvolveError};

const REVIEW_PROMPT_HEADER: &str = r#"You are an independent 3rd-party reviewer evaluating a proposed personal rule for `clew`.
Return ONLY valid JSON matching this exact schema (no prose, no markdown outside JSON):
{
  "verdict": "approve|compress|reject",
  "overlap": "<Korean 1-line <=100 chars: overlap with core/personal rules>",
  "risk": "<Korean 1-line <=100 chars: side effects, latency, or global-vs-skill fit>",
  "reason": "<Korean 1-line <=120 chars: concrete verdict rationale>",
  "compressed_text": "<Optional ultra-concise English 1-line rule <=35 tokens preserving full intent, or empty string if reject>"
}

Criteria:
- Core defaults ALREADY cover: secrets/emails ban, approval before commit/push/delete, Korean reply, scope check, cause->fix->verify, 3-fail stop, minimal diff, multi-agent direct verification.
- Choose "reject" if redundant with core, overly broad (slows down unrelated turns), or belongs in a skill (`ship`, `maestro`, etc.) rather than always-on global rules.
- Choose "compress" if the rule is valuable & non-duplicate, but >40 tokens and can be expressed cleanly in 1 compact English line (consistent with compact-en rules).
- Choose "approve" if concise (<=40 tokens), non-duplicate, and high-value.
- NEVER include file paths, usernames, emails, secrets, or '#' headings in compressed_text.
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalReview {
    pub id: String,
    pub backend: String,
    pub verdict: String,
    pub token_cost: usize,
    pub compressed_tokens: usize,
    pub overlap: String,
    pub risk: String,
    pub reason: String,
    pub compressed_text: String,
}

impl ProposalReview {
    pub fn to_json_value(&self) -> Value {
        json!({
            "id": self.id,
            "backend": self.backend,
            "verdict": self.verdict,
            "token_cost": self.token_cost,
            "compressed_tokens": self.compressed_tokens,
            "overlap": self.overlap,
            "risk": self.risk,
            "reason": self.reason,
            "compressed_text": self.compressed_text,
        })
    }
}

fn find_queued_v1_entry(home: &Path, proposal_id: &str) -> Result<Map<String, Value>, EvolveError> {
    let pending_dir = home.join(".clew").join("pending");
    let (entries, _) = list_raw_v1_at(&pending_dir).map_err(|e| EvolveError::Io(e.to_string()))?;
    entries
        .into_iter()
        .find(|e| e.map.get("id").and_then(Value::as_str) == Some(proposal_id))
        .map(|e| e.map)
        .ok_or_else(|| EvolveError::Value(format!("대기 제안을 찾지 못했다: {proposal_id}")))
}

/// 대기 제안 1건을 외부 경량 CLI로 독립 리뷰한다(외부 전송 전 등급 2 `Approval` 필수).
pub fn review_proposal_at(
    home: &Path,
    proposal_id: &str,
    approval: &Approval,
    runner: Option<&mut dyn DeepCliRunner>,
) -> Result<ProposalReview, EvolveError> {
    require_tier2_for("external_send", Some(approval))?;
    let entry = find_queued_v1_entry(home, proposal_id)?;
    let text = entry
        .get("payload")
        .and_then(Value::as_object)
        .and_then(|p| p.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let tok = if text.is_empty() {
        0
    } else {
        estimate_tokens(text)
    };
    let review_input = json!({
        "proposal": {
            "id": entry.get("id").cloned().unwrap_or(Value::Null),
            "agent": entry.get("agent").cloned().unwrap_or(Value::Null),
            "kind": entry.get("kind").cloned().unwrap_or(Value::Null),
            "summary": entry.get("summary").cloned().unwrap_or(Value::Null),
            "text": text,
            "estimated_tokens": tok,
        },
        "current_personal_rules": current_personal_rules_at(&home.join(".clew").join("profile"))?,
    });
    let compact =
        serde_json::to_string(&review_input).map_err(|e| EvolveError::Value(e.to_string()))?;
    let prompt = format!("{REVIEW_PROMPT_HEADER}\n## Input\n{compact}\n");

    let mut default_runner = SystemDeepCliRunner;
    let active_runner: &mut dyn DeepCliRunner = match runner {
        Some(r) => r,
        None => &mut default_runner,
    };
    let (backend, raw_out) = active_runner.run_prompt(&prompt).map_err(|e| match e {
        DeepCliError::NoLocalCli => EvolveError::Value("로컬 claude/codex CLI 없음".to_string()),
        DeepCliError::ExecFailed { detail, .. } => EvolveError::Value(detail),
    })?;
    let parsed = extract_llm_json_object(&raw_out).map_err(EvolveError::Value)?;
    let raw_verdict = parsed
        .get("verdict")
        .and_then(Value::as_str)
        .unwrap_or("reject")
        .trim()
        .to_ascii_lowercase();
    let verdict = match raw_verdict.as_str() {
        "approve" | "compress" | "reject" => raw_verdict,
        _ => "reject".to_string(),
    };
    let compressed: String = parsed
        .get("compressed_text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(1000)
        .collect();
    let compressed_tok = if compressed.is_empty() {
        0
    } else {
        estimate_tokens(&compressed)
    };
    let clip_field = |key: &str, cap: usize| -> String {
        parsed
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(cap)
            .collect()
    };

    Ok(ProposalReview {
        id: proposal_id.to_string(),
        backend,
        verdict,
        token_cost: tok,
        compressed_tokens: compressed_tok,
        overlap: clip_field("overlap", 160),
        risk: clip_field("risk", 160),
        reason: clip_field("reason", 200),
        compressed_text: compressed,
    })
}

/// V6-02 (D18 계승): 등급 2 `Approval`을 필수로 받아 대기 제안의 본문을 재검증·교체한다 (`evolve_deep.py:rewrite_pending_text`).
pub fn rewrite_pending_text_at(
    home: &Path,
    proposal_id: &str,
    new_text: &str,
    approval: &Approval,
    now: &UtcDateTime,
) -> Result<Map<String, Value>, EvolveError> {
    require_tier2_for("evolve_rewrite", Some(approval))?;
    let mut entry = find_queued_v1_entry(home, proposal_id)?;
    let kind = entry
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !matches!(kind.as_str(), "append" | "replace") {
        return Err(EvolveError::Value(
            "append · replace 제안만 본문을 수정할 수 있다".to_string(),
        ));
    }
    let summary = entry
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut item_map = Map::new();
    item_map.insert("op".to_string(), Value::String(kind.clone()));
    item_map.insert("summary".to_string(), Value::String(summary));
    item_map.insert("text".to_string(), Value::String(new_text.to_string()));
    if kind == "replace" {
        let target = entry
            .get("payload")
            .and_then(Value::as_object)
            .and_then(|p| p.get("target"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let rule_stem = Path::new(target)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        item_map.insert("rule".to_string(), Value::String(rule_stem));
    }
    let agent_str = entry
        .get("agent")
        .and_then(Value::as_str)
        .unwrap_or("claude")
        .to_string();
    let rebuilt = build_proposal_at(home, &Value::Object(item_map), &agent_str, now)
        .map_err(EvolveError::Value)?;
    let new_body = rebuilt
        .get("payload")
        .and_then(Value::as_object)
        .and_then(|p| p.get("text"))
        .cloned()
        .unwrap_or_else(|| Value::String(new_text.to_string()));
    let new_preview = rebuilt
        .get("preview")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));

    if let Some(payload_obj) = entry.get_mut("payload").and_then(Value::as_object_mut) {
        payload_obj.insert("text".to_string(), new_body);
    }
    entry.insert("preview".to_string(), new_preview);

    let target_path = home
        .join(".clew")
        .join("pending")
        .join(format!("{proposal_id}.json"));
    if !target_path.is_file() {
        return Err(EvolveError::Value(format!(
            "대기 파일이 없다: {proposal_id}"
        )));
    }
    replace_json_at(&target_path, &entry).map_err(|e| EvolveError::Io(e.to_string()))?;
    Ok(entry)
}

/// `clew.lock` 잠금 아래 만료 정리 후 `rewrite_pending_text_at`을 실행한다 (`commands/evolve.py:47-50`).
pub fn rewrite_pending_text_locked_at(
    home: &Path,
    proposal_id: &str,
    new_text: &str,
    approval: &Approval,
    now: &UtcDateTime,
) -> Result<Map<String, Value>, EvolveError> {
    require_tier2_for("evolve_rewrite", Some(approval))?;
    let clew_root = home.join(".clew");
    if !clew_root.join("profile").join(".git").is_dir() {
        return Err(EvolveError::NoProfile);
    }
    let held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_evolve_lock_err)?;
    cleanup_with_lock_at(&held, &clew_root.join("pending"), now.unix_secs)
        .map_err(|e| EvolveError::Io(e.to_string()))?;
    rewrite_pending_text_at(home, proposal_id, new_text, approval, now)
}
