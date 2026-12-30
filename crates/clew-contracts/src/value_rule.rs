use std::borrow::Cow;

use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 비밀 값 · 개인정보 탐지 분류 (`guard.py` 6종 + `privacy.py` 3종).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Email,
    Token,
    PrivateKey,
    SecretAssign,
    HomePath,
    Username,
    DrivePath,
    UncPath,
    SessionId,
}

impl ValueKind {
    pub const fn korean_label(self) -> &'static str {
        match self {
            Self::Email => "이메일",
            Self::Token => "토큰",
            Self::PrivateKey => "개인키",
            Self::SecretAssign => "비밀 대입",
            Self::HomePath => "개인 경로",
            Self::Username => "사용자명",
            Self::DrivePath => "드라이브 경로",
            Self::UncPath => "UNC 경로",
            Self::SessionId => "세션 ID",
        }
    }
}

/// 정규식 일치 뒤 후처리 필터 (명세 3.5절 고정 목록).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueFilter {
    NeedsDigitWithin(usize),
    SafeDomain,
    SafeLocal,
    Noise,
    Matmul,
    Mixed,
    SecretValue,
    PlaceholderPassword,
    PlaceholderName,
}

impl Serialize for ValueFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Self::NeedsDigitWithin(n) = self {
            return serializer.serialize_str(&format!("needs_digit_within:{n}"));
        }
        let name = match self {
            Self::NeedsDigitWithin(_) => unreachable!(),
            Self::SafeDomain => "safe_domain",
            Self::SafeLocal => "safe_local",
            Self::Noise => "noise",
            Self::Matmul => "matmul",
            Self::Mixed => "mixed",
            Self::SecretValue => "secret_value",
            Self::PlaceholderPassword => "placeholder_password",
            Self::PlaceholderName => "placeholder_name",
        };
        serializer.serialize_str(name)
    }
}

impl<'de> Deserialize<'de> for ValueFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Cow::<str>::deserialize(deserializer)?;
        if let Some(num) = v.strip_prefix("needs_digit_within:") {
            let n = num.parse::<usize>().map_err(|_| {
                de::Error::custom(format!("유효하지 않은 needs_digit_within 숫자: {num}"))
            })?;
            if n == 0 {
                return Err(de::Error::custom("needs_digit_within은 1 이상이어야 함"));
            }
            return Ok(Self::NeedsDigitWithin(n));
        }
        match v.as_ref() {
            "safe_domain" => Ok(Self::SafeDomain),
            "safe_local" => Ok(Self::SafeLocal),
            "noise" => Ok(Self::Noise),
            "matmul" => Ok(Self::Matmul),
            "mixed" => Ok(Self::Mixed),
            "secret_value" => Ok(Self::SecretValue),
            "placeholder_password" => Ok(Self::PlaceholderPassword),
            "placeholder_name" => Ok(Self::PlaceholderName),
            _ => Err(de::Error::custom(format!("알 수 없는 비밀 값 필터: {v}"))),
        }
    }
}

/// 텍스트에서 비밀 값 · 개인정보를 찾는 단일 정규식 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueRule {
    /// 규칙의 고유 식별자.
    pub id: String,
    /// 탐지된 값의 분류 (`email`, `token` 등).
    pub kind: ValueKind,
    /// 허용 부분집합 문법으로 적은 정규식 패턴 (캡처 그룹 0 ~ 2개).
    pub pattern: String,
    /// 정규식 플래그 (`""` 또는 대소문자 무시 `"i"`).
    #[serde(default)]
    pub flags: String,
    /// 일치 위치 바로 앞 1글자가 해당하면 제외하는 단일 글자 클래스 (비어 있으면 보지 않음).
    #[serde(default)]
    pub before_not: String,
    /// 일치 위치 바로 뒤 1글자가 해당하면 제외하는 단일 글자 클래스 (비어 있으면 보지 않음).
    #[serde(default)]
    pub after_not: String,
    /// 정규식 일치 뒤에 적용할 후처리 필터 이름 목록.
    #[serde(default)]
    pub filters: Vec<ValueFilter>,
}
