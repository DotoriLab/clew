//! POSIX · `ClewSh` 단어 토큰, 작은따옴표, 큰따옴표(홀수 백틱 예외 포함), `$'…'` ANSI-C 이스케이프.

use crate::lex_posix::{PosixParser, StopCond};
use crate::path_norm::{is_clewsh_win_path_start, unquoted_prefix_has_win_path};
use crate::syntax::{LexError, Word, WordPart};

impl<'a> PosixParser<'a> {
    pub(crate) fn read_heredoc_delim(&mut self) -> Result<(String, bool), LexError> {
        let mut delim = String::new();
        let mut quoted = false;
        while let Some(b) = self.peek() {
            if matches!(
                b,
                b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'<' | b'>'
            ) {
                break;
            }
            if b == b'\'' {
                quoted = true;
                delim.push_str(&self.read_single_quoted()?);
            } else if b == b'"' {
                quoted = true;
                self.pos += 1;
                let mut closed = false;
                while let Some(ch) = self.advance_char() {
                    if ch == '"' {
                        closed = true;
                        break;
                    }
                    if ch == '\\' && matches!(self.peek(), Some(b'"' | b'\\')) {
                        if let Some(esc) = self.advance_char() {
                            delim.push(esc);
                        }
                    } else {
                        delim.push(ch);
                    }
                }
                if !closed {
                    return Err(LexError::UnbalancedQuote);
                }
            } else if b == b'\\' {
                quoted = true;
                self.pos += 1;
                if let Some(ch) = self.advance_char() {
                    delim.push(ch);
                }
            } else if let Some(ch) = self.advance_char() {
                delim.push(ch);
            }
        }
        Ok((delim, quoted))
    }

    pub(crate) fn read_word(&mut self, depth: usize, stop: StopCond) -> Result<Word, LexError> {
        if self.peek() == Some(b'\x01')
            && self.peek_at(1).is_none_or(|b| {
                matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')'
                ) || (b == b'`' && stop == StopCond::Backtick)
            })
        {
            self.pos += 1;
            return Ok(Word::single_part(WordPart::Dynamic {
                expr: None,
                quoted: false,
            }));
        }
        if self.peek() == Some(b'$')
            && self
                .peek_at(1)
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        {
            let var_start = self.pos + 1;
            let mut end = var_start + 1;
            while self
                .bytes
                .get(end)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                end += 1;
            }
            let next_is_delim = self.bytes.get(end).is_none_or(|&b| {
                matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')'
                ) || (b == b'`' && stop == StopCond::Backtick)
            });
            if next_is_delim {
                self.pos = end;
                return Ok(Word::single_var(&self.src[var_start..end], self.is_clewsh));
            }
        }
        let plain_start = self.pos;
        while let Some(b) = self.peek() {
            if matches!(
                b,
                b' ' | b'\t'
                    | b'\r'
                    | b'\n'
                    | b';'
                    | b'|'
                    | b'&'
                    | b'<'
                    | b'>'
                    | b'('
                    | b')'
                    | b'\''
                    | b'"'
                    | b'\\'
                    | b'$'
                    | b'`'
                    | b'\x01'
            ) {
                break;
            }
            self.pos += 1;
        }
        if self.pos > plain_start {
            let next_is_delim = self.peek().is_none_or(|b| {
                matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')'
                ) || (b == b'`' && stop == StopCond::Backtick)
            });
            if next_is_delim {
                return Ok(Word::literal(&self.src[plain_start..self.pos], false));
            }
        }

        // `F=$F$F`, `$A/$B` 등 비따옴표 리터럴과 단순 `$변수`만으로 이루어진 2~3조각 단어 무할당 경로
        if let Some(fast_w) = self.try_read_fast_var_chain(plain_start, stop) {
            return Ok(fast_w);
        }

        let mut parts = Vec::with_capacity(4);
        let mut unq_win_path =
            self.is_clewsh && unquoted_prefix_has_win_path(self.bytes, plain_start, self.pos);
        let mut lit = if self.pos > plain_start {
            self.src[plain_start..self.pos].to_string()
        } else {
            String::new()
        };

        while let Some(b) = self.peek() {
            if matches!(
                b,
                b' ' | b'\t' | b'\r' | b'\n' | b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')'
            ) || (b == b'`' && stop == StopCond::Backtick)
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
                b'\'' => {
                    unq_win_path = false;
                    flush_lit(&mut parts, &mut lit, false);
                    let s = self.read_single_quoted()?;
                    Word::push_quoted_with_dyn(&mut parts, s, true);
                }
                b'"' => {
                    unq_win_path = false;
                    flush_lit(&mut parts, &mut lit, false);
                    self.read_double_quoted(depth, &mut parts)?;
                }
                b'\\' => {
                    if self.consume_line_continuation() {
                        continue;
                    }
                    if self.is_clewsh && (unq_win_path || self.is_clewsh_literal_backslash()) {
                        lit.push('\\');
                        self.pos += 1;
                    } else {
                        self.pos += 1;
                        if let Some(ch) = self.advance_char() {
                            if ch == '\x01' {
                                flush_lit(&mut parts, &mut lit, false);
                                parts.push(WordPart::Dynamic {
                                    expr: None,
                                    quoted: false,
                                });
                            } else {
                                lit.push(ch);
                            }
                        }
                    }
                }
                b'$' => {
                    flush_lit(&mut parts, &mut lit, false);
                    if self.peek_at(1) == Some(b'\'') {
                        self.pos += 2;
                        let s = self.read_ansi_c_quoted()?;
                        parts.push(WordPart::Literal {
                            text: s.into(),
                            quoted: true,
                        });
                    } else if self.peek_at(1) == Some(b'"') {
                        self.pos += 1;
                        self.read_double_quoted(depth, &mut parts)?;
                    } else {
                        self.read_dollar(depth, false, &mut parts)?;
                    }
                }
                b'`' => {
                    flush_lit(&mut parts, &mut lit, false);
                    let part = self.read_backtick_subst(depth, false)?;
                    parts.push(part);
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        lit.push(ch);
                        if self.is_clewsh
                            && !unq_win_path
                            && matches!(ch, '=' | ',')
                            && is_clewsh_win_path_start(self.bytes, self.pos, false)
                        {
                            unq_win_path = true;
                        }
                    }
                }
            }
        }
        flush_lit(&mut parts, &mut lit, false);
        Ok(Word::from_parts(parts))
    }

    fn try_read_fast_var_chain(&mut self, plain_start: usize, stop: StopCond) -> Option<Word> {
        let is_delim = |b: u8| {
            matches!(
                b,
                b' ' | b'\t' | b'\r' | b'\n' | b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')'
            ) || (b == b'`' && stop == StopCond::Backtick)
        };
        let mut cur = self.pos;
        let mut count = usize::from(cur > plain_start);
        while let Some(&b) = self.bytes.get(cur) {
            if is_delim(b) {
                break;
            }
            if count >= 4 {
                return None;
            }
            if b == b'$' {
                let first = *self.bytes.get(cur + 1)?;
                if !(first.is_ascii_alphabetic() || first == b'_') {
                    return None;
                }
                cur += 2;
                while self
                    .bytes
                    .get(cur)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    cur += 1;
                }
                count += 1;
            } else if !matches!(b, b'\'' | b'"' | b'\\' | b'`' | b'\x01') {
                cur += 1;
                while self.bytes.get(cur).is_some_and(|&c| {
                    !is_delim(c) && !matches!(c, b'\'' | b'"' | b'\\' | b'$' | b'`' | b'\x01')
                }) {
                    cur += 1;
                }
                count += 1;
            } else {
                return None;
            }
        }
        let end_pos = cur;
        let mut out = Vec::with_capacity(count);
        if self.pos > plain_start {
            out.push(WordPart::Literal {
                text: self.src[plain_start..self.pos].into(),
                quoted: false,
            });
        }
        let mut p = self.pos;
        while p < end_pos {
            if self.bytes[p] == b'$' {
                let vs = p + 1;
                let mut ve = vs + 1;
                while ve < end_pos
                    && (self.bytes[ve].is_ascii_alphanumeric() || self.bytes[ve] == b'_')
                {
                    ve += 1;
                }
                out.push(WordPart::Var {
                    name: self.src[vs..ve].into(),
                    case_insensitive: self.is_clewsh,
                    quoted: false,
                });
                p = ve;
            } else {
                let ls = p;
                p += 1;
                while p < end_pos && self.bytes[p] != b'$' {
                    p += 1;
                }
                out.push(WordPart::Literal {
                    text: self.src[ls..p].into(),
                    quoted: false,
                });
            }
        }
        self.pos = end_pos;
        Some(Word::from_parts(out))
    }

    fn is_clewsh_literal_backslash(&self) -> bool {
        let Some(next) = self.peek_at(1) else {
            return true;
        };
        !matches!(
            next,
            b' ' | b'\t'
                | b'\r'
                | b'\n'
                | b';'
                | b'|'
                | b'&'
                | b'<'
                | b'>'
                | b'('
                | b')'
                | b'"'
                | b'\''
                | b'`'
                | b'$'
                | b'~'
                | b'\\'
        )
    }

    pub(crate) fn read_single_quoted(&mut self) -> Result<String, LexError> {
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() {
            if self.bytes[self.pos] == b'\'' {
                let out = self.src[start..self.pos].to_string();
                self.pos += 1;
                return Ok(out);
            }
            self.pos += 1;
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn read_double_quoted(
        &mut self,
        depth: usize,
        parts: &mut Vec<WordPart>,
    ) -> Result<(), LexError> {
        self.pos += 1;
        let odd_backticks_literal = self.is_clewsh && self.dq_has_odd_unescaped_backticks();
        let mut lit = String::new();
        let start_len = parts.len();
        let mut dq_win_path = false;
        let mut at_dq_boundary = true;

        while let Some(b) = self.peek() {
            if self.is_clewsh
                && !dq_win_path
                && at_dq_boundary
                && is_clewsh_win_path_start(self.bytes, self.pos, true)
            {
                dq_win_path = true;
            }
            match b {
                b'\x01' => {
                    flush_lit(parts, &mut lit, true);
                    self.pos += 1;
                    at_dq_boundary = false;
                    parts.push(WordPart::Dynamic {
                        expr: None,
                        quoted: true,
                    });
                }
                b'"' => {
                    self.pos += 1;
                    if !lit.is_empty() || parts.len() == start_len {
                        parts.push(WordPart::Literal {
                            text: lit.into(),
                            quoted: true,
                        });
                    }
                    return Ok(());
                }
                b'\\' => {
                    if self.consume_line_continuation() {
                        continue;
                    }
                    if dq_win_path {
                        match self.peek_at(1) {
                            Some(b'\\') => {
                                lit.push_str(if at_dq_boundary { "\\\\" } else { "\\" });
                                self.pos += 2;
                                at_dq_boundary = false;
                                continue;
                            }
                            Some(b'"') => dq_win_path = false,
                            Some(_) => {
                                lit.push('\\');
                                self.pos += 1;
                                at_dq_boundary = false;
                                continue;
                            }
                            None => {}
                        }
                    }
                    self.pos += 1;
                    let Some(esc) = self.advance_char() else {
                        return Err(LexError::UnbalancedQuote);
                    };
                    at_dq_boundary = false;
                    if esc == '\x01' {
                        lit.push('\\');
                        flush_lit(parts, &mut lit, true);
                        parts.push(WordPart::Dynamic {
                            expr: None,
                            quoted: true,
                        });
                    } else if matches!(esc, '"' | '\\' | '$' | '`') {
                        lit.push(esc);
                    } else {
                        lit.push('\\');
                        lit.push(esc);
                    }
                }
                b'$' => {
                    flush_lit(parts, &mut lit, true);
                    self.read_dollar(depth, true, parts)?;
                    at_dq_boundary = false;
                }
                b'`' if !odd_backticks_literal => {
                    flush_lit(parts, &mut lit, true);
                    let sub = self.read_backtick_subst(depth, true)?;
                    parts.push(sub);
                    at_dq_boundary = false;
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        lit.push(ch);
                        if matches!(ch, '\n' | '\r') {
                            dq_win_path = false;
                            at_dq_boundary = false;
                        } else {
                            at_dq_boundary = matches!(ch, ' ' | '\t' | '=' | ',' | ';');
                        }
                    }
                }
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    fn dq_has_odd_unescaped_backticks(&self) -> bool {
        let (mut i, mut count) = (self.pos, 0usize);
        while i < self.bytes.len() {
            match self.bytes[i] {
                b'"' => return count % 2 == 1,
                b'\\' => i += 2,
                b'`' => {
                    count += 1;
                    i += 1;
                }
                _ => i += 1,
            }
        }
        false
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
