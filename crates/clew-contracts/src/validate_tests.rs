use crate::{
    parse_safety_policy, parse_secrets_policy, ArgRole, SafetyPolicy, SecretsPolicy, Shell,
    Verdict, SAFETY_POLICY_JSON, SECRETS_POLICY_JSON,
};

fn base_safety() -> SafetyPolicy {
    parse_safety_policy(SAFETY_POLICY_JSON).expect("정본 safety.json")
}

fn base_secrets() -> SecretsPolicy {
    parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json")
}

#[test]
fn reject_empty_name_lists() {
    let mut p = base_safety();
    p.prefixes[0].names.clear();
    assert!(p.validate().is_err(), "빈 prefix.names 거부 실패");

    let mut p = base_safety();
    p.wrappers[0].names.clear();
    assert!(p.validate().is_err(), "빈 wrapper.names 거부 실패");

    let mut p = base_safety();
    p.programs.get_mut("git").unwrap().names.clear();
    assert!(p.validate().is_err(), "빈 program.names 거부 실패");

    let bad_reader_json = r#"{
        "version": 1,
        "verdict": "block",
        "names": { "exact": [".env"], "prefix": [], "suffix": [], "suffix_not": [], "backup_contains": [] },
        "safe_suffix": [],
        "paths": { "tail": [], "inside": [], "dirs": [] },
        "in_dir": [],
        "glob_samples": { "secret": [], "plain": [], "walk": [".env"] },
        "readers": [{ "names": [] }],
        "forbidden_in_repo": { "names": [], "contains": [], "paths": [], "dirs": [] },
        "values": [{ "id": "v", "kind": "token", "pattern": "[A-Z]{10,}" }]
    }"#;
    let err = parse_secrets_policy(bad_reader_json)
        .expect_err("빈 reader.names 거부 실패")
        .to_string();
    assert!(err.contains("readers.names"), "다른 까닭으로 거부됨: {err}");
}

#[test]
fn reject_empty_destructive() {
    let mut p = base_safety();
    p.destructive.clear();
    assert!(p.validate().is_err(), "빈 destructive 거부 실패");
}

#[test]
fn reject_empty_strings_in_safety_and_secrets() {
    let mut p = base_safety();
    p.prefixes[0].names[0] = String::new();
    assert!(p.validate().is_err(), "빈 prefix 이름 문자열 거부 실패");

    let mut p = base_safety();
    p.wrappers[0].names[0] = String::new();
    assert!(p.validate().is_err(), "빈 wrapper 이름 문자열 거부 실패");

    let mut p = base_safety();
    p.wrappers[0].subcommands.push(String::new());
    assert!(
        p.validate().is_err(),
        "빈 wrapper.subcommands 문자열 거부 실패"
    );

    let mut p = base_safety();
    let rm = p.programs.get("rm").unwrap().clone();
    p.programs.insert(String::new(), rm);
    assert!(p.validate().is_err(), "빈 programs 키 거부 실패");

    let mut p = base_safety();
    p.programs.get_mut("rm").unwrap().names[0] = String::new();
    assert!(p.validate().is_err(), "빈 program.names 문자열 거부 실패");

    let mut p = base_safety();
    p.programs
        .get_mut("git")
        .unwrap()
        .sub
        .insert(String::new(), crate::SubProgramSpec { value_opts: vec![] });
    assert!(p.validate().is_err(), "빈 sub 키 거부 실패");

    let mut p = base_safety();
    p.destructive[0].operand_prefix = Some(String::new());
    assert!(p.validate().is_err(), "빈 operand_prefix 거부 실패");

    let mut s = base_secrets();
    s.names.exact[0] = String::new();
    assert!(s.validate().is_err(), "빈 names.exact 문자열 거부 실패");

    let mut s = base_secrets();
    s.safe_suffix[0] = String::new();
    assert!(s.validate().is_err(), "빈 safe_suffix 문자열 거부 실패");

    let mut s = base_secrets();
    s.paths.tail[0] = String::new();
    assert!(s.validate().is_err(), "빈 paths.tail 문자열 거부 실패");

    let mut s = base_secrets();
    s.in_dir[0].dirs[0] = crate::DirMatch::Exact(String::new());
    assert!(s.validate().is_err(), "빈 DirMatch 문자열 거부 실패");

    let mut s = base_secrets();
    s.glob_samples.secret[0] = String::new();
    assert!(s.validate().is_err(), "빈 glob_samples 문자열 거부 실패");

    let mut s = base_secrets();
    s.glob_samples.walk.push(String::new());
    assert!(
        s.validate().is_err(),
        "빈 glob_samples.walk 문자열 거부 실패"
    );

    let mut s = base_secrets();
    s.forbidden_in_repo.names[0] = String::new();
    assert!(
        s.validate().is_err(),
        "빈 forbidden_in_repo 문자열 거부 실패"
    );
}

#[test]
fn reject_invalid_bracket_syntax_variants() {
    for bad_opt in [
        "--h[ard",
        "--hard]",
        "--h[]",
        "--h[ar]d",
        "--h[a][rd]",
        "--h[[ard]]",
        "[ard]",
        "--[hard]",
        "-[ard]",
        "/[s]",
        "/:",
        "-=",
        "--=",
        "/c[d]:",
        "--x[y]=",
        "/c:x",
        "--x=y",
        "/c=",
        "--x:",
        "",
    ] {
        let mut p = base_safety();
        p.destructive[0].flags_all = vec![vec![bad_opt.to_string()]];
        assert!(
            p.validate().is_err(),
            "잘못된 대괄호 옵션 표기가 통과함: {bad_opt}"
        );
    }
}

#[test]
fn reject_invalid_bracket_across_all_option_keys() {
    let bad = "--b[ad]x".to_string();

    // safety.json의 모든 옵션 키
    let mut p = base_safety();
    p.prefixes[0].value_opts.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "prefixes.value_opts 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.prefixes[0].payload_opt.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "prefixes.payload_opt 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.prefixes[0].stop_if.push(bad.clone());
    assert!(p.validate().is_err(), "prefixes.stop_if 대괄호 검사 누락");

    let mut p = base_safety();
    p.wrappers[0].payload_opt.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "wrappers.payload_opt 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.wrappers[0].encoded_opt.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "wrappers.encoded_opt 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.wrappers[0].value_opts.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "wrappers.value_opts 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.wrappers[0].stop_if.push(bad.clone());
    assert!(p.validate().is_err(), "wrappers.stop_if 대괄호 검사 누락");

    let mut p = base_safety();
    p.programs
        .get_mut("git")
        .unwrap()
        .value_opts
        .push(bad.clone());
    assert!(
        p.validate().is_err(),
        "programs.value_opts 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.programs
        .get_mut("remove-item")
        .unwrap()
        .operand_opts
        .push(bad.clone());
    assert!(
        p.validate().is_err(),
        "programs.operand_opts 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.programs
        .get_mut("git")
        .unwrap()
        .sub
        .get_mut("reset")
        .unwrap()
        .value_opts
        .push(bad.clone());
    assert!(
        p.validate().is_err(),
        "programs.sub.value_opts 대괄호 검사 누락"
    );

    let mut p = base_safety();
    p.destructive[0].flags_none.push(bad.clone());
    assert!(
        p.validate().is_err(),
        "destructive.flags_none 대괄호 검사 누락"
    );

    // secrets.json의 모든 옵션 키 (sub 안쪽까지)
    let reader_base = || {
        parse_secrets_policy(
            r#"{
                "version": 1,
                "verdict": "block",
                "names": { "exact": [".env"], "prefix": [], "suffix": [], "suffix_not": [], "backup_contains": [] },
                "safe_suffix": [],
                "paths": { "tail": [], "inside": [], "dirs": [] },
                "in_dir": [],
                "glob_samples": { "secret": [], "plain": [], "walk": [".env"] },
                "readers": [{
                    "names": ["git"],
                    "sub": { "log": {} }
                }],
                "forbidden_in_repo": { "names": [], "contains": [], "paths": [], "dirs": [] },
                "values": [{ "id": "v", "kind": "token", "pattern": "[A-Z]{10,}" }]
            }"#,
        )
        .expect("기본 reader secrets")
    };

    let mut s = reader_base();
    s.readers[0].opts.insert(bad.clone(), crate::ArgRole::Read);
    assert!(s.validate().is_err(), "readers.opts 대괄호 검사 누락");

    for field_name in [
        "drop_first_if",
        "drop_last_if",
        "recursive_if",
        "needs_any",
        "pass_if",
        "force_if",
        "code_opts",
    ] {
        let mut s = reader_base();
        let r = &mut s.readers[0];
        match field_name {
            "drop_first_if" => r.drop_first_if.push(bad.clone()),
            "drop_last_if" => r.drop_last_if.push(bad.clone()),
            "recursive_if" => r.recursive_if.push(bad.clone()),
            "needs_any" => r.needs_any.push(bad.clone()),
            "pass_if" => r.pass_if.push(bad.clone()),
            "force_if" => r.force_if.push(bad.clone()),
            "code_opts" => r.code_opts.push(bad.clone()),
            _ => unreachable!(),
        }
        assert!(
            s.validate().is_err(),
            "readers.{field_name} 대괄호 검사 누락"
        );
    }

    let mut s = reader_base();
    s.readers[0]
        .sub
        .get_mut("log")
        .unwrap()
        .opts
        .insert(bad.clone(), crate::ArgRole::Read);
    assert!(s.validate().is_err(), "readers.sub.opts 대괄호 검사 누락");

    for sub_field in [
        "drop_first_if",
        "drop_last_if",
        "recursive_if",
        "needs_any",
        "pass_if",
        "force_if",
    ] {
        let mut s = reader_base();
        let sub = s.readers[0].sub.get_mut("log").unwrap();
        match sub_field {
            "drop_first_if" => sub.drop_first_if.push(bad.clone()),
            "drop_last_if" => sub.drop_last_if.push(bad.clone()),
            "recursive_if" => sub.recursive_if.push(bad.clone()),
            "needs_any" => sub.needs_any.push(bad.clone()),
            "pass_if" => sub.pass_if.push(bad.clone()),
            "force_if" => sub.force_if.push(bad.clone()),
            _ => unreachable!(),
        }
        assert!(
            s.validate().is_err(),
            "readers.sub.{sub_field} 대괄호 검사 누락"
        );
    }
}

#[test]
fn reject_missing_program_and_missing_subcommand() {
    let mut p = base_safety();
    p.destructive[0].program = "hg".to_string();
    assert!(p.validate().is_err(), "없는 program 거부 실패");

    let mut p = base_safety();
    p.destructive[0].program = "git".to_string();
    p.destructive[0].subcommand = Some("rebase".to_string());
    assert!(
        p.validate().is_err(),
        "program.sub에 없는 subcommand 거부 실패"
    );
}

#[test]
fn reject_allow_on_fail_closed_verdicts() {
    let mut p = base_safety();
    p.limits.over_limit = Verdict::Allow;
    assert!(p.validate().is_err(), "over_limit = allow 거부 실패");

    let mut p = base_safety();
    p.uncertain.unbalanced_quote = Verdict::Allow;
    assert!(p.validate().is_err(), "unbalanced_quote = allow 거부 실패");

    let mut p = base_safety();
    p.uncertain.encoded_command = Verdict::Allow;
    assert!(p.validate().is_err(), "encoded_command = allow 거부 실패");

    let mut s = base_secrets();
    s.verdict = Verdict::Allow;
    assert!(s.validate().is_err(), "secrets.verdict = allow 거부 실패");
}

#[test]
fn reject_incomplete_walk_glob_samples() {
    // 1) names.exact 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| w != "id_dsa");
    assert!(
        s.validate().is_err(),
        "names.exact 항목이 빠진 walk 견본 거부 실패"
    );

    // 2) in_dir 이름 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| w != "auth.json");
    assert!(
        s.validate().is_err(),
        "in_dir 이름이 빠진 walk 견본 거부 실패"
    );

    // 3) paths.tail 끝 조각 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| w != "credentials");
    assert!(
        s.validate().is_err(),
        "paths.tail 끝 조각이 빠진 walk 견본 거부 실패"
    );

    // 4) names.prefix(.env.) 매칭 견본 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| !w.starts_with(".env."));
    assert!(
        s.validate().is_err(),
        "names.prefix 매칭 견본이 빠진 walk 거부 실패"
    );

    // 5) names.suffix(.pfx 및 점으로 시작하지 않는 .env) 매칭 견본 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| !w.ends_with(".pfx"));
    assert!(
        s.validate().is_err(),
        "names.suffix(.pfx) 매칭 견본이 빠진 walk 거부 실패"
    );

    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| w != "zq9.env");
    assert!(
        s.validate().is_err(),
        "names.suffix(.env) 매칭 견본이 빠진 walk 거부 실패"
    );

    // 6) names.backup_contains(.bak) 매칭 견본 누락
    let mut s = base_secrets();
    s.glob_samples.walk.retain(|w| !w.contains(".bak"));
    assert!(
        s.validate().is_err(),
        "names.backup_contains 매칭 견본이 빠진 walk 거부 실패"
    );
}

fn reader_index(policy: &SecretsPolicy, name: &str) -> usize {
    policy
        .readers
        .iter()
        .position(|r| r.names.iter().any(|n| n == name))
        .unwrap_or_else(|| panic!("readers에 {name}이 없음"))
}

#[test]
fn reject_overlapping_option_spellings() {
    // 줄임 표기가 받는 이름과 통째로 적은 이름이 겹친다
    let mut s = base_secrets();
    let i = reader_index(&s, "format-hex");
    s.readers[i].opts.insert("-pat".to_string(), ArgRole::Skip);
    assert!(s.validate().is_err(), "줄임 표기와 겹치는 옵션 거부 실패");

    // 대소문자만 다른 이름은 fold일 때만 겹친다
    let mut s = base_secrets();
    let i = reader_index(&s, "gc");
    assert!(s.readers[i].fold, "gc는 fold여야 함");
    s.readers[i]
        .opts
        .insert("-FILTER".to_string(), ArgRole::Name);
    assert!(s.validate().is_err(), "접으면 겹치는 옵션 거부 실패");
    s.readers[i].fold = false;
    assert!(s.validate().is_ok(), "fold가 아니면 대소문자가 다른 이름임");
}

#[test]
fn reject_overlapping_option_spellings_in_sub_and_attached_notation() {
    // 하위 명령의 표도 같은 검사를 받는다
    let mut s = base_secrets();
    let i = reader_index(&s, "git");
    let sub = s.readers[i].sub.values_mut().next().expect("git의 sub");
    sub.opts.insert("--zz[top]".to_string(), ArgRole::Name);
    sub.opts.insert("--zzt".to_string(), ArgRole::Skip);
    assert!(s.validate().is_err(), "sub.opts에서 겹치는 옵션 거부 실패");

    // "붙인 값만" 표기는 끝 글자를 뗀 이름이 같으면 겹친다
    for (tool, extra) in [
        ("findstr", "/c"),
        ("findstr", "/C:"),
        ("deno", "--env-file"),
    ] {
        let mut s = base_secrets();
        let i = reader_index(&s, tool);
        s.readers[i].opts.insert(extra.to_string(), ArgRole::Skip);
        assert!(s.validate().is_err(), "{tool}의 {extra} 겹침 거부 실패");
    }
}

#[test]
fn reject_empty_protection_lists() {
    let mut p = base_safety();
    p.prefixes.clear();
    assert!(p.validate().is_err(), "빈 prefixes 거부 실패");

    let mut p = base_safety();
    p.wrappers.clear();
    assert!(p.validate().is_err(), "빈 wrappers 거부 실패");

    let mut s = base_secrets();
    s.readers.clear();
    assert!(s.validate().is_err(), "빈 readers 거부 실패");

    let mut s = base_secrets();
    s.values.clear();
    assert!(s.validate().is_err(), "빈 values 거부 실패");

    let mut s = base_secrets();
    s.names.exact.clear();
    assert!(s.validate().is_err(), "빈 names.exact 거부 실패");
}

#[test]
fn reject_uppercase_program_names() {
    let mut p = base_safety();
    p.prefixes[0].names[0] = "Sudo".to_string();
    assert!(p.validate().is_err(), "대문자 prefix 이름 거부 실패");

    let mut p = base_safety();
    p.wrappers[0].names[0] = "Bash".to_string();
    assert!(p.validate().is_err(), "대문자 wrapper 이름 거부 실패");

    let mut p = base_safety();
    p.programs.get_mut("git").unwrap().names[0] = "Git".to_string();
    assert!(p.validate().is_err(), "대문자 program 이름 거부 실패");

    let mut s = base_secrets();
    let i = reader_index(&s, "gc");
    s.readers[i].names.push("Read-All".to_string());
    assert!(s.validate().is_err(), "대문자 reader 이름 거부 실패");
}

#[test]
fn reject_safe_suffix_that_frees_secret_names() {
    for bad in [".env", ".npmrc", ".local", "_rsa", "s"] {
        let mut s = base_secrets();
        s.safe_suffix.push(bad.to_string());
        assert!(
            s.validate().is_err(),
            "비밀 이름을 푸는 safe_suffix 거부 실패: {bad}"
        );
    }
}

#[test]
fn reject_payload_operand_with_conflicting_keys() {
    let i = base_safety()
        .wrappers
        .iter()
        .position(|w| w.payload_operand)
        .expect("payload_operand를 쓰는 래퍼");

    let breakers: [fn(&mut crate::WrapperSpec); 5] = [
        |w| w.payload_opt.clear(),
        |w| w.bundle = false,
        |w| w.slash = true,
        |w| w.rest = true,
        |w| w.bare_payload = true,
    ];
    for (n, breaker) in breakers.iter().enumerate() {
        let mut p = base_safety();
        breaker(&mut p.wrappers[i]);
        assert!(p.validate().is_err(), "payload_operand 조합 {n} 거부 실패");
    }
}

#[test]
fn reject_duplicate_reader_names_in_same_shell() {
    let mut s = base_secrets();
    let mut dup = s.readers[reader_index(&s, "cat")].clone();
    dup.names = vec!["cat".to_string()];
    s.readers.push(dup);
    assert!(s.validate().is_err(), "읽기 도구 이름 중복 거부 실패");

    // 셸이 서로 다르면 같은 이름을 쓸 수 있다
    let mut s = base_secrets();
    let mut dup = s.readers[reader_index(&s, ".")].clone();
    dup.shell = vec![Shell::Cmd];
    s.readers.push(dup);
    assert!(
        s.validate().is_ok(),
        "셸이 다른 같은 이름은 받아들여야 함: {:?}",
        s.validate()
    );
}
