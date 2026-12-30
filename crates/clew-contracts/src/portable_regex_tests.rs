use crate::{
    parse_secrets_policy, validate_optional_char_class, validate_portable_regex,
    SECRETS_POLICY_JSON,
};

#[test]
fn portable_regex_accepts_allowed_patterns_and_counts_groups() {
    let cases = [
        ("[(?]", 0),
        ("[.*+{}|$/]", 0),
        (r"[a\-z]", 0),
        (r"[^a-z\]]", 0),
        ("x{2,}?", 0),
        ("(a)(?:b|c)", 1),
        ("(|a)", 1),
        ("[A-Za-z0-9_가-힣]", 0),
        ("-----BEGIN", 0),
        (r"[A-Za-z0-9._%+-]+@(?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,}", 0),
        (r"\^\$\\\.\*\+\?\(\)\[\]\{\}\|\/\n\r\t", 0),
        (r"[\^\$\\\.\*\+\?\(\)\[\]\{\}\|\/\n\r\t\-]", 0),
        ("^sk-([A-Za-z0-9_-]{20,})$", 1),
        ("([A-Za-z_]+)=([A-Za-z0-9]{8,24}?)", 2),
        ("[-a-z]", 0),
    ];
    for (pat, expected_groups) in cases {
        let got = validate_portable_regex(pat)
            .unwrap_or_else(|e| panic!("허용해야 할 패턴이 거부됨 ({pat}): {e}"));
        assert_eq!(got, expected_groups, "캡처 그룹 수 불일치: pattern={pat}");
    }
}

#[test]
fn portable_regex_rejects_table_examples() {
    let bad_patterns = [
        // 이스케이프 (클래스 밖)
        r"\b",
        r"\d",
        r"\1",
        r"\p",
        r"\p{L}",
        r"\-",
        r"\w",
        r"\s",
        // 이스케이프 (클래스 안)
        r"[\b]",
        r"[\w]",
        r"[\d]",
        r"[\s]",
        // 글자 클래스
        "[a[b]",
        "[]a]",
        "[^]a]",
        "[a&&b]",
        "[a--b]",
        "[--b]",
        "[a--]",
        "[a~~b]",
        "[z-a]",
        "[]",
        "[^]",
        "[abc",
        "[a-b-c]",
        // 그룹
        "(?i)a",
        "(?=a)",
        "(?<a)",
        "(?<name>a)",
        "(?P<name>a)",
        "(?!a)",
        "(?<!a)",
        "(a",
        "a)",
        // 수량자
        "a**",
        "a*+",
        "a{,3}",
        "a{3,2}",
        "a|*",
        "*a",
        "+a",
        "?a",
        "{2}a",
        "(*)",
        "(?:+)",
        "^*",
        "$+",
        "^?",
        "${2}",
        "a???",
        // 그 밖
        ".",
        "a.b",
        "a]b",
        "a{b",
        "a}b",
        r"abc\",
        "",
    ];
    for pat in bad_patterns {
        assert!(
            validate_portable_regex(pat).is_err(),
            "거부해야 할 패턴이 통과함: {pat}"
        );
    }
}

#[test]
fn values_rejects_three_or_more_capture_groups() {
    assert_eq!(validate_portable_regex("(a)(b)(c)"), Ok(3));

    // 정본에서 한 값만 바꾼다. 최소 JSON은 다른 까닭으로 거부돼도 시험이 통과해 버린다.
    let with_pattern = |pat: &str| {
        let mut s = parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json");
        s.values[0].pattern = pat.to_string();
        s.validate()
    };
    assert!(with_pattern("(a)(b)").is_ok());
    assert!(
        with_pattern("(a)(b)(c)").is_err(),
        "캡처 그룹 3개 이상인 values 패턴은 거부해야 함"
    );
}

#[test]
fn before_and_after_not_accept_only_empty_or_single_char_class() {
    for ok_cls in ["", "[A-Za-z0-9._%+-]", r"[^a-z\]]", "[-a-z]"] {
        assert!(
            validate_optional_char_class(ok_cls).is_ok(),
            "허용해야 할 경계 클래스가 거부됨: {ok_cls}"
        );
    }

    for bad_cls in [
        "a", "[a][b]", "[a]+", "(?:[a])", "[z-a]", "[]", "[^]", "[a&&b]",
    ] {
        assert!(
            validate_optional_char_class(bad_cls).is_err(),
            "거부해야 할 경계 클래스가 통과함: {bad_cls}"
        );
    }

    let mut s = parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json");
    s.values[0].before_not = "[a][b]".to_string();
    assert!(s.validate().is_err(), "잘못된 before_not 거부 실패");

    let mut s = parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json");
    s.values[0].after_not = "x".to_string();
    assert!(s.validate().is_err(), "잘못된 after_not 거부 실패");
}
