//! 토큰 근사치 계산 도우미 (`clew/core/cost.py:estimate_tokens` 대응, V4-03).
//! 근사 규칙: ASCII 4자 = 1토큰(올림), 비-ASCII 1자 = 1토큰.

use crate::atomic::strip_bom;

const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";

/// 문자열의 토큰 근사치를 계산한다 (`ceil(ascii_chars / 4) + non_ascii_chars`).
pub fn estimate_tokens(text: &str) -> usize {
    let mut ascii_count = 0usize;
    let mut non_ascii_count = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_count += 1;
        } else {
            non_ascii_count += 1;
        }
    }
    ascii_count.div_ceil(4) + non_ascii_count
}

/// 바이트열(`utf-8-sig`, `errors="replace"` 대응)의 토큰 근사치를 계산한다.
pub fn estimate_tokens_bytes(data: &[u8]) -> usize {
    let body = data.strip_prefix(UTF8_BOM).unwrap_or(data);
    let decoded = String::from_utf8_lossy(body);
    estimate_tokens(strip_bom(&decoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_python_estimate_tokens_character_formula() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens(&"abcd".repeat(10)), 10);
        assert_eq!(estimate_tokens("a"), 1);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("가나다"), 3);
        assert_eq!(estimate_tokens("abcde가"), 3);

        assert_eq!(estimate_tokens_bytes(b""), 0);
        assert_eq!(estimate_tokens_bytes(b"\xef\xbb\xbfabcd"), 1);
        assert_eq!(
            estimate_tokens_bytes("\u{feff}가나다".as_bytes()),
            estimate_tokens("가나다")
        );
    }
}
