//! 대기 제안 1줄 알림 및 24시간 재알림 · 시계 역전 복구 (`clew/core/notice.py` 대응).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clew_contracts::{parse_utc_timestamp_secs, AgentId};
use clew_kernel::clock::UtcDateTime;
use clew_kernel::paths::{notified_file, pending_dir};

use crate::notified::{read_at, write_last_at, Seen};
use crate::pending::{is_snoozed, list_queue_at, EXPIRE_DAYS, QUEUE_CAP};

pub const REMIND_SECS: i64 = 24 * 3600;

/// 훅 경로에서 대기 제안 알림을 출력하는 에이전트 여부 (`paths.NOTICE_AGENTS = ("claude",)`).
pub const fn supports_hook_notice(agent: AgentId) -> bool {
    matches!(agent, AgentId::Claude)
}

/// 만료되지 않았고(`created >= now - 30일`) 보류되지 않은 대기 항목들의 `{id -> created_secs}` 맵.
pub fn active_proposals_at(queue_dir: &Path, now_secs: i64) -> BTreeMap<String, i64> {
    let oldest = now_secs - i64::from(EXPIRE_DAYS) * 86_400;
    let mut active = BTreeMap::new();
    for entry in list_queue_at(queue_dir, Some(QUEUE_CAP)) {
        if let Some(created_secs) = parse_utc_timestamp_secs(&entry.created) {
            if created_secs >= oldest && !is_snoozed(&entry, now_secs) {
                active.insert(entry.id, created_secs);
            }
        }
    }
    active
}

pub fn active_proposals(now_secs: i64) -> BTreeMap<String, i64> {
    active_proposals_at(&pending_dir(), now_secs)
}

pub fn active_count_at(queue_dir: &Path, now_secs: i64) -> usize {
    active_proposals_at(queue_dir, now_secs).len()
}

pub fn active_count(now_secs: i64) -> usize {
    active_count_at(&pending_dir(), now_secs)
}

pub fn notice_text(count: usize) -> Result<String, String> {
    if count < 1 {
        return Err(format!("대기 건수는 1 이상이어야 한다: {count}"));
    }
    Ok(format!(
        "[clew] 규칙 제안 {count}건 대기. 확인: clew pending"
    ))
}

fn has_new_proposal(active: &BTreeMap<String, i64>, seen: &Seen) -> bool {
    if let Some(seen_ids) = &seen.ids {
        !active.keys().all(|id| seen_ids.contains(id))
    } else {
        seen.last_secs
            .is_none_or(|last| active.values().any(|&created| created > last))
    }
}

/// 새 대기 제안이 생겼거나 마지막 알림으로부터 24시간이 지났을 때만 `notified`를 갱신하고 1줄 문구를 돌려준다.
pub fn notice_line_at(
    queue_dir: &Path,
    notified_path: &Path,
    now_utc: &UtcDateTime,
) -> Option<String> {
    let now_secs = now_utc.unix_secs;
    let active = active_proposals_at(queue_dir, now_secs);
    if active.is_empty() {
        return None;
    }

    let mut seen = read_at(notified_path);
    if let Some(last) = seen.last_secs {
        if last > now_secs {
            seen = Seen::empty();
        }
    }

    let should_notify = match seen.last_secs {
        None => true,
        Some(last) => has_new_proposal(&active, &seen) || (now_secs - last >= REMIND_SECS),
    };
    if !should_notify {
        return None;
    }

    let active_ids: BTreeSet<String> = active.keys().cloned().collect();
    if write_last_at(notified_path, &now_utc.format_iso_utc(), &active_ids).is_err() {
        return None;
    }
    notice_text(active.len()).ok()
}

pub fn notice_line(agent: AgentId, now_utc: &UtcDateTime) -> Option<String> {
    notice_line_at(&pending_dir(), &notified_file(agent), now_utc)
}

/// 훅 알림이 없는 에이전트·CLI 끝에 붙이는 무쓰기 폴백 1줄 (`notice.py:fallback_line`).
pub fn fallback_line_at(queue_dir: &Path, now_secs: i64) -> Option<String> {
    let count = active_count_at(queue_dir, now_secs);
    (count > 0).then(|| format!("대기 제안 {count}건. 확인: clew pending"))
}

pub fn fallback_line(now_secs: i64) -> Option<String> {
    fallback_line_at(&pending_dir(), now_secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::clock::parse_iso8601_utc;
    use std::fs;

    fn write_sample_proposal(dir: &Path, id: &str, created: &str, snoozed: Option<&str>) {
        let mut doc = serde_json::json!({
            "v": 1,
            "id": id,
            "created": created,
            "agent": "claude",
            "kind": "append",
            "summary": "테스트 제안",
            "preview": "+ 새 규칙",
            "payload": {
                "op": "append",
                "target": format!("rules/{id}.md"),
                "text": "항상 시험을 먼저 돌린다."
            }
        });
        if let Some(until) = snoozed {
            doc["snoozed_until"] = serde_json::Value::String(until.to_string());
        }
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn handles_first_notice_dedupe_new_id_24h_remind_legacy_and_clock_skew() {
        let dir = std::env::temp_dir().join(format!("clew-queue-notice-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let q_dir = dir.join("pending");
        fs::create_dir_all(&q_dir).unwrap();
        let n_path = dir.join("notified.claude.json");

        let t0 = parse_iso8601_utc("2026-01-05T00:00:00Z").unwrap();
        // 대기 0건이면 notified 파일을 생성하지 않는다.
        assert_eq!(notice_line_at(&q_dir, &n_path, &t0), None);
        assert!(!n_path.exists());

        // 만료(2025-11) · 스누즈(2026-01-10)는 제외되고 활성 1건만 집계되어야 한다.
        write_sample_proposal(
            &q_dir,
            "20251101T120000Z-d4e5f6",
            "2025-11-01T12:00:00Z",
            None,
        );
        write_sample_proposal(
            &q_dir,
            "20260104T100000Z-bbbbbb",
            "2026-01-04T10:00:00Z",
            Some("2026-01-10T00:00:00Z"),
        );
        write_sample_proposal(
            &q_dir,
            "20260104T120000Z-a1b2c3",
            "2026-01-04T12:00:00Z",
            None,
        );

        assert_eq!(
            notice_line_at(&q_dir, &n_path, &t0).as_deref(),
            Some("[clew] 규칙 제안 1건 대기. 확인: clew pending")
        );
        // 같은 제안만 있으면 1시간 뒤에는 재알림하지 않는다.
        let t1h = parse_iso8601_utc("2026-01-05T01:00:00Z").unwrap();
        assert_eq!(notice_line_at(&q_dir, &n_path, &t1h), None);

        // 24시간 경과 시 재알림
        let t24h = parse_iso8601_utc("2026-01-06T00:00:00Z").unwrap();
        assert_eq!(
            notice_line_at(&q_dir, &n_path, &t24h).as_deref(),
            Some("[clew] 규칙 제안 1건 대기. 확인: clew pending")
        );

        // 같은 초에 새 제안 ID 추가 시 즉시 재알림
        write_sample_proposal(
            &q_dir,
            "20260106T000000Z-c4d5e6",
            "2026-01-06T00:00:00Z",
            None,
        );
        assert_eq!(
            notice_line_at(&q_dir, &n_path, &t24h).as_deref(),
            Some("[clew] 규칙 제안 2건 대기. 확인: clew pending")
        );

        // 미래 시계 역전(`last > now`) 및 깨진 파일 복구
        fs::write(&n_path, r#"{"v":1,"last":"2026-12-31T00:00:00Z"}"#).unwrap();
        assert!(notice_line_at(&q_dir, &n_path, &t24h).is_some());

        fs::write(&n_path, b"{corrupt").unwrap();
        assert!(notice_line_at(&q_dir, &n_path, &t24h).is_some());

        let _ = fs::remove_dir_all(&dir);
    }
}
