//! POSIX `case ... esac` 분기 구문 해석 및 히어독 본문 변수·치환 분해, 슬롯 매칭.

use crate::lex_posix::{collapse_seq, PosixParser, StopCond};
use crate::syntax::{Heredoc, LexError, Node, ProgressGuard, StepCheck, Word, WordPart};

impl<'a> PosixParser<'a> {
    pub(crate) fn parse_case_clause(
        &mut self,
        depth: usize,
        stop: StopCond,
    ) -> Result<Node, LexError> {
        if depth > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut items: Vec<Node> = Vec::new();
        self.skip_newlines_with_comments(depth)?;
        let subj = self.read_word(depth, stop)?;
        collect_word_substs(&subj, &mut items);

        self.skip_newlines_with_comments(depth)?;
        let in_word = self.read_word(depth, stop)?;
        collect_word_substs(&in_word, &mut items);

        let mut arm_guard = ProgressGuard::new();
        loop {
            self.skip_newlines_with_comments(depth)?;
            if self.peek().is_none() {
                return Err(LexError::UnbalancedQuote);
            }
            if self.peek_unquoted_esac(stop) {
                let _ = self.read_word(depth, stop)?;
                break;
            }
            match arm_guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => return Err(LexError::UnbalancedQuote),
            }

            // 패턴 목록: `[ ( ] pat [ | pat ]... )`
            let mut pat_guard = ProgressGuard::new();
            loop {
                self.skip_newlines_with_comments(depth)?;
                match self.peek() {
                    None => return Err(LexError::UnbalancedQuote),
                    Some(b'(') => {
                        self.pos += 1;
                        continue;
                    }
                    Some(b')') => {
                        self.pos += 1;
                        break;
                    }
                    Some(b'|') => {
                        self.pos += 1;
                        continue;
                    }
                    _ => {}
                }
                match pat_guard.step(self.src, &mut self.pos) {
                    StepCheck::Ok => {}
                    StepCheck::SkippedOne => continue,
                    StepCheck::Eof => return Err(LexError::UnbalancedQuote),
                }
                let pw = self.read_word(depth, stop)?;
                collect_word_substs(&pw, &mut items);
            }

            // 갈래 본문: `;;` · `;&` · `;;&` 또는 `esac`까지
            let mut body_guard = ProgressGuard::new();
            loop {
                self.skip_newlines_with_comments(depth)?;
                if self.peek().is_none() {
                    return Err(LexError::UnbalancedQuote);
                }
                if self.peek() == Some(b';') && matches!(self.peek_at(1), Some(b';' | b'&')) {
                    self.pos += 2;
                    if self.peek() == Some(b'&') {
                        self.pos += 1;
                    }
                    break;
                }
                if self.peek_unquoted_esac(stop) {
                    let _ = self.read_word(depth, stop)?;
                    return Ok(Node::Group {
                        body: Box::new(collapse_seq(items)),
                        append_only: true,
                    });
                }
                match body_guard.step(self.src, &mut self.pos) {
                    StepCheck::Ok => {}
                    StepCheck::SkippedOne => continue,
                    StepCheck::Eof => return Err(LexError::UnbalancedQuote),
                }
                let (stmt, is_bg, _, hit_sep) = self.parse_and_or(depth, stop, true)?;
                if !matches!(stmt, Node::Empty) {
                    items.push(if is_bg {
                        Node::Background(Box::new(stmt))
                    } else {
                        stmt
                    });
                }
                if hit_sep {
                    break;
                }
            }
        }

        Ok(Node::Group {
            body: Box::new(collapse_seq(items)),
            append_only: true,
        })
    }

    fn peek_unquoted_esac(&self, stop: StopCond) -> bool {
        self.src[self.pos..].starts_with("esac")
            && self.bytes.get(self.pos + 4).is_none_or(|&b| {
                matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b')' | b'<' | b'>' | b'#'
                ) || (b == b'`' && stop == StopCond::Backtick)
            })
    }

    pub(crate) fn consume_newline_and_heredocs(&mut self, depth: usize) -> Result<(), LexError> {
        if self.peek() == Some(b'\n') {
            self.pos += 1;
        }
        self.consume_eof_pending_heredocs(depth)
    }

    pub(crate) fn consume_eof_pending_heredocs(&mut self, depth: usize) -> Result<(), LexError> {
        if self.pending_heredocs.is_empty() {
            return Ok(());
        }
        for hd in std::mem::take(&mut self.pending_heredocs) {
            let mut body = String::new();
            while self.pos < self.bytes.len() {
                let line_start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
                let raw_line = self.src[line_start..self.pos].trim_end_matches('\r');
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\n' {
                    self.pos += 1;
                }
                let check_line = if hd.strip_tabs {
                    raw_line.trim_start_matches('\t')
                } else {
                    raw_line
                };
                if check_line == hd.delim {
                    break;
                }
                body.push_str(raw_line);
                body.push('\n');
            }
            let parts = if hd.quoted {
                if body.contains('\x01') {
                    let mut qparts = Vec::new();
                    Word::push_quoted_with_dyn(&mut qparts, body.clone(), false);
                    qparts
                } else {
                    Vec::new()
                }
            } else {
                parse_unquoted_heredoc_body(&body, self.is_clewsh, depth, self.max_depth)?
            };
            self.resolved_heredocs.push((
                hd.id,
                Heredoc {
                    id: hd.id,
                    body,
                    parts,
                },
            ));
        }
        Ok(())
    }

    pub(crate) fn read_ansi_c_quoted(&mut self) -> Result<String, LexError> {
        let mut out = String::new();
        while let Some(ch) = self.advance_char() {
            if ch == '\'' {
                return Ok(out);
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let Some(esc) = self.advance_char() else {
                return Err(LexError::UnbalancedQuote);
            };
            match esc {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'a' => out.push('\x07'),
                'b' => out.push('\x08'),
                'e' | 'E' => out.push('\x1b'),
                'f' => out.push('\x0c'),
                'v' => out.push('\x0b'),
                '\\' | '\'' | '"' | '?' => out.push(esc),
                'x' => {
                    if let Some(c) = self.read_hex_escape(2) {
                        out.push(c);
                    }
                }
                'u' => {
                    if let Some(c) = self.read_hex_escape(4) {
                        out.push(c);
                    }
                }
                'U' => {
                    if let Some(c) = self.read_hex_escape(8) {
                        out.push(c);
                    }
                }
                c if ('0'..='7').contains(&c) => {
                    let mut val = c as u32 - '0' as u32;
                    for _ in 0..2 {
                        if let Some(nb) = self.peek().filter(|b| (b'0'..=b'7').contains(b)) {
                            val = val * 8 + u32::from(nb - b'0');
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    if let Some(ch_oct) = char::from_u32(val & 0xff) {
                        out.push(ch_oct);
                    }
                }
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    fn read_hex_escape(&mut self, max_digits: usize) -> Option<char> {
        let (mut val, mut count) = (0u32, 0usize);
        while count < max_digits {
            let Some(b) = self.peek() else { break };
            let digit = match b {
                b'0'..=b'9' => u32::from(b - b'0'),
                b'a'..=b'f' => u32::from(b - b'a') + 10,
                b'A'..=b'F' => u32::from(b - b'A') + 10,
                _ => break,
            };
            val = (val << 4) | digit;
            self.pos += 1;
            count += 1;
        }
        (count > 0).then(|| char::from_u32(val)).flatten()
    }
}

fn collect_word_substs(word: &Word, out: &mut Vec<Node>) {
    for p in &word.parts {
        match p {
            WordPart::CommandSubst { body, .. } | WordPart::ProcSubst { body, .. } => {
                out.push((**body).clone());
            }
            WordPart::ParamMod { pattern, arg, .. } => {
                if let Some(pw) = pattern {
                    collect_word_substs(pw, out);
                }
                collect_word_substs(arg, out);
            }
            WordPart::Dynamic {
                expr: Some(body), ..
            } => out.push((**body).clone()),
            _ => {}
        }
    }
}

pub(crate) fn parse_inline_fragment_word(
    s: &str,
    is_clewsh: bool,
    depth: usize,
    max_depth: usize,
) -> Result<Word, LexError> {
    if s.is_empty() {
        return Ok(Word::literal("", false));
    }
    let parts = parse_unquoted_heredoc_body(s, is_clewsh, depth, max_depth)?;
    Ok(Word::from_parts(parts))
}

fn parse_unquoted_heredoc_body(
    body: &str,
    is_clewsh: bool,
    depth: usize,
    max_depth: usize,
) -> Result<Vec<WordPart>, LexError> {
    let mut parser = PosixParser {
        src: body,
        bytes: body.as_bytes(),
        pos: 0,
        is_clewsh,
        max_depth,
        next_hd_id: 100_000,
        pending_heredocs: Vec::new(),
        resolved_heredocs: Vec::new(),
    };
    let mut parts = Vec::new();
    let mut lit = String::new();
    let push_lit_buf = |parts: &mut Vec<WordPart>, lit: &mut String| {
        if !lit.is_empty() {
            parts.push(WordPart::Literal {
                text: lit.as_str().into(),
                quoted: false,
            });
            lit.clear();
        }
    };

    while let Some(b) = parser.peek() {
        if b == b'\x01' {
            push_lit_buf(&mut parts, &mut lit);
            parser.pos += 1;
            parts.push(WordPart::Dynamic {
                expr: None,
                quoted: false,
            });
        } else if b == b'\\' {
            parser.pos += 1;
            if let Some(ch) = parser.advance_char() {
                if !matches!(ch, '$' | '`' | '\\' | '\n') {
                    lit.push('\\');
                }
                if ch != '\n' {
                    lit.push(ch);
                }
            }
        } else if b == b'$' {
            push_lit_buf(&mut parts, &mut lit);
            parser.read_dollar(depth, false, &mut parts)?;
        } else if b == b'`' {
            push_lit_buf(&mut parts, &mut lit);
            let part = parser.read_backtick_subst(depth, false)?;
            parts.push(part);
        } else {
            let s = parser.pos;
            parser.pos += 1;
            while parser
                .peek()
                .is_some_and(|c| !matches!(c, b'\x01' | b'\\' | b'$' | b'`'))
            {
                parser.pos += 1;
            }
            lit.push_str(&body[s..parser.pos]);
        }
    }
    push_lit_buf(&mut parts, &mut lit);
    if !parser.pending_heredocs.is_empty() {
        parser.consume_eof_pending_heredocs(depth)?;
    }
    if !parser.resolved_heredocs.is_empty() {
        for p in &mut parts {
            fill_part_heredocs(p, &mut parser.resolved_heredocs);
        }
    }
    Ok(parts)
}

pub(crate) fn fill_resolved_heredocs(node: &mut Node, resolved: &mut [(u32, Heredoc)]) {
    match node {
        Node::Simple(seg) => {
            for hd in &mut seg.heredocs {
                if hd.body.is_empty() && hd.id != 0 {
                    if let Some((_, found)) = resolved.iter_mut().find(|(id, _)| *id == hd.id) {
                        *hd = if found.body.is_empty() {
                            found.clone()
                        } else {
                            std::mem::take(found)
                        };
                    }
                }
            }
            for a in std::mem::take(&mut seg.args)
                .iter()
                .cloned()
                .collect::<Vec<_>>()
            {
                let mut a_mut = a;
                let mut words: Vec<Word> = a_mut.words.iter().cloned().collect();
                for w in &mut words {
                    fill_word_heredocs(w, resolved);
                }
                a_mut.words = words.into_iter().collect();
                seg.args.push(a_mut);
            }
            for r in &mut seg.redirs {
                fill_word_heredocs(&mut r.target, resolved);
            }
        }
        Node::Seq(list) | Node::Pipeline(list) => {
            for n in list {
                fill_resolved_heredocs(n, resolved);
            }
        }
        Node::AndOr { first, rest } => {
            fill_resolved_heredocs(first, resolved);
            for (_, r) in rest {
                fill_resolved_heredocs(r, resolved);
            }
        }
        Node::Group { body, .. } | Node::Subshell(body) | Node::Background(body) => {
            fill_resolved_heredocs(body, resolved);
        }
        Node::Empty => {}
    }
}

fn fill_word_heredocs(word: &mut Word, resolved: &mut [(u32, Heredoc)]) {
    let has_nested = word.parts.iter().any(|p| {
        matches!(
            p,
            WordPart::CommandSubst { .. }
                | WordPart::ProcSubst { .. }
                | WordPart::ParamMod { .. }
                | WordPart::Dynamic { expr: Some(_), .. }
        )
    });
    if !has_nested {
        return;
    }
    let mut parts: Vec<WordPart> = word.parts.iter().cloned().collect();
    for p in &mut parts {
        fill_part_heredocs(p, resolved);
    }
    *word = Word::from_parts(parts);
}

fn fill_part_heredocs(part: &mut WordPart, resolved: &mut [(u32, Heredoc)]) {
    match part {
        WordPart::CommandSubst { body, .. }
        | WordPart::ProcSubst { body, .. }
        | WordPart::Dynamic {
            expr: Some(body), ..
        } => fill_resolved_heredocs(body, resolved),
        WordPart::ParamMod { pattern, arg, .. } => {
            if let Some(pw) = pattern {
                fill_word_heredocs(pw, resolved);
            }
            fill_word_heredocs(arg, resolved);
        }
        _ => {}
    }
}
