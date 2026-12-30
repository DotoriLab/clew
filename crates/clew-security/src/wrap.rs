//! 구문 나무 순회 및 파이프 · 복합 루프 표준 입력 글 · 이름 흐름 전달.
//! 단순 명령 구간과 접두 벗기기는 `wrap_cmd.rs`가 맡는다.

use std::collections::BTreeSet;

use clew_contracts::{Policy, Shell, Verdict};

use crate::expand::{ExpandState, FlowItem};
use crate::keywords::posix_compound_delta;
use crate::lex_cmd::lex_cmd;
use crate::lex_posix::lex_posix;
use crate::lex_powershell::{lex_powershell, lex_powershell_with_mode};
use crate::matcher::truncate_evidence;
use crate::pipe_emit::{eval_pipeline_stage_names, eval_redir_input_names};
use crate::pipe_secret::check_pipeline_secrets;
use crate::syntax::{LexError, Node, Segment, Word};
use crate::text_flow::{eval_node_texts, resolve_segment_stdin, ScriptText};
pub(crate) use crate::wrap_cmd::{eval_command_tokens, CmdExecEnv};
use crate::wrap_cmd::{eval_segment, eval_segment_redirs_only};
use crate::wrap_exec::{eval_pipeline_node, same_simple_seq_stmt};
pub(crate) use crate::wrap_peel::{is_option_token, split_slash_switches};
use crate::WalkRequest;

pub(crate) struct RawFinding<'p> {
    pub verdict: Verdict,
    pub rule: &'p str,
    pub message: &'p str,
    pub evidence: String,
}

#[derive(Default)]
pub(crate) struct EvalOut<'p> {
    pub findings: Vec<RawFinding<'p>>,
    pub walks: Vec<WalkRequest>,
    pub had_unbalanced_quote: bool,
    pub evaluated_scripts: BTreeSet<(u8, bool, bool, String)>,
    pub(crate) distinct_blocks: usize,
}

impl<'p> EvalOut<'p> {
    pub fn push_finding(
        &mut self,
        verdict: Verdict,
        rule: &'p str,
        message: &'p str,
        evidence: &str,
    ) {
        if verdict == Verdict::Allow || self.distinct_blocks >= 8 {
            return;
        }
        let ev = truncate_evidence(evidence);
        let is_dup = self
            .findings
            .iter()
            .any(|f| f.verdict == verdict && f.rule == rule && f.evidence == ev);
        if is_dup {
            return;
        }
        if verdict == Verdict::Block {
            self.distinct_blocks += 1;
        }
        self.findings.push(RawFinding {
            verdict,
            rule,
            message,
            evidence: ev,
        });
    }

    pub fn push_walk(&mut self, req: WalkRequest) {
        if !self.walks.contains(&req) {
            self.walks.push(req);
        }
    }
}

pub(crate) struct NodeEnv<'a> {
    pub shell: Shell,
    pub depth: usize,
    pub append_only: bool,
    pub has_pipe_input: bool,
    pub stdin_texts: &'a [ScriptText],
    pub pipe_flow: &'a [FlowItem],
}

pub(crate) fn eval_shell_text<'p>(
    policy: &'p Policy,
    text: &str,
    shell: Shell,
    state: &mut ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    eval_shell_text_inner(
        policy,
        ShellParseSpec {
            text,
            shell,
            stdin_texts: &[],
            reject_ps_lt: false,
            depth,
        },
        state,
        out,
    );
}

/// 명세 3.7절 `Unknown`: 맨 위 PowerShell 판정에서만 비주석 `<` 연산자가 나오면 미해석으로 끝낸다.
pub(crate) fn eval_shell_text_unknown_ps<'p>(
    policy: &'p Policy,
    text: &str,
    state: &mut ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    eval_shell_text_inner(
        policy,
        ShellParseSpec {
            text,
            shell: Shell::PowerShell,
            stdin_texts: &[],
            reject_ps_lt: true,
            depth,
        },
        state,
        out,
    );
}

pub(crate) fn eval_shell_text_with_stdin<'p>(
    policy: &'p Policy,
    text: &str,
    shell: Shell,
    stdin_texts: &[ScriptText],
    state: &mut ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    eval_shell_text_inner(
        policy,
        ShellParseSpec {
            text,
            shell,
            stdin_texts,
            reject_ps_lt: false,
            depth,
        },
        state,
        out,
    );
}

struct ShellParseSpec<'a> {
    text: &'a str,
    shell: Shell,
    stdin_texts: &'a [ScriptText],
    reject_ps_lt: bool,
    depth: usize,
}

fn eval_shell_text_inner<'p>(
    policy: &'p Policy,
    req: ShellParseSpec<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let ShellParseSpec {
        text,
        shell,
        stdin_texts,
        reject_ps_lt,
        depth,
    } = req;
    if text.len() > policy.safety.limits.max_command_bytes {
        out.push_finding(
            policy.safety.limits.over_limit,
            "too-large",
            "명령 크기가 허용 한도를 넘었습니다.",
            &format!("{}B", text.len()),
        );
        return;
    }
    if depth > policy.safety.limits.max_depth {
        out.push_finding(
            policy.safety.limits.over_limit,
            "too-deep",
            "중첩 깊이가 허용 한도를 넘었습니다.",
            &format!("depth={depth}"),
        );
        return;
    }
    state.shell = match shell {
        Shell::Unknown => Shell::Posix,
        other => other,
    };
    let max_rem = policy.safety.limits.max_depth - depth;
    let parsed = match shell {
        Shell::Posix | Shell::Unknown => lex_posix(text, false, max_rem),
        Shell::ClewSh => lex_posix(text, true, max_rem),
        Shell::PowerShell if reject_ps_lt => lex_powershell_with_mode(text, max_rem, true),
        Shell::PowerShell => lex_powershell(text, max_rem),
        Shell::Cmd => lex_cmd(text, max_rem),
    };
    match parsed {
        Ok(tree) => {
            let env = NodeEnv {
                shell,
                depth,
                append_only: false,
                has_pipe_input: !stdin_texts.is_empty(),
                stdin_texts,
                pipe_flow: &[],
            };
            eval_node(policy, &tree, &env, state, out);
        }
        Err(LexError::TooDeep) => out.push_finding(
            policy.safety.limits.over_limit,
            "too-deep",
            "중첩 깊이가 허용 한도를 넘었습니다.",
            "lex-depth",
        ),
        Err(LexError::UnbalancedQuote) => {
            out.had_unbalanced_quote = true;
            out.push_finding(
                policy.safety.uncertain.unbalanced_quote,
                "unbalanced-quote",
                "따옴표 또는 묶음의 짝이 맞지 않습니다.",
                "quote",
            );
        }
    }
}

pub(crate) fn eval_node<'p>(
    policy: &'p Policy,
    node: &Node,
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    if env.depth > policy.safety.limits.max_depth {
        out.push_finding(
            policy.safety.limits.over_limit,
            "too-deep",
            "중첩 깊이가 허용 한도를 넘었습니다.",
            &format!("depth={}", env.depth),
        );
        return;
    }
    match node {
        Node::Empty => {}
        Node::Seq(items) => eval_seq_items(policy, items, env, state, out),
        Node::AndOr { first, rest } => {
            let first_env = NodeEnv {
                has_pipe_input: !env.stdin_texts.is_empty(),
                pipe_flow: &[],
                ..*env
            };
            eval_node(policy, first, &first_env, state, out);
            for (_, rhs) in rest {
                let rhs_env = NodeEnv {
                    append_only: true,
                    has_pipe_input: !env.stdin_texts.is_empty(),
                    pipe_flow: &[],
                    ..*env
                };
                eval_node(policy, rhs, &rhs_env, state, out);
            }
        }
        Node::Pipeline(stages) => eval_pipeline_node(policy, stages, env, state, out),
        Node::Subshell(inner) | Node::Background(inner) => {
            let mut sub = state.clone();
            let sub_env = NodeEnv {
                has_pipe_input: !env.stdin_texts.is_empty(),
                ..*env
            };
            eval_node(policy, inner, &sub_env, &mut sub, out);
        }
        Node::Group {
            body,
            append_only: grp_app,
        } => {
            let grp_env = NodeEnv {
                append_only: env.append_only || *grp_app,
                ..*env
            };
            eval_node(policy, body, &grp_env, state, out);
        }
        Node::Simple(seg) => eval_segment(policy, seg, env, state, out),
    }
}

fn eval_seq_items<'p>(
    policy: &'p Policy,
    items: &[Node],
    env: &NodeEnv<'_>,
    state: &mut ExpandState,
    out: &mut EvalOut<'p>,
) {
    let is_posix = matches!(env.shell, Shell::Posix | Shell::ClewSh);
    let mut compound_depth = 0usize;
    let mut repeat_run = 0usize;
    let mut i = 0usize;

    while i < items.len() {
        // `( ... ) <<< 'x'` 또는 `{ ...; } <<'E'`의 뒤따르는 리다이렉션 묶음 처리
        if is_posix {
            if let Some(Node::Simple(rseg)) = items.get(i + 1) {
                if rseg
                    .args
                    .first()
                    .and_then(|a| a.words.first())
                    .and_then(Word::unquoted_literal)
                    == Some("__clew_compound_redir__")
                {
                    eval_segment_redirs_only(policy, rseg, env, state, out);
                    let comp_stdin = resolve_segment_stdin(
                        policy,
                        &rseg.heredocs,
                        &rseg.redirs,
                        env.stdin_texts,
                        state,
                        env.depth,
                    );
                    let c_env = NodeEnv {
                        stdin_texts: &comp_stdin,
                        has_pipe_input: !comp_stdin.is_empty(),
                        pipe_flow: &[],
                        ..*env
                    };
                    eval_node(policy, &items[i], &c_env, state, out);
                    i += 2;
                    continue;
                }
            }
        }

        let (opens, closes) = if is_posix {
            posix_compound_delta(&items[i])
        } else {
            (0, 0)
        };

        if is_posix && compound_depth == 0 && opens > closes {
            if let Some(close_idx) = find_matching_compound_close(items, i) {
                // `ls .env | while read f; do cat $f; done` 파이프 복합 루프
                if let Node::Pipeline(stages) = &items[i] {
                    if stages.len() >= 2 {
                        let (lo, lc) = posix_compound_delta(&stages[stages.len() - 1]);
                        if lo > lc {
                            check_pipeline_secrets(policy, stages, env.shell, state, out);
                            let prefix_stages = &stages[..stages.len() - 1];
                            let mut cur_texts = env.stdin_texts.to_vec();
                            for st in prefix_stages {
                                let mut sub = state.clone();
                                let st_env = NodeEnv {
                                    stdin_texts: &cur_texts,
                                    has_pipe_input: !cur_texts.is_empty(),
                                    pipe_flow: &[],
                                    ..*env
                                };
                                eval_node(policy, st, &st_env, &mut sub, out);
                                cur_texts =
                                    eval_node_texts(policy, st, &cur_texts, state, env.depth);
                            }
                            let pipe_names =
                                eval_pipeline_stage_names(policy, prefix_stages, state, env.depth);
                            let mut loop_sub = state.clone();
                            let head_env = NodeEnv {
                                append_only: true,
                                has_pipe_input: true,
                                stdin_texts: &cur_texts,
                                pipe_flow: &pipe_names,
                                ..*env
                            };
                            eval_node(
                                policy,
                                &stages[stages.len() - 1],
                                &head_env,
                                &mut loop_sub,
                                out,
                            );
                            for body_item in &items[i + 1..=close_idx] {
                                let body_env = NodeEnv {
                                    append_only: true,
                                    has_pipe_input: !cur_texts.is_empty(),
                                    stdin_texts: &cur_texts,
                                    pipe_flow: &[],
                                    ..*env
                                };
                                eval_node(policy, body_item, &body_env, &mut loop_sub, out);
                            }
                            i = close_idx + 1;
                            continue;
                        }
                    }
                }

                // `if ...; fi <<'E'` 또는 `while read ...; done <<< ".env"` / `done < <(ls .env)`
                if let Node::Simple(close_seg) = &items[close_idx] {
                    if !close_seg.heredocs.is_empty() || !close_seg.redirs.is_empty() {
                        eval_segment_redirs_only(policy, close_seg, env, state, out);
                        let block_stdin = resolve_segment_stdin(
                            policy,
                            &close_seg.heredocs,
                            &close_seg.redirs,
                            env.stdin_texts,
                            state,
                            env.depth,
                        );
                        let block_flow =
                            eval_redir_input_names(policy, &close_seg.redirs, state, env.depth);
                        for (bi, b_item) in items[i..=close_idx].iter().enumerate() {
                            let b_env = NodeEnv {
                                append_only: true,
                                has_pipe_input: !block_stdin.is_empty() || !block_flow.is_empty(),
                                stdin_texts: &block_stdin,
                                pipe_flow: if bi == 0 { &block_flow } else { &[] },
                                ..*env
                            };
                            if i + bi == close_idx {
                                let stripped_close = Segment {
                                    args: close_seg.args.clone(),
                                    redirs: Vec::new(),
                                    heredocs: Vec::new(),
                                };
                                eval_segment(policy, &stripped_close, &b_env, state, out);
                            } else {
                                eval_node(policy, b_item, &b_env, state, out);
                            }
                        }
                        i = close_idx + 1;
                        continue;
                    }
                }
            }
        }

        let active_append = env.append_only || compound_depth > 0 || opens > 0;
        compound_depth = (compound_depth + opens).saturating_sub(closes);
        if i > 0 && opens == 0 && closes == 0 && same_simple_seq_stmt(&items[i - 1], &items[i]) {
            repeat_run += 1;
            if repeat_run >= 32 {
                i += 1;
                continue;
            }
        } else {
            repeat_run = 0;
        }
        let item_env = NodeEnv {
            append_only: active_append,
            has_pipe_input: !env.stdin_texts.is_empty(),
            pipe_flow: &[],
            ..*env
        };
        eval_node(policy, &items[i], &item_env, state, out);
        i += 1;
    }
}

fn find_matching_compound_close(items: &[Node], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, item) in items[start..].iter().enumerate() {
        let (o, c) = posix_compound_delta(item);
        depth = (depth + o).saturating_sub(c);
        if idx > 0 && depth == 0 {
            return Some(start + idx);
        }
    }
    None
}
