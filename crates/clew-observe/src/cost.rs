//! `clew cost` 비용 집계: 프로젝트 규칙 비용, 스킬·에이전트 YAML/TOML `description` 추출 및 토큰 계산
//! (`clew/core/cost.py` · `clew/commands/cost.py` 대응, V4-04).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{agent_defs_dir_at, approved_rules_at, skills_dir_at};
use clew_contracts::AgentId;
use clew_kernel::atomic::{is_inside, is_link, strip_bom};
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::settings_edit::extract_toml_top_string;
use clew_kernel::tokens::estimate_tokens;
pub use clew_rules::{
    size_warnings, turn_costs, turn_costs_at, TurnCostError, TurnCostItem, FILE_LIMIT, WARN_BYTES,
};

const MAX_DESC_FILE_BYTES: u64 = 1_048_576;
const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRulesCost {
    pub count: usize,
    pub bytes: usize,
    pub tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescEntry {
    pub name: String,
    pub bytes: usize,
    pub tokens: usize,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDescriptionCost {
    pub agent: AgentId,
    pub skill_count: usize,
    pub skill_bytes: usize,
    pub skill_tokens: usize,
    pub agent_count: usize,
    pub agent_bytes: usize,
    pub agent_tokens: usize,
    pub skills: Vec<DescEntry>,
    pub agents: Vec<DescEntry>,
}

pub fn project_rules_cost_at(local_root: &Path, cwd: &Path) -> ProjectRulesCost {
    let rules = approved_rules_at(local_root, cwd).unwrap_or_default();
    let mut bytes = 0usize;
    let mut tokens = 0usize;
    for (_, text) in &rules {
        bytes += text.len();
        tokens += estimate_tokens(text);
    }
    ProjectRulesCost {
        count: rules.len(),
        bytes,
        tokens,
    }
}

pub fn project_rules_cost(cwd: &Path) -> ProjectRulesCost {
    project_rules_cost_at(&local_dir(), cwd)
}

fn read_text_safe(path: &Path) -> Option<String> {
    if is_link(path) || !path.is_file() {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_DESC_FILE_BYTES {
        return None;
    }
    let raw = fs::read(path).ok()?;
    let body = raw.strip_prefix(UTF8_BOM).unwrap_or(&raw);
    let text = String::from_utf8(body.to_vec()).ok()?;
    Some(strip_bom(&text).to_string())
}

fn is_yaml_key_line(line: &str) -> bool {
    let Some((before_colon, _)) = line.split_once(':') else {
        return false;
    };
    let trimmed_key = before_colon.trim_end_matches([' ', '\t']);
    !trimmed_key.is_empty()
        && trimmed_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn parse_block_scalar_header(raw: &str) -> Option<char> {
    let mut chars = raw.chars();
    let style = chars.next()?;
    if !matches!(style, '|' | '>') {
        return None;
    }
    let rest = chars.as_str();
    let indicator_end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    let indicator = &rest[..indicator_end];
    let tail = &rest[indicator_end..];
    if !tail.is_empty() && !tail.trim_start().starts_with('#') {
        return None;
    }
    let valid_ind = matches!(
        indicator.as_bytes(),
        [] | [b'+' | b'-']
            | [b'1'..=b'9']
            | [b'+' | b'-', b'1'..=b'9']
            | [b'1'..=b'9', b'+' | b'-']
    );
    valid_ind.then_some(style)
}

fn strip_inline_comment(value: &str) -> &str {
    match value.find(" #") {
        Some(idx) => value[..idx].trim_end(),
        None => value.trim_end(),
    }
}

fn parse_double_quoted(raw: &str) -> Option<String> {
    if !raw.starts_with('"') {
        return None;
    }
    let mut escaped = false;
    let mut end_byte = None;
    for (idx, ch) in raw.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            end_byte = Some(idx);
            break;
        }
    }
    let end = end_byte?;
    let tail = raw[end + 1..].trim();
    if !tail.is_empty() && !tail.starts_with('#') {
        return None;
    }
    serde_json::from_str::<String>(&raw[..=end]).ok()
}

fn parse_single_quoted(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix('\'')?;
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0usize;
    let mut out = String::new();
    while i < chars.len() {
        if chars[i] == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            let tail: String = chars[i + 1..].iter().collect();
            let tail_trimmed = tail.trim();
            if !tail_trimmed.is_empty() && !tail_trimmed.starts_with('#') {
                return None;
            }
            return Some(out);
        }
        out.push(chars[i]);
        i += 1;
    }
    None
}

fn fold_block_lines(lines: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            if !paragraph.is_empty() {
                parts.push(paragraph.join(" "));
                paragraph.clear();
            }
            parts.push(String::new());
        } else {
            paragraph.push(line.trim());
        }
    }
    if !paragraph.is_empty() {
        parts.push(paragraph.join(" "));
    }
    parts.join("\n").trim().to_string()
}

fn is_indented_or_blank(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with(' ') || line.starts_with('\t')
}

/// YAML frontmatter(`---` … `---`)에서 문자열 `description`을 추출한다 (`cost.py:_extract_yaml_description`).
pub fn extract_yaml_description(text: &str) -> Option<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return None;
    }
    let close = (1..lines.len()).find(|&i| matches!(lines[i].trim_end(), "---" | "..."))?;
    let head = &lines[1..close];

    let mut description: Option<String> = None;
    let mut idx = 0usize;
    while idx < head.len() {
        let line = head[idx];
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            idx += 1;
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') || !is_yaml_key_line(line) {
            return None;
        }
        let (key_part, rest_part) = line.split_once(':')?;
        let key = key_part.trim();
        let raw = rest_part.trim();
        idx += 1;

        if key != "description" {
            while idx < head.len() && is_indented_or_blank(head[idx]) {
                idx += 1;
            }
            continue;
        }

        if let Some(style) = parse_block_scalar_header(raw) {
            let mut block_lines = Vec::new();
            while idx < head.len() && is_indented_or_blank(head[idx]) {
                block_lines.push(head[idx]);
                idx += 1;
            }
            let min_indent = block_lines
                .iter()
                .filter(|b| !b.trim().is_empty())
                .map(|b| b.chars().take_while(|&c| c == ' ' || c == '\t').count())
                .min()?;
            let dedented: Vec<String> = block_lines
                .iter()
                .map(|b| b.chars().skip(min_indent).collect())
                .collect();
            let val = if style == '|' {
                dedented.join("\n").trim().to_string()
            } else {
                fold_block_lines(&dedented)
            };
            description = (!val.is_empty()).then_some(val);
        } else if raw.starts_with('"') {
            let mut joined = raw.to_string();
            while parse_double_quoted(&joined).is_none()
                && idx < head.len()
                && is_indented_or_blank(head[idx])
            {
                joined.push(' ');
                joined.push_str(head[idx].trim());
                idx += 1;
            }
            let parsed = parse_double_quoted(&joined)?;
            description = (!parsed.is_empty()).then_some(parsed);
        } else if raw.starts_with('\'') {
            let mut joined = raw.to_string();
            while parse_single_quoted(&joined).is_none()
                && idx < head.len()
                && is_indented_or_blank(head[idx])
            {
                joined.push(' ');
                joined.push_str(head[idx].trim());
                idx += 1;
            }
            let parsed = parse_single_quoted(&joined)?;
            description = (!parsed.is_empty()).then_some(parsed);
        } else if raw.is_empty() {
            let mut cont = Vec::new();
            while idx < head.len() && is_indented_or_blank(head[idx]) {
                let t = head[idx].trim();
                if !t.is_empty() {
                    cont.push(t);
                }
                idx += 1;
            }
            if cont.is_empty() || cont[0].starts_with("- ") || is_yaml_key_line(cont[0]) {
                return None;
            }
            description = Some(cont.join(" "));
        } else {
            if raw.starts_with(['[', '{', '&', '*', '!', '%', '@', '`']) {
                return None;
            }
            let mut parts = Vec::new();
            let first_clean = strip_inline_comment(raw);
            if !first_clean.is_empty() {
                parts.push(first_clean.to_string());
            }
            while idx < head.len() && is_indented_or_blank(head[idx]) {
                let t = head[idx].trim();
                if !t.is_empty() {
                    let clean = strip_inline_comment(t);
                    if !clean.is_empty() {
                        parts.push(clean.to_string());
                    }
                }
                idx += 1;
            }
            description = (!parts.is_empty()).then(|| parts.join(" "));
        }
    }

    description.filter(|d| !d.trim().is_empty())
}

pub fn extract_toml_description(text: &str) -> Option<String> {
    extract_toml_top_string(text, "description").filter(|s| !s.trim().is_empty())
}

fn make_desc_entry(name: String, description: &str, path: PathBuf) -> DescEntry {
    DescEntry {
        name,
        bytes: description.len(),
        tokens: estimate_tokens(description),
        path,
    }
}

fn sorted_dir_entries(dir: &Path) -> Vec<PathBuf> {
    if is_link(dir) || !dir.is_dir() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    entries
}

fn scan_skill_descriptions_at(home: &Path, agent: AgentId) -> Vec<DescEntry> {
    let skills_dir = skills_dir_at(home, agent);
    let mut items = Vec::new();
    for entry in sorted_dir_entries(&skills_dir) {
        let Some(name_os) = entry.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy();
        // V4-11: 스킬 루트 안의 정상 심볼릭 링크·정션 스킬 폴더도 집계한다 (깨진 링크·숨김 폴더·폴더 밖 SKILL.md 링크는 제외).
        if name.starts_with('.') || !entry.is_dir() {
            continue;
        }
        let skill_file = entry.join("SKILL.md");
        if !is_inside(&skill_file, &entry) {
            continue;
        }
        let Some(text) = read_text_safe(&skill_file) else {
            continue;
        };
        if let Some(desc) = extract_yaml_description(&text) {
            items.push(make_desc_entry(name.into_owned(), &desc, skill_file));
        }
    }
    items
}

fn scan_agent_descriptions_at(home: &Path, agent: AgentId) -> Vec<DescEntry> {
    let agents_dir = agent_defs_dir_at(home, agent);
    let mut items = Vec::new();
    for entry in sorted_dir_entries(&agents_dir) {
        let Some(ext) = entry.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let lower_ext = ext.to_ascii_lowercase();
        if lower_ext != "md" && lower_ext != "toml" {
            continue;
        }
        let Some(text) = read_text_safe(&entry) else {
            continue;
        };
        let desc = if lower_ext == "md" {
            extract_yaml_description(&text)
        } else {
            extract_toml_description(&text)
        };
        if let Some(desc) = desc {
            let stem = entry
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            items.push(make_desc_entry(stem, &desc, entry));
        }
    }
    items
}

pub fn skill_description_cost_at(home: &Path, agent: AgentId) -> AgentDescriptionCost {
    let skills = scan_skill_descriptions_at(home, agent);
    let agents = scan_agent_descriptions_at(home, agent);
    AgentDescriptionCost {
        agent,
        skill_count: skills.len(),
        skill_bytes: skills.iter().map(|i| i.bytes).sum(),
        skill_tokens: skills.iter().map(|i| i.tokens).sum(),
        agent_count: agents.len(),
        agent_bytes: agents.iter().map(|i| i.bytes).sum(),
        agent_tokens: agents.iter().map(|i| i.tokens).sum(),
        skills,
        agents,
    }
}

pub fn skill_description_cost(agent: AgentId) -> AgentDescriptionCost {
    skill_description_cost_at(&home_dir(), agent)
}

/// `clew/commands/cost.py:_format_warning_en`과 동일하게 크기 경고를 영문으로 변환한다.
pub fn format_size_warning_en(line: &str) -> String {
    if let Some(rest) = line.strip_prefix("경고: ") {
        if let Some((agent, after_agent)) = rest.split_once(" 관리 구간 ") {
            if let Some((bytes, _)) =
                after_agent.split_once("바이트가 18,000바이트(24,000의 75%)를 넘는다.")
            {
                if !bytes.is_empty() && bytes.bytes().all(|b| b.is_ascii_digit()) {
                    return format!(
                        "Warning: {agent} managed block is {bytes} bytes, exceeding 18,000 bytes (75% of 24,000). Clean up: /evolve or clew rollback"
                    );
                }
            }
        }
        if let Some((agent, after_agent)) = rest.split_once(" 파일 전체 ") {
            if let Some((bytes, _)) = after_agent.split_once("바이트가 24,000바이트를 넘는다.")
            {
                if !bytes.is_empty() && bytes.bytes().all(|b| b.is_ascii_digit()) {
                    return format!(
                        "Warning: {agent} full file is {bytes} bytes, exceeding 24,000 bytes. Content past the limit is not read."
                    );
                }
            }
        }
    }
    line.to_string()
}

#[cfg(test)]
#[path = "cost_tests.rs"]
mod tests;
