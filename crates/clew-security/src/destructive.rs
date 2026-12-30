//! `safety.json`의 `programs` 인자 해석과 `destructive` 규칙 매칭.

use std::borrow::Cow;

use clew_contracts::{DestructiveRule, Policy, ProgramSpec, RuleVerdict, Shell, Verdict};

use crate::expand::{strip_colon_prefix_from_word, ExpandState};
use crate::matcher::{is_powershell_only, opt_list_matches, opts_case_insensitive};
use crate::policy_index::matching_program_ids;
use crate::syntax::{Arg, Word};
use crate::target::{classify_pipe_target, classify_target_word};
use crate::wrap::{is_option_token, split_slash_switches, EvalOut};

struct ParsedProgramInvocation<'a> {
    subcommand: Option<String>,
    flags: Vec<String>,
    operands: Vec<Cow<'a, Word>>,
}

pub(crate) fn is_destructive_program(policy: &Policy, verb: &str, shell: Shell) -> bool {
    !matching_program_ids(policy, verb, shell).is_empty()
}

pub(crate) fn check_destructive_segment<'p>(
    policy: &'p Policy,
    verb: &str,
    args: &[Arg],
    shell: Shell,
    state: &ExpandState,
    has_pipe_input: bool,
    out: &mut EvalOut<'p>,
) {
    for prog_id in matching_program_ids(policy, verb, shell) {
        if !policy
            .safety
            .destructive
            .iter()
            .any(|r| r.program == prog_id)
        {
            continue;
        }
        let Some(prog_spec) = policy.safety.programs.get(prog_id) else {
            continue;
        };

        let mut parsed = parse_program_args(prog_spec, args, shell, false);
        let mut operands_collected = false;
        for rule in &policy.safety.destructive {
            if rule.program != prog_id {
                continue;
            }
            if !rule_matches_sub_and_flags(rule, prog_spec, &parsed) {
                continue;
            }
            if !operands_collected
                && (rule.operand_prefix.is_some() || rule.verdict == RuleVerdict::ByTarget)
            {
                parsed = parse_program_args(prog_spec, args, shell, true);
                operands_collected = true;
            }
            if !rule_matches_operand_prefix(
                rule,
                &parsed,
                state,
                policy.safety.limits.max_value_bytes,
            ) {
                continue;
            }
            let (verdict, ev) = compute_rule_verdict(
                rule,
                prog_spec,
                &parsed,
                shell,
                state,
                has_pipe_input,
                policy,
            );
            if verdict > Verdict::Allow {
                out.push_finding(verdict, rule.id.as_str(), rule.message.as_str(), &ev);
            }
        }
    }
}

#[inline]
fn push_unique_flag(flags: &mut Vec<String>, fk: &str) {
    if !flags.iter().any(|x| x == fk) {
        flags.push(fk.to_string());
    }
}

fn parse_program_args<'a>(
    prog: &ProgramSpec,
    args: &'a [Arg],
    shell: Shell,
    collect_operands: bool,
) -> ParsedProgramInvocation<'a> {
    let ci = opts_case_insensitive(prog.slash, false, &prog.shell);
    let no_dd = prog.slash || is_powershell_only(&prog.shell);
    let allow_ps_colon = shell == Shell::PowerShell || is_powershell_only(&prog.shell);
    let expects_sub = !prog.sub.is_empty();

    let mut subcommand: Option<String> = None;
    let mut flags: Vec<String> = Vec::new();
    let mut operands: Vec<Cow<'a, Word>> = Vec::new();
    let mut last_plain_flag: Option<&'a str> = None;
    let mut in_opts = true;
    let mut k = 0usize;

    while k < args.len() {
        let cur_arg = &args[k];
        let Some(first_w) = cur_arg.words.first() else {
            k += 1;
            continue;
        };
        let surf = first_w.surface_cow();

        if in_opts && !no_dd && surf == "--" {
            in_opts = false;
            k += 1;
            continue;
        }

        let sub_val_opts: &[String] = subcommand
            .as_ref()
            .and_then(|sc| prog.sub.get(sc))
            .map_or(&[], |s| s.value_opts.as_slice());

        if in_opts && is_option_token(&surf, prog.slash) {
            if let Some(lit) = first_w.as_single_lit() {
                if last_plain_flag == Some(lit) {
                    k += 1;
                    continue;
                }
            }

            if prog.slash && surf.starts_with('/') {
                if !surf[1..].contains(['/', ':']) {
                    let sw = surf.as_ref();
                    if opt_list_matches(&prog.operand_opts, sw, ci) {
                        if let Some(next_arg) = args.get(k + 1) {
                            if collect_operands {
                                operands.extend(next_arg.words.iter().map(Cow::Borrowed));
                            }
                            k += 2;
                        } else {
                            k += 1;
                        }
                    } else if opt_list_matches(&prog.value_opts, sw, ci)
                        || opt_list_matches(sub_val_opts, sw, ci)
                    {
                        k += if args.get(k + 1).is_some() { 2 } else { 1 };
                    } else {
                        push_unique_flag(&mut flags, sw);
                        last_plain_flag = first_w.as_single_lit();
                        k += 1;
                    }
                    continue;
                }
                let switches = split_slash_switches(&surf);
                for (si, sw) in switches.iter().enumerate() {
                    if let Some((sw_head, rhs)) = sw.split_once(':') {
                        let fk = format!("{sw_head}:");
                        if opt_list_matches(&prog.operand_opts, &fk, ci) {
                            if collect_operands {
                                operands.push(Cow::Owned(Word::literal(rhs, false)));
                            }
                        } else {
                            push_unique_flag(&mut flags, &fk);
                        }
                    } else if si + 1 == switches.len()
                        && opt_list_matches(&prog.operand_opts, sw, ci)
                    {
                        if let Some(next_arg) = args.get(k + 1) {
                            if collect_operands {
                                operands.extend(next_arg.words.iter().map(Cow::Borrowed));
                            }
                            k += 1;
                        }
                    } else if si + 1 == switches.len()
                        && (opt_list_matches(&prog.value_opts, sw, ci)
                            || opt_list_matches(sub_val_opts, sw, ci))
                    {
                        if args.get(k + 1).is_some() {
                            k += 1;
                        }
                    } else {
                        push_unique_flag(&mut flags, sw);
                    }
                }
                k += 1;
                continue;
            }

            // PowerShell `-Force:$false` / `-Path:target` 처리
            if allow_ps_colon && surf.starts_with('-') {
                if let Some((opt_head, colon_val)) = surf.split_once(':') {
                    let fk = format!("{opt_head}=");
                    let is_val_opt = opt_list_matches(&prog.value_opts, &fk, ci)
                        || opt_list_matches(sub_val_opts, &fk, ci);
                    let is_op_opt = opt_list_matches(&prog.operand_opts, &fk, ci);
                    if is_op_opt {
                        if collect_operands {
                            if let Some(val_w) = strip_colon_prefix_from_word(first_w) {
                                operands.push(Cow::Owned(val_w));
                            }
                            operands.extend(cur_arg.words[1..].iter().map(Cow::Borrowed));
                        }
                        k += 1;
                        continue;
                    }
                    if is_val_opt || colon_val.eq_ignore_ascii_case("$false") {
                        k += 1;
                        continue;
                    }
                    push_unique_flag(&mut flags, &fk);
                    k += 1;
                    continue;
                }
            }

            if let Some((opt_head, rhs)) = surf.split_once('=') {
                let fk = format!("{opt_head}=");
                if opt_list_matches(&prog.operand_opts, &fk, ci) {
                    if collect_operands {
                        operands.push(Cow::Owned(Word::literal(rhs, false)));
                    }
                } else {
                    push_unique_flag(&mut flags, &fk);
                }
                k += 1;
                continue;
            }

            if opt_list_matches(&prog.operand_opts, &surf, ci) {
                if let Some(next_arg) = args.get(k + 1) {
                    if collect_operands {
                        operands.extend(next_arg.words.iter().map(Cow::Borrowed));
                    }
                    k += 2;
                } else {
                    k += 1;
                }
                continue;
            }

            if opt_list_matches(&prog.value_opts, &surf, ci)
                || opt_list_matches(sub_val_opts, &surf, ci)
            {
                k += if args.get(k + 1).is_some() { 2 } else { 1 };
                continue;
            }

            if prog.bundle && surf.starts_with('-') && !surf.starts_with("--") && surf.len() > 2 {
                let body = &surf[1..];
                let mut step = 1usize;
                for (ci_pos, ch) in body.char_indices() {
                    let single = format!("-{ch}");
                    let rest = &body[ci_pos + ch.len_utf8()..];
                    if opt_list_matches(&prog.operand_opts, &single, ci) {
                        if !rest.is_empty() {
                            if collect_operands {
                                operands.push(Cow::Owned(Word::literal(rest, false)));
                            }
                        } else if let Some(next_arg) = args.get(k + 1) {
                            if collect_operands {
                                operands.extend(next_arg.words.iter().map(Cow::Borrowed));
                            }
                            step = 2;
                        }
                        break;
                    }
                    if opt_list_matches(&prog.value_opts, &single, ci)
                        || opt_list_matches(sub_val_opts, &single, ci)
                    {
                        if rest.is_empty() && args.get(k + 1).is_some() {
                            step = 2;
                        }
                        break;
                    }
                    push_unique_flag(&mut flags, &single);
                }
                k += step;
                continue;
            }

            push_unique_flag(&mut flags, &surf);
            last_plain_flag = first_w.as_single_lit();
            k += 1;
            continue;
        }

        if expects_sub && subcommand.is_none() && in_opts {
            subcommand = Some(surf.into_owned());
            last_plain_flag = None;
            k += 1;
            continue;
        }

        if collect_operands {
            operands.extend(cur_arg.words.iter().map(Cow::Borrowed));
        }
        k += 1;
    }

    ParsedProgramInvocation {
        subcommand,
        flags,
        operands,
    }
}

fn rule_matches_sub_and_flags(
    rule: &DestructiveRule,
    prog: &ProgramSpec,
    parsed: &ParsedProgramInvocation<'_>,
) -> bool {
    let ci = opts_case_insensitive(prog.slash, false, &prog.shell);
    if let Some(ref req_sub) = rule.subcommand {
        // 명세 3.4절: git의 하위 명령은 대소문자를 그대로 비교한다 (`slash`나 PS/Cmd 전용이면 무시).
        let sub_matches = parsed.subcommand.as_deref().is_some_and(|actual| {
            if ci {
                actual.eq_ignore_ascii_case(req_sub)
            } else {
                actual == req_sub
            }
        });
        if !sub_matches {
            return false;
        }
    }

    if !rule.flags_none.is_empty()
        && parsed
            .flags
            .iter()
            .any(|f| opt_list_matches(&rule.flags_none, f, ci))
    {
        return false;
    }

    for or_group in &rule.flags_all {
        let group_hit = parsed
            .flags
            .iter()
            .any(|f| opt_list_matches(or_group, f, ci));
        if !group_hit {
            return false;
        }
    }
    true
}

fn rule_matches_operand_prefix(
    rule: &DestructiveRule,
    parsed: &ParsedProgramInvocation<'_>,
    state: &ExpandState,
    max_value_bytes: usize,
) -> bool {
    if let Some(ref pref) = rule.operand_prefix {
        return parsed.operands.iter().any(|w| {
            state
                .expand_word(w, max_value_bytes, false)
                .iter()
                .any(|ew| {
                    ew.as_static()
                        .is_some_and(|s| s.starts_with(pref.as_str()) && s.len() > pref.len())
                })
        });
    }
    true
}

fn compute_rule_verdict(
    rule: &DestructiveRule,
    prog: &ProgramSpec,
    parsed: &ParsedProgramInvocation,
    shell: Shell,
    state: &ExpandState,
    has_pipe_input: bool,
    policy: &Policy,
) -> (Verdict, String) {
    if let Some(fixed) = rule.verdict.fixed() {
        let ev = parsed
            .subcommand
            .clone()
            .or_else(|| parsed.flags.first().cloned())
            .unwrap_or_else(|| rule.program.clone());
        return (fixed, ev);
    }

    debug_assert_eq!(rule.verdict, RuleVerdict::ByTarget);
    let mut best = Verdict::Allow;
    let mut best_ev = String::new();

    for op_word in &parsed.operands {
        let classes =
            classify_target_word(op_word, state, shell, policy.safety.limits.max_value_bytes);
        for class in classes {
            let v = policy.safety.target_verdicts.verdict_for(class);
            if v > best {
                best = v;
                best_ev = safe_target_evidence(op_word);
            }
        }
    }

    if has_pipe_input && (prog.pipe_operand || parsed.operands.is_empty()) {
        let class = classify_pipe_target();
        let v = policy.safety.target_verdicts.verdict_for(class);
        if v > best {
            best = v;
            best_ev = "pipe".to_string();
        }
    }

    (best, best_ev)
}

fn safe_target_evidence(word: &Word) -> String {
    // 변수 값에 비밀이 들어 있을 수 있으므로 정적 리터럴이 아니면 표면 기호만 남긴다.
    let s = word.surface_text();
    s.rsplit(['/', '\\'])
        .next()
        .filter(|leaf| !leaf.is_empty())
        .unwrap_or(s.as_str())
        .to_string()
}
