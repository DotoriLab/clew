//! `values` 정규식 실제 컴파일, 캡처 그룹 수 규약(0 ~ 2개), 3.5절 변환 규칙 단위 시험.

use clew_contracts::ValueKind;

use crate::values::compile_value_rules;
use crate::{policy, scan_secrets, ValueHit};

#[test]
fn all_embedded_value_rules_compile_and_obey_capture_group_convention() {
    let rules = &policy().secrets.values;
    assert!(
        !rules.is_empty(),
        "secrets.json의 values가 비어 있으면 안 됨"
    );

    let compiled = compile_value_rules(rules).expect("내장 values 정규식 컴파일 실패");
    assert_eq!(compiled.len(), rules.len());

    for (raw, comp) in rules.iter().zip(compiled.iter()) {
        assert!(
            comp.capture_groups <= 2,
            "규칙 {}의 캡처 그룹 수({})가 규약(0..=2)을 벗어남",
            raw.id,
            comp.capture_groups
        );
    }
}

#[test]
fn assign_split_rules_follow_section_3_5_rule_7() {
    let rules = &policy().secrets.values;
    let compiled = compile_value_rules(rules).expect("내장 values 컴파일 실패");

    let assign_pairs: Vec<_> = rules
        .iter()
        .zip(compiled.iter())
        .filter(|(r, _)| r.id.contains("assign"))
        .collect();
    assert!(
        assign_pairs.len() >= 2,
        "대입(_ASSIGN) 규칙은 따옴표 유/무 2개 항목으로 나뉘어야 함: {:?}",
        rules.iter().map(|r| &r.id).collect::<Vec<_>>()
    );

    let mut saw_quoted = false;
    let mut saw_unquoted = false;
    for (raw, comp) in assign_pairs {
        assert_eq!(
            comp.capture_groups, 2,
            "대입 규칙 {}는 키와 값 캡처 그룹 2개를 가져야 함",
            raw.id
        );
        if raw.id.contains("unquoted") {
            saw_unquoted = true;
            assert!(
                !raw.after_not.is_empty(),
                "따옴표 없는 대입 규칙 {}에는 after_not이 있어야 함",
                raw.id
            );
        } else {
            saw_quoted = true;
            assert!(
                raw.after_not.is_empty(),
                "따옴표 있는 대입 규칙 {}에는 after_not을 두지 않아야 함",
                raw.id
            );
        }
    }
    assert!(saw_quoted && saw_unquoted);

    // 따옴표 있는 대입과 없는 대입, 자리 표시자 제외, (line, kind) 중복 제거 확인
    let k = "API_SECRET";
    let v1 = ["Abcd", "Efgh", "1234", "5678", "Xy"].concat();
    let sample = format!("{k}=\"{v1}\" {k}={v1}\n{k}=$ENV_REF\n{k}={v1}");
    let hits = scan_secrets(&sample, &[]);
    assert_eq!(
        hits,
        vec![
            ValueHit {
                line: 1,
                kind: ValueKind::SecretAssign,
            },
            ValueHit {
                line: 3,
                kind: ValueKind::SecretAssign,
            },
        ]
    );
}

#[test]
fn boundary_retry_from_start_plus_one_and_username_filtering() {
    // 앞 탐색(`before_not`) 실패 시 끝이 아니라 시작+1부터 재탐색하고, 사용자명은 3글자 이상 비일반 이름만 탐지한다.
    let hits = scan_secrets(
        "prefix customwalker suffix\nadmin root ab",
        &["ab", "admin", "customwalker"],
    );
    assert_eq!(
        hits,
        vec![ValueHit {
            line: 1,
            kind: ValueKind::Username,
        }]
    );
}

#[test]
fn assay_collect_sanitized_url_clears_secret_and_email_hits() {
    // V7-02 ④ (`tests/test_assay.py:427` 이관): 원시 OpenAlex URL의 API 키·이메일은 탐지되고,
    // `<redacted>` 마스킹을 거친 URL은 비밀값·이메일 적중이 0건이어야 한다.
    let dummy_key = ["sk-", "TestSecretKey", "9876543210"].concat();
    let dummy_mail = ["researcher", "@", "domain-probe.org"].concat();
    let raw_url =
        format!("https://api.openalex.org/works/W1?api_key={dummy_key}&mailto={dummy_mail}");
    let raw_hits = scan_secrets(&raw_url, &[]);
    assert!(
        raw_hits.iter().any(|h| h.kind == ValueKind::Token),
        "원시 URL의 API 키가 탐지되어야 함: {raw_hits:?}"
    );
    assert!(
        raw_hits.iter().any(|h| h.kind == ValueKind::Email),
        "원시 URL의 이메일이 탐지되어야 함: {raw_hits:?}"
    );

    let sanitized_url = "https://api.openalex.org/works/W1?api_key=<redacted>&mailto=<redacted>";
    assert_eq!(
        scan_secrets(sanitized_url, &[]),
        Vec::<ValueHit>::new(),
        "마스킹된 URL에서는 비밀값·이메일 적중이 0건이어야 함"
    );
}
