//! 저장 직전 개인정보 검사 (`clew/core/privacy.py` 대응).
//! 원문 값은 절대 반환하지 않고 탐지된 분류의 한국어 이름 목록만 중복 없이 돌려준다.

use std::env;

use clew_contracts::ValueKind;
use clew_platform::real_account_home;
use clew_security::scan_secrets;

const GUARD_ORDER: &[ValueKind] = &[
    ValueKind::Email,
    ValueKind::Token,
    ValueKind::PrivateKey,
    ValueKind::SecretAssign,
    ValueKind::HomePath,
    ValueKind::Username,
];

const EXTRA_ORDER: &[ValueKind] = &[
    ValueKind::DrivePath,
    ValueKind::UncPath,
    ValueKind::SessionId,
];

/// Python `getpass.getuser()` 순서(`LOGNAME`, `USER`, `LNAME`, `USERNAME`)를 우선하고,
/// 없을 때 OS 계정 홈 폴더 이름으로 폴백한다.
pub fn os_users() -> Vec<String> {
    for key in ["LOGNAME", "USER", "LNAME", "USERNAME"] {
        if let Ok(val) = env::var(key) {
            if !val.is_empty() {
                return vec![val];
            }
        }
    }
    if let Some(home) = real_account_home() {
        if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
            if !name.is_empty() {
                return vec![name.to_string()];
            }
        }
    }
    Vec::new()
}

/// 지정한 `users` 목록으로 비밀 값·개인정보 9종을 검사해 한국어 분류명 목록을 돌려준다.
pub fn find_with_users(text: &str, users: &[&str]) -> Vec<&'static str> {
    let hits = scan_secrets(text, users);
    if hits.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // `privacy.py`: 먼저 `guard.scan`의 줄 순서 발견을 담고, 이어서 `_EXTRA` 3종 순서대로 담는다.
    for hit in &hits {
        if GUARD_ORDER.contains(&hit.kind) {
            let label = hit.kind.korean_label();
            if !out.contains(&label) {
                out.push(label);
            }
        }
    }
    for extra_kind in EXTRA_ORDER {
        if hits.iter().any(|h| h.kind == *extra_kind) {
            let label = extra_kind.korean_label();
            if !out.contains(&label) {
                out.push(label);
            }
        }
    }
    out
}

/// 현재 OS 사용자명을 포함해 텍스트에 개인정보가 있는지 검사한다 (빈 벡터면 통과).
pub fn find(text: &str) -> Vec<&'static str> {
    let owned = os_users();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    find_with_users(text, &refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_guard_and_extra_privacy_kinds_without_leaking_values() {
        assert!(find_with_users("깨끗한 익명 신호 줄", &["customuser"]).is_empty());
        assert_eq!(
            find_with_users("경로 D:/secret/proj 및 customuser", &["customuser"]),
            vec!["사용자명", "드라이브 경로"]
        );
        assert_eq!(
            find_with_users("세션 00000000-0000-0000-0000-000000000009", &[]),
            vec!["세션 ID"]
        );
        assert_eq!(
            find_with_users(r"\\fileserver\share\doc.txt", &[]),
            vec!["UNC 경로"]
        );
    }
}
