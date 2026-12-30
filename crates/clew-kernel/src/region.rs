//! 관리 구간(`<!-- BEGIN CLEW -->` … `<!-- END CLEW -->`) 읽기·쓰기 커널 (`clew/core/region.py` 대응, V4-03 · V5-04).
//! 마커는 선행 UTF-8 BOM 및 후행 공백·탭만 있는 단독 줄일 때만 경계로 인정하며, 사용자 영역 바이트와 원본 개행(LF/CRLF)을 보존한다.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use clew_contracts::{has_region_marker, REGION_BEGIN_MARKER, REGION_END_MARKER};

use crate::atomic::{check_writable, clew_backup_path, is_link, write_atomic_bytes};

pub const BEGIN_BYTES: &[u8] = REGION_BEGIN_MARKER.as_bytes();
pub const END_BYTES: &[u8] = REGION_END_MARKER.as_bytes();
const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegionError {
    BrokenMarkers {
        begin_count: usize,
        end_count: usize,
    },
    MarkerInBody,
    NonUtf8,
}

impl fmt::Display for RegionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BrokenMarkers {
                begin_count,
                end_count,
            } => write!(
                f,
                "관리 구간 마커가 깨졌다 (BEGIN {begin_count}개, END {end_count}개). 파일을 직접 고친다."
            ),
            Self::MarkerInBody => f.write_str("본문에 관리 구간 마커 문자열이 있다."),
            Self::NonUtf8 => {
                f.write_str("대상 파일이 UTF-8이 아니다. 섞어 쓰면 파일이 깨진다.")
            }
        }
    }
}

impl std::error::Error for RegionError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MarkerMatch {
    /// 마커 바이트(`<!-- ... -->`) 자체의 시작 오프셋 (`group(1).start`).
    marker_start: usize,
    /// 후행 공백·탭까지 포함한 매칭 끝 오프셋 (`match.end()`).
    match_end: usize,
}

pub fn has_marker(text: &str) -> bool {
    has_region_marker(text)
}

/// `(?m)^(?:\xef\xbb\xbf)?(<marker>)[ \t]*(?=\r?$)` 정규식과 바이트 단위로 동일하게 매칭한다.
fn scan_standalone_markers(data: &[u8], marker: &[u8]) -> Vec<MarkerMatch> {
    let mut matches = Vec::new();
    let mut line_start = 0usize;
    while line_start <= data.len() {
        let mut cursor = line_start;
        if data[cursor..].starts_with(UTF8_BOM) {
            cursor += UTF8_BOM.len();
        }
        if data[cursor..].starts_with(marker) {
            let marker_start = cursor;
            cursor += marker.len();
            while cursor < data.len() && matches!(data[cursor], b' ' | b'\t') {
                cursor += 1;
            }
            let at_line_end = cursor == data.len()
                || data[cursor] == b'\n'
                || (data[cursor] == b'\r'
                    && (cursor + 1 == data.len() || data[cursor + 1] == b'\n'));
            if at_line_end {
                matches.push(MarkerMatch {
                    marker_start,
                    match_end: cursor,
                });
            }
        }
        match data[line_start..].iter().position(|&b| b == b'\n') {
            Some(rel_nl) => line_start += rel_nl + 1,
            None => break,
        }
    }
    matches
}

fn find_region_inner(data: &[u8]) -> Result<Option<(MarkerMatch, MarkerMatch)>, RegionError> {
    let begins = scan_standalone_markers(data, BEGIN_BYTES);
    let ends = scan_standalone_markers(data, END_BYTES);
    if begins.is_empty() && ends.is_empty() {
        return Ok(None);
    }
    if begins.len() != 1 || ends.len() != 1 || begins[0].marker_start > ends[0].marker_start {
        return Err(RegionError::BrokenMarkers {
            begin_count: begins.len(),
            end_count: ends.len(),
        });
    }
    Ok(Some((begins[0], ends[0])))
}

/// 관리 구간 전체 바이트 범위 `(begin_marker_start, end_match_end)`를 찾는다 (`region.py:_find_region`).
pub fn find_region(data: &[u8]) -> Result<Option<(usize, usize)>, RegionError> {
    Ok(find_region_inner(data)?.map(|(b, e)| (b.marker_start, e.match_end)))
}

/// 마커 줄 사이의 본문 바이트(마지막 줄바꿈 포함)를 돌려준다 (`region.py:region_body`).
/// 구간이 없으면 `Ok(None)`, 깨진 마커는 `Err(RegionError)`.
pub fn region_body(data: &[u8]) -> Result<Option<&[u8]>, RegionError> {
    let Some((begin, end)) = find_region_inner(data)? else {
        return Ok(None);
    };
    let Some(rel_nl) = data[begin.marker_start..].iter().position(|&b| b == b'\n') else {
        return Err(RegionError::BrokenMarkers {
            begin_count: 1,
            end_count: 1,
        });
    };
    let body_start = begin.marker_start + rel_nl + 1;
    // END 줄 시작에 UTF-8 BOM이 붙은 비정상 케이스까지 제외해 본문 끝을 계산한다.
    let body_end = if end.marker_start >= UTF8_BOM.len()
        && &data[end.marker_start - UTF8_BOM.len()..end.marker_start] == UTF8_BOM
    {
        end.marker_start - UTF8_BOM.len()
    } else {
        end.marker_start
    };
    if body_start > body_end {
        return Err(RegionError::BrokenMarkers {
            begin_count: 1,
            end_count: 1,
        });
    }
    Ok(Some(&data[body_start..body_end]))
}

/// 파일에서 관리 구간 본문 바이트를 읽는다. 파일이 없으면 `Ok(None)`.
pub fn read_file_region_body(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let data = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    region_body(&data)
        .map(|opt| opt.map(<[u8]>::to_vec))
        .map_err(|err| format!("{}: {err}", path.display()))
}

/// `data`의 관리 구간을 `body`로 바꾸거나 파일 끝에 삽입한다 (`region.py:apply_region`, 바이트 보존 · LF/CRLF 유지).
pub fn apply_region(data: &[u8], body: &str) -> Result<Vec<u8>, RegionError> {
    if has_marker(body) {
        return Err(RegionError::MarkerInBody);
    }
    if std::str::from_utf8(data).is_err() {
        return Err(RegionError::NonUtf8);
    }
    let newline: &[u8] = if data.windows(2).any(|w| w == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let normalized = body.replace("\r\n", "\n");
    let trimmed = normalized.trim_matches('\n');

    let mut block = Vec::new();
    block.extend_from_slice(BEGIN_BYTES);
    for line in trimmed.as_bytes().split(|&b| b == b'\n') {
        block.extend_from_slice(newline);
        block.extend_from_slice(line);
    }
    block.extend_from_slice(newline);
    block.extend_from_slice(END_BYTES);

    if let Some((start, end)) = find_region(data)? {
        let mut out = Vec::with_capacity(start + block.len() + (data.len() - end));
        out.extend_from_slice(&data[..start]);
        out.extend_from_slice(&block);
        out.extend_from_slice(&data[end..]);
        return Ok(out);
    }

    if data.is_empty() || data == UTF8_BOM || data.ends_with(b"\n") {
        let mut out = Vec::with_capacity(data.len() + block.len() + newline.len());
        out.extend_from_slice(data);
        out.extend_from_slice(&block);
        out.extend_from_slice(newline);
        Ok(out)
    } else {
        let mut out = Vec::with_capacity(data.len() + newline.len() + block.len());
        out.extend_from_slice(data);
        out.extend_from_slice(newline);
        out.extend_from_slice(&block);
        Ok(out)
    }
}

/// `data`에서 관리 구간을 제거한다 (`region.py:remove_region`, 구간이 없으면 원본 그대로 반환).
pub fn remove_region(data: &[u8]) -> Result<Vec<u8>, RegionError> {
    let Some((start, end)) = find_region(data)? else {
        return Ok(data.to_vec());
    };
    let head = &data[..start];
    let tail = &data[end..];
    for nl in [&b"\r\n"[..], &b"\n"[..]] {
        if let Some(rest_tail) = tail.strip_prefix(nl) {
            let mut out = Vec::with_capacity(head.len() + rest_tail.len());
            out.extend_from_slice(head);
            out.extend_from_slice(rest_tail);
            return Ok(out);
        }
    }
    if tail.is_empty() {
        for nl in [&b"\r\n"[..], &b"\n"[..]] {
            if let Some(trimmed_head) = head.strip_suffix(nl) {
                return Ok(trimmed_head.to_vec());
            }
        }
    }
    let mut out = Vec::with_capacity(head.len() + tail.len());
    out.extend_from_slice(head);
    out.extend_from_slice(tail);
    Ok(out)
}

/// 파일의 관리 구간을 원자적으로 삽입·갱신한다. 바뀐 바이트가 있으면 `Ok(true)`.
pub fn write_region_file(
    path: &Path,
    body: &str,
    keep_initial_backup: bool,
) -> Result<bool, String> {
    check_writable(path).map_err(|e| e.to_string())?;
    let (existed, old) = match fs::read(path) {
        Ok(bytes) => (true, bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => (false, Vec::new()),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let new = apply_region(&old, body).map_err(|e| format!("{}: {e}", path.display()))?;
    if existed && new == old {
        return Ok(false);
    }
    write_atomic_bytes(path, &new, keep_initial_backup)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

/// 파일에서 관리 구간을 원자적으로 제거한다. 바뀐 바이트가 있으면 `Ok(true)`.
pub fn remove_region_file(path: &Path, keep_initial_backup: bool) -> Result<bool, String> {
    check_writable(path).map_err(|e| e.to_string())?;
    let old = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let new = remove_region(&old).map_err(|e| format!("{}: {e}", path.display()))?;
    if new == old {
        return Ok(false);
    }
    write_atomic_bytes(path, &new, keep_initial_backup)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

/// 관리 구간을 제거한 뒤 빈 파일로 남았고 `.clew-bak`이 관리 구간뿐이면(clew가 처음 만든 파일) 파일을 지운다 (`sync.py:delete_if_created`).
pub fn delete_if_created_by_region(path: &Path) -> io::Result<bool> {
    if is_link(path) || !path.is_file() {
        return Ok(false);
    }
    if !fs::read(path)?.is_empty() {
        return Ok(false);
    }
    let backup = clew_backup_path(path);
    if !backup.is_file() || is_link(&backup) {
        return Ok(false);
    }
    let saved = fs::read(&backup)?;
    if !saved.is_empty() && matches!(remove_region(&saved), Ok(rem) if rem.is_empty()) {
        fs::remove_file(path)?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_region_body_preserving_crlf_bom_and_ignoring_inline_mentions() {
        assert_eq!(region_body("본문만\n".as_bytes()), Ok(None));
        assert_eq!(
            region_body(b"see `<!-- BEGIN CLEW -->` and `<!-- END CLEW -->`\n"),
            Ok(None)
        );
        assert_eq!(
            region_body(b"x\n<!-- BEGIN CLEW -->\na\nb\n<!-- END CLEW -->\ny\n"),
            Ok(Some(&b"a\nb\n"[..]))
        );
        assert_eq!(
            region_body(b"<!-- BEGIN CLEW --> \t\r\na\r\n<!-- END CLEW -->  "),
            Ok(Some(&b"a\r\n"[..]))
        );
        assert_eq!(
            region_body(b"\xef\xbb\xbf<!-- BEGIN CLEW -->\n<!-- END CLEW -->\n"),
            Ok(Some(&b""[..]))
        );
        // CR 단독(`\r` 뒤에 `\n`이 아닌 글자)은 줄 끝이 아니므로 마커로 인정하지 않는다.
        assert_eq!(region_body(b"<!-- BEGIN CLEW -->\rx\n"), Ok(None));
    }

    #[test]
    fn rejects_broken_marker_combinations() {
        let b = b"<!-- BEGIN CLEW -->\n";
        let e = b"<!-- END CLEW -->\n";
        let cases: &[Vec<u8>] = &[
            b.to_vec(),
            e.to_vec(),
            [b.as_slice(), e.as_slice(), b.as_slice(), e.as_slice()].concat(),
            [e.as_slice(), b.as_slice()].concat(),
            [b.as_slice(), b.as_slice(), e.as_slice()].concat(),
        ];
        for sample in cases {
            assert!(
                matches!(region_body(sample), Err(RegionError::BrokenMarkers { .. })),
                "깨진 마커로 거부되어야 함: {:?}",
                String::from_utf8_lossy(sample)
            );
        }
    }
}
