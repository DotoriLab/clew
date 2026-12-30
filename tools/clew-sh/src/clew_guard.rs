//! `clew-security` 정본 판정 엔진과 전면 `sleep` 차단기를 연결하는 `clew-sh` 실행 전 가드.

use std::{borrow::Cow, ffi::OsString, path::Path, sync::OnceLock};

use clew_security::{Context, Decision, Shell, Verdict};

pub const SLEEP_DENY_SECONDS: f64 = 30.0;
const ASK_SUFFIX: &str = "사람이 확인해야 하는 명령입니다. 기본 셸 도구로 실행하세요.";

fn cached_home() -> Option<&'static str> {
    static HOME: OnceLock<Option<String>> = OnceLock::new();
    HOME.get_or_init(|| {
        std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .filter(|s| !s.is_empty())
    })
    .as_deref()
}

fn cached_temp() -> &'static str {
    static TEMP: OnceLock<String> = OnceLock::new();
    TEMP.get_or_init(|| std::env::temp_dir().to_string_lossy().into_owned())
}

fn build_context(shell: Shell, cwd: Option<&str>) -> Context<'_> {
    Context {
        shell,
        cwd,
        workspace: None,
        home: cached_home(),
        temp: Some(cached_temp()),
    }
}

fn extract_display_leaf(raw_path: &str) -> String {
    let t = raw_path
        .trim()
        .trim_matches(['\'', '"', '`'])
        .trim_end_matches(['/', '\\']);
    let leaf_raw = t.rsplit(['/', '\\']).next().unwrap_or("");
    let body = match leaf_raw.as_bytes() {
        [b, b':', ..] if b.is_ascii_alphabetic() => &leaf_raw[2..],
        _ => leaf_raw,
    };
    let leaf = body
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' ', '*', '?']);
    (if leaf.is_empty() { t } else { leaf }).to_string()
}

fn replace_ci_bak(s: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while !rest.is_empty() {
        if rest
            .get(..4)
            .is_some_and(|h| h.eq_ignore_ascii_case(".bak"))
        {
            out.push('_');
            rest = &rest[4..];
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

/// 경로가 비밀 파일 정책에 걸리면 표시용 파일 이름을 돌려준다.
pub fn secret_filename(raw_path: &str) -> Option<String> {
    clew_security::secret_path(raw_path).map(|_| extract_display_leaf(raw_path))
}

/// `*.bak*` 규칙에만 걸리는 백업 파일은 빼고 그 밖의 비밀 파일이면 이름을 돌려준다.
pub(crate) fn non_bak_only_secret(raw_path: &str) -> Option<String> {
    clew_security::secret_path(raw_path)?;
    let trimmed = raw_path.trim().trim_matches(['\'', '"', '`']);
    let (folder, leaf) = trimmed.split_at(trimmed.rfind(['/', '\\']).map_or(0, |p| p + 1));
    if let Some(pos) = leaf
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b".bak"))
    {
        let prefix = leaf.get(..pos).unwrap_or("");
        let stripped = format!("{folder}{prefix}");
        let replaced = format!("{folder}{}", replace_ci_bak(leaf));
        if (prefix.is_empty() || clew_security::secret_path(&stripped).is_none())
            && clew_security::secret_path(&replaced).is_none()
        {
            return None;
        }
    }
    Some(extract_display_leaf(raw_path))
}

/// 내장 파일 읽기·리다이렉션 경로가 비밀 파일이면 거부한다.
pub fn check_secret_path(path: &Path) -> Result<(), String> {
    let raw = path.to_string_lossy();
    clew_security::secret_path(&raw).map_or(Ok(()), |rule| {
        Err(format!(
            "[clew-guard:{rule}] 비밀 파일 읽기가 차단되었습니다. ({})",
            extract_display_leaf(&raw)
        ))
    })
}

/// 실행 전 셸 명령 문자열의 보안 정책과 전면 긴 `sleep`(>= 30초)을 함께 판정한다.
pub fn check_command(cmd: &str) -> Result<(), String> {
    check_secret_command(cmd)?;
    check_sleep_depth(cmd, 0)
}

/// 배경 세션 명령에 대해 긴 `sleep` 검사를 빼고 보안 정책만 판정한다.
pub fn check_secret_command(cmd: &str) -> Result<(), String> {
    decision_to_result(&clew_security::check_command(
        cmd,
        &build_context(Shell::ClewSh, None),
    ))
}

/// 외부 프로세스나 확장 후 내장 `rm` 실행 직전에 인자 배열과 `walks` 폴더 순회를 판정한다.
pub fn check_argv(program: &Path, args: &[OsString], cwd: &Path) -> Result<(), String> {
    let prog_cow = program.to_string_lossy();
    let arg_cows: Vec<Cow<'_, str>> = args.iter().map(|a| a.to_string_lossy()).collect();
    let mut argv: Vec<&str> = Vec::with_capacity(1 + arg_cows.len());
    argv.push(&prog_cow);
    argv.extend(arg_cows.iter().map(Cow::as_ref));
    let cwd_str = cwd.to_string_lossy();
    let decision = clew_security::check_argv(&argv, &build_context(Shell::ClewSh, Some(&cwd_str)));
    decision_to_result(&decision)?;
    crate::guard_walk::check_walks(&decision.walks)
}

/// `cmd.exe` 원문 실행 직전에 명령 문자열과 `walks` 폴더 순회를 판정한다.
pub fn check_cmd_raw(command: &str, cwd: &Path) -> Result<(), String> {
    let cwd_str = cwd.to_string_lossy();
    let decision =
        clew_security::check_command(command, &build_context(Shell::Cmd, Some(&cwd_str)));
    decision_to_result(&decision)?;
    crate::guard_walk::check_walks(&decision.walks)
}

/// 대화형 세션 표준 입력을 셸 명령과 REPL 코드 읽기로 판정한다.
pub fn check_secret_input(input: &str) -> Result<(), String> {
    decision_to_result(&clew_security::check_input(
        input,
        &build_context(Shell::Unknown, None),
    ))
}

fn decision_to_result(decision: &Decision) -> Result<(), String> {
    if matches!(decision.verdict, Verdict::Allow | Verdict::Warn) {
        return Ok(());
    }
    let mut parts: Vec<String> = decision
        .findings
        .iter()
        .filter(|f| f.verdict >= Verdict::Ask)
        .take(3)
        .map(|f| format!("[clew-guard:{}] {} ({})", f.rule, f.message, f.evidence))
        .collect();
    if parts.is_empty() {
        parts.push("[clew-guard:internal-error] 보안 정책에 의해 차단되었습니다. (unknown)".into());
    }
    let mut msg = parts.join(" ");
    if decision.verdict == Verdict::Ask {
        msg.push(' ');
        msg.push_str(ASK_SUFFIX);
    }
    Err(msg)
}

fn check_sleep_depth(cmd: &str, depth: u8) -> Result<(), String> {
    let b = cmd.as_bytes();
    let has_kw = b.windows(5).any(|w| w.eq_ignore_ascii_case(b"sleep"))
        || b.windows(7).any(|w| w.eq_ignore_ascii_case(b"timeout"));
    if depth >= 16 || !has_kw {
        return Ok(());
    }
    let mut heredoc_end: Option<String> = None;
    for raw_line in cmd.lines() {
        if let Some(ref delim) = heredoc_end {
            if raw_line.trim() == delim {
                heredoc_end = None;
            }
            continue;
        }
        let line = strip_unquoted_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        heredoc_end = find_heredoc_delim(line);
        for seg in split_sleep_segments(line) {
            let s = seg.trim().trim_matches(['(', ')']).trim();
            if s.is_empty() || (s.ends_with('&') && !s.ends_with("&&")) {
                continue;
            }
            let tokens = tokenize_sleep_seg(s);
            if let Some(secs) = detect_long_sleep(&tokens) {
                return Err(format!(
                    "[clew-guard:token-gate] 전면 대기 {secs:.0}초(>= 30초)가 차단되었습니다. `session` 도구나 짧은 분할 대기를 사용하세요."
                ));
            }
            check_wrapped_sleep(&tokens, depth)?;
        }
    }
    Ok(())
}

fn is_sleep_prefix(tok: &str, allow_sudo: bool) -> bool {
    let low = sleep_prog_name(tok).to_ascii_lowercase();
    matches!(
        low.as_str(),
        "time" | "command" | "exec" | "builtin" | "env" | "nice" | "nohup"
    ) || (allow_sudo && low == "sudo")
        || (tok.contains('=') && !tok.starts_with('-'))
}

fn check_wrapped_sleep(tokens: &[String], depth: u8) -> Result<(), String> {
    let i = tokens
        .iter()
        .position(|t| !is_sleep_prefix(t, true))
        .unwrap_or(tokens.len());
    let Some(prog_tok) = tokens.get(i) else {
        return Ok(());
    };
    let rest = &tokens[i + 1..];
    match sleep_prog_name(prog_tok).to_ascii_lowercase().as_str() {
        "bash" | "sh" | "zsh" | "dash" => {
            if let Some((k, _)) = rest.iter().enumerate().find(|(_, t)| {
                *t == "-c" || (t.starts_with('-') && !t.starts_with("--") && t[1..].contains('c'))
            }) {
                if let Some(inner) = rest.get(k + 1) {
                    check_sleep_depth(inner, depth + 1)?;
                }
            }
        }
        "powershell" | "pwsh" => {
            let mut k = 0;
            while let Some(arg) = rest.get(k) {
                let low = arg.to_ascii_lowercase();
                if matches!(low.as_str(), "-f" | "-file" | "/f" | "/file") {
                    return Ok(());
                }
                let vopts = [
                    "-ep",
                    "-executionpolicy",
                    "-w",
                    "-windowstyle",
                    "-con",
                    "-config",
                    "-configurationname",
                ];
                if vopts.contains(&low.as_str()) {
                    k += 2;
                    continue;
                }
                let Some(o) = low.strip_prefix('-').or_else(|| low.strip_prefix('/')) else {
                    return check_sleep_depth(&rest[k..].join(" "), depth + 1);
                };
                if !o.is_empty() && ("command".starts_with(o) || o == "cmd") {
                    return check_sleep_depth(&rest[k + 1..].join(" "), depth + 1);
                }
                k += 1;
            }
        }
        "cmd" => {
            if let Some((k, _)) = rest.iter().enumerate().find(|(_, t)| {
                let l = t.to_ascii_lowercase();
                matches!(l.as_str(), "/c" | "/k" | "/r") || l.starts_with("/d/c")
            }) {
                return check_sleep_depth(rest[k + 1..].join(" ").trim_matches('"'), depth + 1);
            }
        }
        "eval" | "iex" | "invoke-expression" | "watch" => {
            return check_sleep_depth(&rest.join(" "), depth + 1);
        }
        _ => {}
    }
    Ok(())
}

fn sleep_prog_name(word: &str) -> &str {
    let l = word
        .trim_matches(['\'', '"'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word);
    l.strip_suffix(".exe")
        .or_else(|| l.strip_suffix(".EXE"))
        .unwrap_or(l)
}

fn detect_long_sleep(tokens: &[String]) -> Option<f64> {
    let i = tokens.iter().position(|t| !is_sleep_prefix(t, false))?;
    let tail = &tokens[i + 1..];
    match sleep_prog_name(&tokens[i]).to_ascii_lowercase().as_str() {
        "sleep" => {
            let (cnt, sum) = tail
                .iter()
                .filter_map(|a| parse_sleep_seconds(a))
                .fold((0usize, 0.0), |(c, s), v| (c + 1, s + v));
            (cnt > 0 && sum >= SLEEP_DENY_SECONDS).then_some(sum)
        }
        "start-sleep" => {
            let mut j = 0;
            while let Some(arg) = tail.get(j) {
                let flag = arg.to_ascii_lowercase();
                let nxt = || tail.get(j + 1).and_then(|s| parse_sleep_seconds(s));
                let (cand, step) = match flag.as_str() {
                    "-s" | "-seconds" => (nxt(), 2),
                    "-m" | "-milliseconds" => (nxt().map(|v| v * 0.001), 2),
                    _ => (parse_sleep_seconds(&flag), 1),
                };
                if let Some(v) = cand.filter(|&v| v >= SLEEP_DENY_SECONDS) {
                    return Some(v);
                }
                j += step;
            }
            None
        }
        "timeout" => tail.windows(2).find_map(|p| {
            matches!(p[0].to_ascii_lowercase().as_str(), "/t" | "-t")
                .then(|| parse_sleep_seconds(&p[1]))
                .flatten()
                .filter(|&v| v >= SLEEP_DENY_SECONDS)
        }),
        _ => None,
    }
}

fn parse_sleep_seconds(token: &str) -> Option<f64> {
    let lower = token.trim().trim_matches(['\'', '"']).to_ascii_lowercase();
    if matches!(lower.as_str(), "inf" | "+inf" | "infinity" | "+infinity") {
        return Some(f64::INFINITY);
    }
    let (num, mult) = match lower.as_bytes().last().copied()? {
        b's' => (&lower[..lower.len() - 1], 1.0),
        b'm' => (&lower[..lower.len() - 1], 60.0),
        b'h' => (&lower[..lower.len() - 1], 3600.0),
        b'd' => (&lower[..lower.len() - 1], 86400.0),
        _ => (lower.as_str(), 1.0),
    };
    num.parse::<f64>()
        .ok()
        .filter(|v| !v.is_nan() && *v >= 0.0)
        .map(|v| v * mult)
}

fn strip_unquoted_comment(line: &str) -> &str {
    let (mut sq, mut dq, mut i, b) = (false, false, 0usize, line.as_bytes());
    while i < b.len() {
        if b[i] == b'\\' && !sq && i + 1 < b.len() {
            i += 2;
            continue;
        }
        sq ^= b[i] == b'\'' && !dq;
        dq ^= b[i] == b'"' && !sq;
        if b[i] == b'#' && !sq && !dq && (i == 0 || b[i - 1].is_ascii_whitespace()) {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn find_heredoc_delim(line: &str) -> Option<String> {
    let (mut sq, mut dq, mut arith, mut i, b) = (false, false, 0usize, 0usize, line.as_bytes());
    while i + 1 < b.len() {
        if b[i] == b'\\' && !sq {
            i += 2;
            continue;
        }
        sq ^= b[i] == b'\'' && !dq;
        dq ^= b[i] == b'"' && !sq;
        if !sq && !dq {
            let standalone_arith = arith == 0
                && b[i..].starts_with(b"((")
                && (i == 0 || matches!(b[i - 1], b' ' | b'\t' | b';' | b'&' | b'|' | b'('));
            if b[i..].starts_with(b"$((") || standalone_arith {
                arith += 2;
                i += if standalone_arith { 2 } else { 3 };
                continue;
            }
            if arith > 0 {
                arith = arith + usize::from(b[i] == b'(') - usize::from(b[i] == b')');
                i += 1;
                continue;
            }
            if b[i..].starts_with(b"<<<") {
                i += b[i..].iter().take_while(|&&c| c == b'<').count();
                continue;
            }
            if b[i..].starts_with(b"<<") {
                let r = line[i + 2..].trim_start();
                let r = r.strip_prefix('-').map_or(r, str::trim_start);
                let raw = r
                    .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '>' | '<'))
                    .next()
                    .unwrap_or("")
                    .trim_matches(['\'', '"', '\\']);
                return (!raw.is_empty()).then(|| raw.to_string());
            }
        }
        i += 1;
    }
    None
}

fn push_non_empty(out: &mut Vec<String>, cur: &mut String) {
    if !cur.trim().is_empty() {
        out.push(std::mem::take(cur));
    } else {
        cur.clear();
    }
}

fn split_sleep_segments(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut sq, mut dq) = (Vec::new(), String::new(), false, false);
    let (chars, mut i): (Vec<char>, usize) = (line.chars().collect(), 0);
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && !sq && i + 1 < chars.len() {
            cur.extend([c, chars[i + 1]]);
            i += 2;
            continue;
        }
        sq ^= c == '\'' && !dq;
        dq ^= c == '"' && !sq;
        if !sq
            && !dq
            && (matches!(c, ';' | '|' | '`' | '&') || (c == '$' && chars.get(i + 1) == Some(&'(')))
        {
            let dbl = matches!(c, '|' | '&') && chars.get(i + 1) == Some(&c);
            if c == '&' && !dbl {
                cur.push('&');
            }
            push_non_empty(&mut out, &mut cur);
            i += 1 + usize::from(dbl || c == '$');
            continue;
        }
        cur.push(c);
        i += 1;
    }
    push_non_empty(&mut out, &mut cur);
    out
}

fn tokenize_sleep_seg(seg: &str) -> Vec<String> {
    let (mut out, mut cur, mut sq, mut dq) = (Vec::new(), String::new(), false, false);
    let mut chars = seg.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && !sq {
            if let Some(n) = chars.next() {
                if !(dq && matches!(n, '"' | '\\')) {
                    cur.push(c);
                }
                cur.push(n);
            }
            continue;
        }
        let is_sep = c.is_whitespace() || matches!(c, '(' | ')' | '{' | '}' | '<' | '>');
        if (c == '\'' && !dq) || (c == '"' && !sq) {
            sq ^= c == '\'';
            dq ^= c == '"';
        } else if !sq && !dq && is_sep {
            push_non_empty(&mut out, &mut cur);
        } else {
            cur.push(c);
        }
    }
    push_non_empty(&mut out, &mut cur);
    out
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_basic;
#[cfg(test)]
mod tests_sec_a;
#[cfg(test)]
mod tests_sec_b;
#[cfg(test)]
mod tests_sec_c;
#[cfg(test)]
mod tests_v0_core;
#[cfg(test)]
mod tests_v0_review_a;
#[cfg(test)]
mod tests_v0_review_b;
#[cfg(test)]
mod tests_v1;
