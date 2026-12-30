//! 훅 예외(`hook_errors.<agent>.jsonl`, 64KB 로테이션) 및 안전 경고(`safety_warns.<agent>.jsonl`,
//! 256KB 로테이션) JSONL 기록기 (V2-03 `hook_errors` · `warn_log` 스키마 준수, 실패 시 무음 무시).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_contracts::{
    serde_json, AgentId, HookErrorRecord, SafetyMode, Verdict, WarnLogRecord, HOOK_ERROR_MAX_BYTES,
    WARN_LOG_MAX_BYTES,
};
use clew_platform::{path_link_count, replace_file};

use crate::atomic::is_link;
use crate::clock::now_utc_iso;
use crate::paths::local_dir;

fn sanitize_single_line(raw: &str, fallback: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '\r' | '\n') {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn rotated_path(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".1");
    PathBuf::from(os)
}

fn append_rotated_jsonl_line(local_root: &Path, target: &Path, line: &[u8], max_bytes: usize) {
    if is_link(local_root) || is_link(target) {
        return;
    }
    let rotated = rotated_path(target);
    if is_link(&rotated) {
        return;
    }
    if fs::create_dir_all(local_root).is_err() {
        return;
    }
    if path_link_count(target).unwrap_or(2) > 1 || path_link_count(&rotated).unwrap_or(2) > 1 {
        return;
    }

    if let Ok(meta) = fs::metadata(target) {
        if meta.is_file() && (meta.len() as usize).saturating_add(line.len()) > max_bytes {
            let _ = replace_file(target, &rotated);
        }
    }

    if is_link(target) || path_link_count(target).unwrap_or(2) > 1 {
        return;
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(target) {
        let _ = file.write_all(line);
    }
}

/// 지정한 `local_root` 아래 `hook_errors.<agent|unknown>.jsonl`에 1줄을 남긴다 (64KB 초과 시 `.1` 로테이션).
/// 모든 검증·I/O 실패는 조용히 무시한다.
pub fn log_hook_error_at(
    local_root: &Path,
    now_utc: &str,
    agent: Option<AgentId>,
    kind: &str,
    handler: &str,
    error_name: &str,
) {
    let safe_kind = sanitize_single_line(kind, "unknown");
    let safe_handler = sanitize_single_line(handler, &safe_kind);
    let safe_error = sanitize_single_line(error_name, "Error");

    let record = HookErrorRecord {
        ts: now_utc.to_string(),
        kind: safe_kind,
        handler: safe_handler,
        error: safe_error,
    };
    if record.validate().is_err() {
        return;
    }
    let Ok(mut line) = serde_json::to_vec(&record) else {
        return;
    };
    line.push(b'\n');

    let agent_name = agent.map_or("unknown", AgentId::as_str);
    let target = local_root.join(format!("hook_errors.{agent_name}.jsonl"));
    append_rotated_jsonl_line(local_root, &target, &line, HOOK_ERROR_MAX_BYTES);
}

/// 현재 `<local_dir>/hook_errors.<agent|unknown>.jsonl`에 오류 1줄을 기록한다.
pub fn log_hook_error(agent: Option<AgentId>, kind: &str, handler: &str, error_name: &str) {
    let ts = now_utc_iso();
    log_hook_error_at(&local_dir(), &ts, agent, kind, handler, error_name);
}

/// 지정한 `local_root` 아래 `safety_warns.<agent>.jsonl`에 안전 경고·차단 1줄을 남긴다 (256KB 초과 시 `.1` 로테이션).
pub fn log_safety_warn_at(local_root: &Path, record: &WarnLogRecord) {
    if record.validate().is_err() {
        return;
    }
    let Ok(mut line) = serde_json::to_vec(record) else {
        return;
    };
    line.push(b'\n');

    let target = local_root.join(format!("safety_warns.{}.jsonl", record.agent.as_str()));
    append_rotated_jsonl_line(local_root, &target, &line, WARN_LOG_MAX_BYTES);
}

/// `safety_warns.<agent>.jsonl` 한 줄을 조립할 입력 필드 묶음.
#[derive(Debug, Clone, Copy)]
pub struct SafetyWarnEntry<'a> {
    pub now_utc: &'a str,
    pub agent: AgentId,
    pub session: Option<&'a str>,
    pub verdict: Verdict,
    pub rule_id: &'a str,
    pub mode: SafetyMode,
    pub masked_command: &'a str,
}

/// 단일 줄 정규화를 거쳐 `WarnLogRecord`를 만들고 `<local_dir>/safety_warns.<agent>.jsonl`에 기록한다.
pub fn log_safety_warn_entry_at(local_root: &Path, entry: &SafetyWarnEntry<'_>) {
    if entry.verdict == Verdict::Allow || entry.mode == SafetyMode::Off {
        return;
    }
    let clean_session = entry
        .session
        .map(|s| sanitize_single_line(s, ""))
        .filter(|s| !s.is_empty());
    let record = WarnLogRecord {
        v: 1,
        ts: entry.now_utc.to_string(),
        agent: entry.agent,
        session: clean_session,
        verdict: entry.verdict,
        rule_id: sanitize_single_line(entry.rule_id, "unknown"),
        mode: entry.mode,
        masked_command: sanitize_single_line(entry.masked_command, "<empty>"),
    };
    log_safety_warn_at(local_root, &record);
}

pub fn log_safety_warn(record: &WarnLogRecord) {
    log_safety_warn_at(&local_dir(), record);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_contracts::{parse_hook_error_record, parse_jsonl_records, parse_warn_log_record};

    #[test]
    fn rotates_hook_errors_at_64kb_and_safety_warns_at_256kb_and_ignores_failures() {
        let dir = std::env::temp_dir().join(format!("clew-kern-errlog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1) hook_errors 64KB 로테이션 검증
        let err_path = dir.join("hook_errors.claude.jsonl");
        let pad_err = "E".repeat(HOOK_ERROR_MAX_BYTES - 30);
        log_hook_error_at(
            &dir,
            "2026-12-27T01:00:00Z",
            Some(AgentId::Claude),
            "turn_start",
            "signal",
            &pad_err,
        );
        assert!(err_path.is_file());
        assert!(!dir.join("hook_errors.claude.jsonl.1").exists());

        log_hook_error_at(
            &dir,
            "2026-12-27T01:00:01Z",
            Some(AgentId::Claude),
            "turn_start",
            "signal",
            "JSONDecodeError",
        );
        assert!(dir.join("hook_errors.claude.jsonl.1").is_file());
        let records = parse_jsonl_records(
            &fs::read_to_string(&err_path).unwrap(),
            parse_hook_error_record,
        )
        .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].error, "JSONDecodeError");

        // 2) safety_warns 256KB 로테이션 검증
        let warn_path = dir.join("safety_warns.codex.jsonl");
        let big_cmd = "echo ".to_string() + &"x".repeat(WARN_LOG_MAX_BYTES - 90);
        log_safety_warn_entry_at(
            &dir,
            &SafetyWarnEntry {
                now_utc: "2026-12-27T01:00:00Z",
                agent: AgentId::Codex,
                session: Some("sess-1"),
                verdict: Verdict::Ask,
                rule_id: "git-reset-hard",
                mode: SafetyMode::Warn,
                masked_command: &big_cmd,
            },
        );
        assert!(warn_path.is_file());
        assert!(!dir.join("safety_warns.codex.jsonl.1").exists());

        log_safety_warn_entry_at(
            &dir,
            &SafetyWarnEntry {
                now_utc: "2026-12-27T01:00:02Z",
                agent: AgentId::Codex,
                session: Some("sess-2"),
                verdict: Verdict::Block,
                rule_id: "secret-read",
                mode: SafetyMode::Warn,
                masked_command: "cat <REDACTED>",
            },
        );
        assert!(dir.join("safety_warns.codex.jsonl.1").is_file());
        let warns = parse_jsonl_records(
            &fs::read_to_string(&warn_path).unwrap(),
            parse_warn_log_record,
        )
        .unwrap();
        assert_eq!(warns.len(), 1);
        assert_eq!(warns[0].rule_id, "secret-read");

        // 3) local_root 자리에 일반 파일이 있어 폴더 생성이 실패해도 패닉/오류 없이 무시한다.
        let blocked_root = dir.join("not_a_dir");
        fs::write(&blocked_root, b"file").unwrap();
        log_hook_error_at(
            &blocked_root,
            "2026-12-27T01:00:03Z",
            None,
            "pre_tool",
            "safety",
            "OSError",
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
