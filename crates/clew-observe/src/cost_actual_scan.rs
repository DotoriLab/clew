//! `cost_actual.rs` 내부 세션 기록 탐색 · `cwd` 매칭 · 첫 `usage` 추출 스캐너.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::paths::resolve_existing_or_lexical;
use serde_json::Value;

use super::ActualUsageSample;

const MAX_SCAN_DEPTH: usize = 4;
const MAX_LINES_PER_SESSION: usize = 2000;
const MAX_BYTES_PER_SESSION_SCAN: usize = 8 * 1024 * 1024;

fn extract_usage_from_object(agent: AgentId, obj: &Value) -> Option<ActualUsageSample> {
    let candidates = [
        obj.pointer("/message/usage"),
        obj.get("usage"),
        obj.pointer("/payload/info/last_token_usage"),
        obj.pointer("/payload/info/total_token_usage"),
        obj.pointer("/payload/usage"),
        obj.get("usageMetadata"),
    ];

    for cand in candidates.into_iter().flatten() {
        let Some(u) = cand.as_object() else {
            continue;
        };
        if let Some(inp) = u.get("input_tokens").and_then(Value::as_u64) {
            let inp_usize = inp as usize;
            let has_anthropic_cache = u.get("cache_creation_input_tokens").is_some()
                || u.get("cache_read_input_tokens").is_some();
            if has_anthropic_cache {
                let cache_create = u
                    .get("cache_creation_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let cache_read = u
                    .get("cache_read_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let total = inp_usize
                    .saturating_add(cache_create)
                    .saturating_add(cache_read);
                if total > 0 {
                    return Some(ActualUsageSample {
                        agent,
                        input_tokens: total,
                        uncached_input_tokens: inp_usize,
                        cache_creation_tokens: cache_create,
                        cache_read_tokens: cache_read,
                    });
                }
            } else if inp_usize > 0 {
                // Codex (`cached_input_tokens`) 및 OpenAI (`input_tokens_details.cached_tokens`) 반영 (경미 2-8).
                let cached_subset = u
                    .get("cached_input_tokens")
                    .or_else(|| cand.pointer("/input_tokens_details/cached_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let cache_read = cached_subset.min(inp_usize);
                return Some(ActualUsageSample {
                    agent,
                    input_tokens: inp_usize,
                    uncached_input_tokens: inp_usize.saturating_sub(cache_read),
                    cache_creation_tokens: 0,
                    cache_read_tokens: cache_read,
                });
            }
        }
        if let Some(pt) = u
            .get("promptTokenCount")
            .or_else(|| u.get("prompt_token_count"))
            .and_then(Value::as_u64)
        {
            if pt > 0 {
                let total = pt as usize;
                let cached = u
                    .get("cachedContentTokenCount")
                    .or_else(|| u.get("cached_content_token_count"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let cache_read = cached.min(total);
                return Some(ActualUsageSample {
                    agent,
                    input_tokens: total,
                    uncached_input_tokens: total.saturating_sub(cache_read),
                    cache_creation_tokens: 0,
                    cache_read_tokens: cache_read,
                });
            }
        }
    }
    None
}

fn normalize_cwd_str(raw: &str) -> String {
    let stripped = raw
        .strip_prefix(r"\\?\UNC\")
        .map(|r| format!(r"\\{r}"))
        .or_else(|| raw.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or_else(|| raw.to_string());
    let slash = stripped.replace('\\', "/");
    let trimmed = slash.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn normalize_cwd_path(cwd: &Path) -> String {
    let resolved = resolve_existing_or_lexical(cwd).unwrap_or_else(|| cwd.to_path_buf());
    normalize_cwd_str(&resolved.to_string_lossy())
}

pub(super) fn claude_project_slug(cwd: &Path) -> String {
    let resolved = resolve_existing_or_lexical(cwd).unwrap_or_else(|| cwd.to_path_buf());
    let raw = resolved.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let slug: String = stripped
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if cfg!(windows) {
        slug.to_lowercase()
    } else {
        slug
    }
}

fn object_matches_cwd(obj: &Value, target_norm_cwd: &str) -> bool {
    for cand in [
        obj.get("cwd"),
        obj.pointer("/payload/cwd"),
        obj.get("projectRoot"),
        obj.get("workspace"),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(s) = cand.as_str() {
            if !s.is_empty()
                && (normalize_cwd_str(s) == target_norm_cwd
                    || normalize_cwd_path(Path::new(s)) == target_norm_cwd)
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn inspect_transcript(
    agent: AgentId,
    path: &Path,
    target_norm_cwd: Option<&str>,
    target_claude_slug: Option<&str>,
) -> (bool, Option<ActualUsageSample>) {
    if is_link(path) || !path.is_file() {
        return (false, None);
    }
    let mut cwd_matched = match (agent, target_claude_slug, path.parent()) {
        (AgentId::Claude, Some(slug), Some(parent)) if !slug.is_empty() => {
            parent.components().any(|comp| {
                let name = comp.as_os_str().to_string_lossy();
                if cfg!(windows) {
                    name.to_lowercase() == slug
                } else {
                    name == slug
                }
            })
        }
        _ => false,
    };

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();

    if ext.eq_ignore_ascii_case("json") {
        let Ok(meta) = fs::metadata(path) else {
            return (cwd_matched, None);
        };
        if meta.len() > MAX_BYTES_PER_SESSION_SCAN as u64 {
            return (cwd_matched, None);
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return (cwd_matched, None);
        };
        let Ok(val) = serde_json::from_str::<Value>(strip_bom(&raw)) else {
            return (cwd_matched, None);
        };
        if !cwd_matched {
            if let Some(tcwd) = target_norm_cwd {
                cwd_matched = object_matches_cwd(&val, tcwd);
            }
        }
        if let Some(found) = extract_usage_from_object(agent, &val) {
            return (cwd_matched, Some(found));
        }
        if let Some(arr) = val.get("messages").and_then(Value::as_array) {
            for item in arr {
                if !cwd_matched {
                    if let Some(tcwd) = target_norm_cwd {
                        cwd_matched = object_matches_cwd(item, tcwd);
                    }
                }
                if let Some(found) = extract_usage_from_object(agent, item) {
                    return (cwd_matched, Some(found));
                }
            }
        }
        return (cwd_matched, None);
    }

    let Ok(file) = File::open(path) else {
        return (cwd_matched, None);
    };
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();
    let mut scanned_bytes = 0usize;
    let mut found_usage: Option<ActualUsageSample> = None;

    for line_idx in 0..MAX_LINES_PER_SESSION {
        buf.clear();
        let Ok(n) = reader.read_until(b'\n', &mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        scanned_bytes = scanned_bytes.saturating_add(n);
        if scanned_bytes > MAX_BYTES_PER_SESSION_SCAN {
            break;
        }
        let Ok(line) = std::str::from_utf8(&buf) else {
            continue;
        };
        let trimmed = strip_bom(line).trim();
        if trimmed.is_empty() {
            continue;
        }
        let need_cwd = !cwd_matched && target_norm_cwd.is_some() && line_idx < 32;
        let has_cwd_hint = need_cwd
            && (trimmed.contains("\"cwd\"")
                || trimmed.contains("\"projectRoot\"")
                || trimmed.contains("\"workspace\""));
        let has_usage_hint =
            found_usage.is_none() && (trimmed.contains("usage") || trimmed.contains("Token"));
        if !has_cwd_hint && !has_usage_hint {
            if found_usage.is_some() && !need_cwd {
                break;
            }
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if need_cwd {
            if let Some(tcwd) = target_norm_cwd {
                if object_matches_cwd(&val, tcwd) {
                    cwd_matched = true;
                }
            }
        }
        if found_usage.is_none() {
            found_usage = extract_usage_from_object(agent, &val);
        }
        if found_usage.is_some() && (cwd_matched || target_norm_cwd.is_none() || line_idx >= 31) {
            break;
        }
    }
    (cwd_matched, found_usage)
}

pub(super) fn collect_transcript_files(
    dir: &Path,
    depth: usize,
    allow_json: bool,
    out: &mut Vec<(SystemTime, PathBuf)>,
) {
    if depth > MAX_SCAN_DEPTH || is_link(dir) || !dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if is_link(&p) {
            continue;
        }
        let fname_lower = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if p.is_dir() {
            if fname_lower == "subagents" {
                continue;
            }
            collect_transcript_files(&p, depth + 1, allow_json, out);
        } else if p.is_file() {
            if fname_lower.starts_with("agent-") {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
            let matches_ext = ext.eq_ignore_ascii_case("jsonl")
                || (allow_json && ext.eq_ignore_ascii_case("json"));
            if matches_ext {
                let mtime = fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                out.push((mtime, p));
            }
        }
    }
}

pub(super) fn session_roots_for_agent(home: &Path, agent: AgentId) -> (Vec<PathBuf>, bool) {
    match agent {
        AgentId::Claude => (vec![home.join(".claude").join("projects")], false),
        AgentId::Codex => (vec![home.join(".codex").join("sessions")], false),
        AgentId::Antigravity => (
            vec![
                home.join(".gemini").join("sessions"),
                home.join(".gemini").join("tmp"),
            ],
            true,
        ),
    }
}
