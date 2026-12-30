//! `pending --show <id>` 제안 미리보기 렌더러 및 unified diff 생성기 (`clew/core/proposal.py:render_preview` 대응, V4-09).

use std::fmt;
use std::path::Path;

use clew_kernel::profile_repo::{read_head_blobs_batch_at, GitError, HeadBlobError};
use clew_kernel::rule_file::parse_rule;
use serde_json::Value;

use crate::cleanup::matches_rule_id_regex;

pub const MAX_PROPOSAL_TEXT_CHARS: usize = 4000;
const CORE_OVERRIDE_WARNING: &str = "! 경고: 본문에 제목(`#`) 줄 또는 \"핵심 규칙\" 문구가 있다. 핵심 규칙을 덮어쓰려는 내용인지 확인한다.";
const DIFF_CONTEXT_LINES: usize = 3;

#[derive(Debug)]
pub enum PreviewError {
    Value(String),
    Git(GitError),
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(msg) => f.write_str(msg),
            Self::Git(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PreviewError {}

fn has_disallowed_control_or_bidi(text: &str) -> bool {
    text.chars().any(|ch| {
        if matches!(ch, '\n' | '\t') {
            return false;
        }
        ch.is_control() || matches!(ch as u32, 0x202A..=0x202E | 0x2066..=0x2069)
    })
}

/// 제안 본문(`payload.text`) 검증 및 앞뒤 개행 정리 (`proposal.py:check_body`).
pub fn check_proposal_body(val: Option<&Value>) -> Result<String, PreviewError> {
    let Some(raw) = val.and_then(Value::as_str) else {
        return Err(PreviewError::Value("text 오류".to_string()));
    };
    if raw.trim().is_empty() {
        return Err(PreviewError::Value("text 오류".to_string()));
    }
    let normalized = raw.replace("\r\n", "\n");
    if normalized.chars().count() > MAX_PROPOSAL_TEXT_CHARS
        || has_disallowed_control_or_bidi(&normalized)
    {
        return Err(PreviewError::Value("text 오류".to_string()));
    }
    Ok(normalized.trim_matches('\n').to_string())
}

fn read_committed_rule_body(profile_root: &Path, rule_id: &str) -> Result<String, PreviewError> {
    let rel = format!("rules/{rule_id}.md");
    let blobs = match read_head_blobs_batch_at(profile_root, std::slice::from_ref(&rel)) {
        Ok(b) => b,
        Err(HeadBlobError::Git(_)) => {
            return Err(PreviewError::Value("규칙 없음".to_string()));
        }
        Err(HeadBlobError::Value(msg)) => return Err(PreviewError::Value(msg)),
    };
    let Some((_, raw_text)) = blobs.into_iter().next() else {
        return Err(PreviewError::Value("규칙 없음".to_string()));
    };
    match parse_rule(&raw_text) {
        Ok((_, body)) => Ok(body),
        Err(_) => Ok(raw_text
            .replace("\r\n", "\n")
            .trim_matches('\n')
            .to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize, usize, usize),
    Replace(usize, usize, usize, usize),
    Delete(usize, usize, usize, usize),
    Insert(usize, usize, usize, usize),
}

/// Python `difflib.SequenceMatcher(None, a, b).find_longest_match`와 동일한 최장 연속 일치 탐색.
fn find_longest_match(
    a: &[&str],
    alo: usize,
    ahi: usize,
    b: &[&str],
    blo: usize,
    bhi: usize,
) -> (usize, usize, usize) {
    let (mut best_i, mut best_j, mut best_size) = (alo, blo, 0usize);
    let mut j2len: Vec<usize> = vec![0; bhi + 1];
    for (i, &a_elem) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut new_j2len: Vec<usize> = vec![0; bhi + 1];
        for (j, &b_elem) in b.iter().enumerate().take(bhi).skip(blo) {
            if a_elem == b_elem {
                let k = j2len[j] + 1;
                new_j2len[j + 1] = k;
                if k > best_size {
                    best_i = i + 1 - k;
                    best_j = j + 1 - k;
                    best_size = k;
                }
            }
        }
        j2len = new_j2len;
    }
    (best_i, best_j, best_size)
}

fn collect_matching_blocks(
    a: &[&str],
    alo: usize,
    ahi: usize,
    b: &[&str],
    blo: usize,
    bhi: usize,
    out: &mut Vec<(usize, usize, usize)>,
) {
    let (i, j, k) = find_longest_match(a, alo, ahi, b, blo, bhi);
    if k == 0 {
        return;
    }
    if alo < i && blo < j {
        collect_matching_blocks(a, alo, i, b, blo, j, out);
    }
    out.push((i, j, k));
    if i + k < ahi && j + k < bhi {
        collect_matching_blocks(a, i + k, ahi, b, j + k, bhi, out);
    }
}

fn compute_opcodes(a: &[&str], b: &[&str]) -> Vec<DiffOp> {
    let mut blocks = Vec::new();
    collect_matching_blocks(a, 0, a.len(), b, 0, b.len(), &mut blocks);
    blocks.push((a.len(), b.len(), 0));

    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    for (ai, bj, size) in blocks {
        if i < ai && j < bj {
            ops.push(DiffOp::Replace(i, ai, j, bj));
        } else if i < ai {
            ops.push(DiffOp::Delete(i, ai, j, bj));
        } else if j < bj {
            ops.push(DiffOp::Insert(i, ai, j, bj));
        }
        if size > 0 {
            ops.push(DiffOp::Equal(ai, ai + size, bj, bj + size));
        }
        i = ai + size;
        j = bj + size;
    }
    ops
}

fn format_range_unified(start: usize, stop: usize) -> String {
    let length = stop.saturating_sub(start);
    let beginning = start + 1;
    if length == 1 {
        format!("{beginning}")
    } else if length == 0 {
        format!("{},0", beginning.saturating_sub(1))
    } else {
        format!("{beginning},{length}")
    }
}

fn op_bounds(op: DiffOp) -> (usize, usize, usize, usize) {
    match op {
        DiffOp::Equal(i1, i2, j1, j2)
        | DiffOp::Replace(i1, i2, j1, j2)
        | DiffOp::Delete(i1, i2, j1, j2)
        | DiffOp::Insert(i1, i2, j1, j2) => (i1, i2, j1, j2),
    }
}

/// Python `difflib.unified_diff(a, b, fromfile, tofile, lineterm="")`와 동일한 줄 목록을 만든다.
pub fn unified_diff_lines(a: &[&str], b: &[&str], from_file: &str, to_file: &str) -> Vec<String> {
    let mut codes = compute_opcodes(a, b);
    if codes.is_empty() || matches!(codes.as_slice(), [DiffOp::Equal(..)]) {
        return Vec::new();
    }
    let nn = DIFF_CONTEXT_LINES * 2;
    if let Some(DiffOp::Equal(i1, i2, j1, j2)) = codes.first().copied() {
        codes[0] = DiffOp::Equal(
            i1.max(i2.saturating_sub(DIFF_CONTEXT_LINES)),
            i2,
            j1.max(j2.saturating_sub(DIFF_CONTEXT_LINES)),
            j2,
        );
    }
    if let Some(DiffOp::Equal(i1, i2, j1, j2)) = codes.last().copied() {
        let last = codes.len() - 1;
        codes[last] = DiffOp::Equal(
            i1,
            i2.min(i1 + DIFF_CONTEXT_LINES),
            j1,
            j2.min(j1 + DIFF_CONTEXT_LINES),
        );
    }

    let mut groups: Vec<Vec<DiffOp>> = Vec::new();
    let mut current: Vec<DiffOp> = Vec::new();
    let total_ops = codes.len();
    for (idx, op) in codes.into_iter().enumerate() {
        if let DiffOp::Equal(i1, i2, j1, j2) = op {
            if idx > 0 && idx + 1 < total_ops && i2.saturating_sub(i1) > nn {
                current.push(DiffOp::Equal(
                    i1,
                    i2.min(i1 + DIFF_CONTEXT_LINES),
                    j1,
                    j2.min(j1 + DIFF_CONTEXT_LINES),
                ));
                groups.push(std::mem::take(&mut current));
                current.push(DiffOp::Equal(
                    i1.max(i2.saturating_sub(DIFF_CONTEXT_LINES)),
                    i2,
                    j1.max(j2.saturating_sub(DIFF_CONTEXT_LINES)),
                    j2,
                ));
                continue;
            }
        }
        current.push(op);
    }
    if !current.is_empty() && !matches!(current.as_slice(), [DiffOp::Equal(..)]) {
        groups.push(current);
    }

    if groups.is_empty() {
        return Vec::new();
    }

    let mut lines = vec![format!("--- {from_file}"), format!("+++ {to_file}")];
    for group in groups {
        let (first_i1, _, first_j1, _) = op_bounds(group[0]);
        let (_, last_i2, _, last_j2) = op_bounds(*group.last().unwrap());
        let file1_range = format_range_unified(first_i1, last_i2);
        let file2_range = format_range_unified(first_j1, last_j2);
        lines.push(format!("@@ -{file1_range} +{file2_range} @@"));
        for op in group {
            match op {
                DiffOp::Equal(i1, i2, _, _) => {
                    for line in &a[i1..i2] {
                        lines.push(format!(" {line}"));
                    }
                }
                DiffOp::Delete(i1, i2, _, _) => {
                    for line in &a[i1..i2] {
                        lines.push(format!("-{line}"));
                    }
                }
                DiffOp::Insert(_, _, j1, j2) => {
                    for line in &b[j1..j2] {
                        lines.push(format!("+{line}"));
                    }
                }
                DiffOp::Replace(i1, i2, j1, j2) => {
                    for line in &a[i1..i2] {
                        lines.push(format!("-{line}"));
                    }
                    for line in &b[j1..j2] {
                        lines.push(format!("+{line}"));
                    }
                }
            }
        }
    }
    lines
}

/// `payload`에서 제안 미리보기 문자열을 동적으로 렌더링한다 (`proposal.py:render_preview`).
pub fn render_preview_at(
    profile_root: &Path,
    payload: Option<&Value>,
) -> Result<String, PreviewError> {
    let Some(obj) = payload.and_then(Value::as_object) else {
        return Err(PreviewError::Value("op 오류".to_string()));
    };
    let Some(op) = obj.get("op").and_then(Value::as_str) else {
        return Err(PreviewError::Value("op 오류".to_string()));
    };
    if !matches!(op, "append" | "replace" | "remove") {
        return Err(PreviewError::Value("op 오류".to_string()));
    }
    let Some(target) = obj.get("target").and_then(Value::as_str) else {
        return Err(PreviewError::Value("target 오류".to_string()));
    };
    let Some(rule_id) = target
        .strip_prefix("rules/")
        .and_then(|s| s.strip_suffix(".md"))
        .filter(|id| matches_rule_id_regex(id))
    else {
        return Err(PreviewError::Value("target 오류".to_string()));
    };

    if op == "remove" {
        let old_body = read_committed_rule_body(profile_root, rule_id)?;
        let mut out = vec![format!("- 규칙 {rule_id} 삭제")];
        for line in old_body.split('\n') {
            out.push(format!("- {line}"));
        }
        return Ok(out.join("\n"));
    }

    let text = check_proposal_body(obj.get("text"))?;
    let lines: Vec<&str> = text.split('\n').collect();
    let warn =
        text.contains("핵심 규칙") || lines.iter().any(|line| line.trim_start().starts_with('#'));

    let shown = if op == "append" {
        let mut rows = vec![format!("+ 새 규칙 {rule_id}")];
        for line in &lines {
            rows.push(format!("+ {line}"));
        }
        rows
    } else {
        let old_body = read_committed_rule_body(profile_root, rule_id)?;
        let old_lines: Vec<&str> = old_body.split('\n').collect();
        let diff = unified_diff_lines(
            &old_lines,
            &lines,
            &format!("{target} (지금)"),
            &format!("{target} (제안)"),
        );
        if diff.is_empty() {
            vec!["(바뀌는 내용이 없다)".to_string()]
        } else {
            diff
        }
    };

    if warn {
        let mut with_warn = Vec::with_capacity(1 + shown.len());
        with_warn.push(CORE_OVERRIDE_WARNING.to_string());
        with_warn.extend(shown);
        Ok(with_warn.join("\n"))
    } else {
        Ok(shown.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_append_warning_and_unified_diff_identically_to_python() {
        let dir = std::env::temp_dir().join(format!("clew-queue-prev-{}", std::process::id()));
        let p = json!({
            "op": "append",
            "target": "rules/20261204T010000Z-aaaaaa.md",
            "text": "# 제목\n항상 검증한다."
        });
        let rendered = render_preview_at(&dir, Some(&p)).unwrap();
        assert!(rendered.starts_with("! 경고:"));
        assert!(rendered.contains("+ 새 규칙 20261204T010000Z-aaaaaa"));
        assert!(rendered.contains("+ 항상 검증한다."));

        let diff = unified_diff_lines(&["a", "b", "c"], &["a", "B", "c"], "old", "new");
        assert_eq!(
            diff,
            vec![
                "--- old",
                "+++ new",
                "@@ -1,3 +1,3 @@",
                " a",
                "-b",
                "+B",
                " c"
            ]
        );
    }
}
