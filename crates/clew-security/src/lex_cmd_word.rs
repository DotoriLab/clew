//! `cmd.exe` 단어 토큰, `^` 이스케이프, 큰따옴표, 글자 괄호, `%VAR%` · `%VAR:~n%` 확장 스캔.

use crate::expand::DYN_PLACEHOLDER;
use crate::lex_cmd::CmdParser;
use crate::syntax::{LexError, LogicOp, Node, Word, WordPart};

impl<'a> CmdParser<'a> {
    pub(crate) fn read_word(
        &mut self,
        is_verb_pos: bool,
        is_set_cmd: bool,
        stop_rparen: bool,
        break_lparen: bool,
    ) -> Result<Word, LexError> {
        if self.peek() == Some(b'=') && self.peek_at(1) == Some(b'=') {
            self.pos += 2;
            return Ok(Word::literal("==", false));
        }
        if !is_verb_pos && !is_set_cmd {
            let plain_start = self.pos;
            while self.peek().is_some_and(|b| {
                b.is_ascii()
                    && !matches!(
                        b,
                        b' ' | b'\t'
                            | b'\r'
                            | b'\n'
                            | b'&'
                            | b'|'
                            | b'<'
                            | b'>'
                            | b'('
                            | b')'
                            | b','
                            | b';'
                            | b'='
                            | b'"'
                            | b'^'
                            | b'%'
                            | b'\x01'
                    )
            }) {
                self.pos += 1;
            }
            let at_delim = self.peek().is_none_or(|b| {
                matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b'&' | b'|' | b'<' | b'>' | b',' | b';'
                ) || (b == b')' && stop_rparen)
            });
            if self.pos > plain_start && at_delim {
                return Ok(Word::literal(&self.src[plain_start..self.pos], false));
            }
            self.pos = plain_start;
        }
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut lit_has_bslash_or_colon = false;
        let mut saw_any = false;

        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'&' | b'|' | b'<' | b'>')
                || (b == b')' && stop_rparen)
                || (b == b'(' && break_lparen)
                || (!is_set_cmd && matches!(b, b',' | b';'))
            {
                break;
            }
            if is_verb_pos
                && saw_any
                && (b == b'=' || (b == b'/' && !lit.starts_with('/') && !lit_has_bslash_or_colon))
            {
                break;
            }
            match b {
                b'\x01' => {
                    saw_any = true;
                    flush_lit(&mut parts, &mut lit, false);
                    lit_has_bslash_or_colon = false;
                    self.pos += 1;
                    parts.push(WordPart::Dynamic {
                        expr: None,
                        quoted: false,
                    });
                }
                b'"' => {
                    saw_any = true;
                    flush_lit(&mut parts, &mut lit, false);
                    lit_has_bslash_or_colon = false;
                    self.read_double_quoted(&mut parts)?;
                }
                b'^' => {
                    if self.consume_caret_newline() {
                        continue;
                    }
                    self.pos += 1;
                    if let Some(ch) = self.advance_char() {
                        saw_any = true;
                        if ch == '\x01' {
                            flush_lit(&mut parts, &mut lit, false);
                            lit_has_bslash_or_colon = false;
                            parts.push(WordPart::Dynamic {
                                expr: None,
                                quoted: false,
                            });
                        } else {
                            lit_has_bslash_or_colon |= matches!(ch, '\\' | ':');
                            lit.push(ch);
                        }
                    }
                }
                b'%' => {
                    saw_any = true;
                    if let Some(part) = self.try_read_percent_var(false) {
                        flush_lit(&mut parts, &mut lit, false);
                        lit_has_bslash_or_colon = false;
                        parts.push(part);
                    } else {
                        self.pos += 1;
                        lit.push('%');
                    }
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        saw_any = true;
                        lit_has_bslash_or_colon |= matches!(ch, '\\' | ':');
                        lit.push(ch);
                    }
                }
            }
        }
        flush_lit(&mut parts, &mut lit, false);
        Ok(Word::from_parts(parts))
    }

    fn read_double_quoted(&mut self, parts: &mut Vec<WordPart>) -> Result<(), LexError> {
        self.pos += 1;
        let mut lit = String::new();
        let start_len = parts.len();
        while let Some(b) = self.peek() {
            if b == b'\x01' {
                flush_lit(parts, &mut lit, true);
                self.pos += 1;
                parts.push(WordPart::Dynamic {
                    expr: None,
                    quoted: true,
                });
                continue;
            }
            if b == b'"' {
                self.pos += 1;
                if self.peek() == Some(b'"') {
                    self.pos += 1;
                    lit.push('"');
                    continue;
                }
                if !lit.is_empty() || parts.len() == start_len {
                    parts.push(WordPart::Literal {
                        text: lit.into(),
                        quoted: true,
                    });
                }
                return Ok(());
            }
            if b == b'%' {
                if let Some(part) = self.try_read_percent_var(true) {
                    flush_lit(parts, &mut lit, true);
                    parts.push(part);
                    continue;
                }
            }
            if let Some(ch) = self.advance_char() {
                lit.push(ch);
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    fn try_read_percent_var(&mut self, quoted: bool) -> Option<WordPart> {
        if self.peek_at(1) == Some(b'%') {
            if let Some(v) = self.peek_at(2).filter(|c| c.is_ascii_alphabetic()) {
                if !self
                    .peek_at(3)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
                {
                    self.pos += 3;
                    return Some(WordPart::Var {
                        name: format!("%{}", v as char).into(),
                        case_insensitive: false,
                        quoted,
                    });
                }
            }
        }
        let start = self.pos + 1;
        let mut end = start;
        while end < self.bytes.len() {
            let c = self.bytes[end];
            if c == b'%' {
                break;
            }
            if matches!(
                c,
                b'\n' | b'\r' | b'"' | b' ' | b'\t' | b'&' | b'|' | b'<' | b'>' | b'(' | b')'
            ) {
                break;
            }
            end += 1;
        }
        if end < self.bytes.len() && self.bytes[end] == b'%' && end > start {
            let inner = &self.src[start..end];
            if inner.contains(':') {
                self.pos = end + 1;
                return Some(WordPart::Dynamic { expr: None, quoted });
            }
            if inner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                self.pos = end + 1;
                return Some(WordPart::Var {
                    name: inner.into(),
                    case_insensitive: true,
                    quoted,
                });
            }
        }
        if let Some(v) = self.peek_at(1).filter(|c| c.is_ascii_alphabetic()) {
            if !self
                .peek_at(2)
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                self.pos += 2;
                return Some(WordPart::Var {
                    name: format!("%{}", v as char).into(),
                    case_insensitive: false,
                    quoted,
                });
            }
        }
        None
    }
}

fn flush_lit(parts: &mut Vec<WordPart>, lit: &mut String, quoted: bool) {
    if !lit.is_empty() {
        parts.push(WordPart::Literal {
            text: std::mem::take(lit).into(),
            quoted,
        });
    }
}

pub(crate) fn part_is_quoted(part: &WordPart) -> bool {
    match part {
        WordPart::Literal { quoted, .. }
        | WordPart::Var { quoted, .. }
        | WordPart::ParamMod { quoted, .. }
        | WordPart::CommandSubst { quoted, .. }
        | WordPart::ProcSubst { quoted, .. }
        | WordPart::Dynamic { quoted, .. } => *quoted,
    }
}

/// 단어의 큰따옴표 구간(`quoted: true`)을 원문 그대로 살려 `cmd` 표면 문자열을 복원한다.
pub(crate) fn cmd_quoted_word_surface(word: &Word) -> String {
    let mut out = String::new();
    let mut in_q = false;
    for p in &word.parts {
        let pq = part_is_quoted(p);
        if pq && !in_q {
            out.push('"');
            in_q = true;
        } else if !pq && in_q {
            out.push('"');
            in_q = false;
        }
        match p {
            WordPart::Literal { text, quoted } => {
                if *quoted && text.contains('"') {
                    out.push_str(&text.replace('"', "\"\""));
                } else {
                    out.push_str(text);
                }
            }
            WordPart::Var { name, .. } => {
                if name.starts_with('%') {
                    out.push_str(name);
                } else {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            }
            WordPart::Dynamic {
                expr: Some(grp), ..
            } => {
                let inner = match grp.as_ref() {
                    Node::Group { body, .. } => reconstruct_cmd_node_quoted(body),
                    other => reconstruct_cmd_node_quoted(other),
                };
                out.push('(');
                out.push_str(&inner);
                out.push(')');
            }
            WordPart::Dynamic { expr: None, .. } => out.push(DYN_PLACEHOLDER),
            _ => out.push_str(&word.surface_text()),
        }
    }
    if in_q {
        out.push('"');
    }
    out
}

/// `for /f … in ('명령')` 및 `cmd` 괄호 묶음 안의 구문 노드를 따옴표를 살려 복원한다 (규칙 4).
pub(crate) fn reconstruct_cmd_node_quoted(node: &Node) -> String {
    match node {
        Node::Empty => String::new(),
        Node::Simple(seg) => seg
            .args
            .iter()
            .filter_map(|a| a.words.first().map(cmd_quoted_word_surface))
            .collect::<Vec<_>>()
            .join(" "),
        Node::Pipeline(stages) => stages
            .iter()
            .map(reconstruct_cmd_node_quoted)
            .collect::<Vec<_>>()
            .join(" | "),
        Node::Seq(items) => items
            .iter()
            .map(reconstruct_cmd_node_quoted)
            .collect::<Vec<_>>()
            .join(" & "),
        Node::AndOr { first, rest } => {
            let mut s = reconstruct_cmd_node_quoted(first);
            for (op, r) in rest {
                s.push_str(match op {
                    LogicOp::And => " && ",
                    LogicOp::Or => " || ",
                });
                s.push_str(&reconstruct_cmd_node_quoted(r));
            }
            s
        }
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            format!("({})", reconstruct_cmd_node_quoted(body))
        }
    }
}

/// 따옴표를 남긴 `cmd` 원문 토큰에서 따옴표 밖 `==`의 `(시작 오프셋, 끝 오프셋)`을 찾는다.
pub(crate) fn find_unquoted_cmd_eq_eq(raw: &str) -> Option<(usize, usize)> {
    let bytes = raw.as_bytes();
    let mut in_q = false;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            in_q = !in_q;
            i += 1;
            continue;
        }
        if !in_q && i + 1 < bytes.len() && bytes[i] == b'=' && bytes[i + 1] == b'=' {
            return Some((i, i + 2));
        }
        i += 1;
    }
    None
}
