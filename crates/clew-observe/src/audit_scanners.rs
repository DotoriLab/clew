//! V4-13 `audit.rs` 내부 스캐너: 평문 MCP 인증 헤더 · 잔여 백업 파일 · 미승인 `profile/` 커밋 점검.
//! 평문 MCP 인증 헤더는 값 자체를 읽거나 저장하지 않고 키 이름과 환경 변수 참조 형태만 판정한다.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::profile_repo::run_profile_git_at;
use clew_kernel::settings_edit::visit_toml_mcp_auth_fields;
use serde_json::{Map, Value};

const MAX_CONFIG_SCAN_BYTES: u64 = 1_048_576;
const MAX_APPROVAL_LOG_BYTES: u64 = 1_048_576;

fn is_auth_header_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "auth",
        "token",
        "api-key",
        "apikey",
        "api_key",
        "secret",
        "bearer",
        "credential",
        "cookie",
        "password",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn is_valid_env_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 2
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn is_whole_env_token(tok: &str) -> bool {
    if let Some(inner) = tok.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        let var = inner.strip_prefix("env:").unwrap_or(inner);
        return is_valid_env_name(var);
    }
    if let Some(var) = tok.strip_prefix('$') {
        return is_valid_env_name(var);
    }
    if let Some(var) = tok.strip_prefix('%').and_then(|s| s.strip_suffix('%')) {
        return is_valid_env_name(var);
    }
    false
}

/// 문자열 전체가 `$NAME`, `${NAME}`(`env:` 접두 허용), `%NAME%` 또는 `Bearer <환경변수>` 형태일 때만
/// 환경 변수 참조로 인정한다 (`pa$sword123`, `tok_${MID}_val` 같은 중간 `$` 평문은 거부).
pub(super) fn is_env_reference_shape(raw_val: &str) -> bool {
    let trimmed = raw_val.trim();
    if trimmed.is_empty() || trimmed == "***" {
        return true;
    }
    if is_whole_env_token(trimmed) {
        return true;
    }
    if trimmed.len() > 7
        && trimmed[..6].eq_ignore_ascii_case("bearer")
        && trimmed.as_bytes()[6].is_ascii_whitespace()
    {
        return is_whole_env_token(trimmed[7..].trim_start());
    }
    false
}

fn scan_mcp_containers_in_object(obj: &Map<String, Value>, path: &Path, out: &mut Vec<String>) {
    for container_key in [
        "mcpServers",
        "_clew_disabled_mcp",
        "_clew_disabled_mcpServers",
    ] {
        let Some(servers) = obj.get(container_key).and_then(Value::as_object) else {
            continue;
        };
        for (srv_name, srv_val) in servers {
            let Some(srv_obj) = srv_val.as_object() else {
                continue;
            };
            for hdr_field in ["headers", "http_headers"] {
                let Some(hdrs) = srv_obj.get(hdr_field).and_then(Value::as_object) else {
                    continue;
                };
                for (hkey, hval) in hdrs {
                    if !is_auth_header_key(hkey) {
                        continue;
                    }
                    if let Some(s) = hval.as_str() {
                        if !is_env_reference_shape(s) {
                            out.push(format!("{srv_name}.{hkey} ({})", path.display()));
                        }
                    }
                }
            }
        }
    }
}

fn scan_json_mcp_auth_headers(path: &Path, out: &mut Vec<String>) {
    if is_link(path) || !path.is_file() {
        return;
    }
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() > MAX_CONFIG_SCAN_BYTES {
        return;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(strip_bom(&raw)) else {
        return;
    };
    scan_mcp_containers_in_object(&root, path, out);
    // `.claude.json`의 프로젝트별 `projects.<경로>.mcpServers`도 빠짐없이 점검한다 (중대 2-1).
    if let Some(projects) = root.get("projects").and_then(Value::as_object) {
        for proj_val in projects.values() {
            if let Some(proj_obj) = proj_val.as_object() {
                scan_mcp_containers_in_object(proj_obj, path, out);
            }
        }
    }
}

fn scan_codex_toml_mcp_auth_headers(path: &Path, out: &mut Vec<String>) {
    if is_link(path) || !path.is_file() {
        return;
    }
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() > MAX_CONFIG_SCAN_BYTES {
        return;
    }
    visit_toml_mcp_auth_fields(path, |srv, hkey, hval| {
        if (hkey == "bearer_token" || is_auth_header_key(hkey)) && !is_env_reference_shape(hval) {
            out.push(format!("{srv}.{hkey} ({})", path.display()));
        }
    });
}

pub(super) fn scan_plaintext_mcp_headers_at(home: &Path) -> Vec<String> {
    let mut hits = Vec::new();
    for rel in [
        ".claude.json",
        ".gemini/config/mcp_config.json",
        ".gemini/settings.json",
    ] {
        scan_json_mcp_auth_headers(&home.join(rel), &mut hits);
    }
    scan_codex_toml_mcp_auth_headers(&home.join(".codex").join("config.toml"), &mut hits);
    hits
}

/// `*.bak*` 잔여 백업 파일만 탐지하고, clew가 정상 관리하는 `.clew-bak`은 제외한다 (중대 2-2).
fn is_backup_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".clew-bak") || lower.contains(".clew-bak.") {
        return false;
    }
    lower.contains(".bak")
}

fn collect_backups_in_dir(dir: &Path, only_claude_json_prefix: bool, out: &mut BTreeSet<PathBuf>) {
    if is_link(dir) || !dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if only_claude_json_prefix && !fname.contains("claude.json") {
            continue;
        }
        if p.is_file() && is_backup_filename(fname) {
            out.insert(p);
        }
    }
}

pub(super) fn scan_leftover_backups_at(home: &Path) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    collect_backups_in_dir(home, true, &mut found);
    for rel in [".claude", ".codex", ".gemini", ".gemini/config"] {
        collect_backups_in_dir(&home.join(rel), false, &mut found);
    }
    found.into_iter().collect()
}

pub(super) fn scan_unapproved_profile_commits_at(home: &Path) -> Option<String> {
    let audit_dir = home.join(".clew").join("audit");
    let approvals_path = audit_dir.join("approvals.jsonl");
    if is_link(&audit_dir) || is_link(&approvals_path) {
        return Some(format!(
            "감사 기록 파일이 링크다: {}",
            approvals_path.display()
        ));
    }
    if !approvals_path.is_file() {
        return None;
    }
    let profile_root = home.join(".clew").join("profile");
    if !profile_root.join(".git").is_dir() {
        return None;
    }
    let Ok(file) = File::open(&approvals_path) else {
        return None;
    };
    let mut buf = Vec::new();
    if file
        .take(MAX_APPROVAL_LOG_BYTES + 1)
        .read_to_end(&mut buf)
        .is_err()
        || buf.len() as u64 > MAX_APPROVAL_LOG_BYTES
    {
        return None;
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return None;
    };

    let mut approved_shas = BTreeSet::new();
    let mut baseline_sha: Option<String> = None;
    for raw_line in strip_bom(text).lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let is_baseline = obj.get("kind").and_then(Value::as_str) == Some("baseline")
            || obj.get("baseline").and_then(Value::as_bool) == Some(true);
        for key in ["commit", "head", "baseline_commit"] {
            if let Some(sha) = obj.get(key).and_then(Value::as_str) {
                let lower = sha.to_ascii_lowercase();
                if lower.len() == 40 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
                    if is_baseline || key == "baseline_commit" {
                        baseline_sha = Some(lower.clone());
                    }
                    approved_shas.insert(lower);
                }
            }
        }
    }

    let range_arg = match &baseline_sha {
        Some(base) => format!("{base}..HEAD"),
        None => "HEAD".to_string(),
    };
    let Ok(out) = run_profile_git_at(&profile_root, &["rev-list", &range_arg], None) else {
        return None;
    };
    let unapproved: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|sha| !sha.is_empty() && !approved_shas.contains(sha))
        .collect();
    if unapproved.is_empty() {
        return None;
    }
    let sample: Vec<&str> = unapproved.iter().take(3).map(String::as_str).collect();
    Some(format!(
        "미승인 profile/ 커밋 {}건이 있다: {}",
        unapproved.len(),
        sample.join(", ")
    ))
}
