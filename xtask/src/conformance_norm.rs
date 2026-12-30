use std::path::Path;

use serde_json::Value;

use crate::conformance::conformance_v6::{is_proof_record_entry, normalize_v6_tokens};

#[cfg(test)]
pub use crate::conformance_sandbox::parse_iso_utc;

/// 출력 정규화에 필요한 문맥(명명 경로 변형 목록 및 고정 시각).
#[derive(Debug, Clone)]
pub struct NormContext {
    named_variants: Vec<(String, String)>,
    pinned_now_prefixes: Vec<String>,
    pinned_compact_stamp: Option<String>,
}

impl NormContext {
    #[cfg(test)]
    pub fn new(home_dir: &Path, extra_homes: &[&Path], pinned_now: Option<&str>) -> Self {
        Self::with_named_roots(home_dir, extra_homes, &[], pinned_now)
    }

    pub fn with_named_roots(
        home_dir: &Path,
        extra_homes: &[&Path],
        named_roots: &[(&Path, &str)],
        pinned_now: Option<&str>,
    ) -> Self {
        let mut pairs: Vec<(String, String)> = Vec::new();
        for &(p, token) in named_roots {
            push_named_variants(&mut pairs, p, token);
        }
        for p in std::iter::once(home_dir).chain(extra_homes.iter().copied()) {
            push_named_variants(&mut pairs, p, "<HOME>");
        }
        // 긴 문자열부터 먼저 치환해야 하위 접두어만 먼저 잘리는 일이 없다.
        pairs.sort_by_key(|b| std::cmp::Reverse(b.0.len()));
        let mut deduped: Vec<(String, String)> = Vec::with_capacity(pairs.len());
        for (variant, token) in pairs {
            if !deduped.iter().any(|(v, _)| v == &variant) {
                deduped.push((variant, token));
            }
        }

        let mut pinned_now_prefixes = Vec::new();
        let mut pinned_compact_stamp = None;
        if let Some(raw) = pinned_now {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                pinned_now_prefixes.push(trimmed.to_string());
                let no_z = trimmed.trim_end_matches('Z').trim_end_matches('z');
                if !no_z.is_empty() {
                    pinned_now_prefixes.push(no_z.to_string());
                    pinned_now_prefixes.push(format!("{no_z}Z"));
                }
                let compact: String = trimmed.chars().filter(|c| *c != '-' && *c != ':').collect();
                if compact.len() == 16 && compact.ends_with('Z') {
                    pinned_compact_stamp = Some(compact);
                }
            }
        }
        pinned_now_prefixes.sort();
        pinned_now_prefixes.dedup();

        Self {
            named_variants: deduped,
            pinned_now_prefixes,
            pinned_compact_stamp,
        }
    }
}

pub fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

fn push_named_variants(out: &mut Vec<(String, String)>, path: &Path, token: &str) {
    let mut raw_list = Vec::new();
    let raw = strip_verbatim_prefix(&path.to_string_lossy());
    push_raw_variants(&mut raw_list, &raw);
    if let Ok(canon) = std::fs::canonicalize(path) {
        let stripped = strip_verbatim_prefix(&canon.to_string_lossy());
        push_raw_variants(&mut raw_list, &stripped);
    }
    for cand in raw_list {
        out.push((cand, token.to_string()));
    }
}

fn push_raw_variants(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return;
    }
    let slash = trimmed.replace('\\', "/");
    let back = trimmed.replace('/', "\\");
    let json_back = back.replace('\\', "\\\\");
    for cand in [json_back, back, slash] {
        if !cand.is_empty() {
            out.push(cand);
        }
    }
}

/// 5종 정규화(줄바꿈 · 임시 HOME · 경로 구분자 · 비고정 시각 · git 커밋 해시) 및 JSON 정규화.
pub fn normalize_output(text: &str, ctx: &NormContext) -> String {
    let lf = text.replace("\r\n", "\n");
    let trimmed = lf.trim();

    if (trimmed.starts_with('{') || trimmed.starts_with('[')) && !trimmed.contains('\n') {
        if let Ok(mut val) = serde_json::from_str::<Value>(trimmed) {
            normalize_json_value(&mut val, ctx);
            if let Ok(canon) = serde_json::to_string(&val) {
                let trailing = if lf.ends_with('\n') { "\n" } else { "" };
                return format!("{canon}{trailing}");
            }
        }
    }

    // 여러 줄 JSONL인지 확인한다.
    let lines: Vec<&str> = lf.split('\n').collect();
    let non_empty: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| !l.trim().is_empty())
        .collect();
    if non_empty.len() >= 2
        && non_empty
            .iter()
            .all(|l| l.trim_start().starts_with('{') && l.trim_end().ends_with('}'))
    {
        let mut parsed_lines = Vec::with_capacity(lines.len());
        let mut all_ok = true;
        for line in &lines {
            let t = line.trim();
            if t.is_empty() {
                parsed_lines.push(String::new());
                continue;
            }
            match serde_json::from_str::<Value>(t) {
                Ok(mut val) => {
                    normalize_json_value(&mut val, ctx);
                    match serde_json::to_string(&val) {
                        Ok(s) => parsed_lines.push(s),
                        Err(_) => {
                            all_ok = false;
                            break;
                        }
                    }
                }
                Err(_) => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok {
            return parsed_lines.join("\n");
        }
    }

    // 여러 줄 단일 JSON 객체/배열(`expect/files/*.json` 등) 처리.
    if (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'))
    {
        if let Ok(mut val) = serde_json::from_str::<Value>(trimmed) {
            normalize_json_value(&mut val, ctx);
            if let Ok(canon) = serde_json::to_string(&val) {
                let trailing = if lf.ends_with('\n') { "\n" } else { "" };
                return format!("{canon}{trailing}");
            }
        }
    }

    normalize_plain_string(&lf, ctx)
}

fn normalize_json_value(val: &mut Value, ctx: &NormContext) {
    match val {
        Value::String(s) => {
            *s = normalize_plain_string(s, ctx);
        }
        Value::Array(arr) => {
            for item in arr {
                normalize_json_value(item, ctx);
            }
        }
        Value::Object(map) => {
            // C3 D-04: 워크스페이스 통합 시 clew-ui의 serde_json/preserve_order(IndexMap)가
            // 활성화되더라도 정규화 JSON 키 순서가 항상 사전순으로 고정되게 정렬하고,
            // snapshots.json 등 경로 키와 32자리 16진수 salt 값도 결정론적으로 정규화한다.
            let sorted: std::collections::BTreeMap<String, Value> = std::mem::take(map)
                .into_iter()
                .map(|(k, mut v)| {
                    let norm_k = if is_proof_record_entry(&k, &v) {
                        "<PROOF_KEY_16HEX>".to_string()
                    } else {
                        normalize_plain_string(&k, ctx)
                    };
                    if norm_k == "salt" {
                        if let Value::String(s) = &mut v {
                            if s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                                *s = "<SALT_32HEX>".to_string();
                            }
                        }
                    } else if norm_k == "content_b64" {
                        if let Value::String(s) = &mut v {
                            if let Some(decoded) = decode_base64_utf8(s) {
                                *s = format!("<B64:{}>", normalize_plain_string(&decoded, ctx));
                            }
                        }
                    }
                    normalize_json_value(&mut v, ctx);
                    (norm_k, v)
                })
                .collect();
            map.extend(sorted);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn decode_base64_utf8(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.starts_with("<B64:") || !raw.len().is_multiple_of(4) {
        return None;
    }
    let b64_val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == bytes.len() / 4;
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return None;
            }
            break;
        }
        let c = b64_val(chunk[2])?;
        out.push((b << 4) | (c >> 2));
        if chunk[3] == b'=' {
            if !is_last {
                return None;
            }
            break;
        }
        let d = b64_val(chunk[3])?;
        out.push((c << 6) | d);
    }
    String::from_utf8(out).ok()
}

pub fn normalize_plain_string(input: &str, ctx: &NormContext) -> String {
    let mut s = input.replace("\r\n", "\n");
    for (variant, token) in &ctx.named_variants {
        s = replace_path_token(&s, variant, token);
    }
    s = s.replace('\\', "/");
    s = replace_path_token(
        &s,
        "C:/Windows/system32/cmd.exe",
        "C:/WINDOWS/system32/cmd.exe",
    );
    for stem in ["clew-hook", "clew-sh", "clew-ui", "clew"] {
        let win_bin = format!("<HOME>/.clew/bin/{stem}.exe");
        let norm_bin = format!("<HOME>/.clew/bin/{stem}");
        s = s.replace(&win_bin, &norm_bin);
    }
    s = normalize_fence_nonces(&s);
    s = normalize_v6_tokens(&s, ctx.pinned_compact_stamp.as_deref());
    s = normalize_timestamps(&s, &ctx.pinned_now_prefixes);
    s = normalize_git_hashes(&s);
    s
}

fn replace_path_token(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    if !cfg!(windows) {
        return haystack.replace(needle, replacement);
    }
    // Windows 경로는 대소문자를 구분하지 않고 매칭한다.
    let hay_lower = haystack.to_lowercase();
    let needle_lower = needle.to_lowercase();
    if hay_lower.len() != haystack.len() || needle_lower.len() != needle.len() {
        return haystack.replace(needle, replacement);
    }
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0usize;
    while let Some(rel_pos) = hay_lower[cursor..].find(&needle_lower) {
        let abs_pos = cursor + rel_pos;
        out.push_str(&haystack[cursor..abs_pos]);
        out.push_str(replacement);
        cursor = abs_pos + needle.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

/// `compact_handoff`의 무작위 8자리 hex 경계 표식(`<<<파일 시작 a1b2c3d4>>>` … `<<<파일 끝 a1b2c3d4>>>`) 정규화.
fn normalize_fence_nonces(input: &str) -> String {
    const START_PREFIX: &str = "<<<파일 시작 ";
    const END_PREFIX: &str = "<<<파일 끝 ";
    const SUFFIX: &str = ">>>";

    let Some(s_idx) = input.find(START_PREFIX) else {
        return input.to_string();
    };
    let nonce_start = s_idx + START_PREFIX.len();
    let Some(after_nonce) = input.get(nonce_start..nonce_start + 8) else {
        return input.to_string();
    };
    if !after_nonce
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return input.to_string();
    }
    if !input[nonce_start + 8..].starts_with(SUFFIX) {
        return input.to_string();
    }
    let start_marker = format!("{START_PREFIX}{after_nonce}{SUFFIX}");
    let end_marker = format!("{END_PREFIX}{after_nonce}{SUFFIX}");
    if !input.contains(&end_marker) {
        return input.to_string();
    }
    input
        .replace(&start_marker, "<<<파일 시작 <NONCE>>>>")
        .replace(&end_marker, "<<<파일 끝 <NONCE>>>>")
}

/// 비고정 ISO-8601 시각(`YYYY-MM-DDTHH:MM:SS...`) 및 `YYYY-MM-DD HH:MM(:SS)?` 시각을 `<TIMESTAMP>`로 바꾼다.
fn normalize_timestamps(input: &str, pinned_prefixes: &[String]) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(end) = match_timestamp_at(bytes, i) {
            let token = &input[i..end];
            let is_pinned = pinned_prefixes.iter().any(|p| token == p);
            if is_pinned {
                out.push_str(token);
            } else {
                out.push_str("<TIMESTAMP>");
            }
            i = end;
        } else {
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn match_timestamp_at(b: &[u8], start: usize) -> Option<usize> {
    // 최소 길이 `YYYY-MM-DD HH:MM` = 16바이트.
    if start + 16 > b.len() {
        return None;
    }
    if start > 0 && b[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    // YYYY-MM-DD
    if !(b[start..start + 4].iter().all(u8::is_ascii_digit)
        && b[start + 4] == b'-'
        && b[start + 5..start + 7].iter().all(u8::is_ascii_digit)
        && b[start + 7] == b'-'
        && b[start + 8..start + 10].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let sep = b[start + 10];
    if sep != b'T' && sep != b' ' {
        return None;
    }
    // HH:MM
    if !(b[start + 11..start + 13].iter().all(u8::is_ascii_digit)
        && b[start + 13] == b':'
        && b[start + 14..start + 16].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let mut cur = start + 16;
    // 선택 `:SS`
    if cur + 3 <= b.len() && b[cur] == b':' && b[cur + 1..cur + 3].iter().all(u8::is_ascii_digit) {
        cur += 3;
        // 선택 `.ffffff`
        if cur + 2 <= b.len() && b[cur] == b'.' && b[cur + 1].is_ascii_digit() {
            cur += 1;
            while cur < b.len() && b[cur].is_ascii_digit() {
                cur += 1;
            }
        }
    } else if sep == b'T' {
        return None;
    }
    // 선택 타임존(`Z` 또는 `+HH:MM` / `-HH:MM`)
    if cur < b.len() && (b[cur] == b'Z' || b[cur] == b'z') {
        cur += 1;
    } else if cur + 6 <= b.len()
        && (b[cur] == b'+' || b[cur] == b'-')
        && b[cur + 1..cur + 3].iter().all(u8::is_ascii_digit)
        && b[cur + 3] == b':'
        && b[cur + 4..cur + 6].iter().all(u8::is_ascii_digit)
    {
        cur += 6;
    }
    if cur < b.len() && b[cur].is_ascii_alphanumeric() {
        return None;
    }
    Some(cur)
}

/// 40자리 및 7자리 git 커밋 해시를 `<GIT_SHA>`로 정규화한다.
/// 8자리(`proj`), 12자리(`project_id`), 32자리(`salt`), 64자리(SHA-256), 순수 숫자(`1000000`), 영단어는 보존한다.
fn normalize_git_hashes(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if is_hex_boundary_before(bytes, i) {
            let mut j = i;
            while j < bytes.len() && is_lower_hex(bytes[j]) {
                j += 1;
            }
            let len = j - i;
            if (len == 40 || len == 7) && is_hex_boundary_after(bytes, j) {
                let slice = &bytes[i..j];
                let has_digit = slice.iter().any(u8::is_ascii_digit);
                let has_alpha = slice.iter().any(|c| matches!(c, b'a'..=b'f'));
                if len == 40 || (has_digit && has_alpha) {
                    out.push_str("<GIT_SHA>");
                    i = j;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'a'..=b'f')
}

fn is_hex_boundary_before(b: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = b[idx - 1];
    !prev.is_ascii_alphanumeric() && prev != b'-' && prev != b'_'
}

fn is_hex_boundary_after(b: &[u8], idx: usize) -> bool {
    if idx >= b.len() {
        return true;
    }
    let next = b[idx];
    !next.is_ascii_alphanumeric() && next != b'-' && next != b'_'
}
