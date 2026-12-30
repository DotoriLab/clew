//! POSIX 리다이렉션, 프로세스 치환(`<(...)`), `${...}` 변수 꾸밈, 명령 치환, 히어독 본문 분해.

use crate::lex_posix::{PendingHeredoc, PosixParser, StopCond};
use crate::lex_posix_heredoc::parse_inline_fragment_word;
use crate::syntax::{
    Arg, Heredoc, LexError, Node, ParamModOp, Redir, RedirKind, Segment, Word, WordPart,
};

impl<'a> PosixParser<'a> {
    pub(crate) fn parse_redir(
        &mut self,
        depth: usize,
        stop: StopCond,
        seg: &mut Segment,
    ) -> Result<(), LexError> {
        let op = self.peek().unwrap_or(b'<');
        if self.peek_at(1) == Some(b'(') {
            let proc_w = self.read_proc_subst_word(depth)?;
            seg.args.push(Arg::single(proc_w));
            return Ok(());
        }

        self.pos += 1;
        if op == b'<' {
            if self.peek() == Some(b'<') {
                self.pos += 1;
                if self.peek() == Some(b'<') {
                    self.pos += 1;
                    self.skip_hspace();
                    let target = self.read_word(depth, stop)?;
                    let dup = target.as_single_lit().is_some_and(|tl| {
                        seg.redirs.iter().any(|r| {
                            r.kind == RedirKind::HereString && r.target.as_single_lit() == Some(tl)
                        })
                    });
                    if !target.is_empty() && !dup {
                        seg.redirs.push(Redir {
                            kind: RedirKind::HereString,
                            target,
                        });
                    }
                    return Ok(());
                }
                let strip_tabs = if self.peek() == Some(b'-') {
                    self.pos += 1;
                    true
                } else {
                    false
                };
                self.skip_hspace();
                let (delim, quoted) = self.read_heredoc_delim()?;
                if !delim.is_empty() {
                    let id = self.next_hd_id;
                    self.next_hd_id += 1;
                    self.pending_heredocs.push(PendingHeredoc {
                        id,
                        delim,
                        strip_tabs,
                        quoted,
                    });
                    seg.heredocs.push(Heredoc {
                        id,
                        ..Heredoc::default()
                    });
                }
                return Ok(());
            }
            if self.peek() == Some(b'&') {
                self.pos += 1;
                self.skip_hspace();
                let _ = self.read_word(depth, stop)?;
                return Ok(());
            }
            if self.peek() == Some(b'>') {
                self.pos += 1;
            }
            self.skip_hspace();
            if matches!(self.peek(), Some(b'<' | b'>')) && self.peek_at(1) == Some(b'(') {
                let target = self.read_proc_subst_word(depth)?;
                seg.redirs.push(Redir {
                    kind: RedirKind::ProcSubstRead,
                    target,
                });
                return Ok(());
            }
            let target = self.read_word(depth, stop)?;
            if !target.is_empty() {
                seg.redirs.push(Redir {
                    kind: RedirKind::Read,
                    target,
                });
            }
        } else {
            if matches!(self.peek(), Some(b'>' | b'|')) {
                self.pos += 1;
            } else if self.peek() == Some(b'&') {
                self.pos += 1;
                self.skip_hspace();
                let target = self.read_word(depth, stop)?;
                let is_fd = target.unquoted_literal().is_some_and(|s| {
                    s == "-" || (!s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
                });
                if !is_fd && !target.is_empty() {
                    seg.redirs.push(Redir {
                        kind: RedirKind::Write,
                        target,
                    });
                }
                return Ok(());
            }
            self.skip_hspace();
            if matches!(self.peek(), Some(b'<' | b'>')) && self.peek_at(1) == Some(b'(') {
                let target = self.read_proc_subst_word(depth)?;
                seg.redirs.push(Redir {
                    kind: RedirKind::Write,
                    target,
                });
                return Ok(());
            }
            let target = self.read_word(depth, stop)?;
            if !target.is_empty() {
                seg.redirs.push(Redir {
                    kind: RedirKind::Write,
                    target,
                });
            }
        }
        Ok(())
    }

    fn read_proc_subst_word(&mut self, depth: usize) -> Result<Word, LexError> {
        self.pos += 2;
        let start = self.pos;
        let inner = self.parse_list(depth + 1, StopCond::RParen)?;
        let end = self.pos.saturating_sub(1).max(start);
        Ok(Word::from_parts(vec![WordPart::ProcSubst {
            body: Box::new(inner),
            raw_inner: self.src[start..end].to_string(),
            quoted: false,
        }]))
    }

    pub(crate) fn read_dollar(
        &mut self,
        depth: usize,
        quoted: bool,
        parts: &mut Vec<WordPart>,
    ) -> Result<(), LexError> {
        self.pos += 1;
        match self.peek() {
            Some(b'(') => {
                if self.peek_at(1) == Some(b'(') {
                    let after_first_paren = self.pos + 1;
                    let saved_pending = self.pending_heredocs.len();
                    let saved_resolved = self.resolved_heredocs.len();
                    self.pos += 2;
                    if let Some(part) = self.try_read_arith_expansion(depth, quoted)? {
                        parts.push(part);
                        return Ok(());
                    }
                    // `$((cmd1); (cmd2))`처럼 첫 닫는 `)` 뒤에 `)`가 오지 않으면 `$( (...) ... )` 명령 치환이다.
                    self.pos = after_first_paren;
                    self.pending_heredocs.truncate(saved_pending);
                    self.resolved_heredocs.truncate(saved_resolved);
                } else {
                    self.pos += 1;
                }
                let start = self.pos;
                let inner = self.parse_list(depth + 1, StopCond::RParen)?;
                let end = self.pos.saturating_sub(1).max(start);
                parts.push(WordPart::CommandSubst {
                    body: Box::new(inner),
                    raw_inner: self.src[start..end].to_string(),
                    quoted,
                });
            }
            Some(b'{') => {
                self.pos += 1;
                parts.push(self.read_brace_param(depth, quoted)?);
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                let start = self.pos;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
                {
                    self.pos += 1;
                }
                parts.push(WordPart::Var {
                    name: self.src[start..self.pos].into(),
                    case_insensitive: self.is_clewsh,
                    quoted,
                });
            }
            Some(b)
                if b.is_ascii_digit()
                    || matches!(b, b'@' | b'*' | b'#' | b'?' | b'-' | b'$' | b'!') =>
            {
                self.pos += 1;
                if b.is_ascii_digit() || matches!(b, b'@' | b'*') {
                    parts.push(WordPart::Var {
                        name: (b as char).to_string().into(),
                        case_insensitive: self.is_clewsh,
                        quoted,
                    });
                } else {
                    parts.push(WordPart::Dynamic { expr: None, quoted });
                }
            }
            _ => parts.push(WordPart::Literal {
                text: "$".into(),
                quoted,
            }),
        }
        Ok(())
    }

    fn try_read_arith_expansion(
        &mut self,
        depth: usize,
        quoted: bool,
    ) -> Result<Option<WordPart>, LexError> {
        if depth + 1 > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut paren_depth = 0usize;
        let mut inner_substs = Vec::new();
        while let Some(b) = self.peek() {
            if b == b')' && paren_depth == 0 {
                if self.peek_at(1) == Some(b')') {
                    self.pos += 2;
                    let expr =
                        (!inner_substs.is_empty()).then(|| Box::new(Node::Seq(inner_substs)));
                    return Ok(Some(WordPart::Dynamic { expr, quoted }));
                }
                return Ok(None);
            }
            if b == b'$' && self.peek_at(1) == Some(b'(') && self.peek_at(2) != Some(b'(') {
                self.pos += 2;
                inner_substs.push(self.parse_list(depth + 1, StopCond::RParen)?);
                continue;
            }
            if b == b'`' {
                if let WordPart::CommandSubst { body, .. } =
                    self.read_backtick_subst(depth, quoted)?
                {
                    inner_substs.push(*body);
                }
                continue;
            }
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth = paren_depth.saturating_sub(1);
            }
            let _ = self.advance_char();
        }
        Err(LexError::UnbalancedQuote)
    }

    fn read_brace_param(&mut self, depth: usize, quoted: bool) -> Result<WordPart, LexError> {
        if depth + 1 > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let start = self.pos;
        let mut brace_depth = 1usize;
        let mut inner_substs = Vec::new();
        while let Some(b) = self.peek() {
            match b {
                b'}' => {
                    brace_depth -= 1;
                    if brace_depth == 0 {
                        let content = &self.src[start..self.pos];
                        self.pos += 1;
                        if is_simple_posix_param(content) {
                            return Ok(WordPart::Var {
                                name: content.into(),
                                case_insensitive: self.is_clewsh,
                                quoted,
                            });
                        }
                        if let Some(pm) = try_parse_param_mod(
                            content,
                            self.is_clewsh,
                            depth + 1,
                            self.max_depth,
                            quoted,
                        )? {
                            return Ok(pm);
                        }
                        let expr =
                            (!inner_substs.is_empty()).then(|| Box::new(Node::Seq(inner_substs)));
                        return Ok(WordPart::Dynamic { expr, quoted });
                    }
                    self.pos += 1;
                }
                b'{' => {
                    brace_depth += 1;
                    self.pos += 1;
                }
                b'\\' => {
                    self.pos += 1;
                    let _ = self.advance_char();
                }
                b'\'' => {
                    let _ = self.read_single_quoted()?;
                }
                b'"' => {
                    let mut dq_parts = Vec::new();
                    self.read_double_quoted(depth, &mut dq_parts)?;
                    for p in dq_parts {
                        if let WordPart::CommandSubst { body, .. } = p {
                            inner_substs.push(*body);
                        }
                    }
                }
                b'$' if self.peek_at(1) == Some(b'(') && self.peek_at(2) != Some(b'(') => {
                    self.pos += 2;
                    inner_substs.push(self.parse_list(depth + 1, StopCond::RParen)?);
                }
                b'`' => {
                    if let WordPart::CommandSubst { body, .. } =
                        self.read_backtick_subst(depth, quoted)?
                    {
                        inner_substs.push(*body);
                    }
                }
                _ => {
                    let _ = self.advance_char();
                }
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn read_backtick_subst(
        &mut self,
        depth: usize,
        quoted: bool,
    ) -> Result<WordPart, LexError> {
        if depth + 1 > self.max_depth {
            return Err(LexError::TooDeep);
        }
        self.pos += 1;
        let (mut inner, mut closed) = (String::new(), false);
        while let Some(ch) = self.advance_char() {
            if ch == '`' {
                closed = true;
                break;
            }
            if ch == '\\' {
                let Some(esc) = self.advance_char() else {
                    return Err(LexError::UnbalancedQuote);
                };
                if matches!(esc, '$' | '`' | '\\') || (quoted && esc == '"') {
                    inner.push(esc);
                } else {
                    inner.push('\\');
                    inner.push(esc);
                }
            } else {
                inner.push(ch);
            }
        }
        if !closed {
            return Err(LexError::UnbalancedQuote);
        }
        let body = crate::lex_posix::lex_posix(&inner, self.is_clewsh, self.max_depth - depth - 1)?;
        Ok(WordPart::CommandSubst {
            body: Box::new(body),
            raw_inner: inner,
            quoted,
        })
    }
}

fn try_parse_param_mod(
    content: &str,
    is_clewsh: bool,
    depth: usize,
    max_depth: usize,
    quoted: bool,
) -> Result<Option<WordPart>, LexError> {
    let bytes = content.as_bytes();
    if bytes.is_empty() {
        return Ok(None);
    }
    let name_len = if bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' {
        bytes
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
            .count()
    } else if bytes[0].is_ascii_digit() || matches!(bytes[0], b'@' | b'*') {
        1
    } else {
        return Ok(None);
    };
    let var_name = &content[..name_len];
    let rest = &content[name_len..];
    if rest.is_empty() || rest.starts_with('[') {
        return Ok(None);
    }
    let parse_w = |s: &str| parse_inline_fragment_word(s, is_clewsh, depth, max_depth);

    if let Some(after) = rest
        .strip_prefix(":-")
        .or_else(|| rest.strip_prefix(":="))
        .or_else(|| rest.strip_prefix('-'))
        .or_else(|| rest.strip_prefix('='))
    {
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::DefaultVal,
            pattern: None,
            arg: Box::new(parse_w(after)?),
            quoted,
        }));
    }
    if let Some(after) = rest.strip_prefix("%%") {
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::StripSuffix { greedy: true },
            pattern: None,
            arg: Box::new(parse_w(after)?),
            quoted,
        }));
    }
    if let Some(after) = rest.strip_prefix('%') {
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::StripSuffix { greedy: false },
            pattern: None,
            arg: Box::new(parse_w(after)?),
            quoted,
        }));
    }
    if let Some(after) = rest.strip_prefix("##") {
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::StripPrefix { greedy: true },
            pattern: None,
            arg: Box::new(parse_w(after)?),
            quoted,
        }));
    }
    if let Some(after) = rest.strip_prefix('#') {
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::StripPrefix { greedy: false },
            pattern: None,
            arg: Box::new(parse_w(after)?),
            quoted,
        }));
    }
    if rest.starts_with('/') {
        let all = rest.starts_with("//");
        let body = &rest[if all { 2 } else { 1 }..];
        let (pat_s, rep_s) = split_unescaped_slash(body);
        return Ok(Some(WordPart::ParamMod {
            name: var_name.into(),
            op: ParamModOp::Replace { all },
            pattern: Some(Box::new(parse_w(pat_s)?)),
            arg: Box::new(parse_w(rep_s)?),
            quoted,
        }));
    }
    Ok(None)
}

fn split_unescaped_slash(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'/' {
            return (&s[..i], &s[i + 1..]);
        }
        i += 1;
    }
    (s, "")
}

fn is_simple_posix_param(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) || matches!(s, "@" | "*") {
        return true;
    }
    let first = s.as_bytes()[0];
    (first.is_ascii_alphabetic() || first == b'_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
