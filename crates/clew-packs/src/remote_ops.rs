//! V6-03 원격 팩 스테이징 미리보기 요약(`stage_summary`) 및 승인(`Approval`) 기반 설치·제거·목록 도메인
//! (`clew/core/packs.py:stage_summary` · `clew/commands/packs.py` 대응).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{Approval, ValueKind};
use clew_kernel::pack_store::read_mark;
use clew_security::scan_secrets;
use serde_json::Value;

use crate::manifest::{load_manifest_at, verify_official_manifest_entry_at, PackManifestItem};
use crate::remote::{
    build_unlisted_github_pack_at, require_manifest_pack_approval, require_unlisted_pack_approval,
    validate_commit_sha, validate_remote_url, validate_unlisted_commit_sha, PackError,
};
use crate::remote_stage::{
    rel_to_posix, stage_pack_bundle_at, verify_staged_pack, StagedPack, StagedPackBundle,
};
use crate::store_read::{all_installed_folders_at, pack_summary_state_at};
use crate::store_write::{
    install_staged_pack_with_warnings_at, recover_pack_targets_at, remove_pack_at,
    PackInstallResult,
};

pub const PREVIEW_LINES: usize = 20;
pub const PREVIEW_CHARS: usize = 1200;
pub const PREVIEW_FILES: usize = 20;
pub const PREVIEW_FINDINGS: usize = 5;
const EXEC_EXTS: &[&str] = &[".py", ".sh", ".ps1", ".cmd", ".bat", ".js", ".ts", ".exe"];

fn sanitize_printable(text: &str) -> String {
    text.chars()
        .map(|ch| {
            let unprintable = ch.is_control()
                || (ch.is_whitespace() && ch != ' ')
                || matches!(
                    ch,
                    '\u{2028}'
                        | '\u{2029}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2060}'..='\u{206F}'
                        | '\u{FEFF}'
                        | '\u{FFF9}'..='\u{FFFB}'
                );
            if unprintable {
                '?'
            } else {
                ch
            }
        })
        .collect()
}

fn strip_frontmatter(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return text.to_string();
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if matches!(line.trim(), "---" | "...") {
            let body = lines[idx + 1..].join("\n");
            let trimmed_leading = body.trim_start_matches('\n');
            if !trimmed_leading.trim().is_empty() {
                return trimmed_leading.to_string();
            }
            return text.to_string();
        }
    }
    text.to_string()
}

fn is_guard_value_kind(kind: ValueKind) -> bool {
    matches!(
        kind,
        ValueKind::Email
            | ValueKind::Token
            | ValueKind::PrivateKey
            | ValueKind::SecretAssign
            | ValueKind::HomePath
            | ValueKind::Username
    )
}

/// 사람이 승인 전에 확인할 스테이징 요약(파일 크기 · 실행 파일 수 · `SKILL.md` 본문 · `scan_secrets` 경고)을 생성한다 (`packs.py:stage_summary`).
pub fn stage_summary(stage: &StagedPack) -> Result<Vec<String>, PackError> {
    let mut ordered: Vec<(String, PathBuf)> = Vec::with_capacity(stage.files.len());
    for rel in &stage.files {
        ordered.push((rel_to_posix(rel)?, rel.clone()));
    }
    ordered.sort_by(|a, b| a.0.cmp(&b.0));

    let mut sizes = Vec::with_capacity(ordered.len());
    let mut total_size = 0u64;
    let mut exec_count = 0usize;
    let mut findings = Vec::new();

    for (posix, rel) in &ordered {
        let full = stage.source.join(rel);
        let meta =
            fs::metadata(&full).map_err(|e| PackError(format!("{}: {e}", full.display())))?;
        let sz = meta.len();
        total_size += sz;
        let lower = posix.to_ascii_lowercase();
        if EXEC_EXTS.iter().any(|ext| lower.ends_with(ext)) {
            exec_count += 1;
        }
        let bytes = fs::read(&full).map_err(|e| PackError(format!("{}: {e}", full.display())))?;
        let text = String::from_utf8_lossy(&bytes);
        for hit in scan_secrets(&text, &[]) {
            if is_guard_value_kind(hit.kind) {
                findings.push(format!("{posix}:{} {}", hit.line, hit.kind.korean_label()));
            }
        }
        sizes.push((posix.as_str(), sz));
    }

    let mut lines = Vec::new();
    lines.push(format!(
        "파일: {}개 · {total_size} 바이트 (실행 파일 {exec_count}개)",
        sizes.len()
    ));
    for (posix, sz) in sizes.iter().take(PREVIEW_FILES) {
        lines.push(format!("  - {} ({sz} B)", sanitize_printable(posix)));
    }
    if sizes.len() > PREVIEW_FILES {
        lines.push(format!("  - 외 {}개", sizes.len() - PREVIEW_FILES));
    }
    let raw_stage_src = stage.source.to_string_lossy();
    let clean_stage_src = raw_stage_src
        .strip_prefix(r"\\?\")
        .unwrap_or(&raw_stage_src);
    lines.push(format!(
        "스테이징 경로: {}",
        sanitize_printable(clean_stage_src)
    ));
    lines.push("SKILL.md 미리보기:".to_string());

    let skill_bytes = fs::read(stage.source.join("SKILL.md"))
        .map_err(|e| PackError(format!("SKILL.md 읽기 실패: {e}")))?;
    let skill_raw = String::from_utf8_lossy(&skill_bytes);
    let stripped = strip_frontmatter(&skill_raw);
    let capped_chars: String = stripped.chars().take(PREVIEW_CHARS).collect();
    for line in capped_chars.lines().take(PREVIEW_LINES) {
        lines.push(format!("  | {}", sanitize_printable(line)));
    }

    lines.push(format!("guard.scan 경고: {}건", findings.len()));
    for item in findings.iter().take(PREVIEW_FINDINGS) {
        lines.push(format!("  - {}", sanitize_printable(item)));
    }
    if findings.len() > PREVIEW_FINDINGS {
        lines.push(format!("  - 외 {}건", findings.len() - PREVIEW_FINDINGS));
    }
    Ok(lines)
}

/// 매니페스트 등록 팩(로컬 또는 40자 SHA 고정 원격)을 공식 매니페스트 일치 + 등급 1+ `Approval` 검증 후 설치한다 ([중대 2B-2]).
pub fn install_manifest_pack_at(
    home: &Path,
    packs_root: Option<&Path>,
    pack: &PackManifestItem,
    approval: &Approval,
    warnings: &mut Vec<String>,
    allow_file: bool,
    test_now: Option<&str>,
) -> Result<PackInstallResult, PackError> {
    require_manifest_pack_approval(approval)?;
    verify_official_manifest_entry_at(home, packs_root, pack, allow_file)?;
    if pack.source != "local" {
        validate_remote_url(&pack.source, allow_file)?;
        validate_commit_sha(pack.commit.as_deref().unwrap_or(""))?;
    }
    recover_pack_targets_at(home, pack, warnings, test_now).map_err(PackError)?;
    let mut bundle = stage_pack_bundle_at(packs_root, pack, allow_file)?;
    let mut installed = Vec::new();
    let mut up_to_date = Vec::new();
    let res = (|| -> Result<(), PackError> {
        for (sub_pack, staged) in &bundle.items {
            let expected = verify_staged_pack(staged)?;
            let sub_res = install_staged_pack_with_warnings_at(
                home,
                sub_pack,
                &staged.source,
                Some(&expected),
                warnings,
                test_now,
            )
            .map_err(PackError)?;
            installed.extend(sub_res.installed);
            up_to_date.extend(sub_res.up_to_date);
        }
        Ok(())
    })();
    bundle.cleanup(warnings);
    res?;
    Ok(PackInstallResult {
        installed,
        warnings: warnings.clone(),
        up_to_date,
    })
}

/// 이미 스테이징되어 사람이 본문을 확인한 매니페스트 밖 원격 팩 묶음을 **등급 2 `Approval` + 40자 SHA 검증** 후 설치한다.
pub fn install_unlisted_staged_bundle_at(
    home: &Path,
    bundle: &mut StagedPackBundle,
    approval: &Approval,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<PackInstallResult, PackError> {
    let check = (|| -> Result<PackInstallResult, PackError> {
        require_unlisted_pack_approval(approval)?;
        if bundle.items.is_empty() {
            return Err(PackError("스테이징된 팩 항목이 없다".to_string()));
        }
        for (sub_pack, _) in &bundle.items {
            if sub_pack.source == "local" {
                return Err(PackError(
                    "매니페스트 밖 외부 팩은 local 출처를 쓸 수 없다".to_string(),
                ));
            }
            validate_unlisted_commit_sha(sub_pack.commit.as_deref())?;
        }
        let mut installed = Vec::new();
        let mut up_to_date = Vec::new();
        for (sub_pack, staged) in &bundle.items {
            let expected = verify_staged_pack(staged)?;
            let sub_res = install_staged_pack_with_warnings_at(
                home,
                sub_pack,
                &staged.source,
                Some(&expected),
                warnings,
                test_now,
            )
            .map_err(PackError)?;
            installed.extend(sub_res.installed);
            up_to_date.extend(sub_res.up_to_date);
        }
        Ok(PackInstallResult {
            installed,
            warnings: warnings.clone(),
            up_to_date,
        })
    })();
    bundle.cleanup(warnings);
    check
}

/// 매니페스트 밖 원격 GitHub 팩을 **`--commit <40-hex>` 필수 + 등급 2 `Approval` 필수**로 내려받아 설치한다 (SEC-16 · V6-03).
#[allow(clippy::too_many_arguments)]
pub fn install_unlisted_pack_at(
    home: &Path,
    spec: &str,
    commit: Option<&str>,
    subpath: Option<&str>,
    approval: &Approval,
    warnings: &mut Vec<String>,
    source_url_override: Option<&str>,
    allow_file: bool,
    test_now: Option<&str>,
) -> Result<PackInstallResult, PackError> {
    require_unlisted_pack_approval(approval)?;
    let pack = build_unlisted_github_pack_at(
        home,
        spec,
        commit,
        subpath,
        source_url_override,
        allow_file,
    )?;
    recover_pack_targets_at(home, &pack, warnings, test_now).map_err(PackError)?;
    let mut bundle = stage_pack_bundle_at(None, &pack, allow_file)?;
    install_unlisted_staged_bundle_at(home, &mut bundle, approval, warnings, test_now)
}

/// 등급 1+ `Approval`을 검증한 뒤 설치된 팩(번들 하위 스킬 · 공용 풀 포함)을 제거한다.
pub fn remove_pack_approved_at(
    home: &Path,
    name: &str,
    approval: &Approval,
    warnings: &mut Vec<String>,
    test_now: Option<&str>,
) -> Result<Vec<PathBuf>, PackError> {
    require_manifest_pack_approval(approval)?;
    remove_pack_at(home, name, warnings, test_now).map_err(PackError)
}

/// `clew packs` 목록 출력 줄들을 생성한다 (`clew/commands/packs.py:_list`).
pub fn format_pack_list_at(
    home: &Path,
    manifest_path: &Path,
    allow_file: bool,
) -> Result<Vec<String>, PackError> {
    let manifest = load_manifest_at(manifest_path, allow_file)?;
    let manifest_names: BTreeSet<&str> = manifest.iter().map(|p| p.name.as_str()).collect();
    let mut lines = Vec::new();

    for pack in &manifest {
        let ver = pack.commit.as_deref().map_or_else(
            || "local".to_string(),
            |c| c.chars().take(7).collect::<String>(),
        );
        let agents_csv = pack
            .agents
            .iter()
            .map(|a| a.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let summary = pack_summary_state_at(home, pack);
        lines.push(format!(
            "{}  {}  {ver}  {agents_csv}  {summary}",
            pack.name, pack.license
        ));
    }

    let (folders, _) = all_installed_folders_at(home);
    let mut externals: BTreeMap<String, String> = BTreeMap::new();
    for folder in folders {
        if folder
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        let mark = read_mark(&folder);
        let bundle_name = mark
            .get("bundle")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(name) = bundle_name.or_else(|| {
            mark.get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        }) else {
            continue;
        };
        if manifest_names.contains(name) || externals.contains_key(name) {
            continue;
        }
        let ver = mark
            .get("commit")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .map_or_else(
                || "local".to_string(),
                |c| c.chars().take(7).collect::<String>(),
            );
        externals.insert(name.to_string(), ver);
    }

    for (name, ver) in externals {
        lines.push(format!("{name}  external  {ver}  -  설치됨 (외부)"));
    }
    if lines.is_empty() {
        lines.push("등록된 팩이 없다".to_string());
    }
    Ok(lines)
}
