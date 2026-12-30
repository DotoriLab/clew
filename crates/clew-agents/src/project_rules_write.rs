//! 프로젝트별 격리 규칙 검증 · 원자 쓰기 · 승인 해시(`.approved.json`) 관리
//! (`clew/core/project_rules.py` · `clew/commands/project.py` 쓰기 및 미리보기 대응, V6-06).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{sha256_hex, Approval, ApprovalTier};
use clew_kernel::atomic::{check_writable, is_link, write_atomic_bytes};
use clew_kernel::paths::{local_dir, resolve_existing_or_lexical};
use clew_kernel::rule_file::is_valid_rule_slug;

use crate::project_rules::{
    approved_rules_at, guard_findings, project_rules_dir_at, read_manifest, ProjectRulesError,
    MANIFEST_NAME, MAX_RULE_BYTES, MAX_TOTAL_BYTES,
};
use crate::project_rules_status::read_rule_at;

pub const PROJECT_RULE_APPROVAL_TIER: ApprovalTier = ApprovalTier::Tier2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddRulePreview {
    pub slug: String,
    pub normalized_body: String,
    pub target: PathBuf,
    pub preview_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveRulePreview {
    pub slug: String,
    pub existing_body: String,
    pub target: PathBuf,
    pub preview_text: String,
}

pub(crate) fn py_repr_str(s: &str) -> String {
    let use_double = s.contains('\'') && !s.contains('"');
    let quote = if use_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn push_json_ascii_str(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) <= 0x7E => out.push(c),
            c if (c as u32) <= 0xFFFF => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => {
                let mut utf16 = [0u16; 2];
                for unit in c.encode_utf16(&mut utf16) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// Python `json.dumps(dict(sorted(manifest.items())), ensure_ascii=True, indent=2) + "\n"`과 바이트 단위로 일치한다.
pub fn encode_manifest_ascii_json(manifest: &BTreeMap<String, String>) -> String {
    if manifest.is_empty() {
        return "{}\n".to_string();
    }
    let mut out = String::from("{\n");
    let total = manifest.len();
    for (idx, (k, v)) in manifest.iter().enumerate() {
        out.push_str("  ");
        push_json_ascii_str(&mut out, k);
        out.push_str(": ");
        push_json_ascii_str(&mut out, v);
        if idx + 1 < total {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

fn write_manifest(
    rules_dir: &Path,
    manifest: &BTreeMap<String, String>,
) -> Result<(), ProjectRulesError> {
    let target = rules_dir.join(MANIFEST_NAME);
    if is_link(&target) {
        return Err(ProjectRulesError::LinkedFile(target));
    }
    let encoded = encode_manifest_ascii_json(manifest);
    write_atomic_bytes(&target, encoded.as_bytes(), false).map_err(ProjectRulesError::Io)
}

fn require_project_approval(approval: &Approval) -> Result<(), ProjectRulesError> {
    if approval.tier() < PROJECT_RULE_APPROVAL_TIER || !approval.method().is_human_verified() {
        return Err(ProjectRulesError::InsufficientApproval {
            have: approval.tier().as_u8(),
            need: PROJECT_RULE_APPROVAL_TIER.as_u8(),
        });
    }
    Ok(())
}

/// 규칙 이름이 `<slug>`(`[a-z0-9][a-z0-9-]{0,39}`) 형식인지 검사한다 (`project_rules.py:validate_slug`).
pub fn validate_slug(name: &str) -> Result<&str, ProjectRulesError> {
    if !is_valid_rule_slug(name) {
        return Err(ProjectRulesError::InvalidSlug(name.to_string()));
    }
    Ok(name)
}

/// 규칙 본문 공백·민감정보(`guard`)·단일 파일 크기 상한(`MAX_RULE_BYTES`)을 검사하고 LF 정규화 문자열을 돌려준다 (`project_rules.py:validate_body`).
pub fn validate_body(body: &str) -> Result<String, ProjectRulesError> {
    if body.trim().is_empty() {
        return Err(ProjectRulesError::EmptyBody);
    }
    let findings = guard_findings(body);
    if !findings.is_empty() {
        return Err(ProjectRulesError::SecretDetected(findings));
    }
    let normalized = format!("{}\n", body.replace("\r\n", "\n").trim_end_matches('\n'));
    let size = normalized.len();
    if size > MAX_RULE_BYTES {
        return Err(ProjectRulesError::RuleTooLarge {
            size,
            max: MAX_RULE_BYTES,
        });
    }
    Ok(normalized)
}

fn is_resolved_inside(target: &Path, rules_dir: &Path) -> bool {
    let Some(real_target) = resolve_existing_or_lexical(target) else {
        return false;
    };
    let Some(real_dir) = resolve_existing_or_lexical(rules_dir) else {
        return false;
    };
    if cfg!(windows) {
        let t = real_target
            .to_string_lossy()
            .replace('/', "\\")
            .to_lowercase();
        let mut d = real_dir.to_string_lossy().replace('/', "\\").to_lowercase();
        if !d.ends_with('\\') {
            d.push('\\');
        }
        t.starts_with(&d)
    } else {
        real_target.starts_with(&real_dir) && real_target != real_dir
    }
}

/// 슬러그·조상 링크·대상 파일 링크·격리 폴더 포함 여부를 모두 검증한 규칙 파일 경로 (`project_rules.py:_rule_path`).
pub fn rule_path_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
) -> Result<PathBuf, ProjectRulesError> {
    let slug = validate_slug(name)?;
    let rules_dir = project_rules_dir_at(local_root, cwd)?;
    let target = rules_dir.join(format!("{slug}.md"));
    if is_link(&target) {
        return Err(ProjectRulesError::LinkedFile(target));
    }
    if !is_resolved_inside(&target, &rules_dir) {
        return Err(ProjectRulesError::OutsideIsolationDir(target));
    }
    Ok(target)
}

pub fn rule_path(cwd: &Path, name: &str) -> Result<PathBuf, ProjectRulesError> {
    rule_path_at(&local_dir(), cwd, name)
}

/// `clew project add` 승인 요청 전 입력을 검증하고 미리보기를 만든다 (`project.py:_cmd_add`).
pub fn prepare_add_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
    body: &str,
) -> Result<AddRulePreview, ProjectRulesError> {
    let slug = validate_slug(name)?.to_string();
    let normalized_body = validate_body(body)?;
    let target = rule_path_at(local_root, cwd, &slug)?;
    let preview_text = format!(
        "대상 경로: {}\n규칙 이름: {slug}\n내용:\n{}",
        target.display(),
        normalized_body.trim_end_matches('\n')
    );
    Ok(AddRulePreview {
        slug,
        normalized_body,
        target,
        preview_text,
    })
}

pub fn prepare_add_rule(
    cwd: &Path,
    name: &str,
    body: &str,
) -> Result<AddRulePreview, ProjectRulesError> {
    prepare_add_rule_at(&local_dir(), cwd, name, body)
}

/// `clew project remove` 승인 요청 전 대상 존재를 검증하고 미리보기를 만든다 (`project.py:_cmd_remove`).
pub fn prepare_remove_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
) -> Result<RemoveRulePreview, ProjectRulesError> {
    let slug = validate_slug(name)?.to_string();
    let existing_body = read_rule_at(local_root, cwd, &slug)?;
    let target = rule_path_at(local_root, cwd, &slug)?;
    let preview_text = format!(
        "삭제 대상: {}\n규칙 이름: {slug}\n현재 내용:\n{}",
        target.display(),
        existing_body.trim_end_matches('\n')
    );
    Ok(RemoveRulePreview {
        slug,
        existing_body,
        target,
        preview_text,
    })
}

pub fn prepare_remove_rule(cwd: &Path, name: &str) -> Result<RemoveRulePreview, ProjectRulesError> {
    prepare_remove_rule_at(&local_dir(), cwd, name)
}

/// 등급 2 `Approval`을 검증한 뒤 규칙 파일을 먼저 원자 저장하고 `.approved.json`에 SHA-256을 기록한다 (`project_rules.py:add_rule`).
pub fn add_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
    body: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    require_project_approval(approval)?;
    let target = rule_path_at(local_root, cwd, name)?;
    let normalized = validate_body(body)?;
    let data = normalized.as_bytes();

    let others: usize = approved_rules_at(local_root, cwd)?
        .into_iter()
        .filter(|(rule, _)| rule != name)
        .map(|(_, text)| text.len())
        .sum();
    if others.saturating_add(data.len()) > MAX_TOTAL_BYTES {
        return Err(ProjectRulesError::TotalTooLarge {
            size: others.saturating_add(data.len()),
            max: MAX_TOTAL_BYTES,
        });
    }

    let rules_dir = target.parent().expect("rule target has rules_dir parent");
    let mut manifest = read_manifest(rules_dir);
    // 파일을 먼저 쓴다. 매니페스트 기록 전에 멈춰도 해시 불일치로 주입되지 않는다(fail-closed).
    write_atomic_bytes(&target, data, false).map_err(ProjectRulesError::Io)?;
    manifest.insert(name.to_string(), sha256_hex(data));
    write_manifest(rules_dir, &manifest)?;
    Ok(target)
}

pub fn add_rule(
    cwd: &Path,
    name: &str,
    body: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    add_rule_at(&local_dir(), cwd, name, body, approval)
}

/// 격리 폴더에 이미 있는 미승인·변조 `<slug>.md` 파일을 검증·정규화하고 등급 2 `Approval`로 승인 해시를 갱신한다.
pub fn approve_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    require_project_approval(approval)?;
    let existing = read_rule_at(local_root, cwd, name)?;
    add_rule_at(local_root, cwd, name, &existing, approval)
}

pub fn approve_rule(
    cwd: &Path,
    name: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    approve_rule_at(&local_dir(), cwd, name, approval)
}

/// 등급 2 `Approval`을 검증한 뒤 `.approved.json`에서 승인을 먼저 제거하고 규칙 파일을 삭제한다 (`project_rules.py:remove_rule`).
pub fn remove_rule_at(
    local_root: &Path,
    cwd: &Path,
    name: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    require_project_approval(approval)?;
    let target = rule_path_at(local_root, cwd, name)?;
    if !target.is_file() {
        return Err(ProjectRulesError::RuleNotFound(name.to_string()));
    }
    check_writable(&target).map_err(ProjectRulesError::Io)?;
    let rules_dir = target.parent().expect("rule target has rules_dir parent");
    let mut manifest = read_manifest(rules_dir);
    if manifest.remove(name).is_some() {
        // 승인을 먼저 지운다. 파일 삭제 전에 멈춰도 남은 파일은 주입되지 않는다(fail-closed).
        write_manifest(rules_dir, &manifest)?;
    }
    fs::remove_file(&target).map_err(ProjectRulesError::Io)?;
    Ok(target)
}

pub fn remove_rule(
    cwd: &Path,
    name: &str,
    approval: &Approval,
) -> Result<PathBuf, ProjectRulesError> {
    remove_rule_at(&local_dir(), cwd, name, approval)
}
