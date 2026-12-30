//! POSIX(`Posix`) 및 `clew-sh`(`ClewSh`) 구문 나무 파서.
//! 단어/따옴표는 `lex_posix_word.rs`, 리다이렉션과 `$`/백틱 확장은 `lex_posix_subst.rs`가 맡는다.

use crate::keywords_posix::fold_posix_compound_pipes;
use crate::lex_posix_heredoc::fill_resolved_heredocs;
use crate::syntax::{
    Arg, Heredoc, LexError, LogicOp, Node, ProgressGuard, Segment, StepCheck, Word,
};
use crate::wrap_exec::same_simple_seq_stmt;

pub(crate) fn lex_posix(input: &str, is_clewsh: bool, max_depth: usize) -> Result<Node, LexError> {
    let mut parser = PosixParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
        is_clewsh,
        max_depth,
        next_hd_id: 1,
        pending_heredocs: Vec::new(),
        resolved_heredocs: Vec::new(),
    };
    let mut root = parser.parse_list(0, StopCond::Eof)?;
    if !parser.pending_heredocs.is_empty() {
        parser.consume_eof_pending_heredocs(0)?;
    }
    if !parser.resolved_heredocs.is_empty() {
        fill_resolved_heredocs(&mut root, &mut parser.resolved_heredocs);
    }
    Ok(root)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopCond {
    Eof,
    RParen,
    RBrace,
    Backtick,
}

pub(crate) struct PendingHeredoc {
    pub id: u32,
    pub delim: String,
    pub strip_tabs: bool,
    pub quoted: bool,
}

pub(crate) struct PosixParser<'a> {
    pub src: &'a str,
    pub bytes: &'a [u8],
    pub pos: usize,
    pub is_clewsh: bool,
    pub max_depth: usize,
    pub next_hd_id: u32,
    pub pending_heredocs: Vec<PendingHeredoc>,
    pub resolved_heredocs: Vec<(u32, Heredoc)>,
}

impl<'a> PosixParser<'a> {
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

    pub(crate) fn skip_hspace(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r') {
                self.pos += 1;
            } else if b == b'\\' && self.consume_line_continuation() {
                continue;
            } else {
                break;
            }
        }
    }

    pub(crate) fn consume_line_continuation(&mut self) -> bool {
        if self.peek() != Some(b'\\') {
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

    pub(crate) fn parse_list(&mut self, depth: usize, stop: StopCond) -> Result<Node, LexError> {
        if depth > self.max_depth {
            return Err(LexError::TooDeep);
        }
        let mut seq_items: Vec<Node> = Vec::new();
        let mut repeat_run = 0usize;
        let mut guard = ProgressGuard::new();

        loop {
            self.skip_hspace();
            if self.peek() == Some(b'#') {
                while self.peek().is_some_and(|b| b != b'\n') {
                    self.pos += 1;
                }
            }
            if self.peek() == Some(b'\n') {
                self.consume_newline_and_heredocs(depth)?;
                continue;
            }
            match (stop, self.peek()) {
                (_, None) => {
                    return if stop == StopCond::Eof {
                        Ok(collapse_seq(seq_items))
                    } else {
                        Err(LexError::UnbalancedQuote)
                    };
                }
                (StopCond::RParen, Some(b')')) => {
                    self.pos += 1;
                    return Ok(collapse_seq(seq_items));
                }
                (_, Some(b')')) => {
                    return Err(LexError::UnbalancedQuote);
                }
                (StopCond::Backtick, Some(b'`')) => {
                    self.pos += 1;
                    return Ok(collapse_seq(seq_items));
                }
                _ => {}
            }
            match guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => {
                    return if stop == StopCond::Eof {
                        Ok(collapse_seq(seq_items))
                    } else {
                        Err(LexError::UnbalancedQuote)
                    };
                }
            }

            let (item, ended_with_bg, saw_rbrace, _) = self.parse_and_or(depth, stop, false)?;
            if !matches!(item, Node::Empty) {
                let next_node = if ended_with_bg {
                    Node::Background(Box::new(item))
                } else {
                    item
                };
                if seq_items
                    .last()
                    .is_some_and(|prev| same_simple_seq_stmt(prev, &next_node))
                {
                    repeat_run += 1;
                    if repeat_run < 32 {
                        seq_items.push(next_node);
                    }
                } else {
                    repeat_run = 0;
                    seq_items.push(next_node);
                }
            }
            if (saw_rbrace && stop == StopCond::RBrace)
                || (self.pos >= self.bytes.len() && stop == StopCond::Eof)
            {
                return Ok(collapse_seq(seq_items));
            }
        }
    }

    pub(crate) fn parse_and_or(
        &mut self,
        depth: usize,
        stop: StopCond,
        in_case_arm: bool,
    ) -> Result<(Node, bool, bool, bool), LexError> {
        let (first, mut saw_rbrace) = self.parse_pipeline(depth, stop)?;
        let mut rest = Vec::new();

        loop {
            self.skip_hspace();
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
            self.skip_newlines_with_comments(depth)?;
            let (rhs, rb) = self.parse_pipeline(depth, stop)?;
            saw_rbrace |= rb;
            rest.push((logic_op, rhs));
            if saw_rbrace {
                break;
            }
        }

        self.skip_hspace();
        let mut is_bg = false;
        let mut hit_case_sep = false;
        if self.peek() == Some(b';') {
            if in_case_arm && matches!(self.peek_at(1), Some(b';' | b'&')) {
                self.pos += 2;
                if self.peek() == Some(b'&') {
                    self.pos += 1;
                }
                hit_case_sep = true;
            } else {
                self.pos += 1;
                while !in_case_arm && matches!(self.peek(), Some(b';' | b'&')) {
                    self.pos += 1;
                }
            }
        } else if self.peek() == Some(b'&') && self.peek_at(1) != Some(b'&') {
            self.pos += 1;
            is_bg = true;
        }

        if self.peek() == Some(b'\n') {
            self.consume_newline_and_heredocs(depth)?;
        }

        let node = if rest.is_empty() {
            first
        } else {
            Node::AndOr {
                first: Box::new(first),
                rest,
            }
        };
        Ok((node, is_bg, saw_rbrace, hit_case_sep))
    }

    pub(crate) fn skip_newlines_with_comments(&mut self, depth: usize) -> Result<(), LexError> {
        loop {
            self.skip_hspace();
            if self.peek() == Some(b'#') {
                while self.peek().is_some_and(|b| b != b'\n') {
                    self.pos += 1;
                }
            }
            if self.peek() == Some(b'\n') {
                self.consume_newline_and_heredocs(depth)?;
                continue;
            }
            break;
        }
        Ok(())
    }

    fn parse_pipeline(&mut self, depth: usize, stop: StopCond) -> Result<(Node, bool), LexError> {
        let (first, mut saw_rbrace) = self.parse_command(depth, stop)?;
        self.skip_hspace();
        let has_pipe = self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|');
        if saw_rbrace || !has_pipe {
            return Ok((first, saw_rbrace));
        }
        let mut stages = vec![first];
        loop {
            self.skip_hspace();
            if self.peek() == Some(b'|') && self.peek_at(1) != Some(b'|') {
                self.pos += 1;
                if self.peek() == Some(b'&') {
                    self.pos += 1;
                }
                self.skip_newlines_with_comments(depth)?;
                let (next_cmd, rb) = self.parse_command(depth, stop)?;
                saw_rbrace |= rb;
                stages.push(next_cmd);
                if saw_rbrace {
                    break;
                }
            } else {
                break;
            }
        }
        let out = if stages.len() == 1 {
            stages.pop().unwrap_or(Node::Empty)
        } else {
            Node::Pipeline(stages)
        };
        Ok((out, saw_rbrace))
    }

    fn parse_command(&mut self, depth: usize, stop: StopCond) -> Result<(Node, bool), LexError> {
        self.skip_hspace();
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let inner = self.parse_list(depth + 1, StopCond::RParen)?;
            let sub = Node::Subshell(Box::new(inner));
            return self.attach_compound_trailing_redirs(depth, stop, sub);
        }

        let mut seg = Segment::default();
        let mut saw_rbrace = false;
        let mut cmd_guard = ProgressGuard::new();

        loop {
            self.skip_hspace();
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
                if self.peek_at(1) == Some(b'>') {
                    self.pos += 1;
                    self.parse_redir(depth, stop, &mut seg)?;
                    continue;
                }
                break;
            }
            if b == b')' {
                if stop == StopCond::RParen {
                    break;
                }
                return Err(LexError::UnbalancedQuote);
            }
            if b == b'`' && stop == StopCond::Backtick {
                break;
            }
            if b == b'(' {
                if self.peek_at(1) == Some(b')') && !seg.args.is_empty() {
                    self.pos += 2;
                    self.skip_hspace();
                    if self.peek() == Some(b'{') {
                        self.pos += 1;
                        let body = self.parse_list(depth + 1, StopCond::RBrace)?;
                        let grp = Node::Group {
                            body: Box::new(body),
                            append_only: true,
                        };
                        return self.attach_compound_trailing_redirs(depth, stop, grp);
                    }
                    continue;
                }
                if is_command_head_position(&seg) {
                    self.pos += 1;
                    let inner = self.parse_list(depth + 1, StopCond::RParen)?;
                    let sub = Node::Subshell(Box::new(inner));
                    let (with_redirs, _) =
                        self.attach_compound_trailing_redirs(depth, stop, sub)?;
                    return if seg.args.is_empty() && seg.redirs.is_empty() {
                        Ok((with_redirs, false))
                    } else {
                        Ok((Node::Seq(vec![Node::Simple(seg), with_redirs]), false))
                    };
                }
                break;
            }
            match cmd_guard.step(self.src, &mut self.pos) {
                StepCheck::Ok => {}
                StepCheck::SkippedOne => continue,
                StepCheck::Eof => break,
            }
            if matches!(b, b'<' | b'>') {
                self.parse_redir(depth, stop, &mut seg)?;
                continue;
            }

            let word = self.read_word(depth, stop)?;
            if let Some(lit) = word.unquoted_literal() {
                if !lit.is_empty()
                    && lit.bytes().all(|c| c.is_ascii_digit())
                    && matches!(self.peek(), Some(b'<' | b'>'))
                {
                    self.parse_redir(depth, stop, &mut seg)?;
                    continue;
                }
                if lit == "case" && is_command_head_position(&seg) {
                    let case_node = self.parse_case_clause(depth + 1, stop)?;
                    let (with_redirs, _) =
                        self.attach_compound_trailing_redirs(depth, stop, case_node)?;
                    return if seg.args.is_empty() && seg.redirs.is_empty() {
                        Ok((with_redirs, false))
                    } else {
                        Ok((Node::Seq(vec![Node::Simple(seg), with_redirs]), false))
                    };
                }
                if lit == "{" && is_command_head_position(&seg) {
                    let body = self.parse_list(depth + 1, StopCond::RBrace)?;
                    let grp = Node::Group {
                        body: Box::new(body),
                        append_only: true,
                    };
                    let (with_redirs, _) =
                        self.attach_compound_trailing_redirs(depth, stop, grp)?;
                    return if seg.args.is_empty() && seg.redirs.is_empty() {
                        Ok((with_redirs, false))
                    } else {
                        Ok((Node::Seq(vec![Node::Simple(seg), with_redirs]), false))
                    };
                }
                if lit == "}" && stop == StopCond::RBrace && is_command_head_position(&seg) {
                    saw_rbrace = true;
                    break;
                }
            }
            if !word.is_empty() {
                seg.args.push(Arg::single(word));
            }
        }

        if seg.args.is_empty() && seg.redirs.is_empty() && seg.heredocs.is_empty() {
            Ok((Node::Empty, saw_rbrace))
        } else {
            Ok((Node::Simple(seg), saw_rbrace))
        }
    }

    fn attach_compound_trailing_redirs(
        &mut self,
        depth: usize,
        stop: StopCond,
        compound: Node,
    ) -> Result<(Node, bool), LexError> {
        let mut rseg = Segment::default();
        while {
            self.skip_hspace();
            matches!(self.peek(), Some(b'<' | b'>'))
        } {
            self.parse_redir(depth, stop, &mut rseg)?;
        }
        if rseg.redirs.is_empty() && rseg.heredocs.is_empty() {
            Ok((compound, false))
        } else {
            rseg.args
                .push(Arg::single(Word::literal("__clew_compound_redir__", false)));
            Ok((Node::Seq(vec![compound, Node::Simple(rseg)]), false))
        }
    }
}

fn is_command_head_position(seg: &Segment) -> bool {
    seg.args.iter().all(|a| {
        a.words.len() == 1
            && a.words[0].unquoted_literal().is_some_and(|w| {
                matches!(
                    w,
                    "if" | "then"
                        | "elif"
                        | "else"
                        | "while"
                        | "until"
                        | "do"
                        | "!"
                        | "time"
                        | "coproc"
                )
            })
    })
}

pub(crate) fn collapse_seq(items: Vec<Node>) -> Node {
    let mut folded = fold_posix_compound_pipes(items);
    match folded.len() {
        0 => Node::Empty,
        1 => folded.pop().unwrap_or(Node::Empty),
        _ => Node::Seq(folded),
    }
}
