//! 온디맨드 스킬 마크다운 섹션 슬라이서 (`clew/core/skill_slice.py` 대응, V4-04).
//! 펜스 코드 블록 안의 `#` 줄은 무시하고 1~3단계 헤딩 기준으로 목차(`--toc`)와 섹션(`--section`)을 뽑는다.

use std::fmt;
use std::path::{Path, PathBuf};

use clew_kernel::paths::skills_pool_dir;
use clew_kernel::tokens::estimate_tokens;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub level: usize,
    pub title: String,
    pub start_line: usize,
    pub end_line: usize,
    pub body: String,
    pub tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillSliceError {
    InvalidName(String),
    NotFound(String),
}

impl fmt::Display for SkillSliceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(msg) | Self::NotFound(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for SkillSliceError {}

fn normalize_lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Python `str.splitlines()`와 동일하게 `\r\n`, `\n`, `\r` 경계에서 줄을 나눈다.
fn split_lines_py(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// `^(#{1,3})\s+(.+?)\s*$` 정규식과 동일하게 1~3단계 마크다운 헤딩을 해석한다.
fn parse_heading_line(line: &str) -> Option<(usize, String)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if !(1..=3).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    let first_after = rest.chars().next()?;
    if !first_after.is_whitespace() {
        return None;
    }
    let title = rest.trim();
    if title.is_empty() {
        return None;
    }
    Some((hashes, title.to_string()))
}

pub fn parse_sections(text: &str) -> Vec<Section> {
    let lines = split_lines_py(text);
    let mut anchors: Vec<(usize, usize, String)> = Vec::new();
    let mut in_fence = false;

    for (idx, &line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some((level, title)) = parse_heading_line(line) {
            anchors.push((idx, level, title));
        }
    }

    if anchors.is_empty() {
        let normalized = normalize_lf(text);
        let body = normalized.trim();
        if body.is_empty() {
            return Vec::new();
        }
        return vec![Section {
            level: 1,
            title: "(전체)".to_string(),
            start_line: 1,
            end_line: lines.len().max(1),
            body: body.to_string(),
            tokens: estimate_tokens(body),
        }];
    }

    let mut sections = Vec::with_capacity(anchors.len());
    for (pos, (start, level, title)) in anchors.iter().enumerate() {
        let mut end = lines.len();
        for (next_start, next_level, _) in &anchors[pos + 1..] {
            if *next_level <= *level {
                end = *next_start;
                break;
            }
        }
        let body = lines[*start..end].join("\n").trim_end().to_string();
        let tokens = estimate_tokens(&body);
        sections.push(Section {
            level: *level,
            title: title.clone(),
            start_line: *start + 1,
            end_line: end,
            body,
            tokens,
        });
    }
    sections
}

pub fn resolve_skill_file(name: &str, pool: Option<&Path>) -> Result<PathBuf, SkillSliceError> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(SkillSliceError::InvalidName(format!(
            "잘못된 스킬 이름: {name}"
        )));
    }
    let default_pool;
    let root = match pool {
        Some(p) => p,
        None => {
            default_pool = skills_pool_dir();
            &default_pool
        }
    };
    let candidate = root.join(name).join("SKILL.md");
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(SkillSliceError::NotFound(format!(
            "공용 풀에서 스킬을 찾지 못했다: {name} ({})",
            candidate.display()
        )))
    }
}

pub fn format_toc(name: &str, text: &str) -> String {
    let normalized = normalize_lf(text);
    let sections = parse_sections(&normalized);
    let total = estimate_tokens(&normalized);
    let mut out = Vec::with_capacity(sections.len() + 1);
    out.push(format!(
        "{name}/SKILL.md (전체 약 {total} tok · 섹션 {}개)",
        sections.len()
    ));
    for sec in &sections {
        let indent = "  ".repeat(sec.level - 1);
        out.push(format!(
            "{indent}- L{}-L{} (~{} tok) {}",
            sec.start_line, sec.end_line, sec.tokens, sec.title
        ));
    }
    out.join("\n")
}

pub fn extract_sections(text: &str, query: &str) -> Vec<Section> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    parse_sections(text)
        .into_iter()
        .filter(|sec| sec.title.to_lowercase().contains(&needle))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Title\nIntro\n\n## First Section\nLine 1\n```md\n## Fake Heading Inside Fence\n```\nLine 2\n\n### Nested Sub\nDetail\n\n## Second Section\nTarget body\n";

    #[test]
    fn ignores_fenced_headings_builds_toc_and_extracts_sections() {
        let toc = format_toc("demo", SAMPLE);
        assert!(toc.contains("First Section"), "{toc}");
        assert!(toc.contains("Second Section"), "{toc}");
        assert!(!toc.contains("Fake Heading Inside Fence"), "{toc}");

        let hits = extract_sections(SAMPLE, "second");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].body.contains("Target body"));
        assert!(!hits[0].body.contains("Line 1"));

        assert!(matches!(
            resolve_skill_file("../secret", None),
            Err(SkillSliceError::InvalidName(_))
        ));

        let crlf_sample = SAMPLE.replace('\n', "\r\n");
        assert_eq!(format_toc("demo", &crlf_sample), toc);
    }
}
