//! `secrets.json`의 `values` 정규식 규칙과 사용자명(`users`)을 이용한 비밀 값 · 개인정보 스캔.

use std::sync::OnceLock;

use clew_contracts::{ValueFilter, ValueKind, ValueRule};
use regex::{Regex, RegexBuilder};

use crate::{policy, ValueHit};

pub(crate) struct CompiledValueRule {
    pub kind: ValueKind,
    pub regex: Regex,
    pub capture_groups: usize,
    pub before_not: Option<Regex>,
    pub after_not: Option<Regex>,
    pub filters: Vec<ValueFilter>,
}

const SAFE_FILE_EXTS: &[&str] = &[
    ".json", ".yaml", ".yml", ".toml", ".txt", ".md", ".pem", ".crt", ".key", ".pub", ".env",
    ".cfg", ".conf", ".ini", ".xml", ".py", ".js", ".ts", ".sh", ".ps1",
];

const PLACEHOLDER_PASSWORDS: &[&str] = &[
    "pass", "password", "passwd", "pw", "pwd", "secret", "token", "xxx",
];

const PLACEHOLDER_NAMES: &[&str] = &[
    "me", "you", "user", "username", "name", "public", "default", "runner",
];

const GENERIC_USERS: &[&str] = &[
    "me",
    "you",
    "user",
    "username",
    "name",
    "public",
    "default",
    "runner",
    "admin",
    "administrator",
    "root",
];

static COMPILED_VALUES: OnceLock<Vec<CompiledValueRule>> = OnceLock::new();

pub(crate) fn compiled_embedded_values() -> &'static [CompiledValueRule] {
    COMPILED_VALUES.get_or_init(|| {
        compile_value_rules(&policy().secrets.values)
            .expect("내장 secrets.json의 values 정규식 컴파일 실패")
    })
}

pub(crate) fn compile_value_rules(rules: &[ValueRule]) -> Result<Vec<CompiledValueRule>, String> {
    let mut out = Vec::with_capacity(rules.len());
    for rule in rules {
        let ci = rule.flags == "i";
        let regex = RegexBuilder::new(&rule.pattern)
            .case_insensitive(ci)
            .unicode(true)
            .build()
            .map_err(|e| format!("values.{}.pattern 컴파일 실패: {e}", rule.id))?;
        let capture_groups = regex.captures_len().saturating_sub(1);
        if capture_groups >= 3 {
            return Err(format!(
                "values.{}의 캡처 그룹 수가 3 이상임: {capture_groups}",
                rule.id
            ));
        }
        let before_not = compile_char_class(&rule.id, "before_not", &rule.before_not, ci)?;
        let after_not = compile_char_class(&rule.id, "after_not", &rule.after_not, ci)?;
        out.push(CompiledValueRule {
            kind: rule.kind,
            regex,
            capture_groups,
            before_not,
            after_not,
            filters: rule.filters.clone(),
        });
    }
    Ok(out)
}

fn compile_char_class(id: &str, field: &str, pat: &str, ci: bool) -> Result<Option<Regex>, String> {
    if pat.is_empty() {
        return Ok(None);
    }
    let anchored = format!("^(?:{pat})$");
    let re = RegexBuilder::new(&anchored)
        .case_insensitive(ci)
        .unicode(true)
        .build()
        .map_err(|e| format!("values.{id}.{field} 컴파일 실패: {e}"))?;
    Ok(Some(re))
}

pub(crate) fn scan_secrets_with_compiled(
    compiled: &[CompiledValueRule],
    text: &str,
    users: &[&str],
) -> Vec<ValueHit> {
    let valid_users: Vec<String> = build_valid_users(users);
    let mut hits = Vec::new();

    for (idx, line) in text.split('\n').enumerate() {
        let line_no = idx + 1;
        let mut seen_kinds_on_line: Vec<ValueKind> = Vec::new();

        for rule in compiled {
            if seen_kinds_on_line.contains(&rule.kind) {
                continue;
            }
            if line_matches_rule(line, rule) {
                seen_kinds_on_line.push(rule.kind);
                hits.push(ValueHit {
                    line: line_no,
                    kind: rule.kind,
                });
            }
        }

        if !valid_users.is_empty()
            && !seen_kinds_on_line.contains(&ValueKind::Username)
            && line_matches_username(line, &valid_users)
        {
            hits.push(ValueHit {
                line: line_no,
                kind: ValueKind::Username,
            });
        }
    }

    hits
}

fn line_matches_rule(line: &str, rule: &CompiledValueRule) -> bool {
    let mut pos = 0usize;
    let mut char_buf = [0u8; 4];

    while pos <= line.len() {
        let step_next_char = |start_byte: usize| -> usize {
            line[start_byte..]
                .chars()
                .next()
                .map_or(line.len() + 1, |c| start_byte + c.len_utf8())
        };

        if rule.capture_groups == 0 {
            let Some(m) = rule.regex.find_at(line, pos) else {
                break;
            };
            let (start, end) = (m.start(), m.end());
            if violates_boundary(line, start, end, rule, &mut char_buf) {
                // `before_not` · `after_not`에 걸리면 시작 + 1글자 경계부터 다시 찾는다 (명세 3.5절).
                pos = step_next_char(start);
                continue;
            }
            let whole = &line[start..end];
            if passes_all_filters(&rule.filters, rule.kind, "", whole, whole, line, end) {
                return true;
            }
            pos = if end > start {
                end
            } else {
                step_next_char(start)
            };
        } else {
            let Some(caps) = rule.regex.captures_at(line, pos) else {
                break;
            };
            let Some(m0) = caps.get(0) else { break };
            let (start, end) = (m0.start(), m0.end());
            if violates_boundary(line, start, end, rule, &mut char_buf) {
                pos = step_next_char(start);
                continue;
            }
            let whole = &line[start..end];
            let (key, val) = if rule.capture_groups == 1 {
                ("", caps.get(1).map_or("", |m| m.as_str()))
            } else {
                (
                    caps.get(1).map_or("", |m| m.as_str()),
                    caps.get(2).map_or("", |m| m.as_str()),
                )
            };
            if passes_all_filters(&rule.filters, rule.kind, key, val, whole, line, end) {
                return true;
            }
            pos = if end > start {
                end
            } else {
                step_next_char(start)
            };
        }
    }
    false
}

fn violates_boundary(
    line: &str,
    start: usize,
    end: usize,
    rule: &CompiledValueRule,
    buf: &mut [u8; 4],
) -> bool {
    if start > 0 {
        if let Some(ref bn) = rule.before_not {
            if let Some(prev_ch) = line[..start].chars().next_back() {
                if bn.is_match(prev_ch.encode_utf8(buf)) {
                    return true;
                }
            }
        }
    }
    if end < line.len() {
        if let Some(ref an) = rule.after_not {
            if let Some(next_ch) = line[end..].chars().next() {
                if an.is_match(next_ch.encode_utf8(buf)) {
                    return true;
                }
            }
        }
    }
    false
}

fn passes_all_filters(
    filters: &[ValueFilter],
    kind: ValueKind,
    key: &str,
    val: &str,
    whole: &str,
    line: &str,
    end: usize,
) -> bool {
    let (email_local, email_domain) = if kind == ValueKind::Email {
        whole.split_once('@').unwrap_or((whole, ""))
    } else {
        ("", "")
    };

    for filter in filters {
        let ok = match *filter {
            ValueFilter::NeedsDigitWithin(n) => val
                .chars()
                .position(|c| c.is_ascii_digit())
                .is_some_and(|idx| idx <= n),
            ValueFilter::SafeLocal => !matches!(
                email_local.to_ascii_lowercase().as_str(),
                "git" | "noreply" | "no-reply"
            ),
            ValueFilter::SafeDomain => !is_safe_email_domain(email_domain),
            ValueFilter::Noise => {
                !(email_local.chars().count() == 1 && email_domain.find('.') == Some(1))
            }
            ValueFilter::Matmul => !line[end..].starts_with('('),
            ValueFilter::Mixed => is_mixed_alnum(val),
            ValueFilter::SecretValue => is_secret_assign_value(key, val),
            ValueFilter::PlaceholderPassword => {
                !PLACEHOLDER_PASSWORDS
                    .iter()
                    .any(|p| val.eq_ignore_ascii_case(p))
                    && !val.starts_with(['$', '{', '%', '*'])
                    && !val.contains('…')
            }
            ValueFilter::PlaceholderName => !PLACEHOLDER_NAMES
                .iter()
                .any(|p| val.eq_ignore_ascii_case(p)),
        };
        if !ok {
            return false;
        }
    }
    true
}

fn is_mixed_alnum(val: &str) -> bool {
    val.bytes().any(|b| b.is_ascii_alphabetic()) && val.bytes().any(|b| b.is_ascii_digit())
}

fn is_secret_assign_value(key: &str, val: &str) -> bool {
    if val.starts_with(['$', '%']) {
        return false;
    }
    let low_val = val.to_ascii_lowercase();
    if val.contains('/') && SAFE_FILE_EXTS.iter().any(|ext| low_val.ends_with(ext)) {
        return false;
    }
    if !is_mixed_alnum(val) {
        return false;
    }
    val.chars().count() >= 16
        || (key.to_ascii_lowercase().starts_with("pass")
            && val.bytes().any(|b| b"!@#$%^&*".contains(&b)))
}

fn is_safe_email_domain(domain: &str) -> bool {
    let low = domain.to_ascii_lowercase();
    for reserved in [
        "example.com",
        "example.org",
        "example.net",
        "users.noreply.github.com",
    ] {
        if low == reserved
            || (low.len() > reserved.len()
                && low.ends_with(reserved)
                && low.as_bytes()[low.len() - reserved.len() - 1] == b'.')
        {
            return true;
        }
    }
    for tld in [
        ".example",
        ".invalid",
        ".test",
        ".local",
        ".localhost",
        ".json",
        ".yaml",
        ".yml",
        ".toml",
        ".lock",
    ] {
        if low.len() > tld.len() && low.ends_with(tld) {
            return true;
        }
    }
    // `2x.png` 같은 해상도 배율 이미지 파일 이름
    if let Some((stem, ext)) = low.split_once('.') {
        if matches!(ext, "png" | "jpg" | "jpeg" | "svg" | "webp") {
            if let Some(digits) = stem.strip_suffix('x') {
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                    return true;
                }
            }
        }
    }
    false
}

fn build_valid_users(users: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for &u in users {
        if u.chars().count() < 3 {
            continue;
        }
        if GENERIC_USERS.iter().any(|g| u.eq_ignore_ascii_case(g)) {
            continue;
        }
        let low = u.to_lowercase();
        if !out.contains(&low) {
            out.push(low);
        }
    }
    out
}

fn line_matches_username(line: &str, low_users: &[String]) -> bool {
    let low_line = line.to_lowercase();
    for user in low_users {
        let mut search_from = 0usize;
        while let Some(rel) = low_line[search_from..].find(user.as_str()) {
            let start = search_from + rel;
            let end = start + user.len();
            let before_ok = start == 0 || !low_line.as_bytes()[start - 1].is_ascii_alphanumeric();
            let after_ok =
                end >= low_line.len() || !low_line.as_bytes()[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return true;
            }
            search_from = low_line[start..]
                .chars()
                .next()
                .map_or(low_line.len(), |c| start + c.len_utf8());
            if search_from >= low_line.len() {
                break;
            }
        }
    }
    false
}
