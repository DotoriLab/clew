//! 파이프라인의 비밀 이름 전달(`emit` → 경로 읽기), 접두·예약어 벗기기, 파이프 통째 폴더 `walks`.

use clew_contracts::{ArgRole, Policy, Shell};

use crate::dotnet::{ps_args_have_dotnet_reader, reader_reads_content};
use crate::expand::{ExpandState, FlowItem};
use crate::keywords::is_posix_assignment_arg;
use crate::keywords_ps::peel_ps_assignments;
use crate::matcher::{
    is_cat_or_type, is_ps_foreach_object, is_ps_get_content, is_ps_select_string,
    normalize_program_name_cow, opt_name_matches,
};
use crate::name_flow_filter::{stage_clears_pipe_walks, stage_strips_pipe_fileinfo};
use crate::pipe_emit::{
    apply_one_pipe_stage, eval_node_names, flow_item_probe, unwrap_simple_segment,
};
use crate::secret_name::{
    check_include_filter_secret, check_secret_file_with_cwd, check_secret_glob,
    filter_and_include_hit_walk_samples, include_hits_walk_samples, GlobSecretCheck,
};
use crate::secret_read::find_reader;
use crate::secret_tar::resolve_walk_dir;
use crate::syntax::{Arg, Node, Word, WordPart};
use crate::walks::{parse_find_pipe_walk, parse_ps_emit_dir_walk, FindPipeWalk, PsPipeWalk};
use crate::wrap::EvalOut;
use crate::wrap_peel::{peel_one_prefix, PrefixPeel, PrefixPeelEnv};
use crate::wrap_wrapper::{find_prefix, resolve_program_token};
use crate::wrap_xargs::parse_xargs_options;
use crate::WalkRequest;

/// 파이프 구간의 앞머리에 붙은 예약어, 인라인 대입, 접두 명령(`sudo`, `timeout` 등)을 벗긴 인자 열을 돌려준다.
pub(crate) fn peel_pipe_stage_args<'a>(
    policy: &Policy,
    mut args: &'a [Arg],
    shell: Shell,
    state: &ExpandState,
) -> &'a [Arg] {
    if shell == Shell::PowerShell {
        if let Some((_, rem)) = peel_ps_assignments(args) {
            args = rem;
        }
    }
    while let Some(kw) = args
        .first()
        .and_then(|a| a.words.first())
        .and_then(Word::unquoted_literal)
    {
        let is_kw = match shell {
            Shell::Posix | Shell::ClewSh | Shell::Unknown => matches!(
                kw,
                "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!" | "coproc" | "{"
            ),
            Shell::PowerShell => [
                "if", "elseif", "else", "while", "do", "until", "try", "catch", "finally",
                "return", "throw", "begin", "process", "end",
            ]
            .iter()
            .any(|k| kw.eq_ignore_ascii_case(k)),
            Shell::Cmd => kw.eq_ignore_ascii_case("else") || kw.eq_ignore_ascii_case("call"),
        };
        if is_kw {
            args = &args[1..];
        } else {
            break;
        }
    }

    let mut owned_sub: Option<ExpandState> = None;
    let mut steps = 0usize;
    loop {
        if args.is_empty() || steps >= policy.safety.limits.max_depth {
            break;
        }
        if matches!(shell, Shell::Posix | Shell::ClewSh)
            && args.len() > 1
            && is_posix_assignment_arg(&args[0])
        {
            args = &args[1..];
            continue;
        }
        let Some(fw) = args[0].words.first() else {
            break;
        };
        let cur_st = owned_sub.as_ref().unwrap_or(state);
        let Some(raw) = resolve_program_token(fw, cur_st, policy) else {
            break;
        };
        let verb = normalize_program_name_cow(&raw);
        if verb == "xargs" {
            break;
        }
        let Some(pref) = find_prefix(policy, &verb, shell) else {
            break;
        };
        steps += 1;
        let mut dummy = EvalOut::default();
        let sub = owned_sub.get_or_insert_with(|| state.clone());
        let mut penv = PrefixPeelEnv {
            policy,
            stdin_texts: &[],
            shell,
            depth: steps,
            skip_rest_reparse: true,
        };
        match peel_one_prefix(&mut penv, pref, &verb, &args[1..], sub, &mut dummy) {
            PrefixPeel::StopAllow => return &[],
            PrefixPeel::Remaining(rem) => args = rem,
        }
    }
    args
}

pub(crate) fn check_pipeline_secrets<'p>(
    policy: &'p Policy,
    stages: &[Node],
    shell: Shell,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let mut prev_chk: Option<&Node> = None;
    let mut has_any_consumer = false;
    for st in stages.iter().skip(1) {
        if prev_chk.is_some_and(|p| crate::wrap_exec::same_idempotent_pipe_stage(p, st)) {
            continue;
        }
        prev_chk = Some(st);
        if unwrap_simple_segment(st).is_some_and(|seg| {
            let eff = peel_pipe_stage_args(policy, &seg.args, shell, state);
            !matches!(
                classify_pipe_consumer(policy, eff, shell, state),
                PipeConsumer::None
            )
        }) {
            has_any_consumer = true;
            break;
        }
    }
    if !has_any_consumer {
        return;
    }

    let mut st_flow = state.clone();
    st_flow.shell = shell;
    let mut current_items: Vec<FlowItem> = stages.first().map_or_else(Vec::new, |first| {
        eval_node_names(policy, first, &st_flow, 0)
    });

    let mut pending_ps: Option<PsPipeWalk> = stages
        .first()
        .and_then(unwrap_simple_segment)
        .and_then(|s| parse_ps_emit_dir_walk(s, shell, state, policy));
    let mut pending_find: Option<FindPipeWalk> = stages
        .first()
        .and_then(unwrap_simple_segment)
        .and_then(|s| parse_find_pipe_walk(policy, s, shell, state));
    let mut ps_sls_safe = false;

    for stage in stages.iter().skip(1) {
        let Some(seg) = unwrap_simple_segment(stage) else {
            continue;
        };
        let eff_args = peel_pipe_stage_args(policy, &seg.args, shell, state);
        let consumer = classify_pipe_consumer(policy, eff_args, shell, state);

        if !matches!(consumer, PipeConsumer::None) {
            check_consumed_flow_items(policy, &current_items, &consumer, ps_sls_safe, state, out);
            emit_pending_pipe_walks(
                policy,
                &consumer,
                pending_ps.as_ref(),
                pending_find.as_ref(),
                ps_sls_safe,
                state,
                out,
            );
        }

        if stage_clears_pipe_walks(eff_args, shell) {
            pending_ps = None;
            pending_find = None;
        }
        if stage_strips_pipe_fileinfo(eff_args) {
            ps_sls_safe = true;
            for it in &mut current_items {
                it.file_info = false;
            }
        }
        apply_one_pipe_stage(policy, stage, &mut current_items, &st_flow, 0);

        if let Some(ps_w) = parse_ps_emit_dir_walk(seg, shell, state, policy) {
            pending_ps = Some(ps_w);
            ps_sls_safe = false;
        }
        if let Some(find_w) = parse_find_pipe_walk(policy, seg, shell, state) {
            pending_find = Some(find_w);
        }
    }
}

fn check_consumed_flow_items<'p>(
    policy: &'p Policy,
    items: &[FlowItem],
    consumer: &PipeConsumer,
    ps_sls_safe: bool,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let name_cwd = state.name_cwd_fallback();
    for it in items {
        let accepts = match consumer {
            PipeConsumer::PathReader => true,
            PipeConsumer::SelectString => it.file_info && !ps_sls_safe,
            PipeConsumer::OnlyFromPs => it.ps_emit,
            PipeConsumer::None => false,
        };
        if !accepts {
            continue;
        }
        let Some(probe) = flow_item_probe(it) else {
            continue;
        };
        if state.is_renamed_secret(&probe) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-read",
                "파이프로 전달된 비밀 파일 읽기가 차단되었습니다.",
                &probe,
            );
            continue;
        }
        if let Some(hit) =
            check_secret_file_with_cwd(policy, &probe, name_cwd, state.workspace_has_drive)
        {
            out.push_finding(
                policy.secrets.verdict,
                "secret-read",
                "파이프로 전달된 비밀 파일 읽기가 차단되었습니다.",
                &hit,
            );
            continue;
        }
        if let GlobSecretCheck::SecretOnly(gh) = check_secret_glob(policy, &probe) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-read",
                "파이프로 전달된 비밀 글롭 읽기가 차단되었습니다.",
                &gh,
            );
        }
    }
}

fn emit_pending_pipe_walks<'p>(
    policy: &'p Policy,
    consumer: &PipeConsumer,
    pending_ps: Option<&PsPipeWalk>,
    pending_find: Option<&FindPipeWalk>,
    ps_sls_safe: bool,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    if let Some(psw) = pending_ps {
        for inc_val in psw.filters.iter().chain(psw.includes.iter()) {
            if let Some(hit) = check_include_filter_secret(policy, inc_val) {
                out.push_finding(
                    policy.secrets.verdict,
                    "secret-read",
                    "포함 필터의 비밀 파일 읽기가 차단되었습니다.",
                    &hit,
                );
            }
        }
        let sls_blocked_walk =
            matches!(consumer, PipeConsumer::SelectString) && (ps_sls_safe || psw.name_only);
        if !sls_blocked_walk
            && filter_and_include_hit_walk_samples(policy, &psw.filters, &psw.includes)
        {
            let inc_out = if !psw.filters.is_empty() {
                psw.filters.clone()
            } else {
                psw.includes.clone()
            };
            for d in &psw.dirs {
                if let Some(resolved) = resolve_walk_dir(state, d) {
                    out.push_walk(WalkRequest {
                        dir: resolved,
                        recursive: psw.recursive,
                        include: inc_out.clone(),
                        exclude: psw.excludes.clone(),
                    });
                }
            }
        }
    }
    if let Some(fw) = pending_find {
        if include_hits_walk_samples(policy, &fw.include) {
            for d in &fw.dirs {
                if let Some(resolved) = resolve_walk_dir(state, d) {
                    out.push_walk(WalkRequest {
                        dir: resolved,
                        recursive: fw.recursive,
                        include: fw.include.clone(),
                        exclude: fw.exclude.clone(),
                    });
                }
            }
        }
    }
}

enum PipeConsumer {
    PathReader,
    SelectString,
    OnlyFromPs,
    None,
}

fn classify_pipe_consumer(
    policy: &Policy,
    args: &[Arg],
    shell: Shell,
    state: &ExpandState,
) -> PipeConsumer {
    let Some(first_w) = args.first().and_then(|a| a.words.first()) else {
        return PipeConsumer::None;
    };
    let sc = first_w.surface_cow();
    let verb = normalize_program_name_cow(&sc);
    if is_ps_get_content(&verb) {
        return PipeConsumer::PathReader;
    }
    if is_ps_copy_item_pipe_consumer(policy, &verb, &args[1..], shell) {
        return PipeConsumer::PathReader;
    }
    if is_ps_select_string(&verb) {
        return PipeConsumer::SelectString;
    }
    if is_cat_or_type(&verb) {
        return PipeConsumer::OnlyFromPs;
    }
    if verb == "xargs" {
        let parsed = parse_xargs_options(args.get(1..).unwrap_or_default());
        let inner = peel_pipe_stage_args(policy, parsed.template, shell, state);
        if let Some(iw) = inner.first().and_then(|a| a.words.first()) {
            let isc = iw.surface_cow();
            let iv = normalize_program_name_cow(&isc);
            if iv == "tar" || find_reader(policy, &iv, shell).is_some_and(reader_reads_content) {
                return PipeConsumer::PathReader;
            }
        }
        return PipeConsumer::None;
    }
    if is_ps_foreach_object(&verb) {
        for a in &args[1..] {
            for w in &a.words {
                for p in &w.parts {
                    if let WordPart::Dynamic {
                        expr: Some(body), ..
                    } = p
                    {
                        if node_contains_reader(policy, body, Shell::PowerShell, state) {
                            return PipeConsumer::PathReader;
                        }
                    }
                }
            }
        }
    }
    PipeConsumer::None
}

fn node_contains_reader(policy: &Policy, node: &Node, shell: Shell, state: &ExpandState) -> bool {
    match node {
        Node::Simple(seg) => {
            if shell == Shell::PowerShell && ps_args_have_dotnet_reader(&seg.args) {
                return true;
            }
            let eff = peel_pipe_stage_args(policy, &seg.args, shell, state);
            eff.first().and_then(|a| a.words.first()).is_some_and(|w| {
                let wsc = w.surface_cow();
                let v = normalize_program_name_cow(&wsc);
                v == "tar" || find_reader(policy, &v, shell).is_some_and(reader_reads_content)
            })
        }
        Node::Seq(list) | Node::Pipeline(list) => list
            .iter()
            .any(|n| node_contains_reader(policy, n, shell, state)),
        Node::AndOr { first, rest } => {
            node_contains_reader(policy, first, shell, state)
                || rest
                    .iter()
                    .any(|(_, r)| node_contains_reader(policy, r, shell, state))
        }
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            node_contains_reader(policy, body, shell, state)
        }
        Node::Empty => false,
    }
}

/// PowerShell `Copy-Item` · `cpi`(및 PowerShell `cp` · `copy`)에 명시적 원본 인자가 없으면 파이프 입력을 원본으로 읽는다.
fn is_ps_copy_item_pipe_consumer(
    policy: &Policy,
    verb: &str,
    rest_args: &[Arg],
    shell: Shell,
) -> bool {
    let is_ps_copy = matches!(verb, "copy-item" | "cpi")
        || (shell == Shell::PowerShell && matches!(verb, "cp" | "copy"));
    if !is_ps_copy {
        return false;
    }
    let Some(spec) = find_reader(policy, verb, shell) else {
        return false;
    };
    let mut k = 0usize;
    while k < rest_args.len() {
        let Some(w) = rest_args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if surf.starts_with('-') && surf.len() > 1 {
            let (opt_head, has_colon) = match surf.split_once(':') {
                Some((h, _)) => (h, true),
                None => (surf.as_ref(), false),
            };
            let probe = if has_colon {
                format!("{opt_head}=")
            } else {
                opt_head.to_string()
            };
            if let Some((_, &role)) = spec
                .opts
                .iter()
                .find(|(pat, _)| opt_name_matches(pat, &probe, true))
            {
                if role == ArgRole::Read {
                    return false;
                }
                k += if has_colon { 1 } else { 2 };
            } else {
                k += 1;
            }
            continue;
        }
        return false;
    }
    true
}
