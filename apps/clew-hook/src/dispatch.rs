//! V3-03 단일 프로세스 훅 디스패처:
//! `stdin` 1회 시간 제한 읽기 · `profile.json` 1회 읽기 · 핸들러별 시간 예산(`budget.rs`) ·
//! 오류 정책 선언(`safety`만 `Closed`, 나머지 8종은 `Open`) · `hook_errors.<agent>.jsonl` 기록.

use std::env;
#[cfg(test)]
use std::panic::{catch_unwind, UnwindSafe};

#[cfg(test)]
use clew_agents::PreToolDecision;
use clew_agents::{
    parse_hook_stdin, supports_turn_start_notice, HookEventKind, HookInput, HookStdinOutcome,
    StdinErrorKind, StopDecision,
};
#[cfg(test)]
use clew_contracts::SafetyMode;
use clew_contracts::{AgentId, HookExtraFeature, SignalKind};
use clew_kernel::i18n::Lang;
use clew_kernel::profile::HookProfile;
use clew_kernel::state::collection;

pub(crate) use crate::budget::{run_open_handler, run_safety_closed, DispatchCtx, HandlerId};
#[cfg(test)]
pub(crate) use crate::budget::{ErrorPolicy, EVENT_TOTAL_BUDGET};
use crate::dispatch_extra::{dispatch_extra_only, dispatch_session_start};
use crate::handlers;
#[cfg(test)]
use crate::handlers::safety::SafetyOutcome;
use crate::input::{empty_object_input, io_error_python_name, resolve_forced_panic};
use crate::mode::{effective_lang, load_hook_profile};
use crate::output::{merge_pre_tool, merge_stop, render_pre_tool, render_stop, write_stdout};

pub fn run_cli() {
    let mut args = env::args().skip(1);
    let (Some(agent_raw), Some(event_raw), None) = (args.next(), args.next(), args.next()) else {
        return;
    };
    let Some(agent) = AgentId::parse(&agent_raw) else {
        return;
    };
    let Some(event) = HookEventKind::parse(agent, &event_raw) else {
        return;
    };
    if event == HookEventKind::PostTool {
        return;
    }

    let profile = load_hook_profile();
    let ctx = DispatchCtx::new(
        agent,
        event.as_log_kind(),
        resolve_forced_panic(),
        crate::budget::EVENT_TOTAL_BUDGET,
    );
    if let Some(err_name) = profile.load_error {
        ctx.log_error("_profile_extras", err_name);
    }

    match event {
        HookEventKind::PostTool => {}
        HookEventKind::PreTool => dispatch_pre_tool(&ctx, &profile, true),
        HookEventKind::SessionStart => dispatch_session_start(&ctx, &profile),
        HookEventKind::TurnStart => dispatch_turn_start(&ctx, &profile),
        HookEventKind::TurnEnd => dispatch_turn_end(&ctx, &profile),
        HookEventKind::ExtraOnly(feat) => dispatch_extra_only(&ctx, &profile, feat),
    }
}

#[cfg(test)]
pub(crate) fn evaluate_pre_tool_pair<S, T>(
    safety_mode: SafetyMode,
    run_safety: S,
    run_token_gate: T,
) -> PreToolDecision
where
    S: FnOnce() -> SafetyOutcome + UnwindSafe,
    T: FnOnce() -> Option<String> + UnwindSafe,
{
    let safety_out =
        catch_unwind(run_safety).unwrap_or_else(|_| handlers::safety::panic_outcome(safety_mode));
    let token_out = catch_unwind(run_token_gate).unwrap_or(None);
    merge_pre_tool(safety_out, token_out)
}

pub(crate) fn dispatch_pre_tool(ctx: &DispatchCtx, profile: &HookProfile, safety_always_on: bool) {
    let want_token_gate = profile.has_hook_extra(ctx.agent, HookExtraFeature::TokenGate)
        || ctx.should_force_panic(HandlerId::TokenGate);
    if !safety_always_on && !want_token_gate {
        return;
    }

    let emit_input_error = || {
        if safety_always_on {
            let decision = merge_pre_tool(
                handlers::safety::input_error_outcome(profile.safety_mode),
                None,
            );
            if let Some(rendered) = render_pre_tool(ctx.agent, &decision) {
                write_stdout(&rendered);
            }
        }
    };

    let raw = match ctx.read_stdin() {
        Ok(b) => b,
        Err(err) => {
            ctx.log_error(ctx.log_kind, io_error_python_name(&err));
            emit_input_error();
            return;
        }
    };

    let decision = match parse_hook_stdin(ctx.agent, &raw) {
        HookStdinOutcome::Malformed(err) => {
            ctx.log_error(ctx.log_kind, err.python_error_name());
            emit_input_error();
            return;
        }
        HookStdinOutcome::OversizedNonShell => return,
        HookStdinOutcome::OversizedShell => {
            let safety_out = run_safety_closed(ctx, None, profile.safety_mode, || {
                handlers::safety::oversized_outcome_and_record(ctx.agent, profile.safety_mode)
            });
            merge_pre_tool(safety_out, None)
        }
        HookStdinOutcome::Parsed(parsed) => {
            if let Some(err_name) = parsed.pre_tool_input_error {
                ctx.log_error(ctx.log_kind, err_name);
                emit_input_error();
                return;
            }
            let sess = parsed.session_id.clone();
            let safety_out = run_safety_closed(ctx, sess.as_deref(), profile.safety_mode, || {
                handlers::safety::evaluate_and_record(profile.safety_mode, &parsed)
            });
            let token_out = if want_token_gate {
                run_open_handler(
                    ctx,
                    HandlerId::TokenGate,
                    HandlerId::TokenGate.as_str(),
                    None,
                    |_| handlers::token_gate::decide(&parsed),
                )
            } else {
                None
            };
            merge_pre_tool(safety_out, token_out)
        }
    };

    if let Some(rendered) = render_pre_tool(ctx.agent, &decision) {
        write_stdout(&rendered);
    }
}

fn record_signal_step(
    ctx: &DispatchCtx,
    kind: SignalKind,
    log_name: &'static str,
    salt_opt: Option<&str>,
    stdin_outcome: Option<&HookStdinOutcome>,
) {
    run_open_handler(
        ctx,
        HandlerId::Signal,
        log_name,
        (),
        |_| match stdin_outcome {
            Some(HookStdinOutcome::Parsed(parsed)) => {
                if let Some(salt) = salt_opt {
                    if let Err(err) =
                        handlers::signal::record_with_salt(ctx.agent, kind, parsed, salt)
                    {
                        ctx.log_error(log_name, io_error_python_name(&err));
                    }
                }
            }
            Some(HookStdinOutcome::Malformed(StdinErrorKind::OversizedUnknownTool))
            | Some(HookStdinOutcome::OversizedShell)
            | Some(HookStdinOutcome::OversizedNonShell)
            | None => {}
            Some(HookStdinOutcome::Malformed(err)) => {
                ctx.log_error(log_name, err.python_error_name());
            }
        },
    );
}

fn dispatch_turn_start(ctx: &DispatchCtx, profile: &HookProfile) {
    let (collecting, salt_opt) = collection();
    let want_signal =
        (collecting && salt_opt.is_some()) || ctx.should_force_panic(HandlerId::Signal);
    let want_notice =
        supports_turn_start_notice(ctx.agent) || ctx.should_force_panic(HandlerId::Notice);
    let want_slen = profile.has_hook_extra(ctx.agent, HookExtraFeature::SessionLength)
        || ctx.should_force_panic(HandlerId::SessionLength);

    let stdin_outcome = if want_signal || want_slen {
        match ctx.read_stdin() {
            Ok(raw) => Some(parse_hook_stdin(ctx.agent, &raw)),
            Err(err) => {
                let target = if want_signal {
                    "turn_start"
                } else {
                    "session_length"
                };
                ctx.log_error(target, io_error_python_name(&err));
                None
            }
        }
    } else {
        None
    };

    if want_signal {
        record_signal_step(
            ctx,
            SignalKind::TurnStart,
            "turn_start",
            salt_opt.as_deref(),
            stdin_outcome.as_ref(),
        );
    }

    let mut out_buf = String::new();
    if want_notice {
        if let Some(line) = run_open_handler(ctx, HandlerId::Notice, "notice", None, |_| {
            handlers::notice::check(ctx.agent)
        }) {
            out_buf.push_str(&line);
        }
    }
    if want_slen {
        if let Some(line) = run_open_handler(
            ctx,
            HandlerId::SessionLength,
            "session_length",
            None,
            |_| match &stdin_outcome {
                Some(HookStdinOutcome::Parsed(parsed)) => handlers::session_length::check(parsed)
                    .unwrap_or_else(|err| {
                        ctx.log_error("session_length", io_error_python_name(&err));
                        None
                    }),
                Some(HookStdinOutcome::Malformed(err))
                    if !want_signal && *err != StdinErrorKind::OversizedUnknownTool =>
                {
                    ctx.log_error("session_length", err.python_error_name());
                    None
                }
                _ => None,
            },
        ) {
            out_buf.push_str(&line);
        }
    }
    write_stdout(&out_buf);
}

fn dispatch_turn_end(ctx: &DispatchCtx, profile: &HookProfile) {
    let (collecting, salt_opt) = collection();
    let want_signal =
        (collecting && salt_opt.is_some()) || ctx.should_force_panic(HandlerId::Signal);
    let want_reply = (profile.has_hook_extra(ctx.agent, HookExtraFeature::ReplyGuard)
        && effective_lang(profile) == Lang::Ko)
        || ctx.should_force_panic(HandlerId::ReplyGuard);
    let want_verify = profile.has_hook_extra(ctx.agent, HookExtraFeature::VerifyGate)
        || ctx.should_force_panic(HandlerId::VerifyGate);
    if !want_signal && !want_reply && !want_verify {
        return;
    }

    let stdin_outcome = match ctx.read_stdin() {
        Ok(raw) => Some(parse_hook_stdin(ctx.agent, &raw)),
        Err(err) => {
            let target = if want_signal {
                "turn_end"
            } else if want_reply {
                "reply_guard"
            } else {
                "verify_gate"
            };
            ctx.log_error(target, io_error_python_name(&err));
            return;
        }
    };

    if want_signal {
        record_signal_step(
            ctx,
            SignalKind::TurnEnd,
            "turn_end",
            salt_opt.as_deref(),
            stdin_outcome.as_ref(),
        );
    }

    let empty_fallback = empty_object_input(ctx.agent);
    let parsed_for_stop: Option<&HookInput> = match &stdin_outcome {
        Some(HookStdinOutcome::Parsed(p)) => Some(p.as_ref()),
        Some(HookStdinOutcome::Malformed(StdinErrorKind::Empty)) => Some(&empty_fallback),
        Some(HookStdinOutcome::Malformed(err))
            if !want_signal && *err != StdinErrorKind::OversizedUnknownTool =>
        {
            let target = if want_reply {
                "reply_guard"
            } else {
                "verify_gate"
            };
            ctx.log_error(target, err.python_error_name());
            None
        }
        _ => None,
    };

    let reply_dec = if want_reply {
        run_open_handler(
            ctx,
            HandlerId::ReplyGuard,
            "reply_guard",
            StopDecision::Allow,
            |_| match parsed_for_stop {
                Some(inp) => handlers::reply_guard::check(inp).unwrap_or_else(|err| {
                    ctx.log_error("reply_guard", io_error_python_name(&err));
                    StopDecision::Allow
                }),
                None => StopDecision::Allow,
            },
        )
    } else {
        StopDecision::Allow
    };

    let fallback_cwd = env::current_dir().ok();
    let verify_dec = if want_verify {
        run_open_handler(
            ctx,
            HandlerId::VerifyGate,
            "verify_gate",
            StopDecision::Allow,
            |budget| match parsed_for_stop {
                Some(inp) => {
                    handlers::verify_gate::decide_with_budget(inp, fallback_cwd.as_deref(), budget)
                        .unwrap_or_else(|err| {
                            ctx.log_error(
                                "verify_gate",
                                handlers::verify_gate::process_error_python_name(&err),
                            );
                            StopDecision::Allow
                        })
                }
                None => StopDecision::Allow,
            },
        )
    } else {
        StopDecision::Allow
    };

    if let Some(rendered) = render_stop(&merge_stop(reply_dec, verify_dec)) {
        write_stdout(&rendered);
    }
}
