//! 승인 규칙(`rules/<id>.md`) 및 프로젝트 규칙(`<slug>.md`) 헤더 · 식별자 · 본문 형식 해석
//! (`clew/core/rules.py:10-29` · `clew/core/project_rules.py` 형식 부분, ADR-31 훅 폐포 격리).

use std::fmt;
use std::path::PathBuf;

use clew_contracts::{is_rule_id, AgentId};

use crate::atomic::strip_bom;
use crate::paths::profile_dir;

pub const MAX_PROJECT_RULE_SLUG_LEN: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleFileError {
    InvalidHeader,
    UnknownAgent(String),
}

impl fmt::Display for RuleFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => {
                f.write_str("규칙 파일 형식이 틀렸다: 첫 줄 `agents: ...`, 둘째 줄 빈 줄.")
            }
            Self::UnknownAgent(raw) => write!(f, "알 수 없는 에이전트: {raw}"),
        }
    }
}

impl std::error::Error for RuleFileError {}

/// `~/.clew/profile/rules` 폴더 경로.
pub fn rules_dir() -> PathBuf {
    profile_dir().join("rules")
}

/// `YYYYMMDDTHHMMSSZ-xxxxxx` 형식 여부 (`clew/core/rules.py:RULE_ID_RE`).
pub fn is_valid_rule_id(id: &str) -> bool {
    is_rule_id(id)
}

/// `rules/<RULE_ID>.md` 상대 경로에서 `<RULE_ID>`를 추출한다 (`RULE_FILE_RE` · `_TARGET_RE`).
pub fn extract_target_rule_id(rel_path: &str) -> Option<&str> {
    let id = rel_path
        .strip_prefix("rules/")
        .and_then(|s| s.strip_suffix(".md"))?;
    is_rule_id(id).then_some(id)
}

pub fn is_valid_rule_rel_path(rel_path: &str) -> bool {
    extract_target_rule_id(rel_path).is_some()
}

/// 승인 규칙 마크다운(`첫 줄 agents: ..., 둘째 줄 빈 줄, 셋째 줄부터 본문`)을 해석한다 (`rules.py:parse_rule`).
pub fn parse_rule(text: &str) -> Result<(Vec<AgentId>, String), RuleFileError> {
    let normalized = strip_bom(text).replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let Some(&first) = lines.first() else {
        return Err(RuleFileError::InvalidHeader);
    };
    let Some((key, value)) = first.split_once(':') else {
        return Err(RuleFileError::InvalidHeader);
    };
    if key.trim() != "agents" || lines.len() < 2 || !lines[1].trim().is_empty() {
        return Err(RuleFileError::InvalidHeader);
    }

    let raw_names: Vec<&str> = value.split(',').map(str::trim).collect();
    let agents = if raw_names == ["all"] {
        AgentId::ALL.to_vec()
    } else {
        let mut parsed = Vec::with_capacity(raw_names.len());
        for name in raw_names {
            let Some(agent) = AgentId::parse(name) else {
                return Err(RuleFileError::UnknownAgent(value.trim().to_string()));
            };
            parsed.push(agent);
        }
        parsed
    };

    let body = if lines.len() > 2 {
        lines[2..].join("\n").trim_matches('\n').to_string()
    } else {
        String::new()
    };
    Ok((agents, body))
}

/// `project_rules` 슬러그 형식(`[a-z0-9][a-z0-9-]{0,39}`) 검사 (`project_rules.py:_SLUG`).
pub fn is_valid_rule_slug(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_PROJECT_RULE_SLUG_LEN {
        return false;
    }
    let first_ok = bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit();
    first_ok
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// `project_rules` 단일 규칙을 `## <slug>\n\n<본문>` 마크다운 섹션으로 조립한다.
pub fn format_project_rule_section(slug: &str, raw_text: &str) -> Option<String> {
    if !is_valid_rule_slug(slug) {
        return None;
    }
    let body = strip_bom(raw_text).trim();
    if body.is_empty() {
        None
    } else {
        Some(format!("## {slug}\n\n{body}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profile_rule_headers_and_rejects_malformed_headers() {
        let (all_agents, body) =
            parse_rule("\u{feff}agents: all\r\n\r\n첫 줄 규칙\r\n둘째 줄 규칙\r\n").unwrap();
        assert_eq!(all_agents, AgentId::ALL.to_vec());
        assert_eq!(body, "첫 줄 규칙\n둘째 줄 규칙");

        let (subset, body2) = parse_rule("agents: claude, codex\n\n\n본문만 남긴다\n\n").unwrap();
        assert_eq!(subset, vec![AgentId::Claude, AgentId::Codex]);
        assert_eq!(body2, "본문만 남긴다");

        assert_eq!(
            parse_rule("agents: claude\n빈 줄 아님\n본문"),
            Err(RuleFileError::InvalidHeader)
        );
        assert_eq!(
            parse_rule("title: claude\n\n본문"),
            Err(RuleFileError::InvalidHeader)
        );
        assert!(matches!(
            parse_rule("agents: \n\n본문"),
            Err(RuleFileError::UnknownAgent(_))
        ));
        assert!(matches!(
            parse_rule("agents: claude, gemini\n\n본문"),
            Err(RuleFileError::UnknownAgent(_))
        ));
    }

    #[test]
    fn validates_rule_ids_rel_paths_and_project_slugs() {
        assert_eq!(
            extract_target_rule_id("rules/20261227T010203Z-a1b2c3.md"),
            Some("20261227T010203Z-a1b2c3")
        );
        assert_eq!(
            extract_target_rule_id("../20261227T010203Z-a1b2c3.md"),
            None
        );

        assert!(is_valid_rule_slug("coding-style-1"));
        assert!(is_valid_rule_slug("a"));
        assert!(!is_valid_rule_slug(""));
        assert!(!is_valid_rule_slug("-leading-hyphen"));
        assert!(!is_valid_rule_slug("UpperCase"));
        assert!(!is_valid_rule_slug("../escape"));
        assert!(!is_valid_rule_slug(&"a".repeat(41)));

        assert_eq!(
            format_project_rule_section("coding-style", "  타입 힌트를 적는다.\n"),
            Some("## coding-style\n\n타입 힌트를 적는다.".to_string())
        );
    }
}
