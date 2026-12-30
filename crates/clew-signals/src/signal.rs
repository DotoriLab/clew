//! 훅 stdin JSON → V2-03 `SignalRecord` 순수 변환 및 오류 범주 분류 (`clew/core/signal.py` 대응).

use clew_contracts::{is_utc_timestamp, sha256_hex, AgentId, SignalKind, SignalRecord};
use serde_json::Value;

const PERMISSION_MODES: &[&str] = &[
    "default",
    "plan",
    "acceptEdits",
    "auto",
    "dontAsk",
    "bypassPermissions",
];

const ERROR_WORDS: &[(&str, &[&str])] = &[
    ("timeout", &["timeout", "timed out", "deadline"]),
    ("rate_limit", &["rate limit", "quota", "429"]),
    (
        "permission",
        &["permission", "denied", "forbidden", "401", "403"],
    ),
    ("network", &["network", "connect", "unreachable", "dns"]),
    ("cancelled", &["cancel", "abort", "interrupt"]),
    (
        "file_lock",
        &[
            "winerror 5",
            "winerror 32",
            "being used by another process",
            "ebusy",
            "etxtbsy",
        ],
    ),
    (
        "shell_syntax",
        &[
            "&&",
            "unexpected token",
            "syntax error",
            "unrecognized arguments",
            "not recognized",
        ],
    ),
    (
        "missing_path",
        &[
            "no such file",
            "cannot find",
            "filenotfounderror",
            "enoent",
            "modulenotfounderror",
        ],
    ),
    (
        "encoding",
        &[
            "unicodedecodeerror",
            "unicodeencodeerror",
            "cp949",
            "codec can't",
        ],
    ),
    (
        "git_conflict",
        &[
            "merge conflict",
            "non-fast-forward",
            "dirty working tree",
            "rebase",
        ],
    ),
];

/// 오류 메시지 문자열을 11종 표준 범주(`timeout` ~ `other`)로 분류한다.
pub fn classify_error(text: &str) -> &'static str {
    let lowered = text.to_lowercase();
    for &(category, words) in ERROR_WORDS {
        if words.iter().any(|w| lowered.contains(w)) {
            return category;
        }
    }
    "other"
}

fn split_windows_drive_or_unc(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return (&s[..2], &s[2..]);
    }
    if s.starts_with(r"\\") && !s.starts_with(r"\\\") {
        let rest = &s[2..];
        if let Some(first_sep) = rest.find('\\') {
            if first_sep > 0 {
                let after_host = &rest[first_sep + 1..];
                if !after_host.starts_with('\\') {
                    let share_len = after_host.find('\\').unwrap_or(after_host.len());
                    if share_len > 0 {
                        let split_at = 2 + first_sep + 1 + share_len;
                        return (&s[..split_at], &s[split_at..]);
                    }
                }
            }
        }
    }
    ("", s)
}

/// Python `ntpath.normcase(ntpath.normpath(cwd))` 동등 구현.
pub fn normcase_normpath_windows(cwd: &str) -> String {
    if cwd.is_empty() {
        return ".".to_string();
    }
    let replaced = cwd.replace('/', "\\");
    if let Some(verbatim) = replaced
        .strip_prefix(r"\\.\")
        .or_else(|| replaced.strip_prefix(r"\\?\"))
    {
        return format!(r"\\?\{}", verbatim).to_lowercase();
    }
    let (drive, tail) = split_windows_drive_or_unc(&replaced);
    let rooted = tail.starts_with('\\');
    let mut comps: Vec<&str> = Vec::new();
    for part in tail.split('\\') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if let Some(&last) = comps.last() {
                if last != ".." {
                    comps.pop();
                    continue;
                }
            } else if rooted {
                continue;
            }
        }
        comps.push(part);
    }

    let mut out = String::from(drive);
    if rooted {
        out.push('\\');
    }
    if comps.is_empty() && out.is_empty() {
        return ".".to_string();
    }
    out.push_str(&comps.join("\\"));
    out.to_lowercase()
}

/// Python `posixpath.normcase(posixpath.normpath(cwd))` 동등 구현.
pub fn normcase_normpath_posix(cwd: &str) -> String {
    if cwd.is_empty() {
        return ".".to_string();
    }
    let initial_slashes = if cwd.starts_with('/') {
        if cwd.starts_with("//") && !cwd.starts_with("///") {
            2usize
        } else {
            1usize
        }
    } else {
        0usize
    };
    let mut comps: Vec<&str> = Vec::new();
    for comp in cwd.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp != ".." || (initial_slashes == 0 && comps.is_empty()) || comps.last() == Some(&"..")
        {
            comps.push(comp);
        } else {
            comps.pop();
        }
    }
    let mut out = "/".repeat(initial_slashes);
    out.push_str(&comps.join("/"));
    if out.is_empty() {
        ".".to_string()
    } else {
        out
    }
}

/// `sha256(salt + os.path.normcase(os.path.normpath(cwd)))[:8]`.
pub fn project_hash(salt: &str, cwd: &str) -> String {
    let normalized = if cfg!(windows) {
        normcase_normpath_windows(cwd)
    } else {
        normcase_normpath_posix(cwd)
    };
    let mut combined = String::with_capacity(salt.len() + normalized.len());
    combined.push_str(salt);
    combined.push_str(&normalized);
    let hex = sha256_hex(combined.as_bytes());
    hex[..8].to_string()
}

fn is_valid_termination_reason(reason: &str) -> bool {
    !reason.is_empty()
        && reason.len() <= 32
        && reason.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
}

fn truthy_error_to_string(val: &Value) -> Option<String> {
    match val {
        Value::Null | Value::Bool(false) => None,
        Value::Bool(true) => Some("True".to_string()),
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => {
            if n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64() == Some(0.0) {
                None
            } else {
                Some(n.to_string())
            }
        }
        Value::Array(a) if a.is_empty() => None,
        Value::Object(o) if o.is_empty() => None,
        other => serde_json::to_string(other).ok(),
    }
}

/// 훅 입력 JSON 객체에서 0 ~ 2개의 익명 `SignalRecord`를 생성한다 (`signal.py:build`).
pub fn build_signals(
    agent: AgentId,
    kind: SignalKind,
    data: &Value,
    salt: &str,
    now_utc_iso: &str,
) -> Vec<SignalRecord> {
    if !matches!(kind, SignalKind::TurnStart | SignalKind::TurnEnd)
        || !is_utc_timestamp(now_utc_iso)
    {
        return Vec::new();
    }
    let Some(obj) = data.as_object() else {
        return Vec::new();
    };
    let Some(cwd) = obj
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Vec::new();
    };

    let proj = project_hash(salt, cwd);
    let mut primary = SignalRecord {
        v: 1,
        ts: now_utc_iso.to_string(),
        agent,
        kind,
        proj: proj.clone(),
        permission_mode: None,
        termination_reason: None,
        execution_num: None,
        error_class: None,
    };

    if agent != AgentId::Antigravity {
        if let Some(pm) = obj.get("permission_mode").and_then(Value::as_str) {
            if PERMISSION_MODES.contains(&pm) {
                primary.permission_mode = Some(pm.to_string());
            }
        }
    } else if kind == SignalKind::TurnEnd {
        if let Some(reason) = obj.get("terminationReason").and_then(Value::as_str) {
            if is_valid_termination_reason(reason) {
                primary.termination_reason = Some(reason.to_string());
            }
        }
        if let Some(num) = obj.get("executionNum").and_then(Value::as_u64) {
            if num <= 1_000_000 {
                primary.execution_num = Some(num as u32);
            }
        }
    }

    let mut out = vec![primary];
    if agent == AgentId::Antigravity && kind == SignalKind::TurnEnd {
        if let Some(err_str) = obj.get("error").and_then(truthy_error_to_string) {
            out.push(SignalRecord {
                v: 1,
                ts: now_utc_iso.to_string(),
                agent,
                kind: SignalKind::Error,
                proj,
                permission_mode: None,
                termination_reason: None,
                execution_num: None,
                error_class: Some(classify_error(&err_str).to_string()),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_python_golden_proj_hash_and_antigravity_error_record() {
        assert_eq!(normcase_normpath_windows("D:/fake/proj"), r"d:\fake\proj");
        assert_eq!(
            normcase_normpath_windows("D:/fake/sub/../proj/"),
            r"d:\fake\proj"
        );
        assert_eq!(normcase_normpath_posix("/a/b/../c/"), "/a/c");
        assert_eq!(normcase_normpath_posix("//host/share/"), "//host/share");

        #[cfg(windows)]
        assert_eq!(
            project_hash("0123456789abcdef0123456789abcdef", "D:/fake/proj"),
            "0092cdce"
        );

        let payload = serde_json::json!({
            "cwd": "D:/fake/proj",
            "terminationReason": "model_stop",
            "executionNum": 6,
            "error": "permission denied: rawerror-6",
            "prompt": "must-be-dropped"
        });
        let records = build_signals(
            AgentId::Antigravity,
            SignalKind::TurnEnd,
            &payload,
            "0123456789abcdef0123456789abcdef",
            "2026-01-05T00:00:00Z",
        );
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].termination_reason.as_deref(), Some("model_stop"));
        assert_eq!(records[0].execution_num, Some(6));
        assert_eq!(records[1].kind, SignalKind::Error);
        assert_eq!(records[1].error_class.as_deref(), Some("permission"));
        assert_eq!(records[1].termination_reason, None);
    }
}
