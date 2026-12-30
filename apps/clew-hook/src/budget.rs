//! 핸들러 식별자 · 오류 정책(`Closed` vs `Open`) · 이벤트/핸들러별 시간 예산 추적기 (V3-03 · A-3).

use std::panic::{catch_unwind, UnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use clew_contracts::{AgentId, SafetyMode};
use clew_kernel::errlog::log_hook_error;

use crate::handlers::{self, safety::SafetyOutcome};
use crate::input::read_stdin_with_budget;

/// 단일 훅 프로세스 전체 이벤트 예산(에이전트 등록 제한 10초보다 안전 여유 1.5초를 둔 상한).
pub const EVENT_TOTAL_BUDGET: Duration = Duration::from_millis(8_500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorPolicy {
    Closed,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerId {
    Signal,
    Notice,
    Safety,
    TokenGate,
    SessionLength,
    VerifyGate,
    ProjectRules,
    ReplyGuard,
    CompactHandoff,
}

impl HandlerId {
    #[cfg(test)]
    pub const ALL: &[Self] = &[
        Self::Signal,
        Self::Notice,
        Self::Safety,
        Self::TokenGate,
        Self::SessionLength,
        Self::VerifyGate,
        Self::ProjectRules,
        Self::ReplyGuard,
        Self::CompactHandoff,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Signal => "signal",
            Self::Notice => "notice",
            Self::Safety => "safety",
            Self::TokenGate => "token_gate",
            Self::SessionLength => "session_length",
            Self::VerifyGate => "verify_gate",
            Self::ProjectRules => "project_rules",
            Self::ReplyGuard => "reply_guard",
            Self::CompactHandoff => "compact_handoff",
        }
    }

    /// `PLAN_v2.md` 4.6절(R2-M-07): `safety`만 `Closed`이고 나머지 8종은 모두 `Open`이다.
    pub const fn error_policy(self) -> ErrorPolicy {
        match self {
            Self::Safety => ErrorPolicy::Closed,
            Self::Signal
            | Self::Notice
            | Self::TokenGate
            | Self::SessionLength
            | Self::VerifyGate
            | Self::ProjectRules
            | Self::ReplyGuard
            | Self::CompactHandoff => ErrorPolicy::Open,
        }
    }

    pub const fn budget(self) -> Duration {
        match self {
            Self::Signal | Self::Notice | Self::SessionLength => Duration::from_millis(500),
            Self::Safety | Self::TokenGate => Duration::from_secs(2),
            Self::ReplyGuard => Duration::from_secs(3),
            Self::ProjectRules | Self::CompactHandoff => Duration::from_secs(4),
            Self::VerifyGate => Duration::from_secs(8),
        }
    }
}

pub(crate) struct DispatchCtx {
    pub agent: AgentId,
    pub log_kind: &'static str,
    pub forced_panic: Option<String>,
    pub started_at: Instant,
    pub total_budget: Duration,
    logged_errors: AtomicUsize,
}

impl DispatchCtx {
    pub fn new(
        agent: AgentId,
        log_kind: &'static str,
        forced_panic: Option<String>,
        total_budget: Duration,
    ) -> Self {
        Self {
            agent,
            log_kind,
            forced_panic,
            started_at: Instant::now(),
            total_budget,
            logged_errors: AtomicUsize::new(0),
        }
    }

    pub fn log_error(&self, handler_name: &str, err_name: &str) {
        self.logged_errors.fetch_add(1, Ordering::Relaxed);
        log_hook_error(Some(self.agent), self.log_kind, handler_name, err_name);
    }

    pub fn error_count(&self) -> usize {
        self.logged_errors.load(Ordering::Relaxed)
    }

    pub fn remaining_event_budget(&self) -> Duration {
        self.total_budget.saturating_sub(self.started_at.elapsed())
    }

    pub fn handler_budget(&self, handler: HandlerId) -> Duration {
        handler.budget().min(self.remaining_event_budget())
    }

    pub fn read_stdin(&self) -> std::io::Result<Vec<u8>> {
        read_stdin_with_budget(self.remaining_event_budget())
    }

    pub fn should_force_panic(&self, handler: HandlerId) -> bool {
        self.forced_panic.as_deref() == Some(handler.as_str())
    }
}

pub(crate) fn run_open_handler<T, F>(
    ctx: &DispatchCtx,
    handler: HandlerId,
    log_handler: &str,
    default: T,
    f: F,
) -> T
where
    F: FnOnce(Duration) -> T + UnwindSafe,
{
    debug_assert_eq!(handler.error_policy(), ErrorPolicy::Open);
    let force = ctx.should_force_panic(handler);
    let budget = ctx.handler_budget(handler);
    if budget.is_zero() && !force {
        ctx.log_error(log_handler, "TimeoutError");
        return default;
    }
    let errs_before = ctx.error_count();
    let start = Instant::now();
    let outcome = catch_unwind(|| {
        if force {
            panic!("injected handler panic");
        }
        f(budget)
    });
    let elapsed = start.elapsed();
    match outcome {
        Ok(val) => {
            if elapsed > budget && ctx.error_count() == errs_before {
                ctx.log_error(log_handler, "TimeoutError");
            }
            val
        }
        Err(_) => {
            ctx.log_error(log_handler, "PanicError");
            default
        }
    }
}

pub(crate) fn run_safety_closed<F>(
    ctx: &DispatchCtx,
    session: Option<&str>,
    mode: SafetyMode,
    f: F,
) -> SafetyOutcome
where
    F: FnOnce() -> SafetyOutcome + UnwindSafe,
{
    debug_assert_eq!(HandlerId::Safety.error_policy(), ErrorPolicy::Closed);
    let force = ctx.should_force_panic(HandlerId::Safety);
    let budget = ctx.handler_budget(HandlerId::Safety);
    if budget.is_zero() && !force {
        ctx.log_error(HandlerId::Safety.as_str(), "TimeoutError");
        return handlers::safety::panic_outcome_and_record(ctx.agent, session, mode);
    }
    let errs_before = ctx.error_count();
    let start = Instant::now();
    let outcome = catch_unwind(|| {
        if force {
            panic!("injected safety panic");
        }
        f()
    });
    let elapsed = start.elapsed();
    match outcome {
        Ok(out) => {
            if elapsed > budget && ctx.error_count() == errs_before {
                ctx.log_error(HandlerId::Safety.as_str(), "TimeoutError");
            }
            out
        }
        Err(_) => {
            ctx.log_error(HandlerId::Safety.as_str(), "PanicError");
            handlers::safety::panic_outcome_and_record(ctx.agent, session, mode)
        }
    }
}
