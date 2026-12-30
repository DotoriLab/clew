//! 기본 핸들러 3 (`safety`): `PreToolUse` 파괴 명령 · 비밀 읽기 판정 및 `safety_warns.<agent>.jsonl` 기록 (V3-11).

use std::path::Path;

use clew_agents::HookInput;
use clew_contracts::{AgentId, SafetyMode, Verdict};
use clew_kernel::clock::now_utc_iso;
use clew_kernel::errlog::{log_safety_warn_entry_at, SafetyWarnEntry};
use clew_kernel::paths::{home_dir, local_dir};
use clew_security::{Context, Decision};

use crate::allow_once::{consume_allow_once_at, AllowOnceConsume};
use crate::safety::mask_command_for_warn_log;

const INTERNAL_ERROR_MSG: &str = "[clew-guard:internal-error] 안전 가드 내부 오류가 발생했습니다.";
pub const INPUT_ERROR_MSG: &str =
    "[clew-guard:input-error] 셸 도구 입력을 해석하지 못해 차단했습니다.";
const OVERSIZED_STDIN_MSG: &str =
    "[clew-guard:too-large] 입력 크기가 허용 한도를 넘었습니다. (>1048576B)";
pub const WARN_MODE_PREFIX: &str = "경고 모드(실행 허용): ";
pub const WARN_VERDICT_PREFIX: &str = "경고(실행 허용): ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafetyOutcome {
    Allow,
    Warn(String),
    Block(String),
}

pub fn evaluate_and_record(mode: SafetyMode, input: &HookInput) -> SafetyOutcome {
    if mode == SafetyMode::Off {
        return SafetyOutcome::Allow;
    }
    let home = home_dir();
    let temp = std::env::temp_dir();
    let local = local_dir();
    let now_iso = now_utc_iso();
    evaluate_and_record_at(mode, input, &home, &temp, &local, &now_iso)
}

pub fn evaluate_and_record_at(
    mode: SafetyMode,
    input: &HookInput,
    home: &Path,
    temp: &Path,
    local_data_dir: &Path,
    now_iso: &str,
) -> SafetyOutcome {
    if mode == SafetyMode::Off {
        return SafetyOutcome::Allow;
    }
    let Some(command) = input.command.as_deref() else {
        return SafetyOutcome::Allow;
    };

    let decision = clew_security::check_command(
        command,
        &Context {
            shell: input.shell,
            cwd: input.cwd.as_deref(),
            workspace: None,
            home: home.to_str(),
            temp: temp.to_str(),
        },
    );
    if decision.verdict != Verdict::Allow {
        let rule_id = decision
            .findings
            .first()
            .map_or("internal-error", |f| f.rule);
        let masked = mask_command_for_warn_log(command);
        log_safety_warn_entry_at(
            local_data_dir,
            &SafetyWarnEntry {
                now_utc: now_iso,
                agent: input.agent,
                session: input.session_id.as_deref(),
                verdict: decision.verdict,
                rule_id,
                mode,
                masked_command: &masked,
            },
        );
    }

    // PLAN_v2.md 4.8절 · 5.5절 · schemas/allow_once.json:
    // Deny 모드에서 Ask 판정으로 차단(Block)하기 직전에만 1회 허용 표식을 읽고 즉시 소비한다.
    // Verdict::Block(비밀 읽기 · 크기 한도 초과)은 표식을 읽지 않고 항상 차단한다.
    if mode == SafetyMode::Deny
        && decision.verdict == Verdict::Ask
        && matches!(
            consume_allow_once_at(home, command, now_iso),
            AllowOnceConsume::Matched(_)
        )
    {
        return SafetyOutcome::Allow;
    }

    apply_mode(mode, &decision)
}

#[cfg(test)]
pub fn evaluate_command(mode: SafetyMode, command: &str, ctx: &Context<'_>) -> SafetyOutcome {
    if mode == SafetyMode::Off {
        return SafetyOutcome::Allow;
    }
    let decision = clew_security::check_command(command, ctx);
    apply_mode(mode, &decision)
}

pub fn format_allow_once_hint(rule_id: &str) -> String {
    format!("1회 허용(등급 2 확인): clew _allow-once --rule {rule_id} --command <실행할 명령>")
}

pub fn apply_mode(mode: SafetyMode, decision: &Decision) -> SafetyOutcome {
    match (mode, decision.verdict) {
        (SafetyMode::Off, _) | (_, Verdict::Allow) => SafetyOutcome::Allow,
        (SafetyMode::Warn, Verdict::Warn | Verdict::Ask | Verdict::Block) => {
            SafetyOutcome::Warn(format!(
                "{WARN_MODE_PREFIX}{}",
                format_findings(decision, Verdict::Warn)
            ))
        }
        (SafetyMode::Deny, Verdict::Warn) => SafetyOutcome::Warn(format!(
            "{WARN_VERDICT_PREFIX}{}",
            format_findings(decision, Verdict::Warn)
        )),
        (SafetyMode::Deny, Verdict::Ask) => {
            let body = format_findings(decision, Verdict::Ask);
            match decision.findings.iter().find(|f| f.verdict == Verdict::Ask) {
                Some(f) => {
                    SafetyOutcome::Block(format!("{body}\n{}", format_allow_once_hint(f.rule)))
                }
                None => SafetyOutcome::Block(body),
            }
        }
        (SafetyMode::Deny, Verdict::Block) => {
            SafetyOutcome::Block(format_findings(decision, Verdict::Ask))
        }
    }
}

pub fn oversized_outcome_and_record(agent: AgentId, mode: SafetyMode) -> SafetyOutcome {
    if mode != SafetyMode::Off {
        record_warn_entry(
            agent,
            None,
            Verdict::Block,
            "too-large",
            mode,
            "<oversized>",
        );
    }
    block_verdict_for_mode(mode, OVERSIZED_STDIN_MSG)
}

pub fn panic_outcome_and_record(
    agent: AgentId,
    session: Option<&str>,
    mode: SafetyMode,
) -> SafetyOutcome {
    if mode != SafetyMode::Off {
        record_warn_entry(
            agent,
            session,
            Verdict::Block,
            "internal-error",
            mode,
            "<internal-error>",
        );
    }
    panic_outcome(mode)
}

pub fn panic_outcome(mode: SafetyMode) -> SafetyOutcome {
    block_verdict_for_mode(mode, INTERNAL_ERROR_MSG)
}

/// `PreToolUse` 표준 입력 읽기 실패 · 깨진 JSON · 셸 도구의 비문자열 `command` 해석 실패 시
/// `deny` 모드에서는 차단(`deny` JSON), `warn` / `off` 모드에서는 기존대로 통과를 돌려준다 (`PLAN_v2.md` 5.5절 · P4).
pub fn input_error_outcome(mode: SafetyMode) -> SafetyOutcome {
    match mode {
        SafetyMode::Deny => SafetyOutcome::Block(INPUT_ERROR_MSG.to_string()),
        SafetyMode::Off | SafetyMode::Warn => SafetyOutcome::Allow,
    }
}

fn block_verdict_for_mode(mode: SafetyMode, msg: &str) -> SafetyOutcome {
    match mode {
        SafetyMode::Off => SafetyOutcome::Allow,
        SafetyMode::Warn => SafetyOutcome::Warn(format!("{WARN_MODE_PREFIX}{msg}")),
        SafetyMode::Deny => SafetyOutcome::Block(msg.to_string()),
    }
}

fn record_warn_entry(
    agent: AgentId,
    session: Option<&str>,
    verdict: Verdict,
    rule_id: &str,
    mode: SafetyMode,
    masked_command: &str,
) {
    let now_iso = now_utc_iso();
    log_safety_warn_entry_at(
        &local_dir(),
        &SafetyWarnEntry {
            now_utc: &now_iso,
            agent,
            session,
            verdict,
            rule_id,
            mode,
            masked_command,
        },
    );
}

fn format_findings(decision: &Decision, min_verdict: Verdict) -> String {
    let parts: Vec<String> = decision
        .findings
        .iter()
        .filter(|f| f.verdict >= min_verdict)
        .take(3)
        .map(|f| {
            if f.evidence.is_empty() {
                format!("[clew-guard:{}] {}", f.rule, f.message)
            } else {
                format!("[clew-guard:{}] {} ({})", f.rule, f.message, f.evidence)
            }
        })
        .collect();
    if parts.is_empty() {
        INTERNAL_ERROR_MSG.to_string()
    } else {
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use clew_contracts::Shell;

    use super::*;

    fn sample_ctx() -> Context<'static> {
        Context {
            shell: Shell::Posix,
            cwd: Some("D:/w/proj"),
            workspace: None,
            home: Some("D:/h"),
            temp: Some("D:/t"),
        }
    }

    #[test]
    fn maps_verdicts_across_all_three_modes() {
        let ctx = sample_ctx();
        assert_eq!(
            evaluate_command(SafetyMode::Deny, "git status", &ctx),
            SafetyOutcome::Allow
        );
        assert_eq!(
            evaluate_command(SafetyMode::Off, "cat .env", &ctx),
            SafetyOutcome::Allow
        );

        let warn_on_outside =
            evaluate_command(SafetyMode::Deny, "rm -rf D:/other/deep/sub/folder", &ctx);
        assert!(
            matches!(
                warn_on_outside,
                SafetyOutcome::Warn(ref s)
                    if s.starts_with(WARN_VERDICT_PREFIX)
                        && s.contains("[clew-guard:rm-recursive-force]")
            ),
            "{warn_on_outside:?}"
        );

        let ask_in_warn = evaluate_command(SafetyMode::Warn, "git reset --hard", &ctx);
        assert!(matches!(
            ask_in_warn,
            SafetyOutcome::Warn(ref s)
                if s.starts_with(WARN_MODE_PREFIX) && s.contains("git-reset-hard")
        ));

        let secret_in_warn = evaluate_command(SafetyMode::Warn, "cat .env", &ctx);
        assert!(matches!(
            secret_in_warn,
            SafetyOutcome::Warn(ref s)
                if s.starts_with(WARN_MODE_PREFIX) && s.contains("secret-read")
        ));

        let ask_in_deny = evaluate_command(SafetyMode::Deny, "git reset --hard", &ctx);
        assert!(matches!(ask_in_deny, SafetyOutcome::Block(ref s) if s.contains("git-reset-hard")));

        let secret_in_deny = evaluate_command(SafetyMode::Deny, "cat .env", &ctx);
        assert!(matches!(secret_in_deny, SafetyOutcome::Block(ref s) if s.contains("secret-read")));
    }

    #[test]
    fn ask_denial_appends_allow_once_hint_while_block_and_warn_never_append_hint() {
        let ctx = sample_ctx();

        for (cmd, expected_rule) in [
            ("git reset --hard", "git-reset-hard"),
            ("rm -rf D:/x", "rm-recursive-force"),
            ("git push --force origin main", "git-push-force"),
        ] {
            let out = evaluate_command(SafetyMode::Deny, cmd, &ctx);
            let SafetyOutcome::Block(msg) = out else {
                panic!("Deny + Ask must block for `{cmd}`: {out:?}");
            };
            let expected_hint = format!(
                "\n1회 허용(등급 2 확인): clew _allow-once --rule {expected_rule} --command <실행할 명령>"
            );
            assert!(
                msg.ends_with(&expected_hint),
                "Ask block must end with allow-once hint for `{cmd}`: {msg}"
            );
        }

        let over_limit_cmd = format!("echo {}", "a".repeat(70_000));
        for block_out in [
            evaluate_command(SafetyMode::Deny, "cat .env", &ctx),
            evaluate_command(SafetyMode::Deny, "git reset --hard && cat .env", &ctx),
            evaluate_command(SafetyMode::Deny, &over_limit_cmd, &ctx),
            oversized_outcome_and_record(AgentId::Claude, SafetyMode::Deny),
            panic_outcome(SafetyMode::Deny),
        ] {
            let SafetyOutcome::Block(msg) = block_out else {
                panic!("Deny + Block must block: {block_out:?}");
            };
            assert!(
                !msg.contains("_allow-once") && !msg.contains("1회 허용"),
                "Block verdict must NEVER include allow-once hint: {msg}"
            );
        }

        for warn_cmd in ["git reset --hard", "cat .env"] {
            let SafetyOutcome::Warn(msg) = evaluate_command(SafetyMode::Warn, warn_cmd, &ctx)
            else {
                panic!("Warn mode expected Warn outcome for `{warn_cmd}`");
            };
            assert!(
                !msg.contains("_allow-once") && !msg.contains("1회 허용"),
                "Warn mode must not include allow-once hint: {msg}"
            );
        }
    }
}
