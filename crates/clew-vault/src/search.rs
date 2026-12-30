//! Obsidian 볼트(`orca.vault`) 순수 Rust 직접 훑기 검색 엔진 및 스니펫 생성기
//! (`clew/core/vault_search.py` · `clew/commands/vault.py` 대응, V6-05 · V6-09 SQLite 미사용 결정).

use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use clew_kernel::atomic::is_link;
use clew_kernel::paths::home_dir;
use clew_kernel::profile_repo::ProfileRepoError;
use clew_kernel::py_err::format_python_os_error;
use regex::Regex;

use crate::index::scan_vault_docs;
use crate::{resolve_vault_at, VaultResolveError};

pub use crate::index::{
    reindex, reindex_at, reindex_vault_at, ReindexReport, LEGACY_INDEX_FILENAMES,
};

pub const DEFAULT_SEARCH_LIMIT: usize = 10;
pub const SNIPPET_RADIUS_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub rel_path: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug)]
pub enum VaultSearchError {
    EmptyQuery,
    InvalidLimit(usize),
    Resolve(VaultResolveError),
    Io(String),
}

impl VaultSearchError {
    pub fn is_missing_profile(&self) -> bool {
        matches!(
            self,
            Self::Resolve(VaultResolveError::Io(ProfileRepoError::MissingFile(_)))
        )
    }

    /// `clew/commands/vault.py`와 동일한 CLI 오류 문구를 조립한다.
    pub fn format_cli_error(&self, action: &str) -> String {
        match self {
            Self::EmptyQuery => "검색 질의가 비어 있다.".to_string(),
            Self::Resolve(VaultResolveError::Io(ProfileRepoError::MissingFile(p))) => {
                let os_msg =
                    format_python_os_error(&std::io::Error::from(std::io::ErrorKind::NotFound), p);
                format!(
                    "vault {action} 실패: {os_msg} (profile이 없으면 `clew init`을 먼저 실행한다)"
                )
            }
            _ => format!("vault {action} 실패: {self}"),
        }
    }
}

impl fmt::Display for VaultSearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyQuery => f.write_str("검색 질의가 비어 있다."),
            Self::InvalidLimit(_) => f.write_str("limit은 1 이상이어야 한다."),
            Self::Resolve(err) => write!(f, "{err}"),
            Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for VaultSearchError {}

impl From<VaultResolveError> for VaultSearchError {
    fn from(value: VaultResolveError) -> Self {
        Self::Resolve(value)
    }
}

/// 볼트 루트 폴더가 심볼릭 링크 · 정션이 아니고 실제 폴더인지 검증한다 (`vault_search.py:_validate_vault_dir`).
pub fn validate_vault_dir(vault: &Path) -> Result<(), VaultSearchError> {
    if is_link(vault) {
        return Err(VaultSearchError::Resolve(VaultResolveError::Value(
            format!(
                "심볼릭 링크 · 정션인 볼트 폴더는 지원하지 않는다: {}",
                vault.display()
            ),
        )));
    }
    if !vault.is_dir() {
        return Err(VaultSearchError::Resolve(VaultResolveError::Value(
            format!("볼트 폴더가 없다: {}", vault.display()),
        )));
    }
    Ok(())
}

fn ansi_esc_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")
            .expect("valid ANSI escape regex")
    })
}

fn is_control_char(ch: char) -> bool {
    let code = ch as u32;
    code <= 0x1F || code == 0x7F
}

fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_ws = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

/// 스니펫에서 ANSI 이스케이프 · 제어 문자를 제거하고 공백을 정규화한다 (`vault_search.py:_clean_snippet`).
pub fn clean_snippet(text: &str) -> String {
    let no_ansi = ansi_esc_regex().replace_all(text, "");
    let ws_once = collapse_whitespace(&no_ansi);
    let no_ctrl: String = ws_once.chars().filter(|&c| !is_control_char(c)).collect();
    collapse_whitespace(&no_ctrl).trim().to_string()
}

fn is_short_ascii_alnum(term: &str) -> bool {
    (1..=2).contains(&term.len()) && term.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_ascii_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

struct PatternMatcher {
    re: Regex,
    left_word_boundary: bool,
    right_word_boundary: bool,
}

impl PatternMatcher {
    fn for_token(term: &str) -> Self {
        let boundary = is_short_ascii_alnum(term);
        let pattern = format!("(?i){}", regex::escape(term));
        let re = Regex::new(&pattern).expect("escaped literal regex must compile");
        Self {
            re,
            left_word_boundary: boundary,
            right_word_boundary: boundary,
        }
    }

    fn for_phrase(phrase: &str, tokens: &[&str]) -> Self {
        let left_word_boundary = tokens.first().copied().is_some_and(is_short_ascii_alnum);
        let right_word_boundary = tokens.last().copied().is_some_and(is_short_ascii_alnum);
        let pattern = format!("(?i){}", regex::escape(phrase));
        let re = Regex::new(&pattern).expect("escaped phrase regex must compile");
        Self {
            re,
            left_word_boundary,
            right_word_boundary,
        }
    }

    fn find_first(&self, text: &str) -> Option<(usize, usize)> {
        let bytes = text.as_bytes();
        for mat in self.re.find_iter(text) {
            let start = mat.start();
            let end = mat.end();
            if self.left_word_boundary && start > 0 && is_ascii_word_byte(bytes[start - 1]) {
                continue;
            }
            if self.right_word_boundary && end < bytes.len() && is_ascii_word_byte(bytes[end]) {
                continue;
            }
            return Some((start, end));
        }
        None
    }

    fn is_match(&self, text: &str) -> bool {
        self.find_first(text).is_some()
    }
}

fn make_snippet(
    title: &str,
    body: &str,
    token_matchers: &[PatternMatcher],
    phrase_matcher: Option<&PatternMatcher>,
    radius: usize,
) -> String {
    let cleaned_body = clean_snippet(body);
    let haystack = if cleaned_body.is_empty() {
        clean_snippet(title)
    } else {
        cleaned_body
    };
    if haystack.is_empty() {
        return String::new();
    }

    let mut best: Option<(usize, usize)> = None;
    for matcher in token_matchers.iter().chain(phrase_matcher) {
        if let Some((start, end)) = matcher.find_first(&haystack) {
            let len = end - start;
            let replace = match best {
                None => true,
                Some((b_start, b_end)) => {
                    start < b_start || (start == b_start && len > (b_end - b_start))
                }
            };
            if replace {
                best = Some((start, end));
            }
        }
    }

    let char_indices: Vec<(usize, char)> = haystack.char_indices().collect();
    let total_chars = char_indices.len();

    let Some((best_byte_start, best_byte_end)) = best else {
        let take_end = (radius * 2).min(total_chars);
        let end_byte = if take_end == total_chars {
            haystack.len()
        } else {
            char_indices[take_end].0
        };
        let suffix = if total_chars > radius * 2 { "..." } else { "" };
        return format!("{}{suffix}", &haystack[..end_byte]);
    };

    let byte_to_char = |byte_pos: usize| -> usize {
        if byte_pos >= haystack.len() {
            total_chars
        } else {
            char_indices
                .binary_search_by_key(&byte_pos, |&(idx, _)| idx)
                .unwrap_or(0)
        }
    };

    let best_char_start = byte_to_char(best_byte_start);
    let best_char_end = byte_to_char(best_byte_end);
    let start_char = best_char_start.saturating_sub(radius);
    let end_char = (best_char_end + radius).min(total_chars);

    let start_byte = char_indices[start_char].0;
    let end_byte = if end_char == total_chars {
        haystack.len()
    } else {
        char_indices[end_char].0
    };
    let prefix = if start_char > 0 { "..." } else { "" };
    let suffix = if end_char < total_chars { "..." } else { "" };
    let before = &haystack[start_byte..best_byte_start];
    let matched = &haystack[best_byte_start..best_byte_end];
    let after = &haystack[best_byte_end..end_byte];
    format!("{prefix}{before}[{matched}]{after}{suffix}")
}

/// 지정한 볼트 폴더를 직접 훑어 검색한다 (`vault_search.py:search` 대응).
/// NUL 제거·공백 제거 뒤 빈 문자열이면 빈 목록을 반환한다 (`limit < 1`이면 `InvalidLimit`).
pub fn search_in_vault(
    vault: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, VaultSearchError> {
    if limit < 1 {
        return Err(VaultSearchError::InvalidLimit(limit));
    }
    let no_nul = query.replace('\0', "");
    let cleaned = no_nul.trim();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    validate_vault_dir(vault)?;

    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let token_matchers: Vec<PatternMatcher> = tokens
        .iter()
        .map(|t| PatternMatcher::for_token(t))
        .collect();
    let phrase_norm = tokens.join(" ");
    let phrase_matcher =
        (tokens.len() >= 2).then(|| PatternMatcher::for_phrase(&phrase_norm, &tokens));

    let (docs, _skipped) = scan_vault_docs(vault);
    let mut scored = Vec::new();

    for doc in docs {
        let mut title_hits = 0usize;
        let mut body_hits = 0usize;
        let mut first_bucket = 2u8;
        let mut all_matched = true;

        for (idx, matcher) in token_matchers.iter().enumerate() {
            let in_title = matcher.is_match(&doc.title);
            let in_body = matcher.is_match(&doc.body);
            let in_path = !in_title && !in_body && matcher.is_match(&doc.rel_path);
            if !in_title && !in_body && !in_path {
                all_matched = false;
                break;
            }
            if in_title {
                title_hits += 1;
            }
            if in_body {
                body_hits += 1;
            }
            if idx == 0 {
                first_bucket = if in_title {
                    0
                } else if in_body {
                    1
                } else {
                    2
                };
            }
        }
        if !all_matched {
            continue;
        }

        let title_phrase_rank = match &phrase_matcher {
            Some(pm) if pm.is_match(&doc.title) => 0u8,
            _ => 1u8,
        };
        let body_phrase_rank = match &phrase_matcher {
            Some(pm) if pm.is_match(&doc.body) => 0u8,
            _ => 1u8,
        };
        let rank_key = (
            title_phrase_rank,
            usize::MAX - title_hits,
            first_bucket,
            body_phrase_rank,
            usize::MAX - body_hits,
        );
        scored.push((rank_key, doc));
    }

    scored.sort_by(|(rk_a, doc_a), (rk_b, doc_b)| {
        rk_a.cmp(rk_b)
            .then_with(|| doc_a.rel_path.cmp(&doc_b.rel_path))
    });

    let hits = scored
        .into_iter()
        .take(limit)
        .map(|(_, doc)| {
            let snippet = make_snippet(
                &doc.title,
                &doc.body,
                &token_matchers,
                phrase_matcher.as_ref(),
                SNIPPET_RADIUS_CHARS,
            );
            SearchHit {
                rel_path: doc.rel_path,
                title: doc.title,
                snippet,
            }
        })
        .collect();
    Ok(hits)
}

/// `home`의 `profile.json`(`orca.vault`)을 해석해 볼트를 직접 훑어 검색한다.
pub fn search_at(
    home: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, VaultSearchError> {
    if limit < 1 {
        return Err(VaultSearchError::InvalidLimit(limit));
    }
    let no_nul = query.replace('\0', "");
    if no_nul.trim().is_empty() {
        return Ok(Vec::new());
    }
    let vault = resolve_vault_at(home)?;
    search_in_vault(&vault, query, limit)
}

/// `clew vault search` CLI 진입용: 빈 질의면 즉시 `VaultSearchError::EmptyQuery`를 돌려준다.
pub fn search_cli_at(
    home: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, VaultSearchError> {
    let no_nul = query.replace('\0', "");
    let cleaned = no_nul.trim();
    if cleaned.is_empty() {
        return Err(VaultSearchError::EmptyQuery);
    }
    if limit < 1 {
        return Err(VaultSearchError::InvalidLimit(limit));
    }
    let vault = resolve_vault_at(home)?;
    search_in_vault(&vault, cleaned, limit)
}

pub fn search_vault(query: &str, limit: usize) -> Result<Vec<SearchHit>, VaultSearchError> {
    search_at(&home_dir(), query, limit)
}

pub fn search(query: &str, limit: usize) -> Result<Vec<SearchHit>, VaultSearchError> {
    search_vault(query, limit)
}

/// `clew/commands/vault.py:_search`와 동일한 표준 출력 문자열을 생성한다.
pub fn format_search_output(query: &str, hits: &[SearchHit]) -> String {
    let cleaned = query.replace('\0', "");
    let shown_query = cleaned.trim();
    if hits.is_empty() {
        return format!("검색 결과 없음: {shown_query}\n");
    }
    let mut out = String::new();
    for hit in hits {
        out.push_str(&format!("{}  {}\n", hit.rel_path, hit.title));
        if !hit.snippet.is_empty() {
            out.push_str(&format!("  {}\n", hit.snippet));
        }
    }
    out
}
