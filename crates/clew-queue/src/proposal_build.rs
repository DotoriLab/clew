//! 제출 파일 해석(`read_submission`) · 제안 생성(`build`) · 수정(`revise`) (`clew/core/proposal.py` 대응, V6-02).

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::clock::UtcDateTime;
use clew_kernel::paths::resolve_existing_or_lexical;
use clew_kernel::profile_repo::read_head_blobs_batch_at;
use clew_signals::os_users;
use serde_json::{Map, Value};

use crate::cleanup::matches_rule_id_regex;
use crate::preview::{render_preview_at, MAX_PROPOSAL_TEXT_CHARS};
use crate::proposal::check_proposal_privacy_and_markers_with_users;
use crate::queue_write::new_proposal_id_at;

pub const MAX_INBOX_BYTES: usize = 65_536;
pub const MAX_SUBMISSION_ITEMS: usize = 20;
pub const MAX_SUMMARY_CHARS: usize = 120;
pub const MAX_PREVIEW_BYTES: usize = 32_768;
pub const MAX_USED_RULES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitError(pub String);

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SubmitError {}

fn has_control_except(text: &str, allow_nl_tab: bool) -> bool {
    text.chars()
        .any(|ch| !(allow_nl_tab && matches!(ch, '\n' | '\t')) && ch.is_control())
}

fn has_bidi_control(text: &str) -> bool {
    text.chars()
        .any(|ch| matches!(ch as u32, 0x202A..=0x202E | 0x2066..=0x2069))
}

/// Python `summary.splitlines() != [summary]`와 동일한 줄 구분자 포함 여부.
fn has_python_line_break(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{001C}'
                ..='\u{001E}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
    })
}

/// 규칙 본문 검증 및 앞뒤 개행 정리 (`proposal.py:check_body(text, detailed=...)`).
pub fn check_body_detailed(val: Option<&Value>, detailed: bool) -> Result<String, String> {
    let problem: Option<String> = match val.and_then(Value::as_str) {
        None => Some("비었다".to_string()),
        Some(raw) if raw.trim().is_empty() => Some("비었다".to_string()),
        Some(raw) => {
            let normalized = raw.replace("\r\n", "\n");
            if normalized.chars().count() > MAX_PROPOSAL_TEXT_CHARS {
                Some(format!("{MAX_PROPOSAL_TEXT_CHARS}자를 넘는다"))
            } else if has_control_except(&normalized, true) {
                Some("제어 문자가 있다".to_string())
            } else if has_bidi_control(&normalized) {
                Some("방향 제어 문자가 있다".to_string())
            } else {
                return Ok(normalized.trim_matches('\n').to_string());
            }
        }
    };
    let reason = problem.unwrap_or_else(|| "비었다".to_string());
    if detailed {
        Err(format!("text가 {reason}."))
    } else {
        Err("text 오류".to_string())
    }
}

/// 제안 1줄 요약 검증 (`proposal.py:build` summary 규칙).
pub fn check_summary_text(val: Option<&Value>) -> Result<String, String> {
    let Some(summary) = val.and_then(Value::as_str) else {
        return Err("summary 오류".to_string());
    };
    if summary.trim().is_empty()
        || summary.chars().count() > MAX_SUMMARY_CHARS
        || has_python_line_break(summary)
        || has_control_except(summary, false)
        || has_bidi_control(summary)
    {
        return Err("summary 오류".to_string());
    }
    Ok(summary.to_string())
}

fn same_dir_resolved(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(
                b.to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\'),
            )
    } else {
        a == b
    }
}

/// `pending/inbox/*.json` 제출 파일을 읽고 항상 삭제한다 (`proposal.py:read_submission`).
/// `inbox/` 밖이거나 `.json`이 아니거나 심볼릭 링크인 파일은 삭제하지 않고 거부한다.
pub fn read_submission_at(
    pending_dir: &Path,
    path: &Path,
) -> Result<(Vec<Value>, Vec<String>), SubmitError> {
    let inbox_dir = pending_dir.join("inbox");
    if is_link(pending_dir) || is_link(&inbox_dir) || is_link(path) {
        return Err(SubmitError(
            "제출 파일은 pending/inbox/ 안의 *.json이어야 한다.".to_string(),
        ));
    }
    let Some(inbox_real) = resolve_existing_or_lexical(&inbox_dir) else {
        return Err(SubmitError(
            "제출 파일은 pending/inbox/ 안의 *.json이어야 한다.".to_string(),
        ));
    };
    let Some(path_real) = resolve_existing_or_lexical(path) else {
        return Err(SubmitError(
            "제출 파일은 pending/inbox/ 안의 *.json이어야 한다.".to_string(),
        ));
    };
    let ext_ok = path_real.extension().and_then(|e| e.to_str()) == Some("json");
    let parent_ok = path_real
        .parent()
        .is_some_and(|p| same_dir_resolved(p, &inbox_real));
    if !ext_ok || !parent_ok {
        return Err(SubmitError(
            "제출 파일은 pending/inbox/ 안의 *.json이어야 한다.".to_string(),
        ));
    }
    if !path_real.is_file() {
        return Err(SubmitError("제출 파일이 없다.".to_string()));
    }

    let read_result = (|| -> Result<(Vec<Value>, Vec<String>), SubmitError> {
        let file =
            File::open(&path_real).map_err(|_| SubmitError("제출 파일이 없다.".to_string()))?;
        let mut buf = Vec::new();
        file.take((MAX_INBOX_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|_| SubmitError("제출 파일이 UTF-8 JSON이 아니다.".to_string()))?;
        if buf.len() > MAX_INBOX_BYTES {
            return Err(SubmitError("제출 파일이 64KB를 넘는다.".to_string()));
        }
        let raw_text = std::str::from_utf8(&buf)
            .map_err(|_| SubmitError("제출 파일이 UTF-8 JSON이 아니다.".to_string()))?;
        let parsed: Value = serde_json::from_str(strip_bom(raw_text))
            .map_err(|_| SubmitError("제출 파일이 UTF-8 JSON이 아니다.".to_string()))?;

        let items = parsed
            .as_object()
            .filter(|o| o.get("v").and_then(Value::as_i64) == Some(1))
            .and_then(|o| o.get("proposals"))
            .and_then(Value::as_array)
            .filter(|arr| arr.len() <= MAX_SUBMISSION_ITEMS)
            .cloned()
            .ok_or_else(|| {
                SubmitError(format!(
                    "제출 파일은 {{\"v\": 1, \"proposals\": [0 ~ {MAX_SUBMISSION_ITEMS}개]}} 형식이어야 한다."
                ))
            })?;

        let obj = parsed.as_object().expect("checked object");
        let used_arr = match obj.get("used") {
            None => Vec::new(),
            Some(Value::Array(arr)) => arr.clone(),
            Some(_) => {
                return Err(SubmitError(
                    "제출 파일의 used는 목록이어야 한다.".to_string(),
                ))
            }
        };
        let used: Vec<String> = used_arr
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) if matches_rule_id_regex(&s) => Some(s),
                _ => None,
            })
            .take(MAX_USED_RULES)
            .collect();

        Ok((items, used))
    })();

    let _ = fs::remove_file(&path_real);
    read_result
}

fn ensure_committed_rule_exists(profile_root: &Path, rule_id: &str) -> Result<(), String> {
    let rel = format!("rules/{rule_id}.md");
    let blobs = read_head_blobs_batch_at(profile_root, std::slice::from_ref(&rel))
        .map_err(|_| "규칙 없음".to_string())?;
    if blobs.is_empty() {
        Err("규칙 없음".to_string())
    } else {
        Ok(())
    }
}

fn check_content_with_optional_users(
    summary: &str,
    text: Option<&str>,
    extra_users: Option<&[&str]>,
) -> Result<(), String> {
    let owned_users;
    let user_refs: Vec<&str> = match extra_users {
        Some(slice) => slice.to_vec(),
        None => {
            owned_users = os_users();
            owned_users.iter().map(String::as_str).collect()
        }
    };
    match check_proposal_privacy_and_markers_with_users(summary, text, &user_refs) {
        Ok(()) => Ok(()),
        Err(crate::proposal::ProposalContentError::Privacy(hits)) => {
            let mut seen = BTreeSet::new();
            let deduped: Vec<&str> = hits.into_iter().filter(|k| seen.insert(*k)).collect();
            Err(format!("개인정보: {}", deduped.join(", ")))
        }
        Err(crate::proposal::ProposalContentError::RegionMarker) => Err("마커 문자열".to_string()),
    }
}

fn checked_preview_at(profile_root: &Path, payload: &Value) -> Result<String, String> {
    let preview = render_preview_at(profile_root, Some(payload)).map_err(|e| e.to_string())?;
    if preview.len() > MAX_PREVIEW_BYTES {
        return Err("미리보기 32KB 초과".to_string());
    }
    Ok(preview)
}

/// 제출 항목 1개를 검증해 `pending/<id>.json` 저장용 JSON 객체로 변환한다 (`proposal.py:build`).
pub fn build_proposal_with_users_at(
    home: &Path,
    item: &Value,
    agent: &str,
    now: &UtcDateTime,
    extra_users: Option<&[&str]>,
) -> Result<Map<String, Value>, String> {
    let Some(obj) = item.as_object() else {
        return Err("op 오류".to_string());
    };
    let Some(op) = obj.get("op").and_then(Value::as_str) else {
        return Err("op 오류".to_string());
    };
    if !matches!(op, "append" | "replace" | "remove") {
        return Err("op 오류".to_string());
    }
    let summary = check_summary_text(obj.get("summary"))?;

    let text = if op == "remove" {
        if obj.get("text").is_some_and(|v| !v.is_null()) {
            return Err("text 오류".to_string());
        }
        None
    } else {
        Some(check_body_detailed(obj.get("text"), false)?)
    };

    let profile_root = home.join(".clew").join("profile");
    let rule_id = if op != "append" {
        let Some(rid) = obj
            .get("rule")
            .and_then(Value::as_str)
            .filter(|id| matches_rule_id_regex(id))
        else {
            return Err("규칙 없음".to_string());
        };
        ensure_committed_rule_exists(&profile_root, rid)?;
        Some(rid.to_string())
    } else {
        None
    };

    check_content_with_optional_users(&summary, text.as_deref(), extra_users)?;

    let pending_dir = home.join(".clew").join("pending");
    let rules_dir = profile_root.join("rules");
    let proposal_id =
        new_proposal_id_at(&pending_dir, &rules_dir, now).map_err(|e| e.to_string())?;
    let target_id = rule_id.as_deref().unwrap_or(&proposal_id);

    let mut payload = Map::new();
    payload.insert(
        "target".to_string(),
        Value::String(format!("rules/{target_id}.md")),
    );
    payload.insert("op".to_string(), Value::String(op.to_string()));
    if let Some(body) = &text {
        payload.insert("text".to_string(), Value::String(body.clone()));
    }
    let payload_val = Value::Object(payload);
    let preview = checked_preview_at(&profile_root, &payload_val)?;

    let mut entry = Map::new();
    entry.insert("v".to_string(), Value::from(1));
    entry.insert("id".to_string(), Value::String(proposal_id));
    entry.insert("created".to_string(), Value::String(now.format_iso_utc()));
    entry.insert("agent".to_string(), Value::String(agent.to_string()));
    entry.insert("kind".to_string(), Value::String(op.to_string()));
    entry.insert("summary".to_string(), Value::String(summary));
    entry.insert("preview".to_string(), Value::String(preview));
    entry.insert("payload".to_string(), payload_val);
    Ok(entry)
}

pub fn build_proposal_at(
    home: &Path,
    item: &Value,
    agent: &str,
    now: &UtcDateTime,
) -> Result<Map<String, Value>, String> {
    build_proposal_with_users_at(home, item, agent, now, None)
}

fn value_as_python_summary(val: Option<&Value>) -> String {
    match val {
        None => "None".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "None".to_string(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

/// 대기열 항목의 본문을 수정하고 개인정보·마커·32KB 미리보기를 재검증한 사본을 만든다 (`proposal.py:revise`).
pub fn revise_entry_with_users_at(
    home: &Path,
    entry: &Map<String, Value>,
    new_text: &str,
    extra_users: Option<&[&str]>,
) -> Result<Map<String, Value>, String> {
    let kind = entry.get("kind").and_then(Value::as_str);
    if kind == Some("remove") {
        return Err("remove 제안은 고칠 본문이 없다".to_string());
    }
    let v_ok = entry.get("v").and_then(Value::as_i64) == Some(1);
    let kind_str = match kind {
        Some(k @ ("append" | "replace")) => k,
        _ => return Err("제안 파일의 형식이 틀렸다".to_string()),
    };
    let Some(old_payload) = entry.get("payload").and_then(Value::as_object) else {
        return Err("제안 파일의 형식이 틀렸다".to_string());
    };
    if !v_ok || old_payload.get("op").and_then(Value::as_str) != Some(kind_str) {
        return Err("제안 파일의 형식이 틀렸다".to_string());
    }

    let checked_body = check_body_detailed(Some(&Value::String(new_text.to_string())), false)?;
    let summary_str = value_as_python_summary(entry.get("summary"));
    check_content_with_optional_users(&summary_str, Some(&checked_body), extra_users)?;

    let mut next_payload = old_payload.clone();
    next_payload.insert("text".to_string(), Value::String(checked_body));
    let payload_val = Value::Object(next_payload);
    let profile_root = home.join(".clew").join("profile");
    let preview = checked_preview_at(&profile_root, &payload_val)?;

    let mut revised = entry.clone();
    revised.insert("preview".to_string(), Value::String(preview));
    revised.insert("payload".to_string(), payload_val);
    Ok(revised)
}

pub fn revise_entry_at(
    home: &Path,
    entry: &Map<String, Value>,
    new_text: &str,
) -> Result<Map<String, Value>, String> {
    revise_entry_with_users_at(home, entry, new_text, None)
}
