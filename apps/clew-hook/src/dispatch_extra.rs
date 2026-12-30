//! `SessionStart` 디스패처 및 단독 선택 훅 호출(`clew-hook <agent> <extra_kind>`) 호환 디스패처.

use std::env;
use std::path::Path;

use clew_agents::{parse_hook_stdin, HookInput, HookStdinOutcome, StdinErrorKind, StopDecision};
use clew_contracts::HookExtraFeature;
use clew_kernel::i18n::Lang;
use clew_kernel::profile::HookProfile;

use crate::dispatch::{dispatch_pre_tool, run_open_handler, DispatchCtx, HandlerId};
use crate::handlers;
use crate::input::{empty_object_input, io_error_python_name};
use crate::mode::effective_lang;
use crate::output::{render_session_start, render_stop, write_stdout};

fn parse_optional_json_input(
    ctx: &DispatchCtx,
    handler_name: &str,
    outcome: HookStdinOutcome,
) -> Option<HookInput> {
    match outcome {
        HookStdinOutcome::Parsed(p) => Some(*p),
        HookStdinOutcome::Malformed(StdinErrorKind::Empty) => Some(empty_object_input(ctx.agent)),
        HookStdinOutcome::OversizedShell
        | HookStdinOutcome::OversizedNonShell
        | HookStdinOutcome::Malformed(StdinErrorKind::OversizedUnknownTool) => None,
        HookStdinOutcome::Malformed(err) => {
            ctx.log_error(handler_name, err.python_error_name());
            None
        }
    }
}

pub(crate) fn dispatch_session_start(ctx: &DispatchCtx, profile: &HookProfile) {
    let want_compact = profile.has_hook_extra(ctx.agent, HookExtraFeature::CompactHandoff)
        || ctx.should_force_panic(HandlerId::CompactHandoff);
    let want_proj = profile.has_hook_extra(ctx.agent, HookExtraFeature::ProjectRules)
        || ctx.should_force_panic(HandlerId::ProjectRules);
    if !want_compact && !want_proj {
        return;
    }

    let raw = match ctx.read_stdin() {
        Ok(b) => b,
        Err(err) => {
            ctx.log_error("session_start", io_error_python_name(&err));
            return;
        }
    };
    let Some(parsed) =
        parse_optional_json_input(ctx, "session_start", parse_hook_stdin(ctx.agent, &raw))
    else {
        return;
    };

    let fallback_cwd = env::current_dir().ok();
    let mut contexts = Vec::new();
    if want_compact {
        if let Some(c) = run_open_handler(
            ctx,
            HandlerId::CompactHandoff,
            HandlerId::CompactHandoff.as_str(),
            None,
            |_| match handlers::compact_handoff::build_context(&parsed, fallback_cwd.as_deref()) {
                Ok(val) => val,
                Err(err) => {
                    ctx.log_error(
                        HandlerId::CompactHandoff.as_str(),
                        io_error_python_name(&err),
                    );
                    None
                }
            },
        ) {
            contexts.push(c);
        }
    }
    if want_proj {
        if let Some(c) = run_open_handler(
            ctx,
            HandlerId::ProjectRules,
            HandlerId::ProjectRules.as_str(),
            None,
            |_| match handlers::project_rules::build_context(&parsed, fallback_cwd.as_deref()) {
                Ok(val) => val,
                Err(_) => {
                    ctx.log_error(HandlerId::ProjectRules.as_str(), "ValueError");
                    None
                }
            },
        ) {
            contexts.push(c);
        }
    }
    if let Some(rendered) = render_session_start(&contexts) {
        write_stdout(&rendered);
    }
}

pub(crate) fn dispatch_extra_only(
    ctx: &DispatchCtx,
    profile: &HookProfile,
    feat: HookExtraFeature,
) {
    if !profile.has_hook_extra(ctx.agent, feat) {
        return;
    }
    if feat == HookExtraFeature::TokenGate {
        dispatch_pre_tool(ctx, profile, true);
        return;
    }
    if feat == HookExtraFeature::ReplyGuard && effective_lang(profile) != Lang::Ko {
        return;
    }

    let raw = match ctx.read_stdin() {
        Ok(b) => b,
        Err(err) => {
            ctx.log_error(ctx.log_kind, io_error_python_name(&err));
            return;
        }
    };
    let outcome = parse_hook_stdin(ctx.agent, &raw);
    let fallback_cwd = env::current_dir().ok();

    match feat {
        HookExtraFeature::TokenGate => {}
        HookExtraFeature::SessionLength => run_extra_session_length(ctx, outcome),
        HookExtraFeature::ReplyGuard => run_extra_reply_guard(ctx, outcome),
        HookExtraFeature::VerifyGate => {
            run_extra_verify_gate(ctx, outcome, fallback_cwd.as_deref())
        }
        HookExtraFeature::ProjectRules => {
            run_extra_project_rules(ctx, outcome, fallback_cwd.as_deref())
        }
        HookExtraFeature::CompactHandoff => {
            run_extra_compact_handoff(ctx, outcome, fallback_cwd.as_deref())
        }
    }
}

fn run_extra_session_length(ctx: &DispatchCtx, outcome: HookStdinOutcome) {
    match outcome {
        HookStdinOutcome::Parsed(parsed) => {
            if let Some(line) = run_open_handler(
                ctx,
                HandlerId::SessionLength,
                "session_length",
                None,
                |_| match handlers::session_length::check(&parsed) {
                    Ok(v) => v,
                    Err(err) => {
                        ctx.log_error("session_length", io_error_python_name(&err));
                        None
                    }
                },
            ) {
                write_stdout(&line);
            }
        }
        HookStdinOutcome::OversizedShell
        | HookStdinOutcome::OversizedNonShell
        | HookStdinOutcome::Malformed(StdinErrorKind::OversizedUnknownTool) => {}
        HookStdinOutcome::Malformed(err) => {
            ctx.log_error("session_length", err.python_error_name());
        }
    }
}

fn run_extra_reply_guard(ctx: &DispatchCtx, outcome: HookStdinOutcome) {
    let Some(parsed) = parse_optional_json_input(ctx, "reply_guard", outcome) else {
        return;
    };
    let dec = run_open_handler(
        ctx,
        HandlerId::ReplyGuard,
        "reply_guard",
        StopDecision::Allow,
        |_| {
            handlers::reply_guard::check(&parsed).unwrap_or_else(|err| {
                ctx.log_error("reply_guard", io_error_python_name(&err));
                StopDecision::Allow
            })
        },
    );
    if let Some(rendered) = render_stop(&dec) {
        write_stdout(&rendered);
    }
}

fn run_extra_verify_gate(
    ctx: &DispatchCtx,
    outcome: HookStdinOutcome,
    fallback_cwd: Option<&Path>,
) {
    let Some(parsed) = parse_optional_json_input(ctx, "verify_gate", outcome) else {
        return;
    };
    let dec = run_open_handler(
        ctx,
        HandlerId::VerifyGate,
        "verify_gate",
        StopDecision::Allow,
        |budget| {
            handlers::verify_gate::decide_with_budget(&parsed, fallback_cwd, budget).unwrap_or_else(
                |err| {
                    ctx.log_error(
                        "verify_gate",
                        handlers::verify_gate::process_error_python_name(&err),
                    );
                    StopDecision::Allow
                },
            )
        },
    );
    if let Some(rendered) = render_stop(&dec) {
        write_stdout(&rendered);
    }
}

fn run_extra_project_rules(
    ctx: &DispatchCtx,
    outcome: HookStdinOutcome,
    fallback_cwd: Option<&Path>,
) {
    let Some(parsed) = parse_optional_json_input(ctx, "project_rules", outcome) else {
        return;
    };
    if let Some(c) = run_open_handler(ctx, HandlerId::ProjectRules, "project_rules", None, |_| {
        match handlers::project_rules::build_context(&parsed, fallback_cwd) {
            Ok(v) => v,
            Err(_) => {
                ctx.log_error("project_rules", "ValueError");
                None
            }
        }
    }) {
        if let Some(rendered) = render_session_start(&[c]) {
            write_stdout(&rendered);
        }
    }
}

fn run_extra_compact_handoff(
    ctx: &DispatchCtx,
    outcome: HookStdinOutcome,
    fallback_cwd: Option<&Path>,
) {
    let ctx_out = match outcome {
        HookStdinOutcome::Parsed(parsed) => run_open_handler(
            ctx,
            HandlerId::CompactHandoff,
            "compact_handoff",
            None,
            |_| match handlers::compact_handoff::build_context(&parsed, fallback_cwd) {
                Ok(v) => v,
                Err(err) => {
                    ctx.log_error("compact_handoff", io_error_python_name(&err));
                    None
                }
            },
        ),
        HookStdinOutcome::Malformed(StdinErrorKind::Empty) => None,
        HookStdinOutcome::Malformed(
            err @ (StdinErrorKind::InvalidJson | StdinErrorKind::RecursionLimit),
        ) => {
            ctx.log_error("compact_handoff", err.python_error_name());
            run_open_handler(
                ctx,
                HandlerId::CompactHandoff,
                "compact_handoff",
                None,
                |_| match fallback_cwd {
                    Some(cwd) => match handlers::compact_handoff::build_context_at_dir(cwd) {
                        Ok(v) => v,
                        Err(e) => {
                            ctx.log_error("compact_handoff", io_error_python_name(&e));
                            None
                        }
                    },
                    None => None,
                },
            )
        }
        HookStdinOutcome::Malformed(StdinErrorKind::InvalidUtf8) => {
            ctx.log_error("compact_handoff", "UnicodeDecodeError");
            None
        }
        HookStdinOutcome::OversizedShell
        | HookStdinOutcome::OversizedNonShell
        | HookStdinOutcome::Malformed(StdinErrorKind::OversizedUnknownTool) => None,
    };
    if let Some(c) = ctx_out {
        if let Some(rendered) = render_session_start(&[c]) {
            write_stdout(&rendered);
        }
    }
}
