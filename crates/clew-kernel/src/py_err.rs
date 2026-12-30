//! Python 호환 오류 문자열 형식기 (`json.JSONDecodeError` 및 `OSError`).

use std::io;
use std::path::Path;

use clew_contracts::serde_json;

/// Python `json.JSONDecodeError`와 동일한 `msg: line L column C (char P)` 형식을 만든다.
/// (`serde_json::Error::column()`은 UTF-8 바이트 열 위치이므로 해당 줄의 Unicode 스칼라 문자 수로 변환한다.)
pub fn format_python_json_decode_error(raw: &str, err: &serde_json::Error) -> String {
    let line = err.line().max(1);
    let byte_col = err.column().max(1);
    let mut char_col = 1usize;
    let mut char_pos = 0usize;
    for (idx, seg) in raw.split('\n').enumerate() {
        if idx + 1 < line {
            char_pos += seg.chars().count() + 1;
        } else {
            let byte_offset = byte_col.saturating_sub(1).min(seg.len());
            let valid_prefix = match std::str::from_utf8(&seg.as_bytes()[..byte_offset]) {
                Ok(s) => s,
                Err(utf8_err) => &seg[..utf8_err.valid_up_to()],
            };
            let chars_in_line = valid_prefix.chars().count();
            char_col = chars_in_line + 1;
            char_pos += chars_in_line;
            break;
        }
    }
    let s = err.to_string();
    let py_msg =
        if s.starts_with("key must be a string") || s.starts_with("EOF while parsing an object") {
            "Expecting property name enclosed in double quotes"
        } else if s.starts_with("expected `:`") {
            "Expecting ':' delimiter"
        } else if s.starts_with("expected `,`") {
            "Expecting ',' delimiter"
        } else if s.starts_with("EOF while parsing a string") {
            "Unterminated string starting at"
        } else if s.starts_with("trailing characters") {
            "Extra data"
        } else {
            "Expecting value"
        };
    format!("{py_msg}: line {line} column {char_col} (char {char_pos})")
}

/// Python `repr(str(path))`와 동일한 따옴표 · 역슬래시 이스케이프 표현을 돌려준다.
pub fn py_repr_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let use_double = raw.contains('\'') && !raw.contains('"');
    let quote = if use_double { '"' } else { '\'' };
    let mut out = String::with_capacity(raw.len() + 4);
    out.push(quote);
    for ch in raw.chars() {
        if ch == '\\' {
            out.push_str("\\\\");
        } else if ch == quote {
            out.push('\\');
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.push(quote);
    out
}

/// Python `OSError` 표준 문자열(`[Errno N] Message: '<path>'`)을 생성한다.
pub fn format_python_os_error(err: &io::Error, path: &Path) -> String {
    let quoted = py_repr_path(path);
    match err.kind() {
        io::ErrorKind::NotFound => format!("[Errno 2] No such file or directory: {quoted}"),
        io::ErrorKind::PermissionDenied => format!("[Errno 13] Permission denied: {quoted}"),
        io::ErrorKind::IsADirectory => {
            if cfg!(windows) {
                format!("[Errno 13] Permission denied: {quoted}")
            } else {
                format!("[Errno 21] Is a directory: {quoted}")
            }
        }
        io::ErrorKind::AlreadyExists => format!("[Errno 17] File exists: {quoted}"),
        io::ErrorKind::InvalidInput => format!("[Errno 22] Invalid argument: {quoted}"),
        _ => format!("{err}: {quoted}"),
    }
}
