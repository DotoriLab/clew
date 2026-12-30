//! `.NET` 파일 읽기 단일 정본 표(명세 3.5절 3갈래), `[scriptblock]::Create` 재귀 판정, 읽기 도구 판별.

use clew_contracts::{ArgRole, Policy, ReaderKind, ReaderSpec, Shell};

use crate::expand::{ExpandState, FlowItem};
use crate::matcher::normalize_program_name_cow;
use crate::pipe_emit::{eval_arg_flow, eval_node_names, eval_word_flow, flow_item_probe};
use crate::secret_name::{check_secret_file_with_cwd, check_secret_glob, GlobSecretCheck};
use crate::secret_tar::extract_file_url_path;
use crate::syntax::{Arg, Node, Segment, Word, WordPart};
use crate::text_flow::{eval_node_texts, expand_arg_for_text, run_script_texts, ScriptText};
use crate::wrap::EvalOut;

/// 갈래 1: 호출 이름에 포함되면 모든 인자를 읽는 자리로 보는 메서드 목록.
const DOTNET_ALL_ARGS_METHODS: &[&str] = &[
    "readalltext",
    "readalllines",
    "readallbytes",
    "readlines",
    "openread",
    "opentext",
    "uploadfile",
    "downloadstring",
    "downloaddata",
];

/// 갈래 3: 점(`.`) 앞 객체의 이름 목록을 읽는 자리로 보는 인스턴스 메서드 목록.
const DOTNET_RECEIVER_METHODS: &[&str] = &["opentext", "openread", "open", "copyto"];

/// 정책의 읽기 도구가 실제로 파일 내용을 읽는 역할을 가지는지 판별한다.
/// `Test-Path`, `Out-File`, `Set-Content`, `touch`, `test`처럼 `name` · `write_dest`만 가진 도구는 거짓이다.
pub(crate) fn reader_reads_content(r: &ReaderSpec) -> bool {
    if matches!(r.kind, Some(ReaderKind::Emit | ReaderKind::Rename)) {
        return false;
    }
    if r.kind == Some(ReaderKind::Interpreter) || !r.code_opts.is_empty() || !r.sub.is_empty() {
        return true;
    }
    let is_read = |role: ArgRole| {
        matches!(
            role,
            ArgRole::Read | ArgRole::DirRead | ArgRole::LinkSrc | ArgRole::AtRead | ArgRole::Url
        )
    };
    is_read(r.first.unwrap_or(ArgRole::Read))
        || is_read(r.rest.unwrap_or(ArgRole::Read))
        || r.last.is_some_and(is_read)
        || r.default_opt.is_some_and(is_read)
        || r.opts.values().copied().any(is_read)
        || r.key_value.values().copied().any(is_read)
}

/// 힙 할당 없이 `.NET` 정적 호출(`::`), `New-Object`, 인스턴스 메서드 괄호 인자(`(...)`) 존재 여부를 먼저 거른다.
fn ps_args_may_contain_dotnet(args: &[Arg]) -> bool {
    args.iter().any(|a| {
        paren_expr_of_arg(a).is_some()
            || a.words.iter().any(|w| {
                w.parts.iter().any(|p| match p {
                    WordPart::Literal {
                        text,
                        quoted: false,
                    } => text.contains("::") || text.eq_ignore_ascii_case("new-object"),
                    _ => false,
                })
            })
    })
}

fn is_all_args_static_target(low: &str) -> bool {
    if DOTNET_ALL_ARGS_METHODS.iter().any(|m| low.contains(m)) {
        return true;
    }
    low.ends_with("file]::open")
        || low.contains("streamreader]::new")
        || low.contains("filestream]::new")
}

fn is_first_arg_only_static_target(low: &str) -> bool {
    low.ends_with("file]::copy")
}

fn is_new_object_stream_reader(verb: &str, rest_args: &[Arg]) -> bool {
    verb == "new-object"
        && rest_args.iter().any(|a| {
            a.words.iter().any(|w| {
                let al = w.surface_text().to_ascii_lowercase();
                al.contains("streamreader") || al.contains("filestream")
            })
        })
}

/// PowerShell 인자 열 안에 `.NET` 파일 읽기 호출이 들어 있는지 확인한다 (`pipe_secret` · `wrap_unknown` 공용).
pub(crate) fn ps_args_have_dotnet_reader(args: &[Arg]) -> bool {
    if !ps_args_may_contain_dotnet(args) {
        return false;
    }
    for (idx, arg) in args.iter().enumerate() {
        let Some(w) = arg.words.first() else { continue };
        let surf = w.surface_text();
        let low = surf.to_ascii_lowercase();
        if low.contains("::")
            && (is_all_args_static_target(&low) || is_first_arg_only_static_target(&low))
        {
            return true;
        }
        let verb = normalize_program_name_cow(&surf);
        if is_new_object_stream_reader(&verb, &args[idx + 1..]) {
            return true;
        }
        let next_is_paren = args.get(idx + 1).and_then(paren_expr_of_arg).is_some();
        if !next_is_paren {
            continue;
        }
        if let Some((_, m)) = split_trailing_dot_method(w) {
            if DOTNET_ALL_ARGS_METHODS.contains(&m.as_str())
                || DOTNET_RECEIVER_METHODS.contains(&m.as_str())
            {
                return true;
            }
        } else if idx > 0 {
            if let Some(m) = standalone_dot_method(w) {
                if DOTNET_ALL_ARGS_METHODS.contains(&m.as_str())
                    || DOTNET_RECEIVER_METHODS.contains(&m.as_str())
                {
                    return true;
                }
            }
        }
    }
    false
}

/// PowerShell 구간에서 `.NET` 읽기 3갈래와 `[scriptblock]::Create`를 검사한다.
pub(crate) fn check_ps_dotnet_and_scriptblock<'p>(
    policy: &'p Policy,
    args: &[Arg],
    state: &mut ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    if !ps_args_may_contain_dotnet(args) {
        return;
    }
    let mut recv_items: Option<Vec<FlowItem>> = None;
    let mut i = 0usize;
    while i < args.len() {
        let Some(w) = args[i].words.first() else {
            i += 1;
            continue;
        };
        let surf = w.surface_text();
        let low = surf.to_ascii_lowercase();

        if low.ends_with("scriptblock]::create") {
            if let Some(next_a) = args.get(i + 1) {
                let mut scripts = if let Some(pnode) = paren_expr_of_arg(next_a) {
                    let mut sts = eval_node_texts(policy, pnode, &[], state, depth + 1);
                    if sts.is_empty() {
                        for it in eval_node_names(policy, pnode, state, depth + 1) {
                            if let Some(code) = flow_item_probe(&it) {
                                sts.push(ScriptText {
                                    text: code,
                                    transformed: false,
                                    secret_only: true,
                                });
                            }
                        }
                    }
                    sts
                } else {
                    expand_arg_for_text(policy, next_a, &[], state, depth + 1)
                };
                scripts.retain(|st| !st.text.trim().is_empty());
                run_script_texts(
                    policy,
                    &scripts,
                    Shell::PowerShell,
                    false,
                    &mut state.clone(),
                    depth,
                    out,
                );
                i += 2;
                continue;
            }
        }
        if low.contains("::") {
            if is_first_arg_only_static_target(&low) {
                if let Some(pnode) = args.get(i + 1).and_then(paren_expr_of_arg) {
                    let call_args = split_ps_call_args(pnode);
                    if let Some(first_call_arg) = call_args.first() {
                        let items = eval_node_names(policy, first_call_arg, state, depth + 1);
                        check_dotnet_flow_items(policy, &items, state, out);
                    }
                    i += 2;
                    continue;
                }
            }
            if is_all_args_static_target(&low) {
                if let Some(next_a) = args.get(i + 1) {
                    let items = if let Some(pnode) = paren_expr_of_arg(next_a) {
                        let mut all = Vec::new();
                        for ca in split_ps_call_args(pnode) {
                            all.extend(eval_node_names(policy, &ca, state, depth + 1));
                        }
                        all
                    } else {
                        eval_arg_flow(policy, next_a, state, depth + 1)
                    };
                    check_dotnet_flow_items(policy, &items, state, out);
                    i += 2;
                    continue;
                }
            }
        }
        let verb = normalize_program_name_cow(&surf);
        if is_new_object_stream_reader(&verb, &args[i + 1..]) {
            for a in &args[i + 1..] {
                let items = eval_arg_flow(policy, a, state, depth + 1);
                check_dotnet_flow_items(policy, &items, state, out);
            }
            return;
        }

        let next_paren = args.get(i + 1).and_then(paren_expr_of_arg);
        if let Some((recv_w, method)) = split_trailing_dot_method(w) {
            let cur_recv = eval_word_flow(policy, &recv_w, state, depth + 1);
            if next_paren.is_some() {
                check_instance_method_call(
                    policy, &method, &cur_recv, next_paren, state, depth, out,
                );
                recv_items = Some(cur_recv);
                i += 2;
                continue;
            }
            recv_items = Some(cur_recv);
            i += 1;
            continue;
        }
        if let Some(method) = standalone_dot_method(w) {
            let cur_recv = recv_items.take().unwrap_or_else(|| {
                if i > 0 {
                    eval_arg_flow(policy, &args[i - 1], state, depth + 1)
                } else {
                    Vec::new()
                }
            });
            if next_paren.is_some() {
                check_instance_method_call(
                    policy, &method, &cur_recv, next_paren, state, depth, out,
                );
                recv_items = Some(cur_recv);
                i += 2;
                continue;
            }
            recv_items = Some(cur_recv);
            i += 1;
            continue;
        }
        recv_items = None;
        i += 1;
    }
}

fn check_instance_method_call<'p>(
    policy: &'p Policy,
    method: &str,
    recv_items: &[FlowItem],
    paren_opt: Option<&Node>,
    state: &ExpandState,
    depth: usize,
    out: &mut EvalOut<'p>,
) {
    if DOTNET_RECEIVER_METHODS.contains(&method) {
        check_dotnet_flow_items(policy, recv_items, state, out);
    }
    if DOTNET_ALL_ARGS_METHODS.contains(&method) {
        if let Some(pnode) = paren_opt {
            for ca in split_ps_call_args(pnode) {
                let items = eval_node_names(policy, &ca, state, depth + 1);
                check_dotnet_flow_items(policy, &items, state, out);
            }
        }
    }
}

fn check_dotnet_flow_items<'p>(
    policy: &'p Policy,
    items: &[FlowItem],
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let name_cwd = state.name_cwd_fallback();
    for it in items {
        let Some(raw) = flow_item_probe(it) else {
            continue;
        };
        let cand = extract_file_url_path(&raw).unwrap_or(raw.as_str());
        if state.is_renamed_secret(cand) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-code",
                "코드 안의 비밀 파일 읽기가 차단되었습니다.",
                cand,
            );
            return;
        }
        if let Some(hit) =
            check_secret_file_with_cwd(policy, cand, name_cwd, state.workspace_has_drive)
        {
            out.push_finding(
                policy.secrets.verdict,
                "secret-code",
                "코드 안의 비밀 파일 읽기가 차단되었습니다.",
                &hit,
            );
            return;
        }
        if let GlobSecretCheck::SecretOnly(gh) = check_secret_glob(policy, cand) {
            out.push_finding(
                policy.secrets.verdict,
                "secret-code",
                "코드 안의 비밀 파일 글롭 읽기가 차단되었습니다.",
                &gh,
            );
            return;
        }
    }
}

/// 인자가 괄호 묶음 `( ... )` 하나이면 안쪽 구문 노드를 돌려준다.
pub(crate) fn paren_expr_of_arg(arg: &Arg) -> Option<&Node> {
    if arg.words.len() != 1 || arg.words[0].parts.len() != 1 {
        return None;
    }
    match &arg.words[0].parts[0] {
        WordPart::Dynamic {
            expr: Some(node),
            quoted: false,
        } if !matches!(node.as_ref(), Node::Group { .. }) => Some(node.as_ref()),
        _ => None,
    }
}

/// PowerShell 괄호 호출 인자 `(a, b + c, d)`를 쉼표 기준 개별 식 노드 목록으로 나눈다.
pub(crate) fn split_ps_call_args(paren_node: &Node) -> Vec<Node> {
    let Node::Simple(seg) = paren_node else {
        return if matches!(paren_node, Node::Empty) {
            Vec::new()
        } else {
            vec![paren_node.clone()]
        };
    };
    let mut out = Vec::new();
    let mut cur: Vec<Arg> = Vec::new();
    for arg in &seg.args {
        if arg.words.is_empty() {
            continue;
        }
        cur.push(Arg::single(arg.words[0].clone()));
        if arg.words.len() > 1 {
            out.push(Node::Simple(Segment {
                args: cur.into_iter().collect(),
                redirs: Vec::new(),
                heredocs: Vec::new(),
            }));
            for mid in &arg.words[1..arg.words.len() - 1] {
                out.push(Node::Simple(Segment {
                    args: std::iter::once(Arg::single(mid.clone())).collect(),
                    redirs: Vec::new(),
                    heredocs: Vec::new(),
                }));
            }
            cur = vec![Arg::single(arg.words[arg.words.len() - 1].clone())];
        }
    }
    if !cur.is_empty() {
        out.push(Node::Simple(Segment {
            args: cur.into_iter().collect(),
            redirs: Vec::new(),
            heredocs: Vec::new(),
        }));
    }
    out
}

/// 단어 끝에 비따옴표 `.Method`가 붙어 있으면 `(앞 객체 단어, 소문자 메서드명)`으로 분리한다.
pub(crate) fn split_trailing_dot_method(word: &Word) -> Option<(Word, String)> {
    if word.parts.is_empty() {
        return None;
    }
    let last_idx = word.parts.len() - 1;
    let WordPart::Literal {
        text,
        quoted: false,
    } = &word.parts[last_idx]
    else {
        return None;
    };
    let dot_pos = text.rfind('.')?;
    let method = &text[dot_pos + 1..];
    if !is_ascii_ident(method) {
        return None;
    }
    let prefix = &text[..dot_pos];
    let mut recv_parts: Vec<WordPart> = word.parts[..last_idx].to_vec();
    if !prefix.is_empty() {
        recv_parts.push(WordPart::Literal {
            text: prefix.into(),
            quoted: false,
        });
    }
    if recv_parts.is_empty() {
        return None;
    }
    Some((Word::from_parts(recv_parts), method.to_ascii_lowercase()))
}

/// `(expr).Method`에서 독립 토큰으로 떨어진 `.Method` 또는 `.Prop.Method`의 마지막 이름을 추출한다.
pub(crate) fn standalone_dot_method(word: &Word) -> Option<String> {
    let text = word.unquoted_literal()?;
    if !text.starts_with('.') {
        return None;
    }
    let dot_pos = text.rfind('.')?;
    let method = &text[dot_pos + 1..];
    is_ascii_ident(method).then(|| method.to_ascii_lowercase())
}

fn is_ascii_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
