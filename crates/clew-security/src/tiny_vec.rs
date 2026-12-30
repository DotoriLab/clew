//! 힙 할당을 줄이기 위한 인라인 문자열(`InlineStr`)과 소형 인라인 벡터(`TinyVec1`, `TinyVec2`).

/// 22바이트 이하 문자열을 힙 할당 없이 스택에 담는 안전 인라인 문자열.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum InlineStr {
    Inline { len: u8, buf: [u8; 22] },
    Heap(String),
}

impl InlineStr {
    #[inline]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Inline { len, buf } => {
                std::str::from_utf8(&buf[..usize::from(*len)]).unwrap_or("")
            }
            Self::Heap(s) => s.as_str(),
        }
    }
}

impl std::ops::Deref for InlineStr {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Debug for InlineStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl std::fmt::Display for InlineStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq<&str> for InlineStr {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<str> for InlineStr {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl From<&str> for InlineStr {
    #[inline]
    fn from(s: &str) -> Self {
        if s.len() <= 22 {
            let mut buf = [0u8; 22];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            Self::Inline {
                len: s.len() as u8,
                buf,
            }
        } else {
            Self::Heap(s.to_string())
        }
    }
}

impl From<String> for InlineStr {
    #[inline]
    fn from(s: String) -> Self {
        if s.len() <= 22 {
            Self::from(s.as_str())
        } else {
            Self::Heap(s)
        }
    }
}

/// 원소 2개까지 힙 할당을 하지 않는 인라인 벡터 (`Segment.args` 전용).
#[derive(Debug, Clone, Default)]
pub(crate) enum TinyVec2<T> {
    #[default]
    Empty,
    One([T; 1]),
    Two([T; 2]),
    Many(Vec<T>),
}

impl<T> TinyVec2<T> {
    pub fn push(&mut self, item: T) {
        let prev = std::mem::take(self);
        *self = match prev {
            Self::Empty => Self::One([item]),
            Self::One([a]) => Self::Two([a, item]),
            Self::Two([a, b]) => {
                let mut v = Vec::with_capacity(4);
                v.push(a);
                v.push(b);
                v.push(item);
                Self::Many(v)
            }
            Self::Many(mut v) => {
                v.push(item);
                Self::Many(v)
            }
        };
    }
}

impl<T> std::ops::Deref for TinyVec2<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        match self {
            Self::Empty => &[],
            Self::One(arr) => arr.as_slice(),
            Self::Two(arr) => arr.as_slice(),
            Self::Many(v) => v.as_slice(),
        }
    }
}

impl<'a, T> IntoIterator for &'a TinyVec2<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T> FromIterator<T> for TinyVec2<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut out = Self::Empty;
        for item in iter {
            out.push(item);
        }
        out
    }
}

/// 원소 1개일 때 힙 할당을 하지 않는 인라인 벡터.
#[derive(Debug, Clone, Default)]
pub(crate) enum TinyVec1<T> {
    #[default]
    Empty,
    One([T; 1]),
    Many(Vec<T>),
}

impl<T> TinyVec1<T> {
    pub fn one(item: T) -> Self {
        Self::One([item])
    }

    pub fn from_vec(mut v: Vec<T>) -> Self {
        match v.len() {
            0 => Self::Empty,
            1 => Self::One([v.pop().expect("len == 1")]),
            _ => Self::Many(v),
        }
    }
}

impl<T> std::ops::Deref for TinyVec1<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        match self {
            Self::Empty => &[],
            Self::One(arr) => arr.as_slice(),
            Self::Many(v) => v.as_slice(),
        }
    }
}

impl<'a, T> IntoIterator for &'a TinyVec1<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T> FromIterator<T> for TinyVec1<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut it = iter.into_iter();
        let Some(first) = it.next() else {
            return Self::Empty;
        };
        let Some(second) = it.next() else {
            return Self::One([first]);
        };
        let mut v = Vec::with_capacity(2 + it.size_hint().0);
        v.push(first);
        v.push(second);
        v.extend(it);
        Self::Many(v)
    }
}
