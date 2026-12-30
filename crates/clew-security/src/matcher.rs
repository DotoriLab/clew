//! 옵션 줄임(`--h[ard]`), 셸 적용 규칙, 선형 시간 글롭 매처, 프로그램 이름 정규화.

use std::borrow::Cow;

use clew_contracts::Shell;

/// 프로그램 토큰에서 경로와 Windows 실행 확장자(`.exe` · `.cmd` · `.bat` · `.com`)를 떼고 소문자로 바꾼다.
pub(crate) fn normalize_program_name(raw: &str) -> String {
    normalize_program_name_cow(raw).into_owned()
}

pub(crate) fn normalize_program_name_cow(raw: &str) -> Cow<'_, str> {
    if !raw.is_empty()
        && !raw
            .bytes()
            .any(|b| matches!(b, b'@' | b'/' | b'\\' | b'.') || b.is_ascii_uppercase())
    {
        return Cow::Borrowed(raw);
    }
    let trimmed = raw.trim_start_matches('@');
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let lower = leaf.to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            if !stem.is_empty() {
                return Cow::Owned(stem.to_string());
            }
        }
    }
    Cow::Owned(lower)
}

/// 정책 항목의 `shell` 필터가 현재 셸에 적용되는지 확인한다 (`posix`는 `clewsh`에도 적용).
pub(crate) fn shell_matches(allowed: &[Shell], current: Shell) -> bool {
    if allowed.is_empty() {
        return true;
    }
    match current {
        Shell::ClewSh => allowed
            .iter()
            .any(|s| matches!(s, Shell::Posix | Shell::ClewSh)),
        other => allowed.contains(&other),
    }
}

/// 명세 3.4 · 3.5절의 옵션 대소문자 규칙: `slash`나 `fold`가 참이거나 `shell`이 `powershell` · `cmd`뿐이면 대소문자를 가리지 않는다.
pub(crate) fn opts_case_insensitive(slash: bool, fold: bool, allowed_shells: &[Shell]) -> bool {
    slash
        || fold
        || (!allowed_shells.is_empty()
            && allowed_shells
                .iter()
                .all(|s| matches!(s, Shell::PowerShell | Shell::Cmd)))
}

/// PowerShell 전용 규칙인지 확인한다 (`--` 옵션 종료자가 없는 대상).
pub(crate) fn is_powershell_only(allowed_shells: &[Shell]) -> bool {
    !allowed_shells.is_empty() && allowed_shells.iter().all(|s| *s == Shell::PowerShell)
}

/// "붙인 값만" 표기(`/c:`, `--env-file=`)면 끝 글자를 뗀 옵션 이름을 돌려준다.
pub(crate) fn attached_only_stem(pattern: &str) -> Option<&str> {
    if pattern.starts_with('/') {
        pattern.strip_suffix(':')
    } else if pattern.starts_with('-') {
        pattern.strip_suffix('=')
    } else {
        None
    }
}

/// 단일 옵션 토큰이 정책 패턴(`"--h[ard]"`, `"/c:"`, `"--env-file="` 등)에 맞는지 확인한다.
pub(crate) fn opt_name_matches(pattern: &str, candidate: &str, case_insensitive: bool) -> bool {
    let (cand_head, has_attached) = if candidate.starts_with('/') {
        match candidate.split_once(':') {
            Some((h, _)) => (h, true),
            None => (candidate, false),
        }
    } else {
        match candidate.split_once('=') {
            Some((h, _)) => (h, true),
            None => (candidate, false),
        }
    };
    let pat_body = if let Some(stem) = attached_only_stem(pattern) {
        if !has_attached {
            return false;
        }
        stem
    } else {
        pattern
    };
    if let Some(open) = pat_body.find('[') {
        if let Some(close) = pat_body.strip_suffix(']') {
            let req = &pat_body[..open];
            let opt_tail = &close[open + 1..];
            let min_len = req.len();
            let max_len = req.len() + opt_tail.len();
            if cand_head.len() < min_len || cand_head.len() > max_len {
                return false;
            }
            let tail_len = cand_head.len() - min_len;
            if !cand_head.is_char_boundary(min_len) || !opt_tail.is_char_boundary(tail_len) {
                return false;
            }
            let (c_req, c_tail) = (&cand_head[..min_len], &cand_head[min_len..]);
            let p_tail = &opt_tail[..tail_len];
            return if case_insensitive {
                req.eq_ignore_ascii_case(c_req) && p_tail.eq_ignore_ascii_case(c_tail)
            } else {
                req == c_req && p_tail == c_tail
            };
        }
    }
    if case_insensitive {
        pat_body.eq_ignore_ascii_case(cand_head)
    } else {
        pat_body == cand_head
    }
}

pub(crate) fn opt_list_matches(
    patterns: &[String],
    candidate: &str,
    case_insensitive: bool,
) -> bool {
    patterns
        .iter()
        .any(|p| opt_name_matches(p, candidate, case_insensitive))
}

pub(crate) fn starts_with_ci(hay: &str, needle: &str) -> bool {
    hay.len() >= needle.len()
        && hay.as_bytes()[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

pub(crate) fn ends_with_ci(hay: &str, needle: &str) -> bool {
    hay.len() >= needle.len()
        && hay.as_bytes()[hay.len() - needle.len()..].eq_ignore_ascii_case(needle.as_bytes())
}

pub(crate) fn contains_ci(hay: &str, needle: &str) -> bool {
    !needle.is_empty()
        && hay.len() >= needle.len()
        && hay
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// `evidence`에는 명령 원문·내부 자리 표시·비밀 값을 넣지 않고 최대 80글자(코드포인트 수)만 담는다.
pub(crate) fn truncate_evidence(raw: &str) -> String {
    let replaced = if raw.contains("$__dyn__") {
        std::borrow::Cow::Owned(raw.replace("$__dyn__", "…"))
    } else {
        std::borrow::Cow::Borrowed(raw)
    };
    let cleaned: String = replaced
        .chars()
        .map(|c| {
            if c == crate::expand::DYN_PLACEHOLDER {
                '…'
            } else if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= 80 {
        trimmed.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

#[derive(Debug, Clone)]
pub(crate) enum GlobElem {
    Star,
    AnyChar,
    Lit(char),
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

/// 글롭 문자열을 소문자 기준 선형 시간 토큰 열로 컴파일한다.
/// 닫히지 않은 `[`는 리터럴 `'['`로 처리하여 `[[[[...` 입력에서도 제곱 시간이 되지 않게 한다.
pub(crate) fn compile_glob(pattern: &str) -> Vec<GlobElem> {
    if pattern.is_ascii() {
        let bytes = pattern.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'*' => {
                    if !matches!(out.last(), Some(GlobElem::Star)) {
                        out.push(GlobElem::Star);
                    }
                    i += 1;
                }
                b'?' => {
                    out.push(GlobElem::AnyChar);
                    i += 1;
                }
                b'[' => {
                    let chars: Vec<char> = bytes[i..]
                        .iter()
                        .map(|b| b.to_ascii_lowercase() as char)
                        .collect();
                    if let Some((elem, next_rel)) = parse_char_class(&chars, 0) {
                        out.push(elem);
                        i += next_rel;
                    } else {
                        out.push(GlobElem::Lit('['));
                        i += 1;
                    }
                }
                b => {
                    out.push(GlobElem::Lit(b.to_ascii_lowercase() as char));
                    i += 1;
                }
            }
        }
        return out;
    }
    let chars: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if !matches!(out.last(), Some(GlobElem::Star)) {
                    out.push(GlobElem::Star);
                }
                i += 1;
            }
            '?' => {
                out.push(GlobElem::AnyChar);
                i += 1;
            }
            '[' => {
                if let Some((elem, next_i)) = parse_char_class(&chars, i) {
                    out.push(elem);
                    i = next_i;
                } else {
                    out.push(GlobElem::Lit('['));
                    i += 1;
                }
            }
            ch => {
                out.push(GlobElem::Lit(ch));
                i += 1;
            }
        }
    }
    out
}

fn parse_char_class(chars: &[char], start: usize) -> Option<(GlobElem, usize)> {
    let mut i = start + 1;
    if i >= chars.len() {
        return None;
    }
    let negated = matches!(chars[i], '!' | '^');
    if negated {
        i += 1;
    }
    let first_pos = i;
    let mut close_pos = None;
    while i < chars.len() {
        if chars[i] == ']' && i > first_pos {
            close_pos = Some(i);
            break;
        }
        i += 1;
    }
    let close = close_pos?;
    let mut ranges = Vec::new();
    let mut k = first_pos;
    while k < close {
        let lo = chars[k];
        if k + 2 < close && chars[k + 1] == '-' {
            let hi = chars[k + 2];
            if lo <= hi {
                ranges.push((lo, hi));
            } else {
                ranges.push((hi, lo));
            }
            k += 3;
        } else {
            ranges.push((lo, lo));
            k += 1;
        }
    }
    Some((GlobElem::Class { negated, ranges }, close + 1))
}

fn elem_matches_char(elem: &GlobElem, ch: char) -> bool {
    match elem {
        GlobElem::Star => true,
        GlobElem::AnyChar => true,
        GlobElem::Lit(c) => *c == ch,
        GlobElem::Class { negated, ranges } => {
            let hit = ranges.iter().any(|&(lo, hi)| lo <= ch && ch <= hi);
            if *negated {
                !hit
            } else {
                hit
            }
        }
    }
}

/// 재귀 없는 two-pointer 글롭 매칭 (`compiled`가 소문자일 때 ASCII 텍스트는 힙 할당 없이 대소문자 무시 비교).
pub(crate) fn glob_matches(compiled: &[GlobElem], text: &str) -> bool {
    if text.is_ascii() {
        return glob_matches_ascii_ci(compiled, text.as_bytes());
    }
    let tchars: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None::<usize>, 0usize);

    while ti < tchars.len() {
        if pi < compiled.len() && matches!(compiled[pi], GlobElem::Star) {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if pi < compiled.len() && elem_matches_char(&compiled[pi], tchars[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < compiled.len() && matches!(compiled[pi], GlobElem::Star) {
        pi += 1;
    }
    pi == compiled.len()
}

fn glob_matches_ascii_ci(compiled: &[GlobElem], tbytes: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None::<usize>, 0usize);

    while ti < tbytes.len() {
        let ch = tbytes[ti].to_ascii_lowercase() as char;
        if pi < compiled.len() && matches!(compiled[pi], GlobElem::Star) {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if pi < compiled.len() && elem_matches_char(&compiled[pi], ch) {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < compiled.len() && matches!(compiled[pi], GlobElem::Star) {
        pi += 1;
    }
    pi == compiled.len()
}

#[inline]
pub(crate) fn is_grep_family(verb: &str) -> bool {
    matches!(verb, "grep" | "egrep" | "fgrep")
}

#[inline]
pub(crate) fn is_grep_or_rg(verb: &str) -> bool {
    is_grep_family(verb) || verb == "rg"
}

#[inline]
pub(crate) fn is_rg_glob_opt(verb: &str, opt_name: &str) -> bool {
    verb == "rg" && matches!(opt_name, "-g" | "--glob" | "--iglob")
}

#[inline]
pub(crate) fn is_ps_get_content(verb: &str) -> bool {
    matches!(verb, "gc" | "get-content")
}

#[inline]
pub(crate) fn is_ps_select_string(verb: &str) -> bool {
    matches!(verb, "sls" | "select-string")
}

#[inline]
pub(crate) fn is_cat_or_type(verb: &str) -> bool {
    matches!(verb, "cat" | "type")
}

#[inline]
pub(crate) fn is_ps_where_object(verb: &str) -> bool {
    verb == "?" || verb.eq_ignore_ascii_case("where") || verb.eq_ignore_ascii_case("where-object")
}

#[inline]
pub(crate) fn is_ps_foreach_object(verb: &str) -> bool {
    matches!(verb, "%" | "foreach" | "foreach-object")
}

#[inline]
pub(crate) fn is_ps_dir_listing(verb: &str) -> bool {
    matches!(verb, "gci" | "get-childitem" | "ls" | "dir")
}

#[inline]
pub(crate) fn is_ps_item_emitter(verb: &str, is_ps: bool) -> bool {
    matches!(verb, "gi" | "gci" | "get-item" | "get-childitem")
        || (is_ps && matches!(verb, "ls" | "dir"))
}

#[inline]
pub(crate) fn is_fd_verb(verb: &str) -> bool {
    matches!(verb, "fd" | "fdfind")
}
