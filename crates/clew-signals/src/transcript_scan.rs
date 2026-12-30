//! 오프라인 반복 정정·루프 카운트 스캐너 및 단어쌍 Jaccard(0.6) 중복 판정기
//! (`clew/core/transcript_scan.py` 대응, 원문 비저장 익명 카운트 전용).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoopSummary {
    pub user_correction: usize,
    pub fail_then_succeed: usize,
    pub refetch_loop: usize,
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ('\u{AC00}'..='\u{D7A3}').contains(&ch)
}

fn tokenize_lower(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        for low in ch.to_lowercase() {
            if is_token_char(low) {
                cur.push(low);
            } else if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn word_pairs(text: &str) -> BTreeSet<(String, String)> {
    let words = tokenize_lower(text);
    if words.len() < 2 {
        return words.into_iter().map(|w| (w.clone(), w)).collect();
    }
    (0..words.len() - 1)
        .map(|i| (words[i].clone(), words[i + 1].clone()))
        .collect()
}

/// 정규화된 순서 단어쌍의 Jaccard 유사도(`0.0..=1.0`).
pub fn word_pair_jaccard(a: &str, b: &str) -> f64 {
    let sa = word_pairs(a);
    let sb = word_pairs(b);
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count();
    let union = sa.union(&sb).count();
    (inter as f64) / (union as f64)
}

pub fn is_near_duplicate(a: &str, b: &str, threshold: f64) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase() || word_pair_jaccard(a, b) >= threshold
}

fn contains_ascii_word(hay_lower: &str, needle: &str) -> bool {
    let bytes = hay_lower.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = hay_lower[from..].find(needle) {
        let start = from + rel;
        let end = start + needle.len();
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        from = hay_lower[start..]
            .chars()
            .next()
            .map_or(hay_lower.len(), |c| start + c.len_utf8());
    }
    false
}

fn contains_korean_pair(hay: &str, left: &str, right: &str) -> bool {
    let mut from = 0usize;
    while let Some(rel) = hay[from..].find(left) {
        let after_left = &hay[from + rel + left.len()..];
        let trimmed = after_left.trim_start_matches(char::is_whitespace);
        if trimmed.starts_with(right) {
            return true;
        }
        from += rel + left.len();
    }
    false
}

fn is_correction_prompt(text: &str) -> bool {
    let low = text.to_lowercase();
    let collapsed: String = low.split_whitespace().collect::<Vec<_>>().join(" ");
    if contains_ascii_word(&collapsed, "git push")
        || contains_ascii_word(&collapsed, "commit")
        || contains_ascii_word(&collapsed, "force push")
        || contains_ascii_word(&collapsed, "rm -rf")
    {
        return false;
    }

    low.contains("아니라")
        || low.contains("틀렸")
        || low.contains("빼라고")
        || low.contains("깨진다")
        || contains_korean_pair(&low, "그거", "아니")
        || contains_korean_pair(&low, "다시", "해")
        || contains_korean_pair(&low, "하지", "마")
        || contains_korean_pair(&low, "왜", "안")
        || contains_korean_pair(&low, "안", "사라지")
        || contains_ascii_word(&collapsed, "not that")
        || contains_ascii_word(&collapsed, "wrong")
        || contains_ascii_word(&collapsed, "dont do")
        || contains_ascii_word(&collapsed, "don't do")
        || contains_ascii_word(&collapsed, "undo")
}

/// 구조화 이벤트 목록에서 원문을 저장하지 않고 반복 정정·실패후성공·재조회 루프 횟수만 센다.
pub fn scan_events(events: &[Value]) -> LoopSummary {
    let mut corrections = 0usize;
    let mut fail_then_ok = 0usize;
    let mut prev_failed = false;
    let mut read_counts: BTreeMap<String, usize> = BTreeMap::new();

    for ev in events {
        let Some(obj) = ev.as_object() else {
            continue;
        };
        match obj.get("kind").and_then(Value::as_str).unwrap_or("") {
            "user_prompt" => {
                let text = obj.get("text").and_then(Value::as_str).unwrap_or("");
                if is_correction_prompt(text) {
                    corrections += 1;
                }
            }
            "tool_result" => {
                let ok = obj.get("ok").and_then(Value::as_bool).unwrap_or(true);
                if !ok {
                    prev_failed = true;
                } else if prev_failed {
                    fail_then_ok += 1;
                    prev_failed = false;
                }
                let tool = obj.get("tool").and_then(Value::as_str).unwrap_or("");
                let target_hash = obj.get("target_hash").and_then(Value::as_str).unwrap_or("");
                if matches!(tool, "read_file" | "Read") && !target_hash.is_empty() {
                    *read_counts.entry(target_hash.to_string()).or_insert(0) += 1;
                }
            }
            _ => {}
        }
    }

    let refetch_loop = read_counts.values().filter(|&&c| c >= 3).count();
    LoopSummary {
        user_correction: corrections,
        fail_then_succeed: fail_then_ok,
        refetch_loop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jaccard_and_event_scanner_count_loops_without_policy_noise() {
        assert!(is_near_duplicate(
            "항상 시험을 먼저 실행한다",
            "항상 시험을 먼저 실행한다!",
            0.6
        ));
        assert!(!is_near_duplicate(
            "완전히 다른 규칙",
            "로그 로테이션 상한",
            0.6
        ));

        let events = vec![
            serde_json::json!({"kind": "user_prompt", "text": "git push 하지 마"}),
            serde_json::json!({"kind": "user_prompt", "text": "그거 아니 다시 해"}),
            serde_json::json!({"kind": "tool_result", "ok": false, "tool": "Read", "target_hash": "h1"}),
            serde_json::json!({"kind": "tool_result", "ok": true, "tool": "Read", "target_hash": "h1"}),
            serde_json::json!({"kind": "tool_result", "ok": true, "tool": "read_file", "target_hash": "h1"}),
        ];
        assert_eq!(
            scan_events(&events),
            LoopSummary {
                user_correction: 1,
                fail_then_succeed: 1,
                refetch_loop: 1,
            }
        );
    }
}
