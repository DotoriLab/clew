#![forbid(unsafe_code)]
//! 계약 말뭉치(`safety_corpus.json`)와 엔진 추가 사례(`engine_extra.json`) 전수 검증.

use std::collections::BTreeSet;

use clew_security::{
    check_argv, check_command, scan_secrets, secret_path, Context, Decision, Shell, ValueKind,
    Verdict, WalkRequest,
};
use serde::Deserialize;

const SAFETY_CORPUS_JSON: &str = include_str!("../../../tests/contract/safety_corpus.json");
const ENGINE_EXTRA_JSON: &str = include_str!("../../../tests/contract/engine_extra.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusFile {
    version: u32,
    context: CorpusContext,
    #[serde(default)]
    commands: Vec<CommandCase>,
    #[serde(default)]
    argv: Vec<ArgvCase>,
    #[serde(default)]
    paths: Vec<PathCase>,
    #[serde(default)]
    values: Vec<ValueCase>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusContext {
    cwd: Option<String>,
    workspace: Option<String>,
    home: Option<String>,
    temp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusWalk {
    dir: String,
    recursive: bool,
    #[serde(default)]
    include: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

impl From<CorpusWalk> for WalkRequest {
    fn from(w: CorpusWalk) -> Self {
        Self {
            dir: w.dir,
            recursive: w.recursive,
            include: w.include,
            exclude: w.exclude,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandCase {
    id: String,
    shell: Shell,
    command: String,
    expect: Verdict,
    #[serde(default)]
    rule: Option<String>,
    #[serde(default)]
    walks: Vec<CorpusWalk>,
    #[serde(default)]
    context: Option<CorpusContext>,
    #[serde(default)]
    #[allow(dead_code)]
    tags: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArgvCase {
    id: String,
    #[serde(default)]
    shell: Option<Shell>,
    argv: Vec<String>,
    expect: Verdict,
    #[serde(default)]
    rule: Option<String>,
    #[serde(default)]
    walks: Vec<CorpusWalk>,
    #[serde(default)]
    context: Option<CorpusContext>,
    #[serde(default)]
    #[allow(dead_code)]
    tags: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PathCase {
    id: String,
    path: String,
    secret: bool,
    #[serde(default)]
    #[allow(dead_code)]
    repo_forbidden: Option<bool>,
    #[serde(default)]
    #[allow(dead_code)]
    tags: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ValueCase {
    id: String,
    parts: Vec<String>,
    kind: ValueKind,
    hit: bool,
    #[serde(default)]
    #[allow(dead_code)]
    tags: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

fn build_context<'a>(
    shell: Shell,
    default_ctx: &'a CorpusContext,
    override_ctx: Option<&'a CorpusContext>,
) -> Context<'a> {
    if let Some(ov) = override_ctx {
        Context {
            shell,
            cwd: ov.cwd.as_deref(),
            workspace: ov.workspace.as_deref(),
            home: ov.home.as_deref(),
            temp: ov.temp.as_deref(),
        }
    } else {
        Context {
            shell,
            cwd: default_ctx.cwd.as_deref(),
            workspace: default_ctx.workspace.as_deref(),
            home: default_ctx.home.as_deref(),
            temp: default_ctx.temp.as_deref(),
        }
    }
}

struct DecisionExpect<'a> {
    verdict: Verdict,
    rule: Option<&'a str>,
    walks: &'a [WalkRequest],
}

fn verify_decision(
    label: &str,
    id: &str,
    input_desc: &str,
    exp: &DecisionExpect<'_>,
    actual: &Decision,
    failures: &mut Vec<String>,
) {
    let verdict_ok = actual.verdict == exp.verdict;
    let rule_ok = match exp.rule {
        None => actual.verdict == Verdict::Allow && actual.findings.is_empty(),
        Some(exp_r) => actual
            .findings
            .iter()
            .filter(|f| f.verdict == actual.verdict)
            .any(|f| f.rule == exp_r),
    };
    let walks_ok = actual.walks == exp.walks;

    if !verdict_ok || !rule_ok || !walks_ok {
        let actual_rules: Vec<(&str, Verdict)> = actual
            .findings
            .iter()
            .map(|f| (f.rule, f.verdict))
            .collect();
        failures.push(format!(
            "[{label}:{id}] input={input_desc}\n  expect: verdict={:?}, rule={:?}, walks={:?}\n  actual: verdict={:?}, rules={actual_rules:?}, walks={:?}",
            exp.verdict, exp.rule, exp.walks, actual.verdict, actual.walks
        ));
    }
}

fn check_case_id(
    label: &str,
    id: &str,
    require_x_prefix: bool,
    seen_ids: &mut BTreeSet<String>,
    failures: &mut Vec<String>,
) {
    if require_x_prefix && !id.starts_with("x-") {
        failures.push(format!(
            "[{label}:{id}] engine_extra id는 'x-'로 시작해야 함"
        ));
    }
    if !seen_ids.insert(id.to_string()) {
        failures.push(format!("[{label}:{id}] 중복된 사례 id"));
    }
}

fn run_corpus_file(
    label: &str,
    raw_json: &str,
    seen_ids: &mut BTreeSet<String>,
    require_x_prefix: bool,
    failures: &mut Vec<String>,
) {
    let corpus: CorpusFile = serde_json::from_str(raw_json)
        .unwrap_or_else(|e| panic!("{label} JSON 구문 또는 스키마 오류: {e}"));
    assert_eq!(corpus.version, 1, "{label} version은 1이어야 함");

    for c in &corpus.commands {
        check_case_id(label, &c.id, require_x_prefix, seen_ids, failures);
        let ctx = build_context(c.shell, &corpus.context, c.context.as_ref());
        let actual = check_command(&c.command, &ctx);
        let exp_walks: Vec<WalkRequest> = c.walks.iter().cloned().map(WalkRequest::from).collect();
        verify_decision(
            label,
            &c.id,
            &format!("{:?} {:?}", c.shell, c.command),
            &DecisionExpect {
                verdict: c.expect,
                rule: c.rule.as_deref(),
                walks: &exp_walks,
            },
            &actual,
            failures,
        );
    }

    for a in &corpus.argv {
        check_case_id(label, &a.id, require_x_prefix, seen_ids, failures);
        let shell = a.shell.unwrap_or(Shell::Posix);
        let ctx = build_context(shell, &corpus.context, a.context.as_ref());
        let refs: Vec<&str> = a.argv.iter().map(String::as_str).collect();
        let actual = check_argv(&refs, &ctx);
        let exp_walks: Vec<WalkRequest> = a.walks.iter().cloned().map(WalkRequest::from).collect();
        verify_decision(
            label,
            &a.id,
            &format!("argv={:?}", a.argv),
            &DecisionExpect {
                verdict: a.expect,
                rule: a.rule.as_deref(),
                walks: &exp_walks,
            },
            &actual,
            failures,
        );
    }

    for p in &corpus.paths {
        check_case_id(label, &p.id, require_x_prefix, seen_ids, failures);
        let got = secret_path(&p.path);
        let is_secret = got.is_some();
        if is_secret != p.secret || (is_secret && got != Some("secret-read")) {
            failures.push(format!(
                "[{label}:{}] path={:?} expect_secret={} actual={got:?}",
                p.id, p.path, p.secret
            ));
        }
    }

    for v in &corpus.values {
        check_case_id(label, &v.id, require_x_prefix, seen_ids, failures);
        let text = v.parts.concat();
        let hits = scan_secrets(&text, &[]);
        let matched = hits.iter().any(|h| h.kind == v.kind);
        if matched != v.hit {
            failures.push(format!(
                "[{label}:{}] value kind={:?} expect_hit={} actual_hits={hits:?}",
                v.id, v.kind, v.hit
            ));
        }
    }
}

#[test]
fn safety_corpus_and_engine_extra_all_match() {
    let mut seen_ids = BTreeSet::new();
    let mut failures = Vec::new();

    run_corpus_file(
        "safety_corpus",
        SAFETY_CORPUS_JSON,
        &mut seen_ids,
        false,
        &mut failures,
    );
    run_corpus_file(
        "engine_extra",
        ENGINE_EXTRA_JSON,
        &mut seen_ids,
        true,
        &mut failures,
    );

    if !failures.is_empty() {
        panic!(
            "말뭉치 불일치 총 {}건:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[test]
fn corpus_schema_rejects_unknown_keys() {
    let bad = r#"{
        "version": 1,
        "context": { "cwd": "D:/w/proj" },
        "unknown_top_key": true
    }"#;
    assert!(serde_json::from_str::<CorpusFile>(bad).is_err());
}
