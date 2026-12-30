use std::collections::BTreeSet;

use crate::{
    parse_layers, parse_safety_policy, parse_secrets_policy, ArgRole, Policy, ReaderKind,
    ReaderSpec, RuleVerdict, Shell, SubReaderSpec, TargetClass, ValueFilter, ValueKind, Verdict,
    LAYERS_JSON, SAFETY_POLICY_JSON, SECRETS_POLICY_JSON,
};

#[test]
fn embedded_jsons_parse_and_validate() {
    let layers = parse_layers(LAYERS_JSON).expect("layers.json 해석 실패");
    assert_eq!(layers.version, 1);
    let policy = Policy::from_embedded().expect("policy/*.json 해석 실패");
    assert_eq!(policy.safety.version, 1);
    assert_eq!(policy.secrets.version, 1);
}

#[test]
fn verdict_ordering() {
    assert!(Verdict::Allow < Verdict::Warn);
    assert!(Verdict::Warn < Verdict::Ask);
    assert!(Verdict::Ask < Verdict::Block);
    assert_eq!(RuleVerdict::Ask.fixed(), Some(Verdict::Ask));
    assert_eq!(RuleVerdict::ByTarget.fixed(), None);
}

#[test]
fn unknown_field_rejected_on_all_contracts() {
    parse_layers(LAYERS_JSON).expect("정본 layers.json 통과 확인");
    parse_safety_policy(SAFETY_POLICY_JSON).expect("정본 safety.json 통과 확인");
    parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json 통과 확인");

    let bad_layers = LAYERS_JSON.replacen('{', "{\"typo_key\": 1,", 1);
    assert!(parse_layers(&bad_layers)
        .unwrap_err()
        .to_string()
        .contains("unknown field"));

    let bad_safety = SAFETY_POLICY_JSON.replacen('{', "{\"typo_key\": 1,", 1);
    assert!(parse_safety_policy(&bad_safety)
        .unwrap_err()
        .to_string()
        .contains("unknown field"));

    let bad_secrets = SECRETS_POLICY_JSON.replacen('{', "{\"typo_key\": 1,", 1);
    assert!(parse_secrets_policy(&bad_secrets)
        .unwrap_err()
        .to_string()
        .contains("unknown field"));
}

#[test]
fn layers_crate_counts_and_references() {
    let layers = parse_layers(LAYERS_JSON).expect("layers.json 해석 실패");
    let l0_count = layers.crates.values().filter(|c| c.layer == 0).count();
    let l1_count = layers.crates.values().filter(|c| c.layer == 1).count();
    let l2_count = layers.domains.len();
    assert_eq!(l0_count, 1, "L0 크레이트는 1개여야 함");
    assert_eq!(l1_count, 4, "L1 크레이트는 4개여야 함");
    assert_eq!(l2_count, 11, "L2 도메인 크레이트는 11개여야 함");

    let bad_ref = LAYERS_JSON.replace(
        "\"clew-queue\":   [\"clew-signals\"]",
        "\"clew-queue\":   [\"clew-missing\"]",
    );
    assert_ne!(bad_ref, LAYERS_JSON);
    assert!(parse_layers(&bad_ref).is_err());
}

#[test]
fn unknown_enum_and_filter_names_rejected() {
    assert!(serde_json::from_str::<Verdict>("\"deny\"").is_err());
    assert!(serde_json::from_str::<Shell>("\"fish\"").is_err());
    assert!(serde_json::from_str::<ArgRole>("\"execute\"").is_err());
    assert!(serde_json::from_str::<ReaderKind>("\"delete\"").is_err());
    assert!(serde_json::from_str::<TargetClass>("\"parent\"").is_err());
    assert!(serde_json::from_str::<ValueKind>("\"unknown_kind\"").is_err());
    assert!(serde_json::from_str::<ValueFilter>("\"unknown_filter\"").is_err());
    assert!(serde_json::from_str::<ValueFilter>("\"needs_digit_within:0\"").is_err());
    assert!(serde_json::from_str::<ValueFilter>("\"needs_digit_within:abc\"").is_err());
}

#[test]
fn prose_only_keys_roundtrip() {
    let safety_with_all_keys = r#"{
        "version": 1,
        "default_mode": "warn",
        "limits": { "max_command_bytes": 65536, "max_depth": 16, "max_value_bytes": 4096, "over_limit": "block" },
        "uncertain": { "unbalanced_quote": "ask", "encoded_command": "ask", "dynamic_program": "allow" },
        "prefixes": [
            { "names": ["timeout"], "value_opts": ["-k"], "skip_operands": 1 }
        ],
        "wrappers": [
            { "names": ["bash"], "payload_opt": ["-c"], "value_opts": ["-o"], "bundle": true, "payload_operand": true, "shell": "posix" },
            { "names": ["powershell", "pwsh"], "payload_opt": ["-c", "-command"], "encoded_opt": ["-e[ncodedcommand]"], "bare_payload": true, "stop_if": ["-f[ile]"], "shell": "powershell" }
        ],
        "programs": {
            "git": {
                "names": ["git"], "bundle": true,
                "sub": { "push": { "value_opts": ["-o"] }, "clean": { "value_opts": ["-e"] } }
            }
        },
        "target_verdicts": {
            "root": "ask", "home": "ask", "workdir_self": "ask", "shallow": "ask", "dynamic_wide": "ask",
            "outside": "warn", "dynamic": "warn", "temp": "allow", "inside": "allow"
        },
        "destructive": [
            {
                "id": "git-push-plus", "program": "git", "subcommand": "push",
                "operand_prefix": "+", "verdict": "ask", "message": "강제 참조 갱신입니다."
            },
            {
                "id": "git-clean-force", "program": "git", "subcommand": "clean",
                "flags_all": [["-f", "--f[orce]"]], "flags_none": ["-n", "--d[ry-run]"],
                "verdict": "ask", "message": "추적하지 않는 파일을 지웁니다."
            }
        ]
    }"#;
    let parsed_safety =
        parse_safety_policy(safety_with_all_keys).expect("본문 키 포함 safety 해석 실패");
    assert_eq!(parsed_safety.destructive.len(), 2);
    assert!(parsed_safety.wrappers[0].payload_operand);
    assert!(parsed_safety.wrappers[1].bare_payload);
    assert_eq!(parsed_safety.wrappers[1].stop_if, vec!["-f[ile]"]);

    let bad_sub_operand = safety_with_all_keys.replace(
        r#""push": { "value_opts": ["-o"] }"#,
        r#""push": { "value_opts": ["-o"], "operand_opts": ["-p"] }"#,
    );
    assert!(
        parse_safety_policy(&bad_sub_operand).is_err(),
        "SubProgramSpec.operand_opts는 제거되어 거부되어야 함"
    );

    let secrets_with_all_keys = r#"{
        "version": 1,
        "verdict": "block",
        "names": {
            "exact": [".env"], "prefix": [".env."], "suffix": [".key"],
            "suffix_not": ["process.env"], "backup_contains": [".bak"]
        },
        "safe_suffix": [".example"],
        "paths": { "tail": [".aws/credentials"], "inside": [".clew/backup"], "dirs": [".aws"] },
        "in_dir": [{ "name": "auth.json", "bare": true, "dirs": [{ "exact": ".pi" }, { "contains": "codex" }] }],
        "glob_samples": { "secret": [".env"], "plain": ["a"], "walk": [".env", ".env.local", ".env.bak", "zq9.key", "credentials", "auth.json"] },
        "readers": [
            {
                "names": ["grep"], "kind": "search", "simple": true, "first": "pattern", "rest": "dir_read",
                "opts": { "-e": "pattern", "-f": "read", "--exclude": "name", "-m": "skip" },
                "drop_first_if": ["-e", "-f"], "recursive_if": ["-r"]
            },
            {
                "names": ["cp"], "kind": "copy", "fold": true, "first_only": true, "rest": "read", "last": "write_dest",
                "drop_last_if": ["-t", "--target-directory"]
            },
            {
                "names": ["dd"], "key_value": { "if": "read", "of": "write_dest" }, "rest": "skip"
            },
            {
                "names": ["findstr"], "slash": true, "first": "pattern",
                "opts": { "/c:": "pattern", "/g:": "read" }, "drop_first_if": ["/c:", "/g:"]
            },
            {
                "names": ["deno"], "kind": "interpreter", "opts": { "--env-file=": "name" }
            },
            {
                "names": ["curl"], "kind": "upload", "rest": "url", "default_opt": "at_read",
                "opts": { "-T": "read", "-o": "write_dest" }
            },
            {
                "names": ["git"],
                "sub": {
                    "diff": { "rest": "read", "pass_if": ["--stat"], "force_if": ["-p", "--patch"] },
                    "log": { "rest": "read", "needs_any": ["-p", "--patch"] }
                }
            }
        ],
        "forbidden_in_repo": { "names": ["cap_sid"], "contains": [".bak"], "paths": [".claude/settings.local.json"], "dirs": [".clew/backup"] },
        "values": [
            {
                "id": "email-rule",
                "kind": "email",
                "pattern": "[A-Za-z0-9._%+-]+@(?:[A-Za-z0-9-]+\\.)+[A-Za-z]{2,}",
                "flags": "",
                "before_not": "[A-Za-z0-9._%+-]",
                "after_not": "",
                "filters": ["safe_domain", "safe_local", "noise", "matmul", "needs_digit_within:200"]
            }
        ]
    }"#;
    let parsed_secrets =
        parse_secrets_policy(secrets_with_all_keys).expect("본문 키 포함 secrets 해석 실패");
    assert_eq!(parsed_secrets.readers.len(), 7);
    assert!(parsed_secrets.readers[1].fold && parsed_secrets.readers[1].first_only);
    assert_eq!(parsed_secrets.readers[0].opts["--exclude"], ArgRole::Name);
    assert_eq!(parsed_secrets.values.len(), 1);
    assert_eq!(
        parsed_secrets.values[0].filters[4],
        ValueFilter::NeedsDigitWithin(200)
    );
}

#[test]
fn duplicate_rule_ids_rejected() {
    Policy::from_embedded().expect("정본 정책 id 중복 없음 확인");

    let dup_safety = r#"{
        "version": 1,
        "default_mode": "warn",
        "limits": { "max_command_bytes": 65536, "max_depth": 16, "max_value_bytes": 4096, "over_limit": "block" },
        "uncertain": { "unbalanced_quote": "ask", "encoded_command": "ask", "dynamic_program": "allow" },
        "prefixes": [{ "names": ["sudo"] }],
        "wrappers": [{ "names": ["bash"], "payload_opt": ["-c"] }],
        "programs": { "git": { "names": ["git"] } },
        "target_verdicts": {
            "root": "ask", "home": "ask", "workdir_self": "ask", "shallow": "ask", "dynamic_wide": "ask",
            "outside": "warn", "dynamic": "warn", "temp": "allow", "inside": "allow"
        },
        "destructive": [
            { "id": "dup-id", "program": "git", "flags_all": [["-f"]], "verdict": "ask", "message": "첫째" },
            { "id": "dup-id", "program": "git", "flags_all": [["--force"]], "verdict": "ask", "message": "둘째" }
        ]
    }"#;
    assert_duplicate_id(parse_safety_policy(dup_safety).map(|_| ()));

    let dup_secrets = r#"{
        "version": 1,
        "verdict": "block",
        "names": { "exact": [".env"], "prefix": [], "suffix": [], "suffix_not": [], "backup_contains": [] },
        "safe_suffix": [],
        "paths": { "tail": [], "inside": [], "dirs": [] },
        "in_dir": [],
        "glob_samples": { "secret": [], "plain": [], "walk": [".env"] },
        "readers": [{ "names": ["cat"] }],
        "forbidden_in_repo": { "names": [], "contains": [], "paths": [], "dirs": [] },
        "values": [
            { "id": "val-dup", "kind": "token", "pattern": "[A-Za-z0-9]{10,}" },
            { "id": "val-dup", "kind": "token", "pattern": "[A-Za-z0-9]{12,}" }
        ]
    }"#;
    assert_duplicate_id(parse_secrets_policy(dup_secrets).map(|_| ()));

    let cross_secrets = r#"{
        "version": 1,
        "verdict": "block",
        "names": { "exact": [".env"], "prefix": [], "suffix": [], "suffix_not": [], "backup_contains": [] },
        "safe_suffix": [],
        "paths": { "tail": [], "inside": [], "dirs": [] },
        "in_dir": [],
        "glob_samples": { "secret": [], "plain": [], "walk": [".env"] },
        "readers": [{ "names": ["cat"] }],
        "forbidden_in_repo": { "names": [], "contains": [], "paths": [], "dirs": [] },
        "values": [
            { "id": "git-reset-hard", "kind": "token", "pattern": "[A-Za-z0-9]{10,}" }
        ]
    }"#;
    parse_secrets_policy(cross_secrets).expect("따로 보면 올바른 secrets");
    assert_duplicate_id(Policy::from_json_strs(SAFETY_POLICY_JSON, cross_secrets).map(|_| ()));
}

/// 다른 까닭으로 거부된 것을 "중복을 잡았다"로 잘못 세지 않게 오류 글까지 본다.
fn assert_duplicate_id(result: Result<(), crate::ContractError>) {
    let err = result.expect_err("규칙 id 중복 거부 실패").to_string();
    assert!(err.contains("중복"), "중복이 아닌 까닭으로 거부됨: {err}");
}

#[test]
fn non_portable_value_regex_rejected() {
    for bad_pat in [
        "(?<!a)bc",
        "ab(?=c)",
        "(?<name>abc)",
        "(abc)\\1",
        "\\p{L}+",
        "\\bword\\b",
        "\\d+",
        "\\w+",
        "\\s+",
    ] {
        assert!(
            crate::validate_portable_regex(bad_pat).is_err(),
            "비이식성 패턴이 통과함: {bad_pat}"
        );
    }
}

#[test]
fn legacy_rust_read_and_link_verbs_all_present_in_readers() {
    let secrets = parse_secrets_policy(SECRETS_POLICY_JSON).expect("정본 secrets.json 해석 실패");
    let reader_names: BTreeSet<&str> = secrets
        .readers
        .iter()
        .flat_map(|r| r.names.iter().map(String::as_str))
        .collect();
    // 옛 clew_guard.rs is_read_verb 78종 + is_link_verb 5종 + git / xargs
    let legacy_verbs: Vec<&str> = "\
        cat tac rev paste hexdump format-hex certutil findstr curl wget scp sftp rsync perl ruby \
        php deno bun type gc get-content head tail less more bat select-string sls grep egrep \
        fgrep rg slice awk gawk mawk sed cut tr sort uniq nl wc diff sdiff diff3 jq fold cp copy \
        copy-item cpi base64 base32 basenc xxd od strings dd shuf column pr expand unexpand fmt \
        comm join iconv split csplit zcat tar python python3 py node powershell pwsh \
        ln mklink fsutil new-item ni git xargs"
        .split_whitespace()
        .collect();
    for &verb in &legacy_verbs {
        assert!(
            reader_names.contains(verb),
            "옛 가드의 읽기/링크 도구 '{verb}'가 secrets.json readers에 빠짐"
        );
    }
    // 이름만 있고 모든 자리가 통과 역할이면 표에 없는 것과 같다. `tr`은 파일을 받지 않는다.
    for &verb in legacy_verbs.iter().filter(|&&v| v != "tr") {
        assert!(
            secrets
                .readers
                .iter()
                .filter(|r| r.names.iter().any(|n| n == verb))
                .any(reads_somewhere),
            "'{verb}'에 파일을 읽는 자리가 하나도 없음"
        );
    }
    assert_eq!(
        secrets.glob_samples.secret.len(),
        11,
        "SEC_SAMP 11개여야 함"
    );
    assert_eq!(
        secrets.glob_samples.plain.len(),
        18,
        "NORM_SAMP 18개여야 함"
    );
    assert_eq!(secrets.glob_samples.walk.len(), 23, "walk SAMP 23개여야 함");
}

fn reads_somewhere(reader: &ReaderSpec) -> bool {
    let reads = |role: &ArgRole| {
        matches!(
            role,
            ArgRole::Read | ArgRole::DirRead | ArgRole::LinkSrc | ArgRole::AtRead | ArgRole::Url
        )
    };
    fn sub_reads(sub: &SubReaderSpec, reads: &dyn Fn(&ArgRole) -> bool) -> bool {
        reads(&sub.first.unwrap_or(ArgRole::Read)) || sub.sub.values().any(|s| sub_reads(s, reads))
    }
    reads(&reader.first.unwrap_or(ArgRole::Read))
        || reads(&reader.rest.unwrap_or(ArgRole::Read))
        || reader.opts.values().any(reads)
        || reader.key_value.values().any(reads)
        || reader.sub.values().any(|s| sub_reads(s, &reads))
}
