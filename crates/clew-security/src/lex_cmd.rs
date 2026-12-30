//! Windows `cmd.exe`(`Shell::Cmd`) 구문 나무 파서.
//! 단어 · `^` 이스케이프 · `%VAR%` 스캔은 `lex_cmd_word.rs`가 맡는다.

use crate::cmd_line::{cmd_quoted_word_surface, find_unquoted_cmd_eq_eq};
use crate::syntax::{
    Arg, LexError, LogicOp, Node, ProgressGuard, Redir, RedirKind, Segment, StepCheck, Word,
    WordPart,
};

pub(crate) fn lex_cmd(input: &str, max_depth: usize) -> Result<Node, LexError> {
    let mut parser = CmdParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
        max_depth,
    };
    parser.parse_list(0, false)
}

pub(crate) struct CmdParser<'a> {
    pub src: &'a str,
    pub bytes: &'a [u8],
    pub pos: usize,
    pub max_depth: usize,
}

impl<'a> CmdParser<'a> {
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

    pub(crate) fn skip_delims(&mut self, allow_eq: bool) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b',' | b';')
                || (allow_eq && b == b'=' && self.peek_at(1) != Some(b'='))
            {
                self.pos += 1;
            } else if b == b'^' && self.consume_caret_newline() {
                continue;
            } else {
                break;
            }
        }
    }

    pub(crate) fn consume_caret_newline(&mut self) -> bool {
        if self.peek() != Some(b'^') {
            return false;
        }
        if self.peek_at(1) == Some(b'\n') {
            self.pos += 2;
            true
        } else if self.peek_at(1) == Some(b'\r') && self.peek_at(2) == Some(b'\n') {
            self.pos += 3;
            true
        } else {
            false
        }
    }

    fn parse_list(&mut self, depth: usize, stop_rparen: bool) -> Result<Node, LexError> {
        if depth > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut items = Vec::new();
        let mut guard = ProgressGuard::new();
        loop {
            self.skip_delims(true);
            while self.peek() == Some(b'\n') {
                self.pos += 1;
                self.skip_delims(true);
            }
            match self.peek() {
                None => {
                    return if stop_rparen {
                        Err(LexError::UnbalancedQuote)
                    } else {
                        Ok(collapse_seq(items))
                    };
                }
                Some(b')') if stop_rparen => {
                    self.pos += 1;
                    return Ok(collapse_seq(items));
                }
                _ => {}
            }
            match guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => {
                    return if stop_rparen {
                        Err(LexError::UnbalancedQuote)
                    } else {
                        Ok(collapse_seq(items))
                    };
                }
            }

            let node = self.parse_and_or(depth, stop_rparen)?;
            if !matches!(node, Node::Empty) {
                items.push(node);
            }
            self.skip_delims(false);
            if (self.peek() == Some(b'&') && self.peek_at(1) != Some(b'&'))
                || self.peek() == Some(b'\n')
            {
                self.pos += 1;
            }
        }
    }

    fn parse_and_or(&mut self, depth: usize, stop_rparen: bool) -> Result<Node, LexError> {
        let first = self.parse_pipeline(depth, stop_rparen)?;
        let mut rest = Vec::new();
        loop {
            self.skip_delims(false);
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
            let rhs = self.parse_pipeline(depth, stop_rparen)?;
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

    fn parse_pipeline(&mut self, depth: usize, stop_rparen: bool) -> Result<Node, LexError> {
        let first = self.parse_command(depth, stop_rparen)?;
        self.skip_delims(false);
        let has_pipe = self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|');
        if matches!(first, Node::Empty) && !has_pipe {
            return Ok(Node::Empty);
        }
        let mut stages = vec![first];
        loop {
            self.skip_delims(false);
            if self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|') {
                self.pos += 1;
                stages.push(self.parse_command(depth, stop_rparen)?);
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

    fn parse_command(&mut self, depth: usize, stop_rparen: bool) -> Result<Node, LexError> {
        self.skip_delims(true);
        while self.peek() == Some(b'@') {
            self.pos += 1;
            self.skip_delims(true);
        }
        if self.peek() == Some(b':') && self.peek_at(1) == Some(b':') {
            self.skip_to_eol();
            return Ok(Node::Empty);
        }
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let inner = self.parse_list(depth + 1, true)?;
            let mut grp = Node::Group {
                body: Box::new(inner),
                append_only: true,
            };
            let mut redir_seg = Segment::default();
            while {
                self.skip_delims(false);
                matches!(self.peek(), Some(b'<' | b'>'))
            } {
                self.parse_redir(&mut redir_seg, stop_rparen)?;
            }
            if !redir_seg.redirs.is_empty() {
                grp = Node::Seq(vec![grp, Node::Simple(redir_seg)]);
            }
            return Ok(grp);
        }

        let mut seg = Segment::default();
        let (mut is_set_cmd, mut expect_verb) = (false, true);
        let mut in_for_header = false;
        let mut after_for_in = false;
        let mut if_cond_pending: u8 = 0;
        let mut cmd_guard = ProgressGuard::new();

        loop {
            self.skip_delims(!is_set_cmd);
            if expect_verb {
                while self.peek() == Some(b'@') {
                    self.pos += 1;
                    self.skip_delims(true);
                }
            }
            let Some(b) = self.peek() else { break };
            if matches!(b, b'\n' | b'&' | b'|') || (b == b')' && stop_rparen) {
                break;
            }
            match cmd_guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => break,
            }
            // 명세 3.7절: `(`는 명령 자리 또는 `for ... in` 바로 뒤에서만 묶음을 연다.
            if b == b'(' && (expect_verb || after_for_in) {
                self.pos += 1;
                let inner = self.parse_list(depth + 1, true)?;
                seg.args
                    .push(Arg::single(Word::from_parts(vec![WordPart::Dynamic {
                        expr: Some(Box::new(Node::Group {
                            body: Box::new(inner),
                            append_only: true,
                        })),
                        quoted: false,
                    }])));
                after_for_in = false;
                expect_verb = !in_for_header;
                continue;
            }
            if matches!(b, b'<' | b'>') {
                self.parse_redir(&mut seg, stop_rparen)?;
                continue;
            }

            let can_open_paren = expect_verb || after_for_in;
            let word = self.read_word(expect_verb, is_set_cmd, stop_rparen, can_open_paren)?;
            if let Some(lit) = word.unquoted_literal() {
                if lit.len() == 1
                    && lit.as_bytes()[0].is_ascii_digit()
                    && matches!(self.peek(), Some(b'<' | b'>'))
                {
                    self.parse_redir(&mut seg, stop_rparen)?;
                    continue;
                }
                let low = lit.to_ascii_lowercase();
                if expect_verb && low == "rem" {
                    self.skip_to_eol();
                    return if seg.args.is_empty() && seg.redirs.is_empty() {
                        Ok(Node::Empty)
                    } else {
                        Ok(Node::Simple(seg))
                    };
                }
                if expect_verb && low == "set" {
                    is_set_cmd = true;
                }
                if expect_verb && low == "for" {
                    in_for_header = true;
                }
                if expect_verb && (low == "cd.." || low == "chdir..") {
                    seg.args.push(Arg::single(Word::literal("cd", false)));
                    seg.args.push(Arg::single(Word::literal("..", false)));
                    expect_verb = false;
                    continue;
                }
                if expect_verb && (low.starts_with("cd\\") || low.starts_with("cd/")) {
                    seg.args.push(Arg::single(Word::literal("cd", false)));
                    seg.args.push(Arg::single(Word::literal(&lit[2..], false)));
                    expect_verb = false;
                    continue;
                }
                if expect_verb && low == "if" {
                    if_cond_pending = 1;
                    expect_verb = false;
                } else if if_cond_pending > 0 {
                    update_cmd_if_state(&low, lit, &mut if_cond_pending, &mut expect_verb);
                } else if in_for_header {
                    after_for_in = low == "in";
                    if low == "do" {
                        in_for_header = false;
                        expect_verb = true;
                    } else {
                        expect_verb = false;
                    }
                } else {
                    expect_verb = matches!(low.as_str(), "else" | "call" | "do");
                }
            } else {
                if if_cond_pending > 0 {
                    let q_raw = cmd_quoted_word_surface(&word);
                    update_cmd_if_state(
                        &q_raw.to_ascii_lowercase(),
                        &q_raw,
                        &mut if_cond_pending,
                        &mut expect_verb,
                    );
                } else {
                    expect_verb = false;
                }
                after_for_in = false;
            }
            if !word.is_empty() {
                seg.args.push(Arg::single(word));
            }
        }

        if seg.args.is_empty() && seg.redirs.is_empty() {
            Ok(Node::Empty)
        } else {
            Ok(Node::Simple(seg))
        }
    }

    fn skip_to_eol(&mut self) {
        while self.peek().is_some_and(|b| b != b'\n') {
            self.pos += 1;
        }
    }

    fn parse_redir(&mut self, seg: &mut Segment, stop_rparen: bool) -> Result<(), LexError> {
        let op = self.peek().unwrap_or(b'>');
        self.pos += 1;
        if op == b'>' && self.peek() == Some(b'>') {
            self.pos += 1;
        } else if self.peek() == Some(b'&') {
            self.pos += 1;
            self.skip_delims(false);
            let _ = self.read_word(false, false, stop_rparen, false)?;
            return Ok(());
        }
        self.skip_delims(false);
        let target = self.read_word(false, false, stop_rparen, false)?;
        if !target.is_empty() {
            seg.redirs.push(Redir {
                kind: if op == b'>' {
                    RedirKind::Write
                } else {
                    RedirKind::Read
                },
                target,
            });
        }
        Ok(())
    }
}

/// `cmd`의 `if [/i] [not] <조건> <명령>`에서 따옴표를 남긴 원문으로 조건 끝을 정한다.
fn update_cmd_if_state(low: &str, raw: &str, pending: &mut u8, expect_verb: &mut bool) {
    match *pending {
        1 => {
            if matches!(low, "/i" | "not") {
                return;
            }
            if matches!(low, "exist" | "defined" | "errorlevel" | "cmdextversion") {
                *pending = 2;
            } else if let Some((eq_s, eq_e)) = find_unquoted_cmd_eq_eq(raw) {
                if eq_s > 0 && eq_e < raw.len() {
                    *pending = 0;
                    *expect_verb = true;
                } else {
                    *pending = 2;
                }
            } else {
                *pending = 3;
            }
        }
        2 => {
            *pending = 0;
            *expect_verb = true;
        }
        3 => {
            if raw == "==" || matches!(low, "equ" | "neq" | "lss" | "leq" | "gtr" | "geq") {
                *pending = 2;
            } else if let Some((0, eq_e)) = find_unquoted_cmd_eq_eq(raw) {
                if eq_e < raw.len() {
                    *pending = 0;
                    *expect_verb = true;
                } else {
                    *pending = 2;
                }
            } else {
                *pending = 0;
                *expect_verb = true;
            }
        }
        _ => {}
    }
}

fn collapse_seq(mut items: Vec<Node>) -> Node {
    match items.len() {
        0 => Node::Empty,
        1 => items.pop().unwrap_or(Node::Empty),
        _ => Node::Seq(items),
    }
}
