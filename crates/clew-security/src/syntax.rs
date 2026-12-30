//! 3종 셸 어휘 분석기가 공유하는 구문 나무(AST) 타입.

pub(crate) use crate::tiny_vec::{InlineStr, TinyVec1, TinyVec2};

/// 어휘 분석 단계에서 확정되는 실패 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LexError {
    UnbalancedQuote,
    TooDeep,
}

/// 구간들이 연결되는 구문 나무 노드.
/// 하위 셸 · 묶음 · 파이프 · 조건의 경계를 보존해 변수와 `cd` 상태 규칙에 쓴다.
#[derive(Debug, Clone)]
pub(crate) enum Node {
    Empty,
    /// 단일 실행 구간.
    Simple(Segment),
    /// `;` 또는 줄바꿈으로 이어진 순차 실행 (`cmd`의 `&` 포함).
    Seq(Vec<Node>),
    /// `&&` 또는 `||`로 이어진 조건부 연쇄. 첫 항 뒤의 항들은 실행 여부가 불확실하다.
    AndOr {
        first: Box<Node>,
        rest: Vec<(LogicOp, Node)>,
    },
    /// `|` 또는 `|&`로 이어진 파이프라인 (항이 2개 이상).
    Pipeline(Vec<Node>),
    /// POSIX `( ... )` 하위 셸.
    Subshell(Box<Node>),
    /// POSIX 후행 `&` 배경 실행 (하위 셸과 같이 상태가 밖으로 새지 않음).
    Background(Box<Node>),
    /// `{ ... }` 묶음 또는 PowerShell/cmd의 비하위셸 괄호 묶음.
    /// `append_only`가 참이면 안쪽 대입이 기존 변수 값을 지우지 않고 더한다.
    Group {
        body: Box<Node>,
        append_only: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogicOp {
    And,
    Or,
}

/// 리다이렉션과 히어독을 분리한 단일 명령 구간.
#[derive(Debug, Clone, Default)]
pub(crate) struct Segment {
    pub args: TinyVec2<Arg>,
    pub redirs: Vec<Redir>,
    pub heredocs: Vec<Heredoc>,
}

/// 명령 인자 1개. PowerShell의 `a, b` 쉼표 목록은 한 인자 안에 여러 `Word`를 담는다.
#[derive(Debug, Clone)]
pub(crate) struct Arg {
    pub words: TinyVec1<Word>,
}

impl Arg {
    pub fn single(word: Word) -> Self {
        Self {
            words: TinyVec1::one(word),
        }
    }
}

/// 조각(`WordPart`)들로 이루어진 단일 단어 토큰.
#[derive(Debug, Clone, Default)]
pub(crate) struct Word {
    pub parts: TinyVec1<WordPart>,
    /// PowerShell 배열 부분식 `@(…)`으로 만들어진 단어이면 참 (문자열 `+`와 배열 `+` 구분용).
    pub ps_array: bool,
    /// `check_argv`처럼 이미 셸 글롭 확장이 끝난 인자에서 온 단어이면 참 (`[id]`를 글롭으로 보지 않음).
    pub from_argv: bool,
}

impl Word {
    pub fn single_part(part: WordPart) -> Self {
        Self {
            parts: TinyVec1::one(part),
            ps_array: false,
            from_argv: false,
        }
    }

    pub fn literal(text: impl Into<InlineStr>, quoted: bool) -> Self {
        Self {
            parts: TinyVec1::one(WordPart::Literal {
                text: text.into(),
                quoted,
            }),
            ps_array: false,
            from_argv: false,
        }
    }

    pub fn argv_literal(text: impl Into<InlineStr>) -> Self {
        Self {
            parts: TinyVec1::one(WordPart::Literal {
                text: text.into(),
                quoted: false,
            }),
            ps_array: false,
            from_argv: true,
        }
    }

    pub fn single_var(name: impl Into<InlineStr>, case_insensitive: bool) -> Self {
        Self {
            parts: TinyVec1::one(WordPart::Var {
                name: name.into(),
                case_insensitive,
                quoted: false,
            }),
            ps_array: false,
            from_argv: false,
        }
    }

    pub fn from_parts(parts: Vec<WordPart>) -> Self {
        Self {
            parts: TinyVec1::from_vec(parts),
            ps_array: false,
            from_argv: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// 따옴표가 전혀 없는 순수 리터럴 단어이면 그 문자열을 돌려준다 (예약어 판별용).
    pub fn unquoted_literal(&self) -> Option<&str> {
        if self.parts.len() == 1 {
            if let WordPart::Literal {
                text,
                quoted: false,
            } = &self.parts[0]
            {
                return Some(text.as_str());
            }
        }
        None
    }

    /// 따옴표 조각이 하나라도 포함되어 있는지 돌려준다.
    pub fn has_quotes(&self) -> bool {
        self.parts.iter().any(|p| match p {
            WordPart::Literal { quoted, .. }
            | WordPart::Var { quoted, .. }
            | WordPart::ParamMod { quoted, .. }
            | WordPart::CommandSubst { quoted, .. }
            | WordPart::ProcSubst { quoted, .. }
            | WordPart::Dynamic { quoted, .. } => *quoted,
        })
    }

    /// 조각이 리터럴 1개뿐이면 힙 할당 없이 `&str` 슬라이스를 돌려준다.
    pub fn as_single_lit(&self) -> Option<&str> {
        if self.parts.len() == 1 {
            if let WordPart::Literal { text, .. } = &self.parts[0] {
                return Some(text.as_str());
            }
        }
        None
    }

    /// 모든 조각이 리터럴(따옴표 유무 무관)이면 이어 붙인 문자열을 돌려준다.
    pub fn static_text(&self) -> Option<String> {
        let mut out = String::new();
        for p in &self.parts {
            match p {
                WordPart::Literal { text, .. } => out.push_str(text),
                _ => return None,
            }
        }
        Some(out)
    }

    /// 단일 리터럴 단어면 힙 할당 없이 빌려오고, 복합 단어일 때만 표면 문자열을 만든다.
    pub fn surface_cow(&self) -> std::borrow::Cow<'_, str> {
        match self.as_single_lit() {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(self.surface_text()),
        }
    }

    /// 표시용 · 옵션 파싱용 표면 문자열 (동적 조각은 자리 표시자로 치환하지 않고 원문 근사).
    pub fn surface_text(&self) -> String {
        let mut out = String::new();
        for p in &self.parts {
            match p {
                WordPart::Literal { text, .. } => out.push_str(text),
                WordPart::Var { name, .. } => {
                    if !name.starts_with('%') {
                        out.push('$');
                    }
                    out.push_str(name);
                }
                WordPart::ParamMod { name, .. } => {
                    out.push_str("${");
                    out.push_str(name);
                    out.push('}');
                }
                WordPart::CommandSubst { raw_inner, .. } => {
                    out.push_str("$(");
                    out.push_str(raw_inner);
                    out.push(')');
                }
                WordPart::ProcSubst { raw_inner, .. } => {
                    out.push_str("<(");
                    out.push_str(raw_inner);
                    out.push(')');
                }
                WordPart::Dynamic { .. } => out.push_str("$__dyn__"),
            }
        }
        out
    }

    /// 따옴표 없는 글롭 문자(`*`, `?`, 그리고 미확장 셸 단어의 `[`)가 리터럴 조각에 있는지 확인한다.
    pub fn has_unquoted_glob(&self) -> bool {
        self.parts.iter().any(|p| match p {
            WordPart::Literal {
                text,
                quoted: false,
            } => {
                if self.from_argv {
                    text.contains(['*', '?'])
                } else {
                    text.contains(['*', '?', '['])
                }
            }
            _ => false,
        })
    }

    /// 따옴표 문자열 안에 내부 dynamic 자리 글자(`\x01`)가 있으면 `WordPart::Dynamic`으로 쪼개어 넣는다.
    pub fn push_quoted_with_dyn(parts: &mut Vec<WordPart>, s: String, quoted: bool) {
        if !s.contains('\x01') {
            parts.push(WordPart::Literal {
                text: s.into(),
                quoted,
            });
            return;
        }
        for (idx, seg) in s.split('\x01').enumerate() {
            if idx > 0 {
                parts.push(WordPart::Dynamic { expr: None, quoted });
            }
            if !seg.is_empty() {
                parts.push(WordPart::Literal {
                    text: seg.into(),
                    quoted,
                });
            }
        }
    }

    /// 프로그램 자리 확장 토큰에서 `\x01` 자리 글자를 `WordPart::Dynamic`으로 복원해 `Word`를 만든다.
    pub fn from_script_token(tok: &str) -> Self {
        if !tok.contains('\x01') {
            return Self::literal(tok, false);
        }
        let mut parts = Vec::new();
        Self::push_quoted_with_dyn(&mut parts, tok.to_string(), false);
        Self::from_parts(parts)
    }
}

/// POSIX `${...}` 매개변수 꾸밈 연산 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParamModOp {
    /// `${F:-x}`, `${F-x}`, `${F:=x}`, `${F=x}`
    DefaultVal,
    /// `${F%꼴}`, `${F%%꼴}`
    StripSuffix { greedy: bool },
    /// `${F#꼴}`, `${F##꼴}`
    StripPrefix { greedy: bool },
    /// `${F/a/b}`, `${F//a/b}`
    Replace { all: bool },
}

/// 단어를 이루는 최소 조각.
#[derive(Debug, Clone)]
pub(crate) enum WordPart {
    Literal {
        text: InlineStr,
        quoted: bool,
    },
    Var {
        name: InlineStr,
        case_insensitive: bool,
        quoted: bool,
    },
    ParamMod {
        name: InlineStr,
        op: ParamModOp,
        pattern: Option<Box<Word>>,
        arg: Box<Word>,
        quoted: bool,
    },
    CommandSubst {
        body: Box<Node>,
        raw_inner: String,
        quoted: bool,
    },
    /// `<(cmd)` 또는 `>(cmd)` 프로세스 치환 (경로 문자열이 아니라 파이프 FD를 만든다).
    ProcSubst {
        body: Box<Node>,
        raw_inner: String,
        quoted: bool,
    },
    Dynamic {
        expr: Option<Box<Node>>,
        quoted: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RedirKind {
    Read,
    Write,
    HereString,
    /// `< <(cmd)` 프로세스 치환 입력 (`read`에는 이름을 흘리되 파일 경로 열기로는 보지 않는다).
    ProcSubstRead,
}

#[derive(Debug, Clone)]
pub(crate) struct Redir {
    pub kind: RedirKind,
    pub target: Word,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Heredoc {
    pub id: u32,
    pub body: String,
    /// 따옴표 없는 히어독일 때 본문을 분해한 조각들 (변수 · 명령 치환 확장 및 부분식 평가용).
    pub parts: Vec<WordPart>,
}

/// 구문 분석기 루프의 전진 검사 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepCheck {
    Ok,
    SkippedOne,
    Eof,
}

/// 모든 구문 분석기의 반복이 매 걸음 최소 1글자(UTF-8 경계) 전진하도록 한곳에서 보장한다.
#[derive(Default)]
pub(crate) struct ProgressGuard {
    last_pos: Option<usize>,
}

impl ProgressGuard {
    pub const fn new() -> Self {
        Self { last_pos: None }
    }

    pub fn step(&mut self, src: &str, pos: &mut usize) -> StepCheck {
        if *pos >= src.len() {
            return StepCheck::Eof;
        }
        if self.last_pos == Some(*pos) {
            let ch_len = src[*pos..].chars().next().map_or(1, char::len_utf8);
            *pos += ch_len;
            self.last_pos = None;
            return if *pos >= src.len() {
                StepCheck::Eof
            } else {
                StepCheck::SkippedOne
            };
        }
        self.last_pos = Some(*pos);
        StepCheck::Ok
    }
}
