#![forbid(unsafe_code, clippy::disallowed_methods)]
//! `clew-contracts`의 정책 정본을 해석하는 무상태 보안 판정 엔진.

mod cmd_line;
mod destructive;
mod dotnet;
mod expand;
mod expand_cd;
mod expand_mod;
mod expand_word;
mod keywords;
mod keywords_cmd;
mod keywords_posix;
mod keywords_ps;
mod keywords_ps_assign;
mod keywords_ps_bind;
mod lex_cmd;
mod lex_cmd_word;
mod lex_posix;
mod lex_posix_heredoc;
mod lex_posix_subst;
mod lex_posix_word;
mod lex_powershell;
mod lex_powershell_word;
mod matcher;
mod name_flow_args;
mod name_flow_filter;
mod name_flow_ps;
mod name_flow_ps_stage;
mod path_norm;
mod pipe_emit;
mod pipe_secret;
mod policy_index;
mod posix_word_split;
mod repo_forbidden;
mod secret_code;
mod secret_name;
mod secret_read;
mod secret_read_opt;
mod secret_role;
mod secret_tar;
mod syntax;
mod target;
mod text_flow;
mod text_flow_expand;
mod text_flow_printf;
mod text_flow_ps;
mod text_flow_ps_join;
mod tiny_vec;
mod values;
#[cfg(test)]
mod values_tests;
mod walks;
mod wrap;
mod wrap_cmd;
mod wrap_exec;
mod wrap_find;
mod wrap_payload;
mod wrap_peel;
mod wrap_unknown;
mod wrap_wrapper;
mod wrap_xargs;

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub use clew_contracts::{Policy, Shell, ValueKind, Verdict};

use crate::expand::ExpandState;
use crate::secret_code::check_repl_code_secrets;
use crate::secret_name::match_secret_path_rule;
use crate::syntax::{Arg, Node, Word, WordPart};
use crate::values::{compiled_embedded_values, scan_secrets_with_compiled};
use crate::wrap::{eval_command_tokens, eval_shell_text, CmdExecEnv, EvalOut, RawFinding};

const MAX_FINDINGS: usize = 8;

/// 호출자가 넘기는 세션 경로 · 셸 문맥 (엔진은 환경 변수나 파일 시스템을 직접 읽지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context<'a> {
    pub shell: Shell,
    pub cwd: Option<&'a str>,
    pub workspace: Option<&'a str>,
    pub home: Option<&'a str>,
    pub temp: Option<&'a str>,
}

/// 개별 규칙 적중 정보.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub verdict: Verdict,
    #[serde(borrow)]
    pub rule: &'static str,
    #[serde(borrow)]
    pub message: &'static str,
    pub evidence: String,
}

/// 외부 통째 읽기 · 넓은 글롭 명령에 대해 호출자가 수행할 폴더 확인 요청.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalkRequest {
    pub dir: String,
    pub recursive: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

/// 명령 · 인자 · REPL 입력 판정 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub verdict: Verdict,
    pub findings: Vec<Finding>,
    pub walks: Vec<WalkRequest>,
}

/// 텍스트에서 탐지한 비밀 값 · 개인정보 위치와 종류 (원문 값은 담지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ValueHit {
    pub line: usize,
    pub kind: ValueKind,
}

static EMBEDDED_POLICY: OnceLock<Policy> = OnceLock::new();

/// 빌드에 내장된 정본 보안 정책을 돌려준다.
pub fn policy() -> &'static Policy {
    EMBEDDED_POLICY.get_or_init(|| {
        Policy::from_embedded().expect("내장 보안 정책 JSON 해석 및 불변식 검증 실패")
    })
}

/// 셸 명령 문자열을 판정한다.
pub fn check_command(text: &str, ctx: &Context) -> Decision {
    finalize_static_out(check_command_raw(policy(), text, ctx))
}

/// 이미 분리된 외부 프로그램 인자 배열(`argv[0]`이 프로그램 이름)을 판정한다.
pub fn check_argv(argv: &[&str], ctx: &Context) -> Decision {
    finalize_static_out(check_argv_raw(policy(), argv, ctx))
}

/// 대화형 세션 · REPL에 한 번에 보낸 입력을 셸 명령과 코드 읽기로 모두 판정한다.
pub fn check_input(text: &str, ctx: &Context) -> Decision {
    finalize_static_out(check_input_raw(policy(), text, ctx))
}

/// 파일 경로가 비밀 파일 이름 · 경로 규칙에 걸리면 규칙 id(`"secret-read"`)를 돌려준다.
pub fn secret_path(path: &str) -> Option<&'static str> {
    match_secret_path_rule(policy(), path)
}

/// 저장소에 커밋·해시하면 안 되는 금지된 비밀·식별자 경로(`guard.py:is_forbidden_path`)인지 판정한다.
pub fn is_forbidden_repo_path(path: &str) -> bool {
    crate::repo_forbidden::matches_forbidden_in_repo(&policy().secrets.forbidden_in_repo, path)
}

/// 텍스트에서 비밀 값과 개인정보를 줄 단위로 찾는다 (`(line, kind)` 중복 제거).
pub fn scan_secrets(text: &str, users: &[&str]) -> Vec<ValueHit> {
    scan_secrets_with_compiled(compiled_embedded_values(), text, users)
}

/// 셸 명령 문자열을 주어진 셸 문법으로 해석해 명령 구간마다 `(단어 목록, 배경 실행 여부)`로 나눈다.
pub fn split_shell_commands(shell: Shell, text: &str) -> Vec<(Vec<String>, bool)> {
    const MAX_SPLIT_BYTES: usize = 1024 * 1024;
    if text.len() > MAX_SPLIT_BYTES {
        return Vec::new();
    }
    let max_depth = policy().safety.limits.max_depth;
    let parsed = match shell {
        Shell::Posix | Shell::ClewSh => crate::lex_posix::lex_posix(text, true, max_depth),
        Shell::PowerShell => crate::lex_powershell::lex_powershell(text, max_depth),
        Shell::Cmd => crate::lex_cmd::lex_cmd(text, max_depth),
        Shell::Unknown => crate::lex_posix::lex_posix(text, true, max_depth)
            .or_else(|_| crate::lex_powershell::lex_powershell(text, max_depth)),
    };
    let Ok(root) = parsed else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_split_commands(&root, false, &mut out);
    out
}

fn collect_split_commands(node: &Node, in_bg: bool, out: &mut Vec<(Vec<String>, bool)>) {
    match node {
        Node::Empty => {}
        Node::Background(inner) => collect_split_commands(inner, true, out),
        Node::Subshell(inner) | Node::Group { body: inner, .. } => {
            collect_split_commands(inner, in_bg, out);
        }
        Node::Seq(items) | Node::Pipeline(items) => {
            for item in items {
                collect_split_commands(item, in_bg, out);
            }
        }
        Node::AndOr { first, rest } => {
            collect_split_commands(first, in_bg, out);
            for (_, rhs) in rest {
                collect_split_commands(rhs, in_bg, out);
            }
        }
        Node::Simple(seg) => {
            let is_compound_redir = seg.args.len() == 1
                && seg.args[0].words.len() == 1
                && seg.args[0].words[0].unquoted_literal() == Some("__clew_compound_redir__");
            if !is_compound_redir {
                let mut words = Vec::with_capacity(seg.args.len());
                for arg in &seg.args {
                    if arg.words.len() == 1 {
                        words.push(arg.words[0].surface_text());
                    } else if !arg.words.is_empty() {
                        let joined = arg
                            .words
                            .iter()
                            .map(Word::surface_text)
                            .collect::<Vec<_>>()
                            .join(",");
                        words.push(joined);
                    }
                }
                if !words.is_empty() {
                    out.push((words, in_bg));
                }
            }
            for arg in &seg.args {
                for word in &arg.words {
                    collect_word_subst_commands(word, in_bg, out);
                }
            }
            for redir in &seg.redirs {
                collect_word_subst_commands(&redir.target, in_bg, out);
            }
        }
    }
}

fn collect_word_subst_commands(word: &Word, in_bg: bool, out: &mut Vec<(Vec<String>, bool)>) {
    for part in &word.parts {
        match part {
            WordPart::CommandSubst { body, .. }
            | WordPart::ProcSubst { body, .. }
            | WordPart::Dynamic {
                expr: Some(body), ..
            } => collect_split_commands(body, in_bg, out),
            WordPart::ParamMod { pattern, arg, .. } => {
                if let Some(pat) = pattern {
                    collect_word_subst_commands(pat, in_bg, out);
                }
                collect_word_subst_commands(arg, in_bg, out);
            }
            WordPart::Literal { .. }
            | WordPart::Var { .. }
            | WordPart::Dynamic { expr: None, .. } => {}
        }
    }
}

pub(crate) fn check_command_raw<'p>(pol: &'p Policy, text: &str, ctx: &Context<'_>) -> EvalOut<'p> {
    if ctx.shell == Shell::Unknown {
        let mut posix_state = ExpandState::from_context(ctx);
        posix_state.shell = Shell::Posix;
        let mut posix_out = EvalOut::default();
        eval_shell_text(pol, text, Shell::Posix, &mut posix_state, 0, &mut posix_out);

        let mut ps_state = ExpandState::from_context(ctx);
        ps_state.shell = Shell::PowerShell;
        let mut ps_out = EvalOut::default();
        crate::wrap::eval_shell_text_unknown_ps(pol, text, &mut ps_state, 0, &mut ps_out);

        return merge_unknown_shell_outcomes(posix_out, ps_out);
    }

    let mut state = ExpandState::from_context(ctx);
    let mut out = EvalOut::default();
    eval_shell_text(pol, text, ctx.shell, &mut state, 0, &mut out);
    out
}

pub(crate) fn check_argv_raw<'p>(pol: &'p Policy, argv: &[&str], ctx: &Context<'_>) -> EvalOut<'p> {
    let mut out = EvalOut::default();
    if argv.is_empty() {
        return out;
    }
    let total_bytes: usize = argv.iter().map(|s| s.len().saturating_add(1)).sum();
    if total_bytes > pol.safety.limits.max_command_bytes {
        out.push_finding(
            pol.safety.limits.over_limit,
            "too-large",
            "인자 크기가 허용 한도를 넘었습니다.",
            &format!("{total_bytes}B"),
        );
        return out;
    }
    let shell = match ctx.shell {
        Shell::Unknown => Shell::Posix,
        other => other,
    };
    let args: Vec<Arg> = argv
        .iter()
        .map(|s| Arg::single(Word::argv_literal(*s)))
        .collect();
    let mut state = ExpandState::from_context(ctx);
    state.shell = shell;
    eval_command_tokens(
        &CmdExecEnv {
            policy: pol,
            stdin_texts: &[],
            shell,
            depth: 0,
            has_pipe_input: false,
            from_xargs: false,
            cmd_direct_tail_ok: false,
        },
        &args,
        &mut state,
        &mut out,
    );
    out
}

pub(crate) fn check_input_raw<'p>(pol: &'p Policy, text: &str, ctx: &Context<'_>) -> EvalOut<'p> {
    let mut out = check_command_raw(pol, text, ctx);
    if text.len() <= pol.safety.limits.max_command_bytes {
        let state = ExpandState::from_context(ctx);
        check_repl_code_secrets(pol, text, &state, &mut out);
    }
    out
}

fn merge_unknown_shell_outcomes<'p>(
    mut posix_out: EvalOut<'p>,
    mut ps_out: EvalOut<'p>,
) -> EvalOut<'p> {
    match (posix_out.had_unbalanced_quote, ps_out.had_unbalanced_quote) {
        (true, false) => {
            // POSIX만 따옴표 불균형이면 해석에 성공한 PowerShell 판정을 쓰되 `too-deep` 등 상위 차단은 보존한다.
            posix_out
                .findings
                .retain(|f| f.rule != "unbalanced-quote" && f.verdict == Verdict::Block);
            ps_out.findings.extend(posix_out.findings);
            ps_out
        }
        (false, true) => {
            ps_out
                .findings
                .retain(|f| f.rule != "unbalanced-quote" && f.verdict == Verdict::Block);
            posix_out.findings.extend(ps_out.findings);
            posix_out
        }
        _ => {
            posix_out.findings.extend(ps_out.findings);
            for w in ps_out.walks {
                posix_out.push_walk(w);
            }
            posix_out
        }
    }
}

fn finalize_static_out(raw: EvalOut<'static>) -> Decision {
    let mut findings: Vec<Finding> = raw
        .findings
        .into_iter()
        .filter(|f| f.verdict > Verdict::Allow)
        .map(
            |RawFinding {
                 verdict,
                 rule,
                 message,
                 evidence,
             }| Finding {
                verdict,
                rule,
                message,
                evidence,
            },
        )
        .collect();

    // 판정이 높은 순서대로 안정 정렬하고 중복 `(rule, verdict, evidence)`는 합친 뒤 8개까지만 남긴다.
    findings.sort_by_key(|a| std::cmp::Reverse(a.verdict));
    let mut deduped: Vec<Finding> = Vec::with_capacity(findings.len().min(MAX_FINDINGS));
    for f in findings {
        let dup = deduped
            .iter()
            .any(|d| d.verdict == f.verdict && d.rule == f.rule && d.evidence == f.evidence);
        if !dup {
            deduped.push(f);
            if deduped.len() >= MAX_FINDINGS {
                break;
            }
        }
    }
    let verdict = deduped.first().map_or(Verdict::Allow, |f| f.verdict);
    let walks = if verdict == Verdict::Block {
        Vec::new()
    } else {
        raw.walks
    };

    Decision {
        verdict,
        findings: deduped,
        walks,
    }
}

#[cfg(test)]
mod split_tests {
    use clew_contracts::Shell;

    use super::split_shell_commands;

    #[test]
    fn splits_background_heredoc_comments_and_substitutions() {
        assert_eq!(
            split_shell_commands(Shell::Posix, "(sleep 60 && echo done) &"),
            vec![
                (vec!["sleep".into(), "60".into()], true),
                (vec!["echo".into(), "done".into()], true),
            ]
        );
        assert_eq!(
            split_shell_commands(Shell::Posix, "sleep 60 2>&1"),
            vec![(vec!["sleep".into(), "60".into()], false)]
        );
        assert_eq!(
            split_shell_commands(Shell::Posix, "cat << 'EOF' > notes.md\nsleep 60\nEOF"),
            vec![(vec!["cat".into()], false)]
        );
        assert_eq!(
            split_shell_commands(Shell::Posix, "cat <<EOF\nhello\nEOF\nsleep 60"),
            vec![
                (vec!["cat".into()], false),
                (vec!["sleep".into(), "60".into()], false),
            ]
        );
        assert_eq!(
            split_shell_commands(Shell::Posix, "echo 'sleep 120' # sleep 60"),
            vec![(vec!["echo".into(), "sleep 120".into()], false)]
        );
        let subst = split_shell_commands(Shell::Posix, "echo $(sleep 60)");
        assert!(subst
            .iter()
            .any(|(w, bg)| !bg && w == &vec!["sleep".to_string(), "60".to_string()]));
    }

    #[test]
    fn splits_powershell_blocks_and_unknown_fallback() {
        for sh in [Shell::PowerShell, Shell::Unknown] {
            let cmds = split_shell_commands(sh, "if ($true) { Start-Sleep 60 }");
            assert!(
                cmds.iter()
                    .any(|(w, _)| w == &vec!["Start-Sleep".to_string(), "60".to_string()]),
                "{sh:?}: {cmds:?}"
            );
        }
    }

    #[test]
    fn returns_empty_on_unbalanced_or_over_limit() {
        assert!(split_shell_commands(Shell::Posix, "echo 'unterminated").is_empty());
        assert!(split_shell_commands(Shell::Unknown, "echo 'unterminated").is_empty());
        let over = "a".repeat(1024 * 1024 + 1);
        assert!(split_shell_commands(Shell::Posix, &over).is_empty());
    }
}
