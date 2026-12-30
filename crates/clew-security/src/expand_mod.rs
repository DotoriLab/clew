//! POSIX `${...}` 변수 꾸밈 적용과 PowerShell 범위 접두 · 형식 변환 · 멤버 접근 정규화 보조.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, ExpandedPiece, ExpandedWord, ResolvedVal, MAX_VAR_VALUES};
use crate::matcher::{compile_glob, glob_matches, normalize_program_name};
use crate::secret_name::might_be_secret_token;
use crate::syntax::{Node, ParamModOp, Word, WordPart};

/// PowerShell 변수의 범위 접두(`script:`, `global:`, `local:`, `private:`, `using:`, `env:`)를 떼어 정규화한다.
pub(crate) fn normalize_var_name(name: &str, case_insensitive: bool) -> &str {
    if !case_insensitive {
        return name;
    }
    if let Some((prefix, rest)) = name.split_once(':') {
        if !rest.is_empty()
            && [
                "script", "global", "local", "private", "using", "env", "variable",
            ]
            .iter()
            .any(|p| prefix.eq_ignore_ascii_case(p))
        {
            return rest;
        }
    }
    name
}

/// PowerShell 단어 앞머리에 붙은 `[string]`, `[IO.FileInfo]` 같은 형식 변환 조각인지 판별한다.
pub(crate) fn is_ps_leading_type_cast(part: &WordPart) -> Option<bool> {
    let WordPart::Literal {
        text,
        quoted: false,
    } = part
    else {
        return None;
    };
    if text.starts_with('[') && text.ends_with(']') && !text.contains("::") && text.len() >= 3 {
        let is_file_info = text.to_ascii_lowercase().contains("fileinfo");
        Some(is_file_info)
    } else {
        None
    }
}

/// PowerShell 비따옴표 변수/식 바로 뒤에 붙은 `.속성` 또는 `[]` 첨자 조각인지 판별한다.
pub(crate) fn is_ps_trailing_member_or_index(part: &WordPart) -> bool {
    let WordPart::Literal {
        text,
        quoted: false,
    } = part
    else {
        return false;
    };
    if text.as_str() == "[]" {
        return true;
    }
    let Some(after_dot) = text.strip_prefix('.') else {
        return false;
    };
    let mut chars = after_dot.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
}

/// PowerShell 단어의 조각 열에서 형식 변환 앞머리와 비따옴표 멤버·첨자 꼬리를 정리한 유효 조각 범위를 돌려준다.
pub(crate) fn effective_word_parts(word: &Word, shell: Shell) -> (&[WordPart], bool) {
    let full = &word.parts[..];
    if shell != Shell::PowerShell || full.len() < 2 {
        return (full, false);
    }
    let (mut start, mut is_file_info) = (0usize, false);
    if let Some(fi) = is_ps_leading_type_cast(&full[0]) {
        if full.len() > 1 {
            start = 1;
            is_file_info = fi;
        }
    }
    let mut end = full.len();
    while end > start + 1 && is_ps_trailing_member_or_index(&full[end - 1]) {
        let prev = &full[end - 2];
        let can_have_member = matches!(
            prev,
            WordPart::Var { quoted: false, .. }
                | WordPart::Dynamic { quoted: false, .. }
                | WordPart::Literal { quoted: true, .. }
        );
        if can_have_member {
            end -= 1;
        } else {
            break;
        }
    }
    (&full[start..end], is_file_info)
}

pub(crate) fn apply_posix_param_mod(
    op: ParamModOp,
    base_vals: &[ResolvedVal],
    pat_static: Option<&str>,
    arg_vals: &[ResolvedVal],
    max_bytes: usize,
) -> Vec<ResolvedVal> {
    let mut out: Vec<ResolvedVal> = Vec::new();
    let mut push_unique = |rv: ResolvedVal| {
        if out.len() < MAX_VAR_VALUES && !out.contains(&rv) {
            out.push(rv);
        }
    };

    match op {
        ParamModOp::DefaultVal => {
            for b in base_vals {
                push_unique(b.clone());
            }
            for a in arg_vals {
                push_unique(a.clone());
            }
        }
        ParamModOp::StripSuffix { greedy } => {
            let Some(pat) = pat_static else {
                return base_vals.to_vec();
            };
            for b in base_vals {
                push_unique(strip_affix_from_val(b, pat, true, greedy));
            }
        }
        ParamModOp::StripPrefix { greedy } => {
            let Some(pat) = pat_static else {
                return base_vals.to_vec();
            };
            for b in base_vals {
                push_unique(strip_affix_from_val(b, pat, false, greedy));
            }
        }
        ParamModOp::Replace { all } => {
            for b in base_vals {
                push_unique(b.clone());
            }
            if let Some(pat) = pat_static.filter(|p| !p.is_empty()) {
                for b in base_vals {
                    if let ResolvedVal::Static(s) = b {
                        for a in arg_vals {
                            if let ResolvedVal::Static(rep) = a {
                                let replaced = if all {
                                    s.replace(pat, rep)
                                } else {
                                    s.replacen(pat, rep, 1)
                                };
                                if replaced.len() <= max_bytes {
                                    push_unique(ResolvedVal::Static(replaced));
                                }
                            }
                        }
                    }
                }
            }
            for a in arg_vals {
                if !matches!(a, ResolvedVal::Static(s) if s.is_empty()) {
                    push_unique(a.clone());
                }
            }
        }
    }
    if out.is_empty() {
        out.push(ResolvedVal::Dynamic);
    }
    out
}

fn strip_affix_from_val(
    val: &ResolvedVal,
    pat: &str,
    is_suffix: bool,
    greedy: bool,
) -> ResolvedVal {
    match val {
        ResolvedVal::Static(s) => {
            ResolvedVal::Static(strip_glob_affix(s, pat, is_suffix, greedy).to_string())
        }
        ResolvedVal::Pieces(pcs) => {
            if is_suffix {
                if let Some(ExpandedPiece::Lit(last)) = pcs.last() {
                    let stripped = strip_glob_affix(last, pat, true, greedy);
                    if stripped.len() != last.len() {
                        let mut next = pcs[..pcs.len() - 1].to_vec();
                        if !stripped.is_empty() {
                            next.push(ExpandedPiece::Lit(stripped.to_string()));
                        }
                        return pieces_or_dyn(next);
                    }
                }
            } else if let Some(ExpandedPiece::Lit(first)) = pcs.first() {
                let stripped = strip_glob_affix(first, pat, false, greedy);
                if stripped.len() != first.len() {
                    let mut next = Vec::with_capacity(pcs.len());
                    if !stripped.is_empty() {
                        next.push(ExpandedPiece::Lit(stripped.to_string()));
                    }
                    next.extend_from_slice(&pcs[1..]);
                    return pieces_or_dyn(next);
                }
            }
            ResolvedVal::Pieces(pcs.clone())
        }
        ResolvedVal::Dynamic => ResolvedVal::Dynamic,
    }
}

fn pieces_or_dyn(pcs: Vec<ExpandedPiece>) -> ResolvedVal {
    let ew = ExpandedWord {
        pieces: pcs,
        has_unquoted_glob: false,
        starts_with_unquoted_tilde: false,
    };
    if let Some(s) = ew.as_static() {
        ResolvedVal::Static(s)
    } else if ew
        .pieces
        .iter()
        .any(|p| matches!(p, ExpandedPiece::Lit(s) if !s.is_empty()))
    {
        ResolvedVal::Pieces(ew.pieces)
    } else {
        ResolvedVal::Dynamic
    }
}

fn strip_glob_affix<'a>(s: &'a str, pat: &str, is_suffix: bool, greedy: bool) -> &'a str {
    if pat.is_empty() {
        return s;
    }
    let compiled = compile_glob(pat);
    let boundaries: Vec<usize> = s
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(s.len()))
        .collect();
    if is_suffix {
        if greedy {
            for &idx in &boundaries {
                if glob_matches(&compiled, &s[idx..]) {
                    return &s[..idx];
                }
            }
        } else {
            for &idx in boundaries.iter().rev() {
                if glob_matches(&compiled, &s[idx..]) {
                    return &s[..idx];
                }
            }
        }
    } else if greedy {
        for &idx in boundaries.iter().rev() {
            if glob_matches(&compiled, &s[..idx]) {
                return &s[idx..];
            }
        }
    } else {
        for &idx in &boundaries {
            if glob_matches(&compiled, &s[..idx]) {
                return &s[idx..];
            }
        }
    }
    s
}

pub(crate) fn strip_colon_prefix_from_word(word: &Word) -> Option<Word> {
    let mut parts = Vec::new();
    let mut stripped = false;
    for part in &word.parts {
        if !stripped {
            if let WordPart::Literal {
                text,
                quoted: false,
            } = part
            {
                if let Some((_, after)) = text.split_once(':') {
                    stripped = true;
                    if !after.is_empty() {
                        parts.push(WordPart::Literal {
                            text: after.into(),
                            quoted: false,
                        });
                    }
                    continue;
                }
            }
            return None;
        }
        parts.push(part.clone());
    }
    stripped.then_some(Word::from_parts(parts))
}

pub(crate) fn resolve_known_subst(node: &Node, state: &ExpandState) -> ResolvedVal {
    let Node::Simple(seg) = node else {
        return ResolvedVal::Dynamic;
    };
    if !seg.redirs.is_empty() {
        return ResolvedVal::Dynamic;
    }
    let Some(verb_raw) = seg
        .args
        .first()
        .and_then(|a| a.words.first())
        .and_then(Word::static_text)
    else {
        return ResolvedVal::Dynamic;
    };
    let verb = normalize_program_name(&verb_raw);
    if verb == "pwd" {
        let valid_opts = seg.args[1..].iter().all(|a| {
            a.words
                .first()
                .and_then(Word::static_text)
                .is_some_and(|s| matches!(s.as_str(), "-L" | "-P"))
        });
        if valid_opts && !state.cwd_lost {
            return ResolvedVal::Static(state.cwd.clone().unwrap_or_else(|| ".".to_string()));
        }
    } else if verb == "mktemp" {
        let has_d = seg.args[1..].iter().any(|a| {
            a.words
                .first()
                .and_then(Word::static_text)
                .is_some_and(|s| {
                    s == "--directory"
                        || (s.starts_with('-') && !s.starts_with("--") && s[1..].contains('d'))
                })
        });
        if has_d {
            let base = state.temp.as_deref().unwrap_or("/tmp");
            return ResolvedVal::Static(format!("{}/__clew_mktemp__", base.trim_end_matches('/')));
        }
    }
    ResolvedVal::Dynamic
}

pub(crate) fn resolved_val_might_be_secret(
    pol: &Policy,
    val: &ResolvedVal,
    fb: Option<&str>,
) -> bool {
    match val {
        ResolvedVal::Static(s) => might_be_secret_token(pol, s, fb),
        ResolvedVal::Pieces(pcs) => {
            let ew = ExpandedWord {
                pieces: pcs.clone(),
                has_unquoted_glob: false,
                starts_with_unquoted_tilde: false,
            };
            ew.to_secret_probe_string()
                .is_some_and(|s| might_be_secret_token(pol, &s, fb))
        }
        ResolvedVal::Dynamic => false,
    }
}

pub(crate) fn classify_ps_var_name(name: &str, quoted: bool) -> WordPart {
    match name.to_ascii_lowercase().as_str() {
        "true" => WordPart::Literal {
            text: "$true".into(),
            quoted,
        },
        "false" => WordPart::Literal {
            text: "$false".into(),
            quoted,
        },
        "_" | "psitem" => WordPart::Var {
            name: "_".into(),
            case_insensitive: true,
            quoted,
        },
        "null" => WordPart::Var {
            name: "null".into(),
            case_insensitive: true,
            quoted,
        },
        "args" | "input" | "this" | "?" | "lastexitcode" => {
            WordPart::Dynamic { expr: None, quoted }
        }
        _ => WordPart::Var {
            name: name.into(),
            case_insensitive: true,
            quoted,
        },
    }
}

pub(crate) fn unescape_ps_backtick(ch: char) -> char {
    match ch {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '0' => '\0',
        'a' => '\x07',
        'b' => '\x08',
        'f' => '\x0c',
        'v' => '\x0b',
        other => other,
    }
}

/// 빈칸 없는 `=` · `+=` 앞에서 끊어야 할 PowerShell 좌변(`$f`, `[형식]$f`, `$h.p`, `$h['p']`, `[형식]::속성`)인지 확인한다.
pub(crate) fn is_ps_lhs_before_assign(parts: &[WordPart], lit: &str) -> bool {
    if parts.is_empty() {
        return lit.starts_with('[') && lit.contains("::");
    }
    let has_var = match parts {
        [WordPart::Var { quoted: false, .. }] => true,
        [WordPart::Var { quoted: false, .. }, WordPart::Literal {
            text,
            quoted: false,
        }] if text.as_str() == "[]" => true,
        [WordPart::Literal {
            text,
            quoted: false,
        }, WordPart::Var { quoted: false, .. }]
            if text.starts_with('[') && text.ends_with(']') =>
        {
            true
        }
        _ => false,
    };
    if !has_var {
        return false;
    }
    lit.is_empty()
        || (lit.starts_with('.')
            && lit[1..]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.')))
}
