//! 코드 문자열(`code_opts` · 인터프리터 인자)과 REPL 입력 안의 비밀 파일 접근 판정.
//! PowerShell `.NET` 호출 판정은 단일 정본 표(`dotnet.rs`)가 맡는다.

use clew_contracts::Policy;

use crate::expand::ExpandState;
use crate::secret_name::{check_secret_file_with_cwd, check_secret_glob, GlobSecretCheck};
use crate::syntax::Word;
use crate::wrap::EvalOut;

pub(crate) fn check_repl_code_secrets<'p>(
    policy: &'p Policy,
    text: &str,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let low = text.to_ascii_lowercase();
    if [
        "open(",
        "read(",
        "read_text(",
        "read_bytes(",
        "readfile",
        "readall",
        "readlines(",
    ]
    .iter()
    .any(|kw| low.contains(kw))
    {
        if let Some(hit) = find_quoted_secret_in_code(policy, text, state) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-code",
                "코드 안의 비밀 파일 읽기가 차단되었습니다.",
                &hit,
            );
        }
    }
}

pub(crate) fn check_code_word<'p>(
    policy: &'p Policy,
    word: &Word,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let name_cwd = state.name_cwd_fallback();
    for ew in state.expand_word_secret(policy, word) {
        let Some(code) = ew.to_secret_probe_string() else {
            continue;
        };
        let trimmed = code.trim();
        if !trimmed.is_empty()
            && !trimmed
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | '`' | '(' | ')'))
        {
            if state.is_renamed_secret(trimmed) {
                out.push_finding(
                    policy.secrets.verdict,
                    "secret-read",
                    "이름을 바꾼 비밀 파일 읽기가 차단되었습니다.",
                    trimmed,
                );
                return;
            }
            if let Some(hit) =
                check_secret_file_with_cwd(policy, trimmed, name_cwd, state.workspace_has_drive)
            {
                out.push_finding(
                    policy.secrets.verdict,
                    "secret-read",
                    "비밀 파일 읽기가 차단되었습니다.",
                    &hit,
                );
                return;
            }
            if let GlobSecretCheck::SecretOnly(ghit) = check_secret_glob(policy, trimmed) {
                out.push_finding(
                    policy.secrets.verdict,
                    "secret-read",
                    "비밀 파일 글롭 읽기가 차단되었습니다.",
                    &ghit,
                );
                return;
            }
        }
        if let Some(hit) = find_quoted_secret_in_code(policy, &code, state) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-code",
                "코드 인자 안의 비밀 파일 접근이 차단되었습니다.",
                &hit,
            );
            return;
        }
    }
}

pub(crate) fn check_code_quotes_in_word<'p>(
    policy: &'p Policy,
    word: &Word,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    for ew in state.expand_word_secret(policy, word) {
        if let Some(code) = ew.to_secret_probe_string() {
            if !code.contains(['\'', '"', '`']) {
                continue;
            }
            if let Some(hit) = find_quoted_secret_in_code(policy, &code, state) {
                out.push_finding(
                    policy.secrets.verdict,
                    "secret-code",
                    "코드 인자 안의 비밀 파일 접근이 차단되었습니다.",
                    &hit,
                );
                return;
            }
        }
    }
}

fn find_quoted_secret_in_code(policy: &Policy, code: &str, state: &ExpandState) -> Option<String> {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    let name_cwd = state.name_cwd_fallback();
    while i < bytes.len() {
        let q = bytes[i];
        if !matches!(q, b'\'' | b'"' | b'`') {
            i += 1;
            continue;
        }
        let is_triple = bytes.get(i + 1) == Some(&q) && bytes.get(i + 2) == Some(&q);
        i += if is_triple { 3 } else { 1 };
        let (mut token, mut closed) = (String::new(), false);
        while i < bytes.len() {
            if is_triple {
                if bytes[i] == q && bytes.get(i + 1) == Some(&q) && bytes.get(i + 2) == Some(&q) {
                    i += 3;
                    closed = true;
                    break;
                }
            } else if bytes[i] == q {
                i += 1;
                closed = true;
                break;
            }
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 1;
            }
            let ch = code[i..].chars().next().unwrap_or(' ');
            token.push(ch);
            i += ch.len_utf8();
        }
        let low = token.trim().to_ascii_lowercase();
        let is_expr_noise =
            low.ends_with(".env") && !low.starts_with('.') && low.contains([' ', '(', '=']);
        if closed && !token.is_empty() && !is_expr_noise {
            if let Some(hit) =
                check_secret_file_with_cwd(policy, &token, name_cwd, state.workspace_has_drive)
            {
                return Some(hit);
            }
        }
    }
    None
}
