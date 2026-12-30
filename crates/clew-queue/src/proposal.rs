//! 제안 요약 · 본문 개인정보 및 관리 구간 마커 검사 (`clew/core/proposal.py:_check_content` 대응).

use std::fmt;

use clew_contracts::has_region_marker;
use clew_signals::{find_privacy_hits, find_with_users};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalContentError {
    Privacy(Vec<&'static str>),
    RegionMarker,
}

impl fmt::Display for ProposalContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Privacy(kinds) => write!(f, "개인정보: {}", kinds.join(", ")),
            Self::RegionMarker => f.write_str("마커 문자열"),
        }
    }
}

impl std::error::Error for ProposalContentError {}

pub fn check_proposal_privacy_and_markers_with_users(
    summary: &str,
    text: Option<&str>,
    users: &[&str],
) -> Result<(), ProposalContentError> {
    let combined = format!("{summary}\n{}", text.unwrap_or(""));
    let hits = find_with_users(&combined, users);
    if !hits.is_empty() {
        return Err(ProposalContentError::Privacy(hits));
    }
    if has_region_marker(&combined) {
        return Err(ProposalContentError::RegionMarker);
    }
    Ok(())
}

pub fn check_proposal_privacy_and_markers(
    summary: &str,
    text: Option<&str>,
) -> Result<(), ProposalContentError> {
    let combined = format!("{summary}\n{}", text.unwrap_or(""));
    let hits = find_privacy_hits(&combined);
    if !hits.is_empty() {
        return Err(ProposalContentError::Privacy(hits));
    }
    if has_region_marker(&combined) {
        return Err(ProposalContentError::RegionMarker);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_private_info_and_region_markers_in_proposals() {
        assert!(check_proposal_privacy_and_markers_with_users(
            "요약",
            Some("안전한 규칙 본문"),
            &[]
        )
        .is_ok());
        assert_eq!(
            check_proposal_privacy_and_markers_with_users("요약", Some("경로 C:/Temp/a 참조"), &[]),
            Err(ProposalContentError::Privacy(vec!["드라이브 경로"]))
        );
        assert_eq!(
            check_proposal_privacy_and_markers_with_users("<!-- BEGIN CLEW -->", Some("본문"), &[]),
            Err(ProposalContentError::RegionMarker)
        );
    }
}
