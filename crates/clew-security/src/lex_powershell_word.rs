//! PowerShell 단어, 여기 문자열(`@'…'@`, `@"…"@`), 따옴표, 백틱 이스케이프, `$` 부분식 스캔.

use crate::lex_powershell::{
    classify_ps_var_name, is_ps_lhs_before_assign, unescape_ps_backtick, PsParser, PsStop,
};
use crate::syntax::{LexError, Node, Word, WordPart};

fn is_ps_delim(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b';'
            | b'|'
            | b'&'
            | b','
            | b'<'
            | b'>'
            | b'('
            | b')'
            | b'{'
            | b'}'
    )
}

impl<'a> PsParser<'a> {
    pub(crate) fn read_word(&mut self, depth: usize) -> Result<Word, LexError> {
        self.read_word_in_mode(depth, false)
    }

    pub(crate) fn read_word_in_mode(
        &mut self,
        depth: usize,
        in_expr: bool,
    ) -> Result<Word, LexError> {
        if self.peek() == Some(b'.')
            && matches!(self.peek_at(1), Some(b'\'' | b'"' | b'(' | b'{'))
            && (self.pos == 0 || !matches!(self.bytes[self.pos - 1], b')' | b'}' | b']'))
        {
            self.pos += 1;
            return Ok(Word::literal(".", false));
        }
        if self.peek() == Some(b'{') {
            self.pos += 1;
            let inner = self.parse_list(depth + 1, PsStop::RBrace)?;
            return Ok(Word::single_part(WordPart::Dynamic {
                expr: Some(Box::new(Node::Group {
                    body: Box::new(inner),
                    append_only: true,
                })),
                quoted: false,
            }));
        }
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let inner = self.parse_list(depth + 1, PsStop::RParen)?;
            return Ok(Word::single_part(WordPart::Dynamic {
                expr: Some(Box::new(inner)),
                quoted: false,
            }));
        }
        if self.peek() == Some(b'=') {
            self.pos += 1;
            return Ok(Word::literal("=", false));
        }
        if self.peek() == Some(b'+') && self.peek_at(1) == Some(b'=') {
            self.pos += 2;
            return Ok(Word::literal("+=", false));
        }
        if in_expr && self.peek() == Some(b'+') && self.peek_at(1) != Some(b'+') {
            self.pos += 1;
            return Ok(Word::literal("+", false));
        }
        // 단일 `$변수` 및 이스케이프 없는 `'문자열'` 무할당 빠른 경로
        if self.peek() == Some(b'$')
            && self
                .peek_at(1)
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            let vs = self.pos + 1;
            let mut ve = vs + 1;
            while self
                .bytes
                .get(ve)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                ve += 1;
            }
            let next_ok = self.bytes.get(ve).is_none_or(|&nb| {
                is_ps_delim(nb)
                    || (nb == b'=' && self.bytes.get(ve + 1) != Some(&b'='))
                    || (nb == b'+'
                        && (self.bytes.get(ve + 1) == Some(&b'=')
                            || (in_expr && self.bytes.get(ve + 1) != Some(&b'+'))))
            });
            if next_ok
                && !self.src[vs..ve].eq_ignore_ascii_case("true")
                && !self.src[vs..ve].eq_ignore_ascii_case("false")
            {
                self.pos = ve;
                return Ok(Word::single_var(&self.src[vs..ve], true));
            }
        }
        if self.peek() == Some(b'\'') {
            let ss = self.pos + 1;
            if let Some(rel_end) = self.src[ss..].find('\'') {
                let se = ss + rel_end;
                if !self.src[ss..se].contains('\x01')
                    && self.bytes.get(se + 1).is_none_or(|&nb| {
                        is_ps_delim(nb)
                            || (in_expr
                                && nb == b'+'
                                && !matches!(self.bytes.get(se + 2), Some(&b'=' | &b'+')))
                    })
                {
                    self.pos = se + 1;
                    return Ok(Word::literal(&self.src[ss..se], true));
                }
            }
        }

        let plain_start = self.pos;
        while self.peek().is_some_and(|b| {
            !is_ps_delim(b)
                && !matches!(b, b'@' | b'\'' | b'"' | b'`' | b'$' | b'=' | b'+' | b'\x01')
        }) {
            self.pos += 1;
        }
        if self.pos > plain_start && self.peek().is_none_or(is_ps_delim) {
            return Ok(Word::literal(&self.src[plain_start..self.pos], false));
        }
        let mut parts = Vec::with_capacity(1);
        let mut saw_ps_array = false;
        let mut lit = if self.pos > plain_start {
            self.src[plain_start..self.pos].to_string()
        } else {
            String::new()
        };

        while let Some(b) = self.peek() {
            if is_ps_delim(b) {
                break;
            }
            if ((b == b'=' && self.peek_at(1) != Some(b'='))
                || (b == b'+' && self.peek_at(1) == Some(b'=')))
                && is_ps_lhs_before_assign(&parts, &lit)
            {
                break;
            }
            if in_expr
                && b == b'+'
                && !matches!(self.peek_at(1), Some(b'=' | b'+'))
                && (!parts.is_empty() || !lit.is_empty())
            {
                break;
            }
            match b {
                b'\x01' => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.pos += 1;
                    parts.push(WordPart::Dynamic {
                        expr: None,
                        quoted: false,
                    });
                }
                b'@' if self.is_herestring_start(b'\'') => {
                    flush_lit(&mut parts, &mut lit, false);
                    let s = self.read_single_herestring()?;
                    Word::push_quoted_with_dyn(&mut parts, s, true);
                }
                b'@' if self.is_herestring_start(b'"') => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.read_double_herestring(depth, &mut parts)?;
                }
                b'@' if self.peek_at(1) == Some(b'(') => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.pos += 2;
                    let inner = self.parse_list(depth + 1, PsStop::RParen)?;
                    saw_ps_array = true;
                    parts.push(WordPart::Dynamic {
                        expr: Some(Box::new(inner)),
                        quoted: false,
                    });
                }
                b'@' if self.peek_at(1) == Some(b'{') => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.pos += 2;
                    let inner = self.parse_hashtable_body(depth + 1)?;
                    parts.push(WordPart::Dynamic {
                        expr: Some(Box::new(inner)),
                        quoted: false,
                    });
                }
                b'\'' => {
                    flush_lit(&mut parts, &mut lit, false);
                    let s = self.read_single_quoted()?;
                    Word::push_quoted_with_dyn(&mut parts, s, true);
                }
                b'"' => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.read_double_quoted(depth, &mut parts)?;
                }
                b'`' => {
                    if self.peek_at(1) == Some(b'\n') {
                        self.pos += 2;
                        continue;
                    }
                    if self.peek_at(1) == Some(b'\r') && self.peek_at(2) == Some(b'\n') {
                        self.pos += 3;
                        continue;
                    }
                    self.pos += 1;
                    if let Some(ch) = self.advance_char() {
                        lit.push(unescape_ps_backtick(ch));
                    }
                }
                b'$' => {
                    flush_lit(&mut parts, &mut lit, false);
                    self.read_dollar(depth, false, &mut parts)?;
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        lit.push(ch);
                    }
                }
            }
        }
        flush_lit(&mut parts, &mut lit, false);
        let mut word = Word::from_parts(parts);
        word.ps_array = saw_ps_array;
        Ok(word)
    }

    fn parse_hashtable_body(&mut self, depth: usize) -> Result<Node, LexError> {
        if depth > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut items = Vec::new();
        let mut guard = crate::syntax::ProgressGuard::new();
        loop {
            self.skip_ws_and_newlines()?;
            match self.peek() {
                None => return Err(LexError::UnbalancedQuote),
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(match items.len() {
                        0 => Node::Empty,
                        1 => items.pop().unwrap_or(Node::Empty),
                        _ => Node::Seq(items),
                    });
                }
                Some(b';') => {
                    self.pos += 1;
                    continue;
                }
                _ => {}
            }
            if !matches!(
                guard.step(self.src, &mut self.pos),
                crate::syntax::StepCheck::Ok
            ) {
                continue;
            }
            match self.peek() {
                Some(b'\'') => {
                    let _ = self.read_single_quoted()?;
                }
                Some(b'"') => {
                    let mut dummy = Vec::new();
                    self.read_double_quoted(depth, &mut dummy)?;
                }
                Some(b'(') => {
                    let _ = self.read_word(depth)?;
                }
                _ => {
                    while self.peek().is_some_and(|b| {
                        !matches!(b, b'=' | b' ' | b'\t' | b'\r' | b'\n' | b';' | b'}')
                    }) {
                        let _ = self.advance_char();
                    }
                }
            }
            self.skip_ws_and_newlines()?;
            if self.peek() == Some(b'=') {
                self.pos += 1;
                self.skip_ws_and_newlines()?;
            }
            let val_node = self.parse_and_or(depth, PsStop::RBrace)?;
            if !matches!(val_node, Node::Empty) {
                items.push(val_node);
            }
            self.skip_hspace()?;
            if self.peek() == Some(b';') {
                self.pos += 1;
            }
        }
    }

    fn read_double_herestring(
        &mut self,
        depth: usize,
        parts: &mut Vec<WordPart>,
    ) -> Result<(), LexError> {
        self.consume_herestring_open();
        let mut lit = String::new();
        let mut at_line_start = true;
        while let Some(b) = self.peek() {
            if at_line_start && b == b'"' && self.peek_at(1) == Some(b'@') {
                self.pos += 2;
                parts.push(WordPart::Literal {
                    text: lit.into(),
                    quoted: true,
                });
                return Ok(());
            }
            at_line_start = false;
            match b {
                b'\x01' => {
                    flush_lit(parts, &mut lit, true);
                    self.pos += 1;
                    parts.push(WordPart::Dynamic {
                        expr: None,
                        quoted: true,
                    });
                }
                b'\n' => {
                    self.pos += 1;
                    lit.push('\n');
                    at_line_start = true;
                }
                b'`' => {
                    self.pos += 1;
                    if let Some(ch) = self.advance_char() {
                        if ch == '\n' {
                            at_line_start = true;
                        }
                        lit.push(unescape_ps_backtick(ch));
                    }
                }
                b'$' => {
                    flush_lit(parts, &mut lit, true);
                    self.read_dollar(depth, true, parts)?;
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        lit.push(ch);
                    }
                }
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn read_double_quoted(
        &mut self,
        depth: usize,
        parts: &mut Vec<WordPart>,
    ) -> Result<(), LexError> {
        self.pos += 1;
        let mut lit = String::new();
        let start_len = parts.len();
        while let Some(b) = self.peek() {
            match b {
                b'\x01' => {
                    flush_lit(parts, &mut lit, true);
                    self.pos += 1;
                    parts.push(WordPart::Dynamic {
                        expr: None,
                        quoted: true,
                    });
                }
                b'"' => {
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
                b'`' => {
                    self.pos += 1;
                    let Some(ch) = self.advance_char() else {
                        return Err(LexError::UnbalancedQuote);
                    };
                    lit.push(unescape_ps_backtick(ch));
                }
                b'$' => {
                    flush_lit(parts, &mut lit, true);
                    self.read_dollar(depth, true, parts)?;
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        lit.push(ch);
                    }
                }
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    fn read_dollar(
        &mut self,
        depth: usize,
        quoted: bool,
        parts: &mut Vec<WordPart>,
    ) -> Result<(), LexError> {
        self.pos += 1;
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_list(depth + 1, PsStop::RParen)?;
                parts.push(WordPart::Dynamic {
                    expr: Some(Box::new(inner)),
                    quoted,
                });
            }
            Some(b'{') => {
                self.pos += 1;
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'}' {
                        let raw = &self.src[start..self.pos];
                        self.pos += 1;
                        let name =
                            if raw.len() > 4 && raw.as_bytes()[..4].eq_ignore_ascii_case(b"env:") {
                                &raw[4..]
                            } else {
                                raw
                            };
                        parts.push(classify_ps_var_name(name, quoted));
                        return Ok(());
                    }
                    let _ = self.advance_char();
                }
                return Err(LexError::UnbalancedQuote);
            }
            Some(b) if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'?') => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || matches!(c, b'_' | b':') {
                        if c == b':'
                            && !self
                                .peek_at(1)
                                .is_some_and(|n| n.is_ascii_alphanumeric() || n == b'_')
                        {
                            break;
                        }
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if self.pos == start {
                    self.pos += 1;
                }
                let raw = &self.src[start..self.pos];
                let name = if raw.len() > 4 && raw.as_bytes()[..4].eq_ignore_ascii_case(b"env:") {
                    &raw[4..]
                } else {
                    raw
                };
                parts.push(classify_ps_var_name(name, quoted));
                if !quoted && self.peek() == Some(b'[') {
                    self.skip_ps_indexer()?;
                    parts.push(WordPart::Literal {
                        text: "[]".into(),
                        quoted: false,
                    });
                }
            }
            _ => {
                parts.push(WordPart::Literal {
                    text: "$".into(),
                    quoted,
                });
            }
        }
        Ok(())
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
