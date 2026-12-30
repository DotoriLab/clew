//! `token_gate` 셸 명령(`sleep` 합산 · 워커 `--model`) 및 금지 모델 경계 스캐너.

use clew_contracts::Shell;

const DENY_MODELS: &[&str] = &["fable"];
pub const SLEEP_DENY_SECONDS: f64 = 30.0;

const SHELLS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "dash",
    "ksh",
    "pwsh",
    "powershell",
    "cmd",
];
const WRAPPERS: &[&str] = &[
    "time", "nohup", "command", "exec", "builtin", "sudo", "env", "nice",
];
const KEYWORDS: &[&str] = &[
    "!", "{", "then", "do", "else", "if", "elif", "while", "until",
];

pub fn scan_command(shell: Shell, command: &str, depth: usize) -> (f64, Vec<String>) {
    let mut seconds = 0.0;
    let mut models = Vec::new();
    for (raw_words, background) in clew_security::split_shell_commands(shell, command) {
        let (words, limit) = strip_prefix(&raw_words);
        let Some(first) = words.first() else {
            continue;
        };
        let leaf = first.rsplit(['/', '\\']).next().unwrap_or("");
        let low_leaf = leaf.to_lowercase();
        let name = low_leaf.strip_suffix(".exe").unwrap_or(&low_leaf);
        let args = &words[1..];

        if SHELLS.contains(&name) && depth < 5 {
            if let Some(inner) = shell_inner(args) {
                let inner_shell = match name {
                    "pwsh" | "powershell" => Shell::PowerShell,
                    "cmd" => Shell::Cmd,
                    _ => Shell::Posix,
                };
                let (inner_secs, inner_models) = scan_command(inner_shell, &inner, depth + 1);
                if !background {
                    seconds += inner_secs.min(limit);
                }
                models.extend(inner_models);
                continue;
            }
        }
        if !background && matches!(name, "sleep" | "start-sleep") {
            seconds += sleep_seconds(args).min(limit);
        } else if !background
            && name == "timeout"
            && args.len() > 1
            && args[0].eq_ignore_ascii_case("/t")
        {
            seconds += to_seconds(&args[1]).unwrap_or(0.0);
        } else if name.starts_with("orca")
            && args.iter().any(|a| a.eq_ignore_ascii_case("worker-start"))
        {
            models.extend(worker_models(args));
        }
    }
    (seconds, models)
}

fn strip_prefix(mut words: &[String]) -> (&[String], f64) {
    let mut limit = f64::INFINITY;
    while let Some(first) = words.first() {
        let head = first.to_lowercase();
        let next_is_slash_t = words.get(1).is_some_and(|w| w.eq_ignore_ascii_case("/t"));
        if KEYWORDS.contains(&head.as_str()) || head == "&" || is_assignment(&head) {
            words = &words[1..];
        } else if head.starts_with('$') && words.get(1).map(String::as_str) == Some("=") {
            words = &words[2..];
        } else if WRAPPERS.contains(&head.as_str()) || (head == "timeout" && !next_is_slash_t) {
            words = &words[1..];
            while words.first().is_some_and(|w| w.starts_with('-')) {
                words = &words[1..];
            }
            if head == "timeout" {
                if let Some(dur_word) = words.first() {
                    if let Some(secs) = to_seconds(dur_word).filter(|&v| v > 0.0) {
                        limit = limit.min(secs);
                    }
                    words = &words[1..];
                }
            }
        } else {
            break;
        }
    }
    (words, limit)
}

fn is_assignment(head: &str) -> bool {
    let mut chars = head.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    for ch in chars {
        if ch == '=' {
            return true;
        }
        if !(ch.is_alphanumeric() || ch == '_') {
            return false;
        }
    }
    false
}

fn shell_inner(args: &[String]) -> Option<String> {
    for (i, arg) in args.iter().enumerate() {
        if is_shell_c_flag(arg) {
            let joined = args[i + 1..].join(" ");
            return (!joined.is_empty()).then_some(joined);
        }
    }
    None
}

fn is_shell_c_flag(arg: &str) -> bool {
    let Some(rest) = arg.strip_prefix('-').or_else(|| arg.strip_prefix('/')) else {
        return false;
    };
    if rest.eq_ignore_ascii_case("command") {
        return true;
    }
    let bytes = rest.as_bytes();
    !bytes.is_empty()
        && bytes.iter().all(u8::is_ascii_alphabetic)
        && matches!(bytes.last(), Some(b'c' | b'C'))
}

fn worker_models(args: &[String]) -> Vec<String> {
    let mut models = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if let Some((flag, value)) = arg.split_once('=') {
            if flag.eq_ignore_ascii_case("--model") {
                models.push(value.to_string());
            }
        } else if arg.eq_ignore_ascii_case("--model") {
            models.push(args.get(i + 1).cloned().unwrap_or_default());
        }
    }
    models
}

fn sleep_seconds(args: &[String]) -> f64 {
    let mut total = 0.0;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if let Some((name, inline_val)) = parse_ps_flag(arg) {
            let low = name.to_ascii_lowercase();
            let scale = if low == "ms" || "milliseconds".starts_with(&low) {
                Some(0.001)
            } else if "seconds".starts_with(&low) {
                Some(1.0)
            } else {
                None
            };
            let mut val = inline_val;
            if val.is_none() && scale.is_some() && i < args.len() {
                val = Some(args[i].as_str());
                i += 1;
            }
            if let (Some(sc), Some(secs)) = (scale, to_seconds(val.unwrap_or(""))) {
                total += secs * sc;
            }
        } else if let Some(secs) = to_seconds(arg) {
            total += secs;
        }
    }
    total
}

fn parse_ps_flag(arg: &str) -> Option<(&str, Option<&str>)> {
    let rest = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-'))?;
    let name_len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    if name_len == 0 {
        return None;
    }
    let name = &rest[..name_len];
    let tail = &rest[name_len..];
    if tail.is_empty() {
        Some((name, None))
    } else if let Some(val) = tail.strip_prefix(':').or_else(|| tail.strip_prefix('=')) {
        Some((name, Some(val)))
    } else {
        None
    }
}

fn to_seconds(text: &str) -> Option<f64> {
    if text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    let (num_part, unit_scale) = match bytes.last().copied()? {
        b's' | b'S' => (&text[..text.len() - 1], 1.0),
        b'm' | b'M' => (&text[..text.len() - 1], 60.0),
        b'h' | b'H' => (&text[..text.len() - 1], 3600.0),
        b'd' | b'D' => (&text[..text.len() - 1], 86400.0),
        _ => (text, 1.0),
    };
    let core = num_part.strip_prefix('+').unwrap_or(num_part);
    if core.eq_ignore_ascii_case("inf") || core.eq_ignore_ascii_case("infinity") {
        return Some(f64::INFINITY);
    }
    if !is_valid_sleep_float(core.as_bytes()) {
        return None;
    }
    core.parse::<f64>().ok().map(|v| v * unit_scale)
}

fn is_valid_sleep_float(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    let int_digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    i += int_digits;
    let mut frac_digits = 0;
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        frac_digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        i += frac_digits;
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exp_digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp_digits == 0 {
            return false;
        }
        i += exp_digits;
    }
    i == bytes.len()
}

pub fn denied_model(model: &str) -> Option<&'static str> {
    let low = model.to_lowercase();
    for part in low.split(',') {
        let name = match part.find(['[', '@']) {
            Some(idx) => &part[..idx],
            None => part,
        };
        for &denied in DENY_MODELS {
            if matches_model_boundary(name, denied) {
                return Some(denied);
            }
        }
    }
    None
}

fn matches_model_boundary(name: &str, needle: &str) -> bool {
    let is_sep = |b: u8| matches!(b, b'-' | b'_' | b'.' | b'/' | b':');
    let nb = name.as_bytes();
    for (pos, _) in name.match_indices(needle) {
        let end = pos + needle.len();
        let left_ok = pos == 0 || is_sep(nb[pos - 1]);
        let right_ok = end == nb.len() || is_sep(nb[end]);
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

/// Python `f"{seconds:g}"`(유효숫자 6자리)와 같은 문자열을 만든다.
pub fn format_py_g(val: f64) -> String {
    if val.is_infinite() {
        return if val.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    if val == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{val:.5e}");
    let Some((mantissa, exp_str)) = sci.split_once('e') else {
        return sci;
    };
    let Ok(exp) = exp_str.parse::<i32>() else {
        return sci;
    };
    let (sign, unsigned_m) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    if (-4..6).contains(&exp) {
        let digits: String = unsigned_m.chars().filter(|&c| c != '.').collect();
        if exp >= 0 {
            let split_at = ((exp + 1) as usize).min(digits.len());
            let int_part = &digits[..split_at];
            let frac_part = digits[split_at..].trim_end_matches('0');
            if frac_part.is_empty() {
                format!("{sign}{int_part}")
            } else {
                format!("{sign}{int_part}.{frac_part}")
            }
        } else {
            let zeros = "0".repeat((-exp - 1) as usize);
            let trimmed = digits.trim_end_matches('0');
            format!("{sign}0.{zeros}{trimmed}")
        }
    } else {
        let trimmed_m = unsigned_m.trim_end_matches('0').trim_end_matches('.');
        let exp_sign = if exp >= 0 { '+' } else { '-' };
        let abs_exp = exp.unsigned_abs();
        format!("{sign}{trimmed_m}e{exp_sign}{abs_exp:02}")
    }
}

#[cfg(test)]
mod tests {
    use clew_agents::parse_hook_value;
    use clew_contracts::AgentId;
    use serde_json::Value;

    use super::*;
    use crate::handlers::token_gate::decide;

    const TOKEN_GATE_CORPUS: &str = include_str!("../../../tests/contract/token_gate_corpus.json");

    fn classify_reason(reason: Option<&str>) -> &'static str {
        match reason {
            None => "allow",
            Some(r) if r.contains("워커 모델") => "deny_worker_model",
            Some(r) if r.contains("모델") => "deny_model",
            Some(_) => "deny_sleep",
        }
    }

    fn bash_call(agent: AgentId, cmd: &str) -> clew_agents::HookInput {
        parse_hook_value(
            agent,
            serde_json::json!({
                "tool_name": "Bash",
                "tool_input": { "command": cmd }
            }),
        )
    }

    #[test]
    fn matches_entire_token_gate_corpus() {
        let doc: Value = serde_json::from_str(TOKEN_GATE_CORPUS).expect("corpus json");
        let cases = doc["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 30);
        for case in cases {
            let id = case["id"].as_str().expect("id");
            let agent =
                AgentId::parse(case["agent"].as_str().expect("agent")).expect("valid agent");
            let expect = case["expect"].as_str().expect("expect");
            let parsed = parse_hook_value(agent, case["input"].clone());
            let reason = decide(&parsed);
            let actual = classify_reason(reason.as_deref());
            assert_eq!(actual, expect, "{id}: reason={reason:?}");
        }
    }

    #[test]
    fn formats_seconds_and_exact_messages() {
        let huge = format!("Start-Sleep -Milliseconds 1{}", "0".repeat(4301));
        assert_eq!(
            decide(&bash_call(AgentId::Codex, &huge)).as_deref(),
            Some("토큰 절약 관문: inf초 sleep은 막는다. 기다림마다 대화 전체를 다시 읽는다. 30초 미만으로 나눈다.")
        );
        assert_eq!(
            decide(&bash_call(AgentId::Claude, "sleep 30")).as_deref(),
            Some("토큰 절약 관문: 30초 sleep은 막는다. 기다림마다 대화 전체를 다시 읽는다. 배경 실행(run_in_background)이나 완료 알림(Monitor)을 쓰고, 그래도 필요하면 30초 미만으로 나눈다.")
        );
        assert_eq!(
            decide(&bash_call(AgentId::Claude, "orca orchestration worker-start --model claude-fable-5-2")).as_deref(),
            Some("토큰 절약 관문: 워커 모델 fable은 쓰지 않는다. --model을 sonnet이나 haiku로 바꿔 다시 시작한다.")
        );
        assert_eq!(format_py_g(30.123456), "30.1235");
        assert_eq!(format_py_g(999_999.0), "999999");
        assert_eq!(format_py_g(1_000_000.0), "1e+06");
        assert_eq!(format_py_g(1_036_800.0), "1.0368e+06");
    }
}
