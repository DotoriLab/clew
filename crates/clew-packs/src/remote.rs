//! V6-03 원격 스킬 팩 출처 · 커밋 SHA · 승인 등급 검증 및 GitHub 사양 해석
//! (`clew/core/packs.py` 출처 · GitHub spec 대응, SEC-16 `--commit <40-hex>` + 등급 2 강제).

use std::fmt;
use std::path::Path;
use std::time::Duration;

use clew_contracts::{Approval, ApprovalTier};
use clew_kernel::profile_repo::read_profile_repo_at;

use crate::manifest::{
    is_40_hex, is_printable_line_str, is_safe_rel_subpath_str, is_valid_pack_name,
    PackManifestItem, PackReadError,
};

pub const GIT_TIMEOUT: Duration = Duration::from_secs(120);
pub const MANIFEST_PACK_APPROVAL_TIER: ApprovalTier = ApprovalTier::Tier1;
pub const UNLISTED_PACK_APPROVAL_TIER: ApprovalTier = ApprovalTier::Tier2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackError(pub String);

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PackError {}

impl From<PackReadError> for PackError {
    fn from(err: PackReadError) -> Self {
        Self(err.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackUpdateStatus {
    UpToDate,
    UpdateAvailable,
    CheckFailed,
}

impl PackUpdateStatus {
    pub const fn as_korean(self) -> &'static str {
        match self {
            Self::UpToDate => "최신",
            Self::UpdateAvailable => "업데이트 있음",
            Self::CheckFailed => "확인 실패",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackUpdateRow {
    pub name: String,
    pub source: String,
    pub current: String,
    pub latest: String,
    pub status: PackUpdateStatus,
    pub error: String,
    pub path: Option<String>,
    pub bundle: bool,
    pub license: String,
}

pub fn is_valid_commit_sha(sha: &str) -> bool {
    is_40_hex(sha)
}

pub fn validate_commit_sha(sha: &str) -> Result<&str, PackError> {
    if is_valid_commit_sha(sha) {
        Ok(sha)
    } else {
        Err(PackError(format!(
            "commit은 40자 소문자 16진수 SHA여야 한다: {sha}"
        )))
    }
}

/// SEC-16 / V6-03: 매니페스트 밖 원격 팩 설치는 `--commit <40-hex>`가 필수다 (원격 HEAD 자동 신뢰 금지).
pub fn validate_unlisted_commit_sha(commit: Option<&str>) -> Result<String, PackError> {
    let Some(raw) = commit.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(PackError(
            "매니페스트 밖 외부 저장소는 --commit <40자 커밋 SHA>가 필수다".to_string(),
        ));
    };
    validate_commit_sha(raw).map(str::to_owned)
}

/// 매니페스트 등록 팩 설치·제거는 최소 등급 1 `Approval`을 요구한다.
pub fn require_manifest_pack_approval(approval: &Approval) -> Result<(), PackError> {
    if approval.satisfies(MANIFEST_PACK_APPROVAL_TIER) {
        Ok(())
    } else {
        Err(PackError(format!(
            "매니페스트 팩 작업에는 등급 {} 이상의 승인이 필요하다 (실제 등급: {})",
            MANIFEST_PACK_APPROVAL_TIER.as_u8(),
            approval.tier().as_u8()
        )))
    }
}

/// SEC-16 / V6-03: 매니페스트 밖 외부 원격 팩 설치·업그레이드는 등급 2 사람 확인 `Approval`을 필수 요구한다.
pub fn require_unlisted_pack_approval(approval: &Approval) -> Result<(), PackError> {
    if approval.tier() >= UNLISTED_PACK_APPROVAL_TIER && approval.method().is_human_verified() {
        Ok(())
    } else {
        Err(PackError(format!(
            "매니페스트 밖 외부 팩 설치에는 등급 {} 사람 확인 승인이 필수다 (실제 등급: {}, 수단: {})",
            UNLISTED_PACK_APPROVAL_TIER.as_u8(),
            approval.tier().as_u8(),
            approval.method().as_str()
        )))
    }
}

pub fn validate_remote_url(url: &str, allow_file: bool) -> Result<&str, PackError> {
    if !is_printable_line_str(url, 500) || url.starts_with('-') {
        return Err(PackError(format!("허용되지 않은 출처 URL이다: {url}")));
    }
    let scheme_ok = url.starts_with("https://") || (allow_file && url.starts_with("file://"));
    if !scheme_ok {
        return Err(PackError(format!("허용되지 않은 출처 URL이다: {url}")));
    }
    Ok(url)
}

pub fn github_url(owner: &str, repo: &str) -> String {
    format!("https://github.com/{owner}/{repo}.git")
}

fn is_github_seg_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
}

/// `<owner/repo>` 형식과 선택적 `--path` 하위 폴더를 검증해 `(owner, repo, pack_name)`을 돌려준다 (`packs.py:parse_github_spec`).
pub fn parse_github_spec(
    spec: &str,
    subpath: Option<&str>,
) -> Result<(String, String, String), PackError> {
    let valid_shape = is_printable_line_str(spec, 200) && {
        let mut parts = spec.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(o), Some(r), None) => {
                !o.is_empty()
                    && !r.is_empty()
                    && o.bytes().all(is_github_seg_char)
                    && r.bytes().all(is_github_seg_char)
            }
            _ => false,
        }
    };
    if !valid_shape {
        return Err(PackError(format!(
            "GitHub 저장소 형식(<owner/repo>)이 아니다: {spec}"
        )));
    }
    let (owner, repo) = spec.split_once('/').expect("checked single slash");
    if owner.contains("..")
        || repo.contains("..")
        || matches!(owner, "." | "..")
        || matches!(repo, "." | "..")
        || owner.starts_with('-')
        || repo.starts_with('-')
    {
        return Err(PackError(format!(
            "GitHub 저장소 이름이 규칙에 맞지 않는다: {spec}"
        )));
    }

    let raw_name = if let Some(sub) = subpath {
        let trimmed = sub.trim_matches('/');
        if !is_safe_rel_subpath_str(sub) || trimmed.is_empty() {
            return Err(PackError(format!("path가 규칙에 맞지 않는다: {sub}")));
        }
        trimmed
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    } else {
        repo.to_ascii_lowercase()
    };

    if !is_valid_pack_name(&raw_name) || raw_name == "evolve" {
        return Err(PackError(format!(
            "팩 이름이 규칙에 맞지 않는다: {raw_name}"
        )));
    }
    Ok((owner.to_string(), repo.to_string(), raw_name))
}

/// 매니페스트 밖 외부 GitHub 저장소 사양(`<owner/repo>`)과 필수 40자 `commit`으로 `PackManifestItem`을 만든다 (SEC-16).
pub fn build_unlisted_github_pack_at(
    home: &Path,
    spec: &str,
    commit: Option<&str>,
    subpath: Option<&str>,
    source_url_override: Option<&str>,
    allow_file: bool,
) -> Result<PackManifestItem, PackError> {
    let (owner, repo, name) = parse_github_spec(spec, subpath)?;
    let url = source_url_override
        .map(str::to_owned)
        .unwrap_or_else(|| github_url(&owner, &repo));
    validate_remote_url(&url, allow_file)?;
    let commit_sha = validate_unlisted_commit_sha(commit)?;

    let profile = read_profile_repo_at(home).map_err(|e| PackError(e.to_string()))?;
    let clean_path = subpath.map(|s| s.trim_matches('/').to_string());
    let description = match &clean_path {
        Some(p) => format!("외부 GitHub 저장소 ({owner}/{repo}, path={p})"),
        None => format!("외부 GitHub 저장소 ({owner}/{repo})"),
    };

    Ok(PackManifestItem {
        name,
        kind: "skill".to_string(),
        description,
        source: url,
        commit: Some(commit_sha),
        path: clean_path,
        license: "unknown (외부 GitHub)".to_string(),
        agents: profile.agents,
        bundle: None,
        bundle_path: None,
    })
}
