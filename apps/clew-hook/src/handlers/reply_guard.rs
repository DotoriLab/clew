//! 선택 핸들러 5 (`reply_guard`): Claude `Stop` 훅에서 한국어 모드(`language == "ko"`)일 때
//! 마지막 어시스턴트 응답이 영어 위주면 한국어로 다시 작성하도록 차단한다.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use clew_agents::{HookInput, StopDecision};
use serde_json::Value;

pub const MIN_ENGLISH_WORDS: usize = 4;
pub const MAX_HANGUL_SHARE: f64 = 0.2;
pub const TAIL_BYTES: u64 = 4 * 1024 * 1024;
pub const REASON_QUOTE_CHARS: usize = 80;

const fn is_hangul_syllable(ch: char) -> bool {
    matches!(ch, '\u{AC00}'..='\u{D7A3}')
}

const fn is_ascii_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_fenced_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("```") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 3..];
        if let Some(close) = after_open.find("```") {
            out.push(' ');
            rest = &after_open[close + 3..];
        } else {
            out.push_str(&rest[open..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn replace_inline_code(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'`' && bytes[j] != b'\n' {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'`' {
                out.push(' ');
                i = j + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_blockquotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if line.trim_start().starts_with('>') {
            out.push(' ');
        } else {
            out.push_str(line);
        }
    }
    out
}

fn replace_markdown_links(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let bang = bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[');
        if bang || bytes[i] == b'[' {
            let open_bracket = if bang { i + 1 } else { i };
            if let Some(rel_close_b) = text[open_bracket + 1..].find(']') {
                let close_b = open_bracket + 1 + rel_close_b;
                if bytes.get(close_b + 1) == Some(&b'(') {
                    if let Some(rel_close_p) = text[close_b + 2..].find(')') {
                        let close_p = close_b + 2 + rel_close_p;
                        out.push(' ');
                        i = close_p + 1;
                        continue;
                    }
                }
            }
        }
        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        let tail = &text[i..];
        let scheme_len = if tail.starts_with("https://") {
            Some(8usize)
        } else if tail.starts_with("http://") {
            Some(7usize)
        } else {
            None
        };
        if let Some(slen) = scheme_len {
            let after_scheme = &tail[slen..];
            if let Some(first_ch) = after_scheme.chars().next() {
                if !first_ch.is_whitespace() {
                    let ws_rel = after_scheme
                        .find(char::is_whitespace)
                        .unwrap_or(after_scheme.len());
                    out.push(' ');
                    i += slen + ws_rel;
                    continue;
                }
            }
        }
        let ch = tail.chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn map_non_ws_tokens<F: Fn(&str) -> String>(text: &str, f: F) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap_or('\0');
        if ch.is_whitespace() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            let start = i;
            while i < text.len() {
                let c = text[i..].chars().next().unwrap_or('\0');
                if c.is_whitespace() {
                    break;
                }
                i += c.len_utf8();
            }
            out.push_str(&f(&text[start..i]));
        }
    }
    out
}

fn replace_paths_without_hangul(text: &str) -> String {
    map_non_ws_tokens(text, |tok| {
        if (tok.contains('/') || tok.contains('\\')) && !tok.chars().any(is_hangul_syllable) {
            " ".to_string()
        } else {
            tok.to_string()
        }
    })
}

fn valid_file_ext_end(bytes: &[u8], dot_idx: usize) -> Option<usize> {
    let mut j = dot_idx + 1;
    while j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
        j += 1;
    }
    let ext_len = j - (dot_idx + 1);
    if !(1..=5).contains(&ext_len) {
        return None;
    }
    if j < bytes.len() && is_ascii_word_byte(bytes[j]) {
        return None;
    }
    Some(j)
}

fn replace_file_names(text: &str) -> String {
    map_non_ws_tokens(text, |tok| {
        let bytes = tok.as_bytes();
        let mut out = String::with_capacity(tok.len());
        let mut cur = 0usize;
        while cur < bytes.len() {
            let mut chosen: Option<usize> = None;
            for idx in ((cur + 1)..bytes.len()).rev() {
                if bytes[idx] == b'.' {
                    if let Some(ext_end) = valid_file_ext_end(bytes, idx) {
                        chosen = Some(ext_end);
                        break;
                    }
                }
            }
            if let Some(ext_end) = chosen {
                out.push(' ');
                cur = ext_end;
            } else {
                out.push_str(&tok[cur..]);
                break;
            }
        }
        out
    })
}

fn replace_issue_refs(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'#' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            out.push(' ');
            i = j;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn strip_allowed(text: &str) -> String {
    let s = replace_fenced_blocks(text);
    let s = replace_inline_code(&s);
    let s = replace_blockquotes(&s);
    let s = replace_markdown_links(&s);
    let s = replace_urls(&s);
    let s = replace_paths_without_hangul(&s);
    let s = replace_file_names(&s);
    replace_issue_refs(&s)
}

pub fn is_mostly_english(text: &str) -> bool {
    let prose = strip_allowed(text);
    let bytes = prose.as_bytes();
    let mut word_count = 0usize;
    let mut latin_letters = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if is_ascii_word_byte(bytes[i]) {
            let start = i;
            let mut all_alpha = true;
            while i < bytes.len() && is_ascii_word_byte(bytes[i]) {
                if !bytes[i].is_ascii_alphabetic() {
                    all_alpha = false;
                }
                i += 1;
            }
            let len = i - start;
            if all_alpha && len >= 2 {
                word_count += 1;
                latin_letters += len;
            }
        } else {
            i += 1;
        }
    }
    if word_count < MIN_ENGLISH_WORDS {
        return false;
    }
    let hangul = prose.chars().filter(|&c| is_hangul_syllable(c)).count();
    (hangul as f64) / ((hangul + latin_letters) as f64) < MAX_HANGUL_SHARE
}

fn is_truthy(val: Option<&Value>) -> bool {
    match val {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => {
            n.as_i64() != Some(0) && n.as_u64() != Some(0) && n.as_f64() != Some(0.0)
        }
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn is_user_prompt(entry: &serde_json::Map<String, Value>) -> bool {
    if entry.get("type").and_then(Value::as_str) != Some("user")
        || is_truthy(entry.get("isMeta"))
        || is_truthy(entry.get("isSidechain"))
    {
        return false;
    }
    let content = entry
        .get("message")
        .and_then(Value::as_object)
        .and_then(|m| m.get("content"));
    match content {
        Some(Value::String(_)) => true,
        Some(Value::Array(arr)) => arr.iter().any(|item| {
            item.as_object()
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str)
                == Some("text")
        }),
        _ => false,
    }
}

fn is_turn_boundary(entry: &serde_json::Map<String, Value>) -> bool {
    if is_user_prompt(entry) {
        return true;
    }
    let entry_type = entry.get("type").and_then(Value::as_str);
    if entry_type == Some("attachment")
        && entry
            .get("attachment")
            .and_then(Value::as_object)
            .and_then(|a| a.get("type"))
            .and_then(Value::as_str)
            == Some("queued_command")
    {
        return true;
    }
    entry_type == Some("system")
        && entry.get("subtype").and_then(Value::as_str) == Some("stop_hook_summary")
}

pub fn current_turn_texts(lines: &[String]) -> Vec<String> {
    let mut entries = Vec::new();
    for line in lines {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(line) {
            entries.push(obj);
        }
    }
    let start = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| is_turn_boundary(e))
        .map(|(idx, _)| idx + 1)
        .max()
        .unwrap_or(0);

    let mut texts = Vec::new();
    for entry in &entries[start..] {
        if entry.get("type").and_then(Value::as_str) != Some("assistant")
            || is_truthy(entry.get("isSidechain"))
        {
            continue;
        }
        let Some(arr) = entry
            .get("message")
            .and_then(Value::as_object)
            .and_then(|m| m.get("content"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for part in arr {
            let Some(obj) = part.as_object() else {
                continue;
            };
            if obj.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(t) = obj.get("text").and_then(Value::as_str) {
                    if !t.is_empty() {
                        texts.push(t.to_string());
                    }
                }
            }
        }
    }
    texts
}

pub fn read_tail_lines(path: &Path, max_bytes: u64) -> io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(size.saturating_sub(max_bytes)))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    Ok(text.split('\n').map(str::to_owned).collect())
}

fn is_orca_bot_cwd(cwd: Option<&str>) -> bool {
    let Some(raw) = cwd else { return false };
    raw.replace('\\', "/")
        .to_ascii_lowercase()
        .contains("/.orca/bots/")
}

pub fn decide_from_lines(input: &HookInput, lines: &[String]) -> StopDecision {
    if input.stop_hook_active || is_orca_bot_cwd(input.cwd.as_deref()) {
        return StopDecision::Allow;
    }
    let texts = current_turn_texts(lines);
    let Some(answer) = texts.last() else {
        return StopDecision::Allow;
    };
    if !is_mostly_english(answer) {
        return StopDecision::Allow;
    }
    let quote: String = answer.trim().chars().take(REASON_QUOTE_CHARS).collect();
    StopDecision::Block {
        reason: format!(
            "이번 턴의 마지막 답이 영어였다. 사과 1줄을 쓰고, 그 답을 한국어로 다시 써라. 코드·명령·파일 이름·인용한 공개 글(이슈·PR 원문)은 영어 그대로 둔다. 영어였던 글의 시작: \"{quote}\""
        ),
        system_message: None,
    }
}

pub fn check(input: &HookInput) -> io::Result<StopDecision> {
    if !input.is_object {
        return Ok(StopDecision::Allow);
    }
    let Some(transcript) = input.transcript_path.as_deref() else {
        return Ok(StopDecision::Allow);
    };
    let lines = read_tail_lines(Path::new(transcript), TAIL_BYTES)?;
    Ok(decide_from_lines(input, &lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_allowed_constructs_and_detects_english_vs_korean_prose() {
        assert!(is_mostly_english(
            "Now the robot is visible. Run the script again for the remaining robots."
        ));
        assert!(!is_mostly_english(
            "확인/검토 결과 `git status --short`와 [PR #12](https://example.com/p) (notes.md) 모두 정상이다.\n```\nrun the script again for all robots\n```"
        ));
        assert!(!is_mostly_english(
            "> Quoted English sentence from an external GitHub issue.\n확인했습니다."
        ));
    }
}
