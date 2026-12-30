//! `safety_warns.<agent>.jsonl` 기록용 명령 문자열 비밀 패턴·개인 경로 마스킹 도우미 (V3-11 · V2-03).

use clew_agents::guard_findings;
use clew_kernel::paths::home_dir;
use clew_platform::real_account_home;
use clew_signals::privacy::os_users;

pub const MAX_MASKED_COMMAND_CHARS: usize = 512;

fn replace_case_insensitive_ascii_or_exact(haystack: &str, needle: &str, rep: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    if cfg!(windows) && haystack.is_ascii() && needle.is_ascii() {
        let h_low = haystack.to_ascii_lowercase();
        let n_low = needle.to_ascii_lowercase();
        let mut out = String::with_capacity(haystack.len());
        let mut cur = 0usize;
        while let Some(rel) = h_low[cur..].find(&n_low) {
            let abs = cur + rel;
            out.push_str(&haystack[cur..abs]);
            out.push_str(rep);
            cur = abs + needle.len();
        }
        out.push_str(&haystack[cur..]);
        out
    } else {
        haystack.replace(needle, rep)
    }
}

fn mask_home_prefixes(mut text: String) -> String {
    let mut homes = vec![home_dir()];
    if let Some(real) = real_account_home() {
        if !homes.contains(&real) {
            homes.push(real);
        }
    }
    for home in homes {
        let raw = home.to_string_lossy();
        let trimmed = raw.trim_end_matches(['/', '\\']);
        if trimmed.len() < 3 {
            continue;
        }
        let slash = trimmed.replace('\\', "/");
        let back = trimmed.replace('/', "\\");
        text = replace_case_insensitive_ascii_or_exact(&text, &back, "~");
        text = replace_case_insensitive_ascii_or_exact(&text, &slash, "~");
    }
    text
}

fn mask_os_usernames(mut text: String, users: &[String]) -> String {
    const GENERIC: &[&str] = &[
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
    for user in users {
        if user.chars().count() < 3 || GENERIC.iter().any(|g| user.eq_ignore_ascii_case(g)) {
            continue;
        }
        text = replace_case_insensitive_ascii_or_exact(&text, user, "<REDACTED>");
    }
    text
}

fn redact_secret_tokens(line: &str) -> String {
    if guard_findings(line).is_empty() {
        return line.to_string();
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut redacted: Vec<String> = Vec::with_capacity(tokens.len());
    let mut skip_next = false;

    for (idx, &tok) in tokens.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if let Some(&next_tok) = tokens.get(idx + 1) {
            let pair = format!("{tok} {next_tok}");
            if guard_findings(tok).is_empty()
                && guard_findings(next_tok).is_empty()
                && !guard_findings(&pair).is_empty()
            {
                redacted.push(tok.to_string());
                redacted.push("<REDACTED>".to_string());
                skip_next = true;
                continue;
            }
        }
        if !guard_findings(tok).is_empty() {
            if let Some((lhs, _)) = tok.split_once('=') {
                if !lhs.is_empty() && !lhs.contains("://") && guard_findings(lhs).is_empty() {
                    redacted.push(format!("{lhs}=<REDACTED>"));
                    continue;
                }
            }
            redacted.push("<REDACTED>".to_string());
        } else {
            redacted.push(tok.to_string());
        }
    }

    let rebuilt = redacted.join(" ");
    if guard_findings(&rebuilt).is_empty() {
        rebuilt
    } else {
        "<REDACTED>".to_string()
    }
}

/// 단일 줄 정규화 · 홈 경로(`~`) 치환 · 비밀 값 패턴(`<REDACTED>`) 마스킹 · 길이 상한을 적용한다.
pub fn mask_command_for_warn_log(command: &str) -> String {
    let single_line: String = command
        .chars()
        .map(|c| {
            if matches!(c, '\r' | '\n' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = single_line.trim();
    if trimmed.is_empty() {
        return "<empty>".to_string();
    }

    let users = os_users();
    let home_masked = mask_home_prefixes(trimmed.to_string());
    let user_masked = mask_os_usernames(home_masked, &users);
    let secret_masked = redact_secret_tokens(&user_masked);

    match secret_masked.char_indices().nth(MAX_MASKED_COMMAND_CHARS) {
        Some((byte_idx, _)) => format!("{}...", &secret_masked[..byte_idx]),
        None => secret_masked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_secret_tokens_assignments_and_preserves_ordinary_commands() {
        assert_eq!(
            mask_command_for_warn_log("git reset --hard HEAD~1"),
            "git reset --hard HEAD~1"
        );

        let gh_tok = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let cmd_with_tok = format!("curl -H 'Authorization: Bearer {gh_tok}' https://example.com");
        let masked = mask_command_for_warn_log(&cmd_with_tok);
        assert!(!masked.contains(&gh_tok), "{masked}");
        assert!(masked.contains("<REDACTED>"), "{masked}");
        assert!(guard_findings(&masked).is_empty(), "{masked}");

        let assign_cmd = format!("API_KEY={} cat .env", "Abcd1234".repeat(3));
        let masked_assign = mask_command_for_warn_log(&assign_cmd);
        assert_eq!(masked_assign, "API_KEY=<REDACTED> cat .env");
        assert!(guard_findings(&masked_assign).is_empty());

        let long_cmd = format!("git status {}", "a".repeat(1000));
        let truncated = mask_command_for_warn_log(&long_cmd);
        assert!(truncated.ends_with("..."));
        assert_eq!(truncated.chars().count(), MAX_MASKED_COMMAND_CHARS + 3);
    }
}
