//! PowerShell(`Shell::PowerShell`) 구문 나무 파서.
//! 단어 · 여기 문자열 · 따옴표 · `$` 부분식은 `lex_powershell_word.rs`가 맡는다.

pub(crate) use crate::expand_mod::{
    classify_ps_var_name, is_ps_lhs_before_assign, unescape_ps_backtick,
};
use crate::syntax::{
    Arg, LexError, LogicOp, Node, ProgressGuard, Redir, RedirKind, Segment, StepCheck, TinyVec1,
    Word,
};
use crate::wrap_exec::{same_idempotent_pipe_stage, same_simple_seq_stmt};

pub(crate) fn lex_powershell(input: &str, max_depth: usize) -> Result<Node, LexError> {
    lex_powershell_with_mode(input, max_depth, false)
}

pub(crate) fn lex_powershell_with_mode(
    input: &str,
    max_depth: usize,
    reject_lt_redir: bool,
) -> Result<Node, LexError> {
    let mut parser = PsParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
        max_depth,
        reject_lt_redir,
    };
    parser.parse_list(0, PsStop::Eof)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsStop {
    Eof,
    RParen,
    RBrace,
}

pub(crate) struct PsParser<'a> {
    pub src: &'a str,
    pub bytes: &'a [u8],
    pub pos: usize,
    pub max_depth: usize,
    pub reject_lt_redir: bool,
}

impl<'a> PsParser<'a> {
    pub(crate) fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    pub(crate) fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    pub(crate) fn advance_char(&mut self) -> Option<char> {
        let ch = self.src[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    pub(crate) fn skip_hspace(&mut self) -> Result<(), LexError> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r') => self.pos += 1,
                Some(b'`') if self.peek_at(1) == Some(b'\n') => self.pos += 2,
                Some(b'`') if self.peek_at(1) == Some(b'\r') && self.peek_at(2) == Some(b'\n') => {
                    self.pos += 3;
                }
                Some(b'<') if self.peek_at(1) == Some(b'#') => self.skip_block_comment()?,
                _ => break,
            }
        }
        Ok(())
    }

    fn skip_block_comment(&mut self) -> Result<(), LexError> {
        self.pos += 2;
        while self.pos + 1 < self.bytes.len() {
            if self.bytes[self.pos] == b'#' && self.bytes[self.pos + 1] == b'>' {
                self.pos += 2;
                return Ok(());
            }
            let _ = self.advance_char();
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn skip_ws_and_newlines(&mut self) -> Result<(), LexError> {
        loop {
            self.skip_hspace()?;
            if self.peek() == Some(b'#') {
                while self.peek().is_some_and(|b| b != b'\n') {
                    self.pos += 1;
                }
            }
            if self.peek() == Some(b'\n') {
                self.pos += 1;
                continue;
            }
            break;
        }
        Ok(())
    }

    pub(crate) fn parse_list(&mut self, depth: usize, stop: PsStop) -> Result<Node, LexError> {
        if depth > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut items = Vec::new();
        let mut repeat_run = 0usize;
        let mut guard = ProgressGuard::new();
        loop {
            self.skip_ws_and_newlines()?;
            match (stop, self.peek()) {
                (PsStop::Eof, None) => return Ok(collapse_seq(items)),
                (_, None) => return Err(LexError::UnbalancedQuote),
                (PsStop::RParen, Some(b')')) => {
                    self.pos += 1;
                    return Ok(collapse_seq(items));
                }
                (PsStop::RBrace, Some(b'}')) => {
                    self.pos += 1;
                    return Ok(collapse_seq(items));
                }
                (_, Some(b')' | b'}')) => return Err(LexError::UnbalancedQuote),
                _ => {}
            }
            if self.peek() == Some(b';') {
                self.pos += 1;
                continue;
            }
            match guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => {
                    return if stop == PsStop::Eof {
                        Ok(collapse_seq(items))
                    } else {
                        Err(LexError::UnbalancedQuote)
                    };
                }
            }
            let node = self.parse_and_or(depth, stop)?;
            if !matches!(node, Node::Empty) {
                if items
                    .last()
                    .is_some_and(|prev| same_simple_seq_stmt(prev, &node))
                {
                    repeat_run += 1;
                    if repeat_run < 32 {
                        items.push(node);
                    }
                } else {
                    repeat_run = 0;
                    items.push(node);
                }
            }
            self.skip_hspace()?;
            if self.peek() == Some(b';')
                || (self.peek() == Some(b'&') && self.peek_at(1) != Some(b'&'))
            {
                self.pos += 1;
            }
        }
    }

    pub(crate) fn parse_and_or(&mut self, depth: usize, stop: PsStop) -> Result<Node, LexError> {
        let first = self.parse_pipeline(depth, stop)?;
        let mut rest = Vec::new();
        loop {
            self.skip_hspace()?;
            let op = if self.peek() == Some(b'&') && self.peek_at(1) == Some(b'&') {
                self.pos += 2;
                Some(LogicOp::And)
            } else if self.peek() == Some(b'|') && self.peek_at(1) == Some(b'|') {
                self.pos += 2;
                Some(LogicOp::Or)
            } else {
                None
            };
            let Some(logic_op) = op else { break };
            self.skip_ws_and_newlines()?;
            let rhs = self.parse_pipeline(depth, stop)?;
            rest.push((logic_op, rhs));
        }
        if rest.is_empty() {
            Ok(first)
        } else {
            Ok(Node::AndOr {
                first: Box::new(first),
                rest,
            })
        }
    }

    fn parse_pipeline(&mut self, depth: usize, stop: PsStop) -> Result<Node, LexError> {
        let first = self.parse_command(depth, stop)?;
        self.skip_hspace()?;
        let has_pipe = self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|');
        if !has_pipe {
            return Ok(first);
        }
        let mut stages = vec![first];
        loop {
            self.skip_hspace()?;
            if self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|') {
                self.pos += 1;
                self.skip_ws_and_newlines()?;
                let next = self.parse_command(depth, stop)?;
                let dup = stages.len() >= 2
                    && stages
                        .last()
                        .is_some_and(|p| same_idempotent_pipe_stage(p, &next));
                if !dup {
                    stages.push(next);
                }
            } else {
                break;
            }
        }
        if stages.len() == 1 {
            Ok(stages.pop().unwrap_or(Node::Empty))
        } else {
            Ok(Node::Pipeline(stages))
        }
    }

    fn parse_command(&mut self, depth: usize, stop: PsStop) -> Result<Node, LexError> {
        let mut seg = Segment::default();
        let mut cmd_guard = ProgressGuard::new();
        let mut in_expr = false;
        let mut at_expr_head = true;
        loop {
            self.skip_hspace()?;
            let Some(b) = self.peek() else { break };
            if b == b'#' {
                while self.peek().is_some_and(|c| c != b'\n') {
                    self.pos += 1;
                }
                break;
            }
            if matches!(b, b'\n' | b';' | b'|') {
                break;
            }
            if b == b'&' {
                let can_be_call_op = seg.args.is_empty()
                    || seg
                        .args
                        .last()
                        .and_then(|a| a.words.first())
                        .and_then(Word::unquoted_literal)
                        .is_some_and(|l| {
                            matches!(l, "=" | "+=")
                                || ["return", "throw", "else", "do", "try", "finally"]
                                    .iter()
                                    .any(|k| l.eq_ignore_ascii_case(k))
                        });
                if self.peek_at(1) == Some(b'&') || !can_be_call_op {
                    break;
                }
                self.pos += 1;
                seg.args.push(Arg::single(Word::literal("&", false)));
                in_expr = false;
                at_expr_head = false;
                continue;
            }
            if (b == b')' && stop == PsStop::RParen) || (b == b'}' && stop == PsStop::RBrace) {
                break;
            }
            if b == b')' || b == b'}' {
                return Err(LexError::UnbalancedQuote);
            }
            match cmd_guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => break,
            }
            if matches!(b, b'<' | b'>') && !(b == b'<' && self.peek_at(1) == Some(b'#')) {
                if b == b'<' && self.reject_lt_redir {
                    return Err(LexError::UnbalancedQuote);
                }
                self.parse_redir(depth, &mut seg)?;
                continue;
            }

            if at_expr_head {
                in_expr = self.starts_ps_value_expr(b);
                at_expr_head = false;
            }
            let first_word = self.read_word_in_mode(depth, in_expr)?;
            if let Some(lit) = first_word.unquoted_literal() {
                if (lit == "*" || (lit.len() == 1 && lit.as_bytes()[0].is_ascii_digit()))
                    && self.peek() == Some(b'>')
                {
                    self.parse_redir(depth, &mut seg)?;
                    continue;
                }
                if matches!(lit, "=" | "+=")
                    || ["return", "throw"]
                        .iter()
                        .any(|k| lit.eq_ignore_ascii_case(k))
                {
                    in_expr = false;
                    at_expr_head = true;
                }
            }
            if first_word.is_empty() {
                continue;
            }
            self.skip_hspace()?;
            if self.peek() != Some(b',') {
                seg.args.push(Arg::single(first_word));
                continue;
            }
            let mut words = vec![first_word];
            while self.peek() == Some(b',') {
                self.pos += 1;
                self.skip_ws_and_newlines()?;
                let elem_expr =
                    in_expr || self.peek().is_some_and(|nb| self.starts_ps_value_expr(nb));
                let next_w = self.read_word_in_mode(depth, elem_expr)?;
                if !next_w.is_empty() {
                    words.push(next_w);
                }
                self.skip_hspace()?;
            }
            seg.args.push(Arg {
                words: TinyVec1::from_vec(words),
            });
        }
        if seg.args.is_empty() && seg.redirs.is_empty() {
            Ok(Node::Empty)
        } else {
            Ok(Node::Simple(seg))
        }
    }

    fn parse_redir(&mut self, depth: usize, seg: &mut Segment) -> Result<(), LexError> {
        let op = self.peek().unwrap_or(b'>');
        self.pos += 1;
        if op == b'>' {
            if self.peek() == Some(b'>') {
                self.pos += 1;
            } else if self.peek() == Some(b'&') {
                self.pos += 1;
                self.skip_hspace()?;
                let _ = self.read_word(depth)?;
                return Ok(());
            }
            self.skip_hspace()?;
            let target = self.read_word(depth)?;
            if !target.is_empty() {
                seg.redirs.push(Redir {
                    kind: RedirKind::Write,
                    target,
                });
            }
        } else {
            self.skip_hspace()?;
            let target = self.read_word(depth)?;
            if !target.is_empty() {
                seg.redirs.push(Redir {
                    kind: RedirKind::Read,
                    target,
                });
            }
        }
        Ok(())
    }
}

fn collapse_seq(mut items: Vec<Node>) -> Node {
    match items.len() {
        0 => Node::Empty,
        1 => items.pop().unwrap_or(Node::Empty),
        _ => Node::Seq(items),
    }
}

impl<'a> PsParser<'a> {
    pub(crate) fn starts_ps_value_expr(&self, b: u8) -> bool {
        matches!(b, b'$' | b'\'' | b'"' | b'(' | b'[')
            || b.is_ascii_digit()
            || (b == b'@' && matches!(self.peek_at(1), Some(b'\'' | b'"' | b'(' | b'{')))
    }

    pub(crate) fn read_single_quoted(&mut self) -> Result<String, LexError> {
        self.pos += 1;
        let mut out = String::new();
        while let Some(ch) = self.advance_char() {
            if ch == '\'' {
                if self.peek() == Some(b'\'') {
                    self.pos += 1;
                    out.push('\'');
                } else {
                    return Ok(out);
                }
            } else {
                out.push(ch);
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn is_herestring_start(&self, quote: u8) -> bool {
        self.peek_at(1) == Some(quote)
            && (self.peek_at(2) == Some(b'\n')
                || (self.peek_at(2) == Some(b'\r') && self.peek_at(3) == Some(b'\n')))
    }

    pub(crate) fn consume_herestring_open(&mut self) {
        self.pos += 2;
        if self.peek() == Some(b'\r') {
            self.pos += 1;
        }
        if self.peek() == Some(b'\n') {
            self.pos += 1;
        }
    }

    pub(crate) fn read_single_herestring(&mut self) -> Result<String, LexError> {
        self.consume_herestring_open();
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let line_start = self.pos;
            if self.peek() == Some(b'\'') && self.peek_at(1) == Some(b'@') {
                self.pos += 2;
                return Ok(out);
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                self.pos += 1;
            }
            out.push_str(&self.src[line_start..self.pos]);
            if self.peek() == Some(b'\n') {
                self.pos += 1;
                out.push('\n');
            }
        }
        Err(LexError::UnbalancedQuote)
    }

    pub(crate) fn skip_ps_indexer(&mut self) -> Result<(), LexError> {
        while self.peek() == Some(b'[') {
            self.pos += 1;
            let mut bracket_depth = 1usize;
            while let Some(b) = self.peek() {
                if b == b'\'' {
                    let _ = self.read_single_quoted()?;
                } else if b == b'"' {
                    let mut dummy = Vec::new();
                    self.read_double_quoted(0, &mut dummy)?;
                } else if b == b'[' {
                    bracket_depth += 1;
                    self.pos += 1;
                } else if b == b']' {
                    bracket_depth -= 1;
                    self.pos += 1;
                    if bracket_depth == 0 {
                        break;
                    }
                } else {
                    let _ = self.advance_char();
                }
            }
            if bracket_depth != 0 {
                return Err(LexError::UnbalancedQuote);
            }
        }
        Ok(())
    }
}
