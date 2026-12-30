//! 내장 에이전트 정의(`crates/clew-install/agent_defs/*.md`) 파서·렌더러 및 충돌·누락 조회
//! (`clew/core/agent_defs.py` · `clew/core/extras.py:67-102` 읽기 대응, V4-09).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clew_agents::{agent_def_extension, agent_defs_dir_at, is_clew_agent_def_file};
use clew_contracts::AgentId;
use clew_kernel::atomic::strip_bom;

const RELAY_BUILD_MD: &str = include_str!("../agent_defs/relay-build.md");
const RELAY_DESIGN_MD: &str = include_str!("../agent_defs/relay-design.md");
const RELAY_REVIEW_MD: &str = include_str!("../agent_defs/relay-review.md");
const SUMMARIZER_MD: &str = include_str!("../agent_defs/summarizer.md");

const EMBEDDED_AGENT_SOURCES: &[&str] = &[
    RELAY_BUILD_MD,
    RELAY_DESIGN_MD,
    RELAY_REVIEW_MD,
    SUMMARIZER_MD,
];

const MARK_MD: &str = "<!-- clew-agent -->";
const MARK_TOML: &str = "# clew-agent";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSource {
    pub name: String,
    pub description: String,
    pub tier: String,
    pub body: String,
}

fn language_display(language: &str) -> &str {
    match language {
        "ko" => "한국어",
        "en" => "영어",
        other => other,
    }
}

fn edit_tool_display(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Claude => "Edit 또는 Write 도구",
        AgentId::Antigravity => "`replace_file_content` 또는 `write_to_file`",
        AgentId::Codex => "`apply_patch`",
    }
}

fn claude_tier_spec(
    tier: &str,
) -> Option<(&'static str, Option<&'static str>, Option<&'static str>)> {
    match tier {
        "light" => Some(("haiku", None, Some("Read, Glob, Grep"))),
        "design" => Some(("opus", Some("high"), Some("Read, Glob, Grep"))),
        "review" => Some((
            "opus",
            Some("high"),
            Some("Read, Glob, Grep, Bash, PowerShell"),
        )),
        "build" => Some(("inherit", Some("medium"), None)),
        _ => None,
    }
}

fn antigravity_tier_spec(tier: &str) -> Option<(&'static str, &'static [&'static str])> {
    match tier {
        "light" => Some((
            "flash",
            &["view_file", "list_dir", "find_by_name", "grep_search"],
        )),
        "design" => Some((
            "pro",
            &["view_file", "list_dir", "find_by_name", "grep_search"],
        )),
        "review" => Some((
            "pro",
            &[
                "view_file",
                "list_dir",
                "find_by_name",
                "grep_search",
                "run_command",
            ],
        )),
        "build" => Some((
            "pro",
            &[
                "view_file",
                "list_dir",
                "find_by_name",
                "grep_search",
                "write_to_file",
                "replace_file_content",
                "multi_replace_file_content",
                "run_command",
            ],
        )),
        _ => None,
    }
}

fn codex_effort(tier: &str) -> Option<&'static str> {
    match tier {
        "light" => Some("low"),
        "design" | "review" => Some("high"),
        "build" => Some("medium"),
        _ => None,
    }
}

pub fn parse_agent_source(raw_text: &str) -> Result<AgentSource, String> {
    let normalized = strip_bom(raw_text).replace("\r\n", "\n");
    let Some(after_open) = normalized.strip_prefix("---\n") else {
        return Err("에이전트 정의 머리(`---`)가 없다".to_string());
    };
    let Some((head, rest_body)) = after_open.split_once("---\n") else {
        return Err("에이전트 정의 닫는 머리(`---`)가 없다".to_string());
    };

    let mut meta: BTreeMap<&str, &str> = BTreeMap::new();
    for line in head.lines() {
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once(": ") else {
            return Err(format!("잘못된 에이전트 정의 머리 줄: {line}"));
        };
        meta.insert(k, v);
    }

    let name = meta
        .get("name")
        .ok_or_else(|| "name 키 누락".to_string())?
        .to_string();
    let description = meta
        .get("description")
        .ok_or_else(|| "description 키 누락".to_string())?
        .to_string();
    let tier = meta
        .get("tier")
        .ok_or_else(|| "tier 키 누락".to_string())?
        .to_string();

    if claude_tier_spec(&tier).is_none() {
        return Err(format!("{name}: 모르는 등급 {tier:?}"));
    }
    if description.is_empty()
        || description.contains(": ")
        || description.contains(" #")
        || description
            .chars()
            .next()
            .is_some_and(|c| "\"'[{&*!|>%@`-".contains(c))
    {
        return Err(format!("{name}: 설명이 YAML 한 줄 값으로 안전하지 않다"));
    }

    let body = format!("{}\n", rest_body.trim_matches('\n'));
    Ok(AgentSource {
        name,
        description,
        tier,
        body,
    })
}

pub fn load_embedded_agent_sources() -> Result<Vec<AgentSource>, String> {
    EMBEDDED_AGENT_SOURCES
        .iter()
        .map(|src| parse_agent_source(src))
        .collect()
}

fn fill_body(source: &AgentSource, agent: AgentId, language: &str) -> Result<String, String> {
    let filled = source
        .body
        .replace("{language}", language_display(language))
        .replace("{edit_tool}", edit_tool_display(agent));
    if filled.contains('{') {
        return Err(format!("{}: 채워지지 않은 자리표시가 있다", source.name));
    }
    Ok(filled)
}

pub fn render_agent_def(
    source: &AgentSource,
    agent: AgentId,
    language: &str,
) -> Result<String, String> {
    let body = fill_body(source, agent, language)?;
    match agent {
        AgentId::Claude => {
            let (model, effort, tools) = claude_tier_spec(&source.tier).unwrap();
            let mut head = vec![
                format!("name: {}", source.name),
                format!("description: {}", source.description),
                format!("model: {model}"),
            ];
            if let Some(eff) = effort {
                head.push(format!("effort: {eff}"));
            }
            if let Some(tls) = tools {
                head.push(format!("tools: {tls}"));
            }
            Ok(format!(
                "---\n{}\n---\n\n{body}{MARK_MD}\n",
                head.join("\n")
            ))
        }
        AgentId::Antigravity => {
            let (model, tools) = antigravity_tier_spec(&source.tier).unwrap();
            let mut head = vec![
                format!("name: {}", source.name),
                format!("description: {}", source.description),
                "tools:".to_string(),
            ];
            for tool in tools {
                head.push(format!("  - {tool}"));
            }
            head.push("subagent: true".to_string());
            head.push("mainAgent: false".to_string());
            head.push(format!("model: {model}"));
            Ok(format!(
                "---\n{}\n---\n\n{body}{MARK_MD}\n",
                head.join("\n")
            ))
        }
        AgentId::Codex => {
            if body.contains("'''") {
                return Err(format!(
                    "{}: 본문에 ''' 가 있어 TOML 리터럴 문자열로 쓸 수 없다",
                    source.name
                ));
            }
            let effort = codex_effort(&source.tier).unwrap();
            let name_json = serde_json::to_string(&source.name).map_err(|e| e.to_string())?;
            let desc_json =
                serde_json::to_string(&source.description).map_err(|e| e.to_string())?;
            Ok(format!(
                "{MARK_TOML}\nname = {name_json}\ndescription = {desc_json}\nmodel_reasoning_effort = \"{effort}\"\ndeveloper_instructions = '''\n{body}'''\n"
            ))
        }
    }
}

pub fn render_all_agent_defs(
    agent: AgentId,
    language: &str,
) -> Result<Vec<(String, String)>, String> {
    let ext = agent_def_extension(agent);
    let mut out = Vec::new();
    for src in load_embedded_agent_sources()? {
        let fname = format!("{}.{ext}", src.name);
        let rendered = render_agent_def(&src, agent, language)?;
        out.push((fname, rendered));
    }
    Ok(out)
}

/// 에이전트가 받는 정의 파일 이름 목록 (`extras.py:agent_def_names`).
pub fn agent_def_names(agent: AgentId) -> Result<Vec<String>, String> {
    let ext = agent_def_extension(agent);
    Ok(load_embedded_agent_sources()?
        .into_iter()
        .map(|s| format!("{}.{ext}", s.name))
        .collect())
}

/// 같은 이름의 비-clew 에이전트 정의 파일 목록 (`extras.py:agent_def_conflicts`).
pub fn agent_def_conflicts_at(home: &Path, agents: &[AgentId]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for &agent in agents {
        let folder = agent_defs_dir_at(home, agent);
        for name in agent_def_names(agent)? {
            let path = folder.join(name);
            if path.exists() && !is_clew_agent_def_file(&path) {
                found.push(path);
            }
        }
    }
    Ok(found)
}

/// 아직 생성되지 않은 에이전트 정의 파일 목록 (`extras.py:agent_def_missing`).
pub fn agent_def_missing_at(home: &Path, agents: &[AgentId]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for &agent in agents {
        let folder = agent_defs_dir_at(home, agent);
        for name in agent_def_names(agent)? {
            let path = folder.join(name);
            if !path.exists() {
                found.push(path);
            }
        }
    }
    Ok(found)
}
