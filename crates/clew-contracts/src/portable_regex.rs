use crate::ContractError;

#[cfg(test)]
#[path = "portable_regex_tests.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClassToken {
    Escaped(char),
    Raw(char),
}

impl ClassToken {
    const fn ch(self) -> char {
        match self {
            Self::Escaped(c) | Self::Raw(c) => c,
        }
    }
}

fn parse_escape(
    chars: &[char],
    pos: &mut usize,
    in_class: bool,
    pattern: &str,
) -> Result<char, ContractError> {
    let Some(&ch) = chars.get(*pos) else {
        return Err(ContractError::Validation(format!(
            "끝나지 않은 이스케이프: {pattern}"
        )));
    };
    *pos += 1;
    match ch {
        'n' => Ok('\n'),
        'r' => Ok('\r'),
        't' => Ok('\t'),
        '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        | '/' => Ok(ch),
        '-' if in_class => Ok('-'),
        _ => Err(ContractError::Validation(format!(
            "허용되지 않은 정규식 이스케이프(\\{ch}): {pattern}"
        ))),
    }
}

fn parse_char_class(chars: &[char], pos: &mut usize, pattern: &str) -> Result<(), ContractError> {
    if chars.get(*pos) == Some(&'^') {
        *pos += 1;
    }

    let mut tokens = Vec::new();
    let mut closed = false;
    while let Some(&ch) = chars.get(*pos) {
        *pos += 1;
        match ch {
            ']' => {
                closed = true;
                break;
            }
            '[' => {
                return Err(ContractError::Validation(format!(
                    "글자 클래스 안에 이스케이프 없는 '['가 있음: {pattern}"
                )));
            }
            '\\' => {
                let esc = parse_escape(chars, pos, true, pattern)?;
                tokens.push(ClassToken::Escaped(esc));
            }
            other => tokens.push(ClassToken::Raw(other)),
        }
    }

    if !closed {
        return Err(ContractError::Validation(format!(
            "닫히지 않은 글자 클래스: {pattern}"
        )));
    }
    if tokens.is_empty() {
        return Err(ContractError::Validation(format!(
            "비어 있거나 첫 자리가 ']'인 글자 클래스: {pattern}"
        )));
    }

    // Rust 집합 연산자(&&, --, ~~)는 JS u 모드와 뜻이 갈리므로 거부한다.
    for pair in tokens.windows(2) {
        if matches!(
            pair,
            [ClassToken::Raw('&'), ClassToken::Raw('&')]
                | [ClassToken::Raw('-'), ClassToken::Raw('-')]
                | [ClassToken::Raw('~'), ClassToken::Raw('~')]
        ) {
            return Err(ContractError::Validation(format!(
                "글자 클래스 안에 금지된 연속 연산자가 있음: {pattern}"
            )));
        }
    }

    let mut idx = 0usize;
    while idx < tokens.len() {
        if tokens[idx] == ClassToken::Raw('-') {
            if idx == 0 || idx + 1 == tokens.len() {
                idx += 1;
                continue;
            }
            return Err(ContractError::Validation(format!(
                "글자 클래스 안에 모호한 '-'가 있음: {pattern}"
            )));
        }

        let start = tokens[idx].ch();
        if idx + 1 < tokens.len() && tokens[idx + 1] == ClassToken::Raw('-') {
            if idx + 2 == tokens.len() {
                idx += 1;
                continue;
            }
            let end = tokens[idx + 2].ch();
            if start > end {
                return Err(ContractError::Validation(format!(
                    "글자 클래스 범위의 앞({start})이 뒤({end})보다 큼: {pattern}"
                )));
            }
            idx += 3;
        } else {
            idx += 1;
        }
    }

    Ok(())
}

fn read_uint(chars: &[char], pos: &mut usize) -> Result<Option<u32>, ()> {
    let start = *pos;
    while let Some(&ch) = chars.get(*pos) {
        if ch.is_ascii_digit() {
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos == start {
        return Ok(None);
    }
    let s: String = chars[start..*pos].iter().collect();
    s.parse::<u32>().map(Some).map_err(|_| ())
}

fn parse_brace_quantifier(
    chars: &[char],
    pos: &mut usize,
    pattern: &str,
) -> Result<(), ContractError> {
    let min = match read_uint(chars, pos) {
        Ok(Some(n)) => n,
        _ => {
            return Err(ContractError::Validation(format!(
                "잘못된 중괄호 수량자: {pattern}"
            )));
        }
    };

    match chars.get(*pos) {
        Some(&'}') => {
            *pos += 1;
            Ok(())
        }
        Some(&',') => {
            *pos += 1;
            if chars.get(*pos) == Some(&'}') {
                *pos += 1;
                return Ok(());
            }
            let max = match read_uint(chars, pos) {
                Ok(Some(m)) => m,
                _ => {
                    return Err(ContractError::Validation(format!(
                        "잘못된 중괄호 수량자 상한: {pattern}"
                    )));
                }
            };
            if chars.get(*pos) != Some(&'}') {
                return Err(ContractError::Validation(format!(
                    "닫히지 않은 중괄호 수량자: {pattern}"
                )));
            }
            *pos += 1;
            if min > max {
                return Err(ContractError::Validation(format!(
                    "수량자 하한({min})이 상한({max})보다 큼: {pattern}"
                )));
            }
            Ok(())
        }
        _ => Err(ContractError::Validation(format!(
            "잘못된 중괄호 수량자: {pattern}"
        ))),
    }
}

/// 명세 3.5절의 허용 부분집합 문법만 통과시키고 캡처 그룹의 개수를 돌려준다.
pub fn validate_portable_regex(pattern: &str) -> Result<usize, ContractError> {
    if pattern.is_empty() {
        return Err(ContractError::Validation(
            "정규식 패턴이 비어 있음".to_string(),
        ));
    }

    let chars: Vec<char> = pattern.chars().collect();
    let mut pos = 0usize;
    let mut group_depth = 0usize;
    let mut capture_groups = 0usize;
    let mut quantifiable = false;

    while let Some(&ch) = chars.get(pos) {
        match ch {
            '\\' => {
                pos += 1;
                let _ = parse_escape(&chars, &mut pos, false, pattern)?;
                quantifiable = true;
            }
            '[' => {
                pos += 1;
                parse_char_class(&chars, &mut pos, pattern)?;
                quantifiable = true;
            }
            '(' => {
                pos += 1;
                if chars.get(pos) == Some(&'?') {
                    pos += 1;
                    if chars.get(pos) == Some(&':') {
                        pos += 1;
                    } else {
                        return Err(ContractError::Validation(format!(
                            "허용되지 않은 정규식 그룹 문법: {pattern}"
                        )));
                    }
                } else {
                    capture_groups += 1;
                }
                group_depth += 1;
                quantifiable = false;
            }
            ')' => {
                if group_depth == 0 {
                    return Err(ContractError::Validation(format!(
                        "짝이 맞지 않는 ')': {pattern}"
                    )));
                }
                pos += 1;
                group_depth -= 1;
                quantifiable = true;
            }
            '^' | '$' | '|' => {
                pos += 1;
                quantifiable = false;
            }
            '*' | '+' | '?' => {
                if !quantifiable {
                    return Err(ContractError::Validation(format!(
                        "수량자 '{ch}' 앞에 반복할 대상이 없음: {pattern}"
                    )));
                }
                pos += 1;
                if chars.get(pos) == Some(&'?') {
                    pos += 1;
                }
                quantifiable = false;
            }
            '{' => {
                if !quantifiable {
                    return Err(ContractError::Validation(format!(
                        "홀로 있거나 대상이 없는 '{{': {pattern}"
                    )));
                }
                pos += 1;
                parse_brace_quantifier(&chars, &mut pos, pattern)?;
                if chars.get(pos) == Some(&'?') {
                    pos += 1;
                }
                quantifiable = false;
            }
            '.' => {
                return Err(ContractError::Validation(format!(
                    "이스케이프 없는 '.'은 허용하지 않음: {pattern}"
                )));
            }
            ']' | '}' => {
                return Err(ContractError::Validation(format!(
                    "홀로 있는 '{ch}'는 허용하지 않음: {pattern}"
                )));
            }
            _ => {
                pos += 1;
                quantifiable = true;
            }
        }
    }

    if group_depth != 0 {
        return Err(ContractError::Validation(format!(
            "닫히지 않은 정규식 그룹: {pattern}"
        )));
    }

    Ok(capture_groups)
}

/// `before_not` · `after_not`이 빈 문자열이거나 단일 글자 클래스(`[…]` · `[^…]`)인지 검사한다.
pub fn validate_optional_char_class(input: &str) -> Result<(), ContractError> {
    if input.is_empty() {
        return Ok(());
    }
    let chars: Vec<char> = input.chars().collect();
    if chars.first() != Some(&'[') {
        return Err(ContractError::Validation(format!(
            "경계 조건은 단일 글자 클래스('[...]')여야 함: {input}"
        )));
    }
    let mut pos = 1usize;
    parse_char_class(&chars, &mut pos, input)?;
    if pos != chars.len() {
        return Err(ContractError::Validation(format!(
            "경계 조건에는 글자 클래스 하나만 적을 수 있음: {input}"
        )));
    }
    Ok(())
}
