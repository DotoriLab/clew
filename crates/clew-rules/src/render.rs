//! 에이전트별 관리 구간 본문 렌더러 (`clew/core/render.py` 대응, V4-04).

use std::fmt;
use std::path::Path;

use clew_agents::{adapter_fragments, orca_fragments, orca_vault_fragments};
use clew_contracts::{AgentId, ORCA_ROLES};
use clew_kernel::atomic::strip_bom;
use clew_kernel::paths::home_dir;
use clew_kernel::rule_file::parse_rule;
use serde_json::Value;

use crate::modes::render_routing_table_at;
use crate::rules::{committed_rules_at, RulesReadError};

const CORE_00: &str = include_str!("../fragments/core/00_protected.md");
const CORE_10: &str = include_str!("../fragments/core/10_work.md");
const CORE_20: &str = include_str!("../fragments/core/20_coding.md");
const CORE_30: &str = include_str!("../fragments/core/30_collaboration.md");

const COMPACT_CORE: &str = include_str!("../fragments/compact/core.md");
const COMPACT_CLAUDE: &str = include_str!("../fragments/compact/claude.md");
const COMPACT_CODEX: &str = include_str!("../fragments/compact/codex.md");
const COMPACT_ANTIGRAVITY: &str = include_str!("../fragments/compact/antigravity.md");
const COMPACT_CLEW_SH: &str = include_str!("../fragments/compact/clew_sh.md");
const COMPACT_ORCA: &str = include_str!("../fragments/compact/orca.md");

const EXTRA_CLEW_SH: &str = include_str!("../fragments/extra/clew_sh.md");

#[derive(Debug)]
pub enum RenderError {
    Rules(RulesReadError),
    InvalidRule(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(e) => write!(f, "{e}"),
            Self::InvalidRule(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for RenderError {}

fn clean_fragment(raw: &str) -> String {
    strip_bom(raw)
        .replace("\r\n", "\n")
        .trim_matches('\n')
        .to_string()
}

fn compact_agent_fragment(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude => COMPACT_CLAUDE,
        AgentId::Codex => COMPACT_CODEX,
        AgentId::Antigravity => COMPACT_ANTIGRAVITY,
    }
}

fn language_display(language: &str, compact: bool) -> &str {
    if compact {
        match language {
            "ko" => "Korean",
            "en" => "English",
            other => other,
        }
    } else {
        match language {
            "ko" => "한국어",
            "en" => "영어",
            other => other,
        }
    }
}

fn clew_sh_section(profile: Option<&Value>, compact: bool) -> Vec<String> {
    let enabled = profile
        .and_then(Value::as_object)
        .and_then(|obj| obj.get("extras"))
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("clew-sh")));
    if !enabled {
        return Vec::new();
    }
    let raw = if compact {
        COMPACT_CLEW_SH
    } else {
        EXTRA_CLEW_SH
    };
    vec![clean_fragment(raw)]
}

fn orca_section(profile: Option<&Value>, compact: bool) -> Vec<String> {
    let Some(orca_val) = profile
        .and_then(Value::as_object)
        .and_then(|obj| obj.get("orca"))
        .filter(|v| !v.is_null())
    else {
        return Vec::new();
    };
    let mut text = if compact {
        clean_fragment(COMPACT_ORCA)
    } else {
        orca_fragments()
            .iter()
            .map(|f| clean_fragment(f))
            .collect::<Vec<_>>()
            .join("\n\n")
    };

    if let Some(roles_obj) = orca_val
        .as_object()
        .and_then(|o| o.get("roles"))
        .and_then(Value::as_object)
    {
        let mut pairs = Vec::new();
        for &role in ORCA_ROLES {
            if let Some(val) = roles_obj.get(role).and_then(Value::as_str) {
                pairs.push(format!("{role} = {val}"));
            }
        }
        if !pairs.is_empty() {
            let joined = pairs.join("; ");
            if compact {
                text.push_str(&format!(
                    "\n- User roles (overrides core, below project `ROLES.md`): {joined}"
                ));
            } else {
                text.push_str(&format!(
                    "\n- 사용자 역할 값 (core 기본값보다 앞, 프로젝트 `ROLES.md`보다 뒤): {joined}"
                ));
            }
        }
    }
    vec![text]
}

fn profile_rule_bodies(
    profile_root: &Path,
    agent: AgentId,
    rules: &[(String, String)],
) -> Result<Vec<String>, RenderError> {
    let mut bodies = Vec::new();
    for (name, text) in rules {
        let (agents, body) = parse_rule(text).map_err(|err| {
            RenderError::InvalidRule(format!("{}: {err}", profile_root.join(name).display()))
        })?;
        if agents.contains(&agent) {
            bodies.push(body);
        }
    }
    Ok(bodies)
}

/// 볼트 `AGENTS.md`의 관리 구간 본문을 렌더링한다 (`render.py:render_vault`).
pub fn render_vault() -> String {
    let joined = orca_vault_fragments()
        .iter()
        .map(|f| clean_fragment(f))
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("{joined}\n")
}

/// 지정한 `home` 기준으로 에이전트 관리 구간 본문을 렌더링한다 (`render.py:render`).
pub fn render_at(
    home: &Path,
    agent: AgentId,
    language: &str,
    rules: Option<&[(String, String)]>,
    profile: Option<&Value>,
    routing_table: Option<&str>,
) -> Result<String, RenderError> {
    let compact = profile
        .and_then(Value::as_object)
        .and_then(|o| o.get("compact"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut parts = Vec::new();
    if compact {
        parts.push(clean_fragment(COMPACT_CORE));
        parts.push(clean_fragment(compact_agent_fragment(agent)));
        parts.extend(clew_sh_section(profile, true));
        parts.extend(orca_section(profile, true));
        let table = match routing_table {
            Some(t) => t.to_string(),
            None => render_routing_table_at(home, true),
        };
        if !table.is_empty() {
            parts.push(table);
        }
    } else {
        for frag in [CORE_00, CORE_10, CORE_20, CORE_30] {
            parts.push(clean_fragment(frag));
        }
        for frag in adapter_fragments(agent) {
            parts.push(clean_fragment(frag));
        }
        parts.extend(clew_sh_section(profile, false));
        parts.extend(orca_section(profile, false));
        let table = match routing_table {
            Some(t) => t.to_string(),
            None => render_routing_table_at(home, false),
        };
        if !table.is_empty() {
            parts.push(table);
        }
    }

    let fixed = parts
        .join("\n\n")
        .replace("{language}", language_display(language, compact));

    let profile_root = home.join(".clew").join("profile");
    let loaded_rules;
    let effective_rules: &[(String, String)] = match rules {
        Some(slice) => slice,
        None => {
            loaded_rules = committed_rules_at(&profile_root).map_err(RenderError::Rules)?;
            &loaded_rules
        }
    };
    let bodies = profile_rule_bodies(&profile_root, agent, effective_rules)?;
    if bodies.is_empty() {
        Ok(format!("{fixed}\n"))
    } else {
        let heading = if compact {
            "## Approved Personal Rules"
        } else {
            "## 승인한 개인 규칙"
        };
        let mut all = vec![fixed, heading.to_string()];
        all.extend(bodies);
        Ok(format!("{}\n", all.join("\n\n")))
    }
}

pub fn render(
    agent: AgentId,
    language: &str,
    rules: Option<&[(String, String)]>,
    profile: Option<&Value>,
    routing_table: Option<&str>,
) -> Result<String, RenderError> {
    render_at(&home_dir(), agent, language, rules, profile, routing_table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_full_and_compact_sections_with_roles_clew_sh_and_rules() {
        let home = std::env::temp_dir().join(format!("clew-rules-rnd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();

        let prof_ko = serde_json::json!({
            "orca": { "roles": { "총괄": "Antigravity" } },
            "extras": ["clew-sh"]
        });
        let sample_rules = vec![
            (
                "rules/20261204T010000Z-aaaaaa.md".to_string(),
                "agents: claude\n\nFIRST\n".to_string(),
            ),
            (
                "rules/20261204T020000Z-bbbbbb.md".to_string(),
                "agents: all\n\nSECOND\n".to_string(),
            ),
        ];

        let ko = render_at(
            &home,
            AgentId::Claude,
            "ko",
            Some(&sample_rules),
            Some(&prof_ko),
            Some(""),
        )
        .unwrap();
        assert!(ko.contains("## 핵심 규칙"));
        assert!(ko.contains("## Claude Code"));
        assert!(ko.contains("FIRST"));
        assert!(ko.contains("SECOND"));
        assert!(!ko.contains("{language}"));

        let prof_compact = serde_json::json!({
            "compact": true,
            "orca": { "roles": { "총괄": "Antigravity" } },
            "extras": ["clew-sh"]
        });
        let en = render_at(
            &home,
            AgentId::Claude,
            "ko",
            Some(&[]),
            Some(&prof_compact),
            Some(""),
        )
        .unwrap();
        assert!(en.contains("## Core Safety"));
        assert!(en.contains("Reply in Korean"));
        assert!(en
            .contains("User roles (overrides core, below project `ROLES.md`): 총괄 = Antigravity"));

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn delegation_rule_in_full_and_compact() {
        let home =
            std::env::temp_dir().join(format!("clew-rules-delegation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();

        let prof_full = serde_json::json!({
            "orca": { "roles": { "총괄": "Antigravity" } }
        });
        let full_ko = render_at(
            &home,
            AgentId::Claude,
            "ko",
            Some(&[]),
            Some(&prof_full),
            Some(""),
        )
        .unwrap();
        assert!(full_ko.contains("- 위임: 작업자나 하위 에이전트에게 숙의 · 설계 · 구현 · 검토를 맡기기 전에 `maestro` 스킬을 읽는다(단순 검색 · 요약 제외). 사용자가 말하지 않은 제한(줄 수 · 분량 · 범위 축소)을 지시서에 넣지 않고, 필요하면 먼저 묻는다."));
        assert!(full_ko.contains("표식이 없어도 위임 전 `maestro` 읽기는 적용한다."));

        let prof_compact = serde_json::json!({
            "compact": true,
            "orca": { "roles": { "총괄": "Antigravity" } }
        });
        let compact_en = render_at(
            &home,
            AgentId::Claude,
            "ko",
            Some(&[]),
            Some(&prof_compact),
            Some(""),
        )
        .unwrap();
        assert!(compact_en.contains("Read `maestro` skill before delegating deliberation/design/impl/review (not simple search/summary); never add limits the user didn't state (lines/length/scope) to briefs."));
        assert!(
            compact_en.contains("Reading `maestro` before delegating applies without the tag too.")
        );

        let _ = std::fs::remove_dir_all(&home);
    }
}
