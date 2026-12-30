//! 프로젝트별 격리 규칙 로더 및 무결성(`.approved.json` SHA-256 · 크기 상한 · 비밀 값 스캔) 검증기
//! (`clew/core/project_rules.py` 대응, ADR-31 `clew-agents` 배치).

use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clew_contracts::{sha256_hex, ValueKind};
use clew_kernel::atomic::is_link;
use clew_kernel::paths::{local_dir, resolve_existing_or_lexical};
use clew_kernel::rule_file::{format_project_rule_section, is_valid_rule_slug};
use clew_platform::{git_show_toplevel, DEFAULT_GIT_TIMEOUT};
use clew_security::scan_secrets;
use serde_json::Value;

use crate::hook_io::render_session_start_context;

pub const MAX_RULE_BYTES: usize = 4096;
pub const MAX_TOTAL_BYTES: usize = 16_384;
pub(crate) const MANIFEST_NAME: &str = ".approved.json";
const MAX_MANIFEST_BYTES: usize = 65_536;

pub use crate::project_rules_status::{
    format_list_output, list_rule_statuses, list_rule_statuses_at, read_rule, read_rule_at,
    unapproved_rules_summary, unapproved_rules_summary_at,
};
pub use crate::project_rules_write::{
    add_rule, add_rule_at, approve_rule, approve_rule_at, encode_manifest_ascii_json,
    prepare_add_rule, prepare_add_rule_at, prepare_remove_rule, prepare_remove_rule_at,
    remove_rule, remove_rule_at, rule_path, rule_path_at, validate_body, validate_slug,
    AddRulePreview, RemoveRulePreview, PROJECT_RULE_APPROVAL_TIER,
};

#[derive(Debug)]
pub enum ProjectRulesError {
    LinkedPath(PathBuf),
    LinkedFile(PathBuf),
    OutsideIsolationDir(PathBuf),
    InvalidSlug(String),
    EmptyBody,
    SecretDetected(Vec<&'static str>),
    RuleTooLarge { size: usize, max: usize },
    TotalTooLarge { size: usize, max: usize },
    RuleNotFound(String),
    InsufficientApproval { have: u8, need: u8 },
    Io(io::Error),
}

impl fmt::Display for ProjectRulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LinkedPath(p) => {
                write!(
                    f,
                    "심볼릭 링크 · 정션 경로는 허용하지 않는다: {}",
                    p.display()
                )
            }
            Self::LinkedFile(p) => {
                write!(
                    f,
                    "심볼릭 링크 · 정션 파일은 허용하지 않는다: {}",
                    p.display()
                )
            }
            Self::OutsideIsolationDir(p) => {
                write!(f, "규칙 경로가 격리 폴더 밖을 가리킨다: {}", p.display())
            }
            Self::InvalidSlug(s) => write!(
                f,
                "잘못된 규칙 이름이다 (영소문자 · 숫자 · 하이픈 1~40자, 첫 글자는 영소문자 · 숫자): {}",
                crate::project_rules_write::py_repr_str(s)
            ),
            Self::EmptyBody => f.write_str("규칙 본문이 비어 있다."),
            Self::SecretDetected(kinds) => write!(
                f,
                "규칙 본문에 허용되지 않는 민감 정보가 포함돼 있다 ({}).",
                kinds.join(", ")
            ),
            Self::RuleTooLarge { size, max } => {
                write!(f, "규칙 본문이 너무 크다 ({size}바이트 > {max}바이트).")
            }
            Self::TotalTooLarge { size, max } => {
                write!(
                    f,
                    "프로젝트 규칙 합계가 너무 크다 ({size}바이트 > {max}바이트)."
                )
            }
            Self::RuleNotFound(name) => write!(f, "규칙이 없다: {name}"),
            Self::InsufficientApproval { have, need } => write!(
                f,
                "프로젝트 규칙 변경에는 등급 {need} 이상의 사람 승인이 필요하다 (실제 등급: {have})."
            ),
            Self::Io(e) => write!(f, "프로젝트 규칙 I/O 실패: {e}"),
        }
    }
}

impl std::error::Error for ProjectRulesError {}

fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

fn resolve_target_for_hash(cwd: &Path) -> io::Result<PathBuf> {
    let base = resolve_existing_or_lexical(cwd)
        .or_else(|| env::current_dir().ok().map(|cur| cur.join(cwd)))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("경로를 해석할 수 없음: {}", cwd.display()),
            )
        })?;
    if base.is_dir() {
        if let Some(top) = git_show_toplevel(&base, DEFAULT_GIT_TIMEOUT) {
            if let Some(canon_top) = resolve_existing_or_lexical(&top) {
                return Ok(canon_top);
            }
        }
    }
    Ok(base)
}

/// git 최상위 경로(비-git이면 `cwd` 실제 경로)를 OS 규칙으로 정규화해 SHA-256 앞 12자 ID를 계산한다.
pub fn project_id(cwd: &Path) -> io::Result<String> {
    let target = resolve_target_for_hash(cwd)?;
    let stripped = strip_verbatim_prefix(&target.to_string_lossy());
    let normalized = if cfg!(windows) {
        stripped.replace('/', "\\").to_lowercase()
    } else {
        stripped
    };
    let hex = sha256_hex(normalized.as_bytes());
    Ok(hex[..12].to_string())
}

pub fn project_rules_dir_at(local_root: &Path, cwd: &Path) -> Result<PathBuf, ProjectRulesError> {
    let pid = project_id(cwd).map_err(ProjectRulesError::Io)?;
    let projects = local_root.join("projects");
    let proj = projects.join(pid);
    let rules_dir = proj.join("rules");
    for ancestor in [
        local_root,
        projects.as_path(),
        proj.as_path(),
        rules_dir.as_path(),
    ] {
        if is_link(ancestor) {
            return Err(ProjectRulesError::LinkedPath(ancestor.to_path_buf()));
        }
    }
    Ok(rules_dir)
}

pub fn project_rules_dir(cwd: &Path) -> Result<PathBuf, ProjectRulesError> {
    project_rules_dir_at(&local_dir(), cwd)
}

/// `guard.py:scan`과 동일한 6종(`이메일`, `토큰`, `개인키`, `비밀 대입`, `개인 경로`, `사용자명`)만 탐지한다.
pub fn guard_findings(text: &str) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    for hit in scan_secrets(text, &[]) {
        let is_guard_kind = matches!(
            hit.kind,
            ValueKind::Email
                | ValueKind::Token
                | ValueKind::PrivateKey
                | ValueKind::SecretAssign
                | ValueKind::HomePath
                | ValueKind::Username
        );
        if is_guard_kind {
            let label = hit.kind.korean_label();
            if !kinds.contains(&label) {
                kinds.push(label);
            }
        }
    }
    kinds
}

pub(crate) fn read_manifest(rules_dir: &Path) -> BTreeMap<String, String> {
    let manifest_path = rules_dir.join(MANIFEST_NAME);
    if is_link(&manifest_path) {
        return BTreeMap::new();
    }
    let Ok(file) = File::open(&manifest_path) else {
        return BTreeMap::new();
    };
    let mut buf = Vec::new();
    if file
        .take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .is_err()
        || buf.len() > MAX_MANIFEST_BYTES
    {
        return BTreeMap::new();
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        if let Some(s) = v.as_str() {
            out.insert(k, s.to_string());
        }
    }
    out
}

pub fn list_rules_at(local_root: &Path, cwd: &Path) -> Result<Vec<String>, ProjectRulesError> {
    let rules_dir = project_rules_dir_at(local_root, cwd)?;
    if !rules_dir.is_dir() {
        return Ok(Vec::new());
    }
    let Ok(read_dir) = fs::read_dir(&rules_dir) else {
        return Ok(Vec::new());
    };
    let mut entries: Vec<PathBuf> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut names = Vec::new();
    for path in entries {
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        if is_link(&path) || !path.is_file() {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if is_valid_rule_slug(stem) {
                names.push(stem.to_string());
            }
        }
    }
    Ok(names)
}

pub fn list_rules(cwd: &Path) -> Result<Vec<String>, ProjectRulesError> {
    list_rules_at(&local_dir(), cwd)
}

/// 승인 해시 일치 · 파일/누적 크기 상한 · `guard` 민감정보 무검출을 모두 통과한 `(이름, 본문)` 목록.
pub fn approved_rules_at(
    local_root: &Path,
    cwd: &Path,
) -> Result<Vec<(String, String)>, ProjectRulesError> {
    let rules_dir = project_rules_dir_at(local_root, cwd)?;
    let manifest = read_manifest(&rules_dir);
    if manifest.is_empty() {
        return Ok(Vec::new());
    }

    let mut approved = Vec::new();
    let mut total = 0usize;
    for name in list_rules_at(local_root, cwd)? {
        let Some(expected_hash) = manifest.get(&name) else {
            continue;
        };
        let rule_path = rules_dir.join(format!("{name}.md"));
        if is_link(&rule_path) {
            continue;
        }
        let Ok(file) = File::open(&rule_path) else {
            continue;
        };
        let mut data = Vec::new();
        if file
            .take((MAX_RULE_BYTES + 1) as u64)
            .read_to_end(&mut data)
            .is_err()
        {
            continue;
        }
        if data.len() > MAX_RULE_BYTES || total.saturating_add(data.len()) > MAX_TOTAL_BYTES {
            continue;
        }
        if &sha256_hex(&data) != expected_hash {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&data) else {
            continue;
        };
        if !guard_findings(text).is_empty() {
            continue;
        }
        total += data.len();
        approved.push((name, text.to_string()));
    }
    Ok(approved)
}

pub fn approved_rules(cwd: &Path) -> Result<Vec<(String, String)>, ProjectRulesError> {
    approved_rules_at(&local_dir(), cwd)
}

pub fn render_project_rules_at(local_root: &Path, cwd: &Path) -> Result<String, ProjectRulesError> {
    let mut sections = Vec::new();
    for (name, text) in approved_rules_at(local_root, cwd)? {
        if let Some(sec) = format_project_rule_section(&name, &text) {
            sections.push(sec);
        }
    }
    if sections.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("{}\n", sections.join("\n\n")))
    }
}

pub fn render_project_rules(cwd: &Path) -> Result<String, ProjectRulesError> {
    render_project_rules_at(&local_dir(), cwd)
}

pub fn run_session_start_hook_at(
    local_root: &Path,
    stdin_text: &str,
    fallback_cwd: &Path,
) -> Result<Option<String>, ProjectRulesError> {
    let trimmed = stdin_text
        .strip_prefix('\u{feff}')
        .unwrap_or(stdin_text)
        .trim();
    let target_cwd = if trimmed.is_empty() {
        fallback_cwd.to_path_buf()
    } else {
        let val: Value = serde_json::from_str(trimmed)
            .map_err(|e| ProjectRulesError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        let Some(obj) = val.as_object() else {
            return Ok(None);
        };
        match obj.get("cwd") {
            None | Some(Value::Null) => fallback_cwd.to_path_buf(),
            Some(Value::String(s)) if s.is_empty() => fallback_cwd.to_path_buf(),
            Some(Value::String(s)) => PathBuf::from(s),
            Some(_) => return Ok(None),
        }
    };

    let rendered = render_project_rules_at(local_root, &target_cwd)?;
    if rendered.is_empty() {
        return Ok(None);
    }
    let context = format!("# 프로젝트 규칙 (clew project)\n\n{}\n", rendered.trim());
    Ok(render_session_start_context(&context))
}

pub fn run_session_start_hook(
    stdin_text: &str,
    fallback_cwd: &Path,
) -> Result<Option<String>, ProjectRulesError> {
    run_session_start_hook_at(&local_dir(), stdin_text, fallback_cwd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_only_hash_verified_clean_rules_and_rejects_tampered_or_secret_rules() {
        let dir = env::temp_dir().join(format!("clew-agents-pr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let local_root = dir.join("local_clew");
        let work = dir.join("work");
        fs::create_dir_all(&work).unwrap();

        let rules_dir = project_rules_dir_at(&local_root, &work).unwrap();
        fs::create_dir_all(&rules_dir).unwrap();

        let ok_body = b"Always run unit tests first.\n";
        let tampered_body = b"Modified after approval.\n";
        let secret_body = b"api_key = \"Abcd1234Efgh5678Ijkl\"\n";

        fs::write(rules_dir.join("01-style.md"), ok_body).unwrap();
        fs::write(rules_dir.join("02-tampered.md"), tampered_body).unwrap();
        fs::write(rules_dir.join("03-secret.md"), secret_body).unwrap();
        fs::write(rules_dir.join("04-unapproved.md"), b"Not in manifest.\n").unwrap();

        let manifest = serde_json::json!({
            "01-style": sha256_hex(ok_body),
            "02-tampered": sha256_hex(b"Original body.\n"),
            "03-secret": sha256_hex(secret_body),
        });
        fs::write(
            rules_dir.join(MANIFEST_NAME),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();

        let approved = approved_rules_at(&local_root, &work).unwrap();
        assert_eq!(approved.len(), 1);
        assert_eq!(approved[0].0, "01-style");

        let payload = serde_json::json!({ "cwd": work.to_string_lossy() }).to_string();
        let out = run_session_start_hook_at(&local_root, &payload, &work)
            .unwrap()
            .expect("session start context json");
        let parsed: Value = serde_json::from_str(&out).unwrap();
        let ctx = parsed["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(ctx.contains("## 01-style"));
        assert!(!ctx.contains("02-tampered"));
        assert!(!ctx.contains("03-secret"));
        assert!(!ctx.contains("04-unapproved"));

        let _ = fs::remove_dir_all(&dir);
    }
}
