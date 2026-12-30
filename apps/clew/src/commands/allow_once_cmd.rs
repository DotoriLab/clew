//! 숨김 내부 1회 허용 표식 발급 하위 명령 `clew _allow-once` (`V5-12` · 중대 B-1).
//!
//! - 31개 공개 명령 수와 최상위 사용법을 바꾸지 않고, `clew-hook`이 `Ask` 차단 시 안내하는
//!   `clew _allow-once --rule <id> --command <cmd> [--agent <agent>]` 경로를 실제 발급기에 연결한다.
//! - 반드시 `clew-consent` 등급 2 `Approval`(`action = "allow_once"`)을 획득한 뒤
//!   `clew_consent::issue_allow_once_at`을 호출해 `<home>/.clew/allow_once.json`을 원자 기록한다.

use std::io::Write;
use std::path::Path;

use clew_consent::{
    allow_once_file_at, issue_allow_once_at, request_approval_at, Approval, ConsentAction,
    ConsentError, ConsentRequest, ALLOW_ONCE_MAX_TTL_SECS,
};
use clew_contracts::AgentId;
use serde::Serialize;

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowOnceCliArgs {
    pub rule: String,
    pub command: String,
    pub agent: Option<AgentId>,
    pub ttl_secs: Option<u64>,
}

#[derive(Serialize)]
struct AllowOnceIssuedJson<'a> {
    issued: bool,
    rule: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<&'a str>,
    command_hash: &'a str,
    expires_at: &'a str,
}

fn is_valid_rule_id(rule: &str) -> bool {
    !rule.is_empty()
        && rule.len() <= 80
        && rule
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn summarize_command_for_prompt(command: &str) -> String {
    let single_line: String = command
        .chars()
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= 160 {
        trimmed.to_string()
    } else {
        let head: String = trimmed.chars().take(160).collect();
        format!("{head}...")
    }
}

pub fn parse_allow_once_args(args: &[String]) -> Result<AllowOnceCliArgs, String> {
    let mut rule: Option<String> = None;
    let mut command: Option<String> = None;
    let mut agent: Option<AgentId> = None;
    let mut ttl_secs: Option<u64> = None;

    let mut idx = 0usize;
    while idx < args.len() {
        let cur = args[idx].as_str();
        if is_help_token(cur) {
            return Err("_allow-once: 내부 전용 하위 명령이다".to_string());
        }
        if cur == "--yes" {
            return Err(
                "_allow-once: 등급 2 1회 허용 표식 발급에는 --yes를 사용할 수 없다".to_string(),
            );
        }
        match match_opt_with_value(args, idx, "--rule") {
            Ok(Some((val, consumed))) => {
                if rule.is_some() {
                    return Err("_allow-once: --rule 옵션이 중복되었다".to_string());
                }
                let trimmed = val.trim();
                if !is_valid_rule_id(trimmed) {
                    return Err(format!("_allow-once: 유효하지 않은 --rule 값이다: {val}"));
                }
                rule = Some(trimmed.to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => return Err("_allow-once: --rule 값이 누락되었다".to_string()),
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--command") {
            Ok(Some((val, consumed))) => {
                if command.is_some() {
                    return Err("_allow-once: --command 옵션이 중복되었다".to_string());
                }
                if val.trim().is_empty() {
                    return Err("_allow-once: --command 값은 비어 있을 수 없다".to_string());
                }
                command = Some(val.to_string());
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => return Err("_allow-once: --command 값이 누락되었다".to_string()),
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--agent") {
            Ok(Some((val, consumed))) => {
                if agent.is_some() {
                    return Err("_allow-once: --agent 옵션이 중복되었다".to_string());
                }
                let Some(parsed_agent) = AgentId::parse(val.trim()) else {
                    return Err(format!(
                        "_allow-once: 유효하지 않은 --agent 값이다 (claude | codex | antigravity): {val}"
                    ));
                };
                agent = Some(parsed_agent);
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => return Err("_allow-once: --agent 값이 누락되었다".to_string()),
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--ttl") {
            Ok(Some((val, consumed))) => {
                if ttl_secs.is_some() {
                    return Err("_allow-once: --ttl 옵션이 중복되었다".to_string());
                }
                let Ok(parsed_ttl) = val.trim().parse::<u64>() else {
                    return Err(format!("_allow-once: 유효하지 않은 --ttl 값이다: {val}"));
                };
                if parsed_ttl == 0 || parsed_ttl > ALLOW_ONCE_MAX_TTL_SECS {
                    return Err(format!(
                        "_allow-once: --ttl은 1~{ALLOW_ONCE_MAX_TTL_SECS}초 범위여야 한다: {parsed_ttl}"
                    ));
                }
                ttl_secs = Some(parsed_ttl);
                idx += if consumed { 2 } else { 1 };
                continue;
            }
            Err(()) => return Err("_allow-once: --ttl 값이 누락되었다".to_string()),
            Ok(None) => {}
        }

        return Err(format!("_allow-once: 알 수 없는 인자다: {cur}"));
    }

    let Some(req_rule) = rule else {
        return Err("_allow-once: 필수 인자 --rule <id>가 누락되었다".to_string());
    };
    let Some(req_command) = command else {
        return Err("_allow-once: 필수 인자 --command <cmd>가 누락되었다".to_string());
    };

    Ok(AllowOnceCliArgs {
        rule: req_rule,
        command: req_command,
        agent,
        ttl_secs,
    })
}

pub fn build_allow_once_request(home: &Path, parsed: &AllowOnceCliArgs) -> ConsentRequest {
    let cmd_preview = summarize_command_for_prompt(&parsed.command);
    let summary = match parsed.agent {
        Some(ag) => format!(
            "규칙 `{}` 차단 명령 1회 허용 (에이전트: {}): {}",
            parsed.rule,
            ag.as_str(),
            cmd_preview
        ),
        None => format!("규칙 `{}` 차단 명령 1회 허용: {}", parsed.rule, cmd_preview),
    };
    ConsentRequest::for_action(
        &ConsentAction::IssueAllowOnce,
        "clew 1회 허용 표식 발급",
        summary,
    )
    .with_targets(vec![allow_once_file_at(home)])
}

pub fn run_internal_allow_once_with_authorizer<WOut, WErr, F>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
    authorize: F,
) -> i32
where
    WOut: Write,
    WErr: Write,
    F: FnOnce(&Path, &ConsentRequest) -> Result<Approval, ConsentError>,
{
    let parsed = match parse_allow_once_args(args) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(stderr, "{msg}");
            return 2;
        }
    };

    let req = build_allow_once_request(&ctx.home, &parsed);
    let approval = match authorize(&ctx.home, &req) {
        Ok(app) => app,
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            return if err.is_argument_or_tier_violation() {
                2
            } else {
                3
            };
        }
    };

    match issue_allow_once_at(&ctx.home, &approval, &parsed.command, parsed.ttl_secs) {
        Ok(token) => {
            let payload = AllowOnceIssuedJson {
                issued: true,
                rule: &parsed.rule,
                agent: parsed.agent.map(AgentId::as_str),
                command_hash: &token.command_hash,
                expires_at: &token.expires_at,
            };
            match serde_json::to_string(&payload) {
                Ok(line) => {
                    let _ = writeln!(stdout, "{line}");
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "_allow-once 직렬화 실패: {err}");
                    1
                }
            }
        }
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            if err.is_argument_or_tier_violation() {
                2
            } else {
                1
            }
        }
    }
}

pub fn run_internal_allow_once<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    run_internal_allow_once_with_authorizer(args, ctx, stdout, stderr, request_approval_at)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use clew_consent::{
        consume_allow_once_at, peek_allow_once_at, AllowOnceConsume, ApprovalMethod, ApprovalTier,
    };
    use clew_contracts::{compute_command_hash, parse_allow_once_token};
    use clew_platform::{os_temp_candidates, real_account_home};

    use super::*;

    #[allow(clippy::disallowed_methods)]
    fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
        Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
    }

    fn make_temp_sandbox(tag: &str) -> PathBuf {
        let base = real_account_home()
            .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("clew-v512-allow-cmd-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_ctx(home: PathBuf, local: PathBuf) -> CliContext {
        CliContext {
            home,
            local_root: local,
            cwd: PathBuf::from("."),
            env_lang: None,
            test_now: None,
            self_exe: None,
            path_override: None,
            no_window: true,
            stdin_is_tty: Some(false),
        }
    }

    #[test]
    fn issues_allow_once_file_in_temp_home_with_tier2_approval_and_verifies_hash_and_rejects_tier1()
    {
        let sb = make_temp_sandbox("issue");
        let home = sb.join("home");
        let local = sb.join("local");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&local).unwrap();
        let ctx = sample_ctx(home.clone(), local);

        // 1) 등급 1 위조 승인 대역은 issue_allow_once_at에서 거부되고 표식 파일이 절대 생성되면 안 된다.
        let mut out_err = Vec::new();
        let mut err_buf = Vec::new();
        let args = vec![
            "--rule".to_string(),
            "git-reset-hard".to_string(),
            "--command".to_string(),
            "git reset --hard HEAD~1".to_string(),
            "--agent".to_string(),
            "claude".to_string(),
        ];
        let rc_tier1 = run_internal_allow_once_with_authorizer(
            &args,
            &ctx,
            &mut out_err,
            &mut err_buf,
            |_h, _req| {
                Ok(test_mint(
                    ApprovalTier::Tier1,
                    "allow_once",
                    ApprovalMethod::Dialog,
                ))
            },
        );
        assert_eq!(rc_tier1, 2);
        assert!(!allow_once_file_at(&home).exists());

        // 2) 등급 2 `allow_once` 승인 대역으로 발급 시 `<home>/.clew/allow_once.json`이 생성되고
        //    해시·유효 기간·소유자 전용 DACL·1회 소비가 모두 정확히 동작해야 한다.
        let mut out_ok = Vec::new();
        let mut err_ok = Vec::new();
        let rc_ok = run_internal_allow_once_with_authorizer(
            &args,
            &ctx,
            &mut out_ok,
            &mut err_ok,
            |_h, req| {
                assert_eq!(req.tier, ApprovalTier::Tier2);
                assert_eq!(req.action, "allow_once");
                Ok(test_mint(
                    ApprovalTier::Tier2,
                    "allow_once",
                    ApprovalMethod::OsAuth,
                ))
            },
        );
        assert_eq!(rc_ok, 0, "stderr={}", String::from_utf8_lossy(&err_ok));

        let token_path = allow_once_file_at(&home);
        assert!(token_path.is_file(), "allow_once.json이 생성되어야 함");
        #[cfg(windows)]
        assert!(
            clew_platform::verify_owner_only_dacl(&token_path).unwrap(),
            "allow_once.json에 소유자 전용 DACL이 설정되어야 함"
        );

        let raw = fs::read_to_string(&token_path).unwrap();
        let token = parse_allow_once_token(&raw).unwrap();
        let expected_hash = compute_command_hash("git reset --hard HEAD~1");
        assert_eq!(token.command_hash, expected_hash);

        let stdout_str = String::from_utf8_lossy(&out_ok);
        assert!(
            stdout_str.contains("\"issued\":true"),
            "stdout={stdout_str}"
        );
        assert!(stdout_str.contains(&expected_hash), "stdout={stdout_str}");

        let now_iso = clew_kernel::clock::now_utc_iso();
        assert!(peek_allow_once_at(&home, &now_iso).unwrap().is_some());
        let consumed = consume_allow_once_at(&home, "git reset --hard HEAD~1", &now_iso).unwrap();
        assert!(matches!(consumed, AllowOnceConsume::Matched(_)));
        assert!(
            !token_path.exists(),
            "1회 소비 직후 allow_once.json이 즉시 삭제되어야 함"
        );

        let _ = fs::remove_dir_all(&sb);
    }
}
