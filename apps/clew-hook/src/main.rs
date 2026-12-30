#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_methods)]

mod allow_once;
#[cfg(test)]
mod allow_once_tests;
mod budget;
mod dispatch;
mod dispatch_extra;
mod handlers;
mod input;
mod mode;
mod output;
mod safety;
mod token_gate;

use std::panic::{catch_unwind, set_hook, UnwindSafe};
use std::process::ExitCode;

use clew_agents::HookEventKind;
use clew_contracts::AgentId;
use clew_kernel::errlog::log_hook_error;

fn run_with_top_level_catch<F>(raw_args: &[String], f: F)
where
    F: FnOnce() + UnwindSafe,
{
    if catch_unwind(f).is_err() {
        let _ = catch_unwind(|| {
            let agent = raw_args.first().and_then(|s| AgentId::parse(s));
            let log_kind = match (agent, raw_args.get(1)) {
                (Some(a), Some(ev)) => {
                    HookEventKind::parse(a, ev).map_or("dispatch", HookEventKind::as_log_kind)
                }
                (_, Some(ev)) if !ev.is_empty() => "dispatch",
                _ => "main",
            };
            log_hook_error(agent, log_kind, "main", "PanicError");
        });
    }
}

fn main() -> ExitCode {
    // panic 시 소스 경로와 명령 원문이 기본 훅으로 stderr에 노출되지 않게 막는다.
    set_hook(Box::new(|_| {}));
    let raw_args: Vec<String> = std::env::args().skip(1).take(3).collect();
    run_with_top_level_catch(&raw_args, dispatch::run_cli);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_agents::PreToolDecision;
    use clew_contracts::SafetyMode;

    use crate::dispatch::{
        evaluate_pre_tool_pair, run_open_handler, run_safety_closed, DispatchCtx, ErrorPolicy,
        HandlerId, EVENT_TOTAL_BUDGET,
    };
    use crate::handlers::safety::SafetyOutcome;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn declares_safety_closed_and_all_other_eight_handlers_open() {
        assert_eq!(HandlerId::ALL.len(), 9);
        for &h in HandlerId::ALL {
            if h == HandlerId::Safety {
                assert_eq!(h.error_policy(), ErrorPolicy::Closed);
            } else {
                assert_eq!(h.error_policy(), ErrorPolicy::Open, "{h:?}는 Open이어야 함");
            }
        }
    }

    #[test]
    fn safety_panic_respects_mode_without_leaking_payload() {
        set_hook(Box::new(|_| {}));

        let warn_resp = evaluate_pre_tool_pair(
            SafetyMode::Warn,
            || panic!("secret-payload-should-not-leak"),
            || None,
        );
        match warn_resp {
            PreToolDecision::Warn(msg) => {
                assert!(msg.contains("internal-error"), "{msg}");
                assert!(!msg.contains("secret-payload"));
            }
            other => panic!("warn 모드에서는 경고여야 함: {other:?}"),
        }

        let deny_resp = evaluate_pre_tool_pair(
            SafetyMode::Deny,
            || panic!("secret-payload-should-not-leak"),
            || None,
        );
        match deny_resp {
            PreToolDecision::Deny(msg) => {
                assert!(msg.contains("internal-error"), "{msg}");
                assert!(!msg.contains("secret-payload"));
            }
            other => panic!("deny 모드에서는 차단이어야 함: {other:?}"),
        }

        let off_resp = evaluate_pre_tool_pair(SafetyMode::Off, || panic!("boom"), || None);
        assert_eq!(off_resp, PreToolDecision::Allow);
    }

    #[test]
    fn token_gate_panic_fails_open_and_preserves_safety() {
        set_hook(Box::new(|_| {}));

        let allow_resp = evaluate_pre_tool_pair(
            SafetyMode::Deny,
            || SafetyOutcome::Allow,
            || panic!("token-gate-crash"),
        );
        assert_eq!(allow_resp, PreToolDecision::Allow);

        let warn_resp = evaluate_pre_tool_pair(
            SafetyMode::Warn,
            || SafetyOutcome::Warn("safety-warn".into()),
            || panic!("token-gate-crash"),
        );
        assert_eq!(warn_resp, PreToolDecision::Warn("safety-warn".into()));

        let block_resp = evaluate_pre_tool_pair(
            SafetyMode::Deny,
            || SafetyOutcome::Block("safety-block".into()),
            || panic!("token-gate-crash"),
        );
        assert_eq!(block_resp, PreToolDecision::Deny("safety-block".into()));
    }

    #[test]
    fn enforces_handler_budget_tracking_capping_and_closed_vs_open_exhaustion() {
        set_hook(Box::new(|_| {}));

        // 1) 이벤트 예산이 0으로 고갈된 경우: Open 핸들러는 실행을 건너뛰고 기본값(통과) + TimeoutError 기록
        let exhausted_ctx = DispatchCtx::new(AgentId::Claude, "stop", None, Duration::ZERO);
        let ran = AtomicBool::new(false);
        let open_res = run_open_handler(
            &exhausted_ctx,
            HandlerId::VerifyGate,
            "verify_gate",
            "sibling-preserved",
            |_| {
                ran.store(true, Ordering::Relaxed);
                "should-not-run"
            },
        );
        assert_eq!(open_res, "sibling-preserved");
        assert!(!ran.load(Ordering::Relaxed));
        assert_eq!(exhausted_ctx.error_count(), 1);

        // 2) 이벤트 예산이 0으로 고갈된 경우: Closed 핸들러(safety)는 fail-closed로 차단/경고 + TimeoutError 기록
        let closed_ctx = DispatchCtx::new(AgentId::Claude, "pre_tool", None, Duration::ZERO);
        let safety_deny =
            run_safety_closed(&closed_ctx, None, SafetyMode::Deny, || SafetyOutcome::Allow);
        assert!(matches!(safety_deny, SafetyOutcome::Block(ref s) if s.contains("internal-error")));
        assert_eq!(closed_ctx.error_count(), 1);

        // 3) 남은 이벤트 예산이 핸들러 고유 예산보다 작으면 남은 예산으로 캡핑되고, 초과 실행 시 TimeoutError 기록
        let tight_ctx = DispatchCtx::new(AgentId::Claude, "stop", None, Duration::from_millis(25));
        let received_budget_ms = AtomicU64::new(0);
        let val = run_open_handler(
            &tight_ctx,
            HandlerId::VerifyGate,
            "verify_gate",
            0usize,
            |budget| {
                received_budget_ms.store(budget.as_millis() as u64, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(45));
                42usize
            },
        );
        assert_eq!(val, 42);
        assert!(received_budget_ms.load(Ordering::Relaxed) <= 25);
        assert_eq!(tight_ctx.error_count(), 1);

        // 4) 전체 이벤트 예산(8.5초)과 VerifyGate 예산(8초)이 등록 제한(10초) 미만임을 보장
        assert!(EVENT_TOTAL_BUDGET < Duration::from_secs(10));
        assert!(HandlerId::VerifyGate.budget() < Duration::from_secs(10));
    }

    #[test]
    fn top_level_catch_unwind_does_not_abort_on_outer_panic() {
        set_hook(Box::new(|_| {}));
        let args = vec!["claude".to_string(), "pre_tool".to_string()];
        run_with_top_level_catch(&args, || panic!("outer-dispatch-panic"));
    }
}
