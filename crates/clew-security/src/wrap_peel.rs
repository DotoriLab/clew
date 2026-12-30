//! 접두 명령(`prefixes`) 벗기기와 공통 옵션(붙은 슬래시 `/c"..."` 포함) 스캔 보조.
//! 안쪽 명령 문자열 생성은 `text_flow_expand.rs`의 단일 함수를 공유한다.

use clew_contracts::{Policy, PrefixSpec, Shell, WrapperSpec};

use crate::expand::{strip_colon_prefix_from_word, ExpandState};
use crate::keywords::is_posix_assignment_arg;
use crate::matcher::{is_powershell_only, opt_list_matches, opts_case_insensitive};
use crate::secret_role::strip_delim_prefix_from_word;
use crate::syntax::{Arg, Word, WordPart};
use crate::text_flow::{
    combine_script_texts, expand_arg_for_text_target, expand_args_for_text,
    expand_word_for_text_target, run_script_texts_at_depth, ScriptBatchSpec, ScriptText,
};
use crate::wrap::EvalOut;
pub(crate) use crate::wrap_payload::{
    rem_needs_shell_reparse, scan_payload_operand_args, PayloadOperandScan,
};

#[derive(Clone, Copy)]
pub(crate) struct OptScanFlags {
    pub bundle: bool,
    pub slash: bool,
    pub allow_ps_colon: bool,
    pub ci: bool,
}

pub(crate) struct TextExpandCtx<'a, 'p> {
    pub policy: &'p Policy,
    pub stdin_texts: &'a [ScriptText],
    pub state: &'a ExpandState,
    pub depth: usize,
}

pub(crate) struct PrefixPeelEnv<'a, 'p> {
    pub policy: &'p Policy,
    pub stdin_texts: &'a [ScriptText],
    pub shell: Shell,
    pub depth: usize,
    pub skip_rest_reparse: bool,
}

pub(crate) enum PrefixPeel<'a> {
    StopAllow,
    Remaining(&'a [Arg]),
}

pub(crate) fn peel_one_prefix<'a, 'p>(
    env: &mut PrefixPeelEnv<'_, 'p>,
    pref: &'p PrefixSpec,
    verb: &str,
    args: &'a [Arg],
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) -> PrefixPeel<'a> {
    let policy = env.policy;
    let stdin_texts = env.stdin_texts;
    let shell = env.shell;
    let depth = env.depth;
    let max_cmd = policy.safety.limits.max_command_bytes;
    let ci = opts_case_insensitive(pref.slash, false, &pref.shell);
    let no_dd = pref.slash || is_powershell_only(&pref.shell);
    let flags = OptScanFlags {
        bundle: pref.bundle,
        slash: pref.slash,
        allow_ps_colon: shell == Shell::PowerShell,
        ci,
    };
    let (mut k, mut skipped) = (0usize, 0usize);
    let mut leading_ops: Vec<Arg> = Vec::new();
    let mut cmd_start_title = shell == Shell::Cmd && verb == "start";

    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if !no_dd && surf == "--" {
            k += 1;
            break;
        }
        if verb == "env" && surf == "-" {
            k += 1;
            continue;
        }
        if is_option_token(&surf, pref.slash) {
            if opt_matches_with_bundle(&pref.stop_if, &surf, pref.bundle, pref.slash, ci) {
                return PrefixPeel::StopAllow;
            }
            let tctx = TextExpandCtx {
                policy,
                stdin_texts,
                state,
                depth,
            };
            if let Some((payload_vals, step)) =
                extract_payload_opt_texts(&pref.payload_opt, args, k, flags, Some(shell), &tctx)
            {
                let tail_scripts =
                    expand_args_for_text(policy, &args[k + step..], stdin_texts, state, depth);
                let comb_a = combine_script_texts(&payload_vals, &tail_scripts, " ", max_cmd);
                let bspec = ScriptBatchSpec {
                    sub_stdin: stdin_texts,
                    inner_shell: shell,
                    clear_cwd: false,
                    eval_depth: depth,
                };
                run_script_texts_at_depth(policy, &comb_a, &bspec, state, out);
                if !leading_ops.is_empty() && matches!(verb, "start-process" | "saps" | "start") {
                    let lead_scripts =
                        expand_args_for_text(policy, &leading_ops, stdin_texts, state, depth);
                    let comb_b = combine_script_texts(&lead_scripts, &payload_vals, " ", max_cmd);
                    run_script_texts_at_depth(policy, &comb_b, &bspec, state, out);
                }
                return PrefixPeel::StopAllow;
            }
            if let Some(step) = match_opt_step(&pref.value_opts, args, k, flags) {
                k += step;
                continue;
            }
            k += 1;
            continue;
        }
        if pref.assignments && is_posix_assignment_arg(&args[k]) {
            k += 1;
            continue;
        }
        // 예외 6: `cmd`의 `start "창 제목"` 첫 따옴표 인자는 명령이 아니다.
        if cmd_start_title {
            cmd_start_title = false;
            if w.has_quotes() {
                k += 1;
                continue;
            }
        }
        if skipped < pref.skip_operands {
            skipped += 1;
            leading_ops.push(args[k].clone());
            k += 1;
            continue;
        }
        break;
    }

    let rem = &args[k..];
    if pref.rest && !rem.is_empty() && !env.skip_rest_reparse {
        if rem_needs_shell_reparse(rem) {
            let joined = expand_args_for_text(policy, rem, stdin_texts, state, depth);
            let bspec = ScriptBatchSpec {
                sub_stdin: stdin_texts,
                inner_shell: shell,
                clear_cwd: false,
                eval_depth: depth,
            };
            run_script_texts_at_depth(policy, &joined, &bspec, state, out);
        } else {
            env.skip_rest_reparse = true;
        }
    }
    PrefixPeel::Remaining(rem)
}

pub(crate) fn is_option_token(surf: &str, slash: bool) -> bool {
    (slash && surf.starts_with('/') && surf.len() > 1) || (surf.starts_with('-') && surf.len() > 1)
}

pub(crate) fn wrapper_has_slash_opts(wrap: &WrapperSpec) -> bool {
    wrap.slash
        || [
            wrap.payload_opt.as_slice(),
            wrap.encoded_opt.as_slice(),
            wrap.stop_if.as_slice(),
            wrap.value_opts.as_slice(),
        ]
        .into_iter()
        .flatten()
        .any(|opt| opt.starts_with('/'))
}

pub(crate) fn is_wrapper_opt_token(surf: &str, slash: bool, has_slash_opts: bool) -> bool {
    let head = surf.split_once(':').map_or(surf, |(h, _)| h);
    is_option_token(surf, slash)
        || (has_slash_opts
            && head.starts_with('/')
            && head.len() > 1
            && !head[1..].contains('/')
            && !head.to_ascii_lowercase().ends_with(".ps1"))
}

pub(crate) fn split_slash_switches(surf: &str) -> Vec<String> {
    let norm = surf.strip_prefix("//").map_or(surf, |_| &surf[1..]);
    if !norm.starts_with('/') {
        return vec![norm.to_string()];
    }
    let (head_part, colon_tail) = norm
        .find(':')
        .map_or((norm, ""), |idx| (&norm[..idx], &norm[idx..]));
    let mut out: Vec<String> = head_part[1..]
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| format!("/{p}"))
        .collect();
    if !colon_tail.is_empty() {
        match out.last_mut() {
            Some(last) => last.push_str(colon_tail),
            None => out.push(format!("/{colon_tail}")),
        }
    }
    out
}

pub(crate) fn opt_matches_with_bundle(
    patterns: &[String],
    surf: &str,
    bundle: bool,
    slash: bool,
    ci: bool,
) -> bool {
    if patterns.is_empty() {
        return false;
    }
    if slash && surf.starts_with('/') {
        return split_slash_switches(surf)
            .iter()
            .any(|sw| opt_list_matches(patterns, sw, ci));
    }
    if let Some((h, _)) = surf.split_once('=') {
        return opt_list_matches(patterns, &format!("{h}="), ci);
    }
    if ci && surf.starts_with('-') {
        if let Some((h, _)) = surf.split_once(':') {
            return opt_list_matches(patterns, &format!("{h}="), ci);
        }
    }
    if opt_list_matches(patterns, surf, ci) {
        return true;
    }
    bundle
        && surf.starts_with('-')
        && !surf.starts_with("--")
        && surf.len() > 2
        && surf[1..]
            .chars()
            .any(|ch| opt_list_matches(patterns, &format!("-{ch}"), ci))
}

/// 값 옵션이 현재 토큰만 소비하는지(1) 다음 토큰까지 소비하는지(2) 할당 없이 계산한다.
pub(crate) fn match_opt_step(
    patterns: &[String],
    args: &[Arg],
    idx: usize,
    flags: OptScanFlags,
) -> Option<usize> {
    let OptScanFlags {
        bundle,
        slash,
        allow_ps_colon,
        ci,
    } = flags;
    if patterns.is_empty() {
        return None;
    }
    let w = args[idx].words.first()?;
    let surf = w.surface_cow();
    let step_next = if args.get(idx + 1).is_some() { 2 } else { 1 };
    if slash && surf.starts_with('/') {
        let attached = extract_slash_tail_word(patterns, w, ci)?;
        return Some(if attached.is_some() { 1 } else { step_next });
    }
    if let Some((opt_head, _)) = surf.split_once('=') {
        if opt_list_matches(patterns, &format!("{opt_head}="), ci) {
            return Some(1);
        }
    }
    if allow_ps_colon && (surf.starts_with('-') || (!slash && surf.starts_with('/'))) {
        if let Some((opt_head, _)) = surf.split_once(':') {
            let probe = if surf.starts_with('/') {
                format!("{opt_head}:")
            } else {
                format!("{opt_head}=")
            };
            if opt_list_matches(patterns, &probe, ci) {
                return Some(1);
            }
        }
    }
    if opt_list_matches(patterns, &surf, ci) {
        return Some(step_next);
    }
    if bundle && surf.starts_with('-') && !surf.starts_with("--") && surf.len() > 2 {
        let body = &surf[1..];
        for (ci_pos, ch) in body.char_indices() {
            if opt_list_matches(patterns, &format!("-{ch}"), ci) {
                let rest = &body[ci_pos + ch.len_utf8()..];
                return Some(if rest.is_empty() { step_next } else { 1 });
            }
        }
    }
    None
}

/// `payload_opt` 값을 단일 두 벌 글 생성기로 추출한다.
pub(crate) fn extract_payload_opt_texts(
    patterns: &[String],
    args: &[Arg],
    idx: usize,
    flags: OptScanFlags,
    target_shell: Option<Shell>,
    ctx: &TextExpandCtx<'_, '_>,
) -> Option<(Vec<ScriptText>, usize)> {
    let OptScanFlags {
        bundle,
        slash,
        allow_ps_colon,
        ci,
    } = flags;
    let TextExpandCtx {
        policy,
        stdin_texts,
        state,
        depth,
    } = *ctx;
    if patterns.is_empty() {
        return None;
    }
    let w = args[idx].words.first()?;
    let surf = w.surface_cow();
    let next_expanded = || -> (Vec<ScriptText>, usize) {
        if let Some(na) = args.get(idx + 1) {
            (
                expand_arg_for_text_target(policy, na, target_shell, stdin_texts, state, depth),
                2,
            )
        } else {
            (
                vec![ScriptText {
                    text: String::new(),
                    transformed: false,
                    secret_only: false,
                }],
                1,
            )
        }
    };
    if slash && surf.starts_with('/') {
        let attached = extract_slash_tail_word(patterns, w, ci)?;
        return Some(match attached {
            Some(tw) => (
                expand_word_for_text_target(policy, &tw, target_shell, stdin_texts, state, depth),
                1,
            ),
            None => next_expanded(),
        });
    }
    if let Some((opt_head, _)) = surf.split_once('=') {
        if opt_list_matches(patterns, &format!("{opt_head}="), ci) {
            let vw = strip_delim_prefix_from_word(w, '=')?;
            return Some((
                expand_word_for_text_target(policy, &vw, target_shell, stdin_texts, state, depth),
                1,
            ));
        }
    }
    if allow_ps_colon && (surf.starts_with('-') || (!slash && surf.starts_with('/'))) {
        if let Some((opt_head, _)) = surf.split_once(':') {
            let probe = if surf.starts_with('/') {
                format!("{opt_head}:")
            } else {
                format!("{opt_head}=")
            };
            if opt_list_matches(patterns, &probe, ci) {
                let vw = strip_colon_prefix_from_word(w)?;
                return Some((
                    expand_word_for_text_target(
                        policy,
                        &vw,
                        target_shell,
                        stdin_texts,
                        state,
                        depth,
                    ),
                    1,
                ));
            }
        }
    }
    if opt_list_matches(patterns, &surf, ci) {
        return Some(next_expanded());
    }
    if bundle && surf.starts_with('-') && !surf.starts_with("--") && surf.len() > 2 {
        let body = &surf[1..];
        for (ci_pos, ch) in body.char_indices() {
            if opt_list_matches(patterns, &format!("-{ch}"), ci) {
                let rest = &body[ci_pos + ch.len_utf8()..];
                if !rest.is_empty() {
                    let tw = strip_bundled_opt_prefix(w, 1 + ci_pos + ch.len_utf8());
                    return Some((
                        expand_word_for_text_target(
                            policy,
                            &tw,
                            target_shell,
                            stdin_texts,
                            state,
                            depth,
                        ),
                        1,
                    ));
                }
                return Some(next_expanded());
            }
        }
    }
    None
}

/// `/c"type $f"` · `/s/c"..."` · `/c:...`에서 매칭되면 붙은 값 `Some(Some(Word))` 또는 분리된 값 `Some(None)`을 돌려준다.
pub(crate) fn extract_slash_tail_word(
    patterns: &[String],
    word: &Word,
    ci: bool,
) -> Option<Option<Word>> {
    let WordPart::Literal {
        text: head_lit,
        quoted: false,
    } = word.parts.first()?
    else {
        return None;
    };
    let head = head_lit.strip_prefix("//").map_or(head_lit.as_str(), |r| {
        &head_lit[head_lit.len() - r.len() - 1..]
    });
    if !head.starts_with('/') {
        return None;
    }

    let mut pos = 0usize;
    while pos < head.len() && head.as_bytes()[pos] == b'/' {
        let next_slash = head[pos + 1..]
            .find('/')
            .map_or(head.len(), |rel| pos + 1 + rel);
        let sw_seg = &head[pos..next_slash];

        if let Some((sw_head, after_col)) = sw_seg.split_once(':') {
            if opt_list_matches(patterns, &format!("{sw_head}:"), ci) {
                return Some(Some(build_tail_word(after_col, &word.parts[1..])));
            }
            pos = next_slash;
            continue;
        }
        if opt_list_matches(patterns, sw_seg, ci) {
            let rem_unquoted = &head[next_slash..];
            if rem_unquoted.is_empty() && word.parts.len() == 1 {
                return Some(None);
            }
            return Some(Some(build_tail_word(rem_unquoted, &word.parts[1..])));
        }
        if let Some(first_ch) = sw_seg.strip_prefix('/').and_then(|s| s.chars().next()) {
            let split_at = 1 + first_ch.len_utf8();
            if sw_seg.len() >= split_at && opt_list_matches(patterns, &sw_seg[..split_at], ci) {
                let rem_unquoted = &head[pos + split_at..];
                if rem_unquoted.is_empty() && word.parts.len() == 1 {
                    return Some(None);
                }
                return Some(Some(build_tail_word(rem_unquoted, &word.parts[1..])));
            }
        }
        pos = next_slash;
    }
    None
}

fn strip_bundled_opt_prefix(word: &Word, byte_offset: usize) -> Word {
    if let Some(WordPart::Literal {
        text,
        quoted: false,
    }) = word.parts.first()
    {
        if byte_offset <= text.len() {
            return build_tail_word(&text[byte_offset..], &word.parts[1..]);
        }
    }
    word.clone()
}

fn build_tail_word(rem_unquoted: &str, rest_parts: &[WordPart]) -> Word {
    let mut parts = Vec::with_capacity(1 + rest_parts.len());
    if !rem_unquoted.is_empty() {
        parts.push(WordPart::Literal {
            text: rem_unquoted.into(),
            quoted: false,
        });
    }
    parts.extend_from_slice(rest_parts);
    Word::from_parts(parts)
}
