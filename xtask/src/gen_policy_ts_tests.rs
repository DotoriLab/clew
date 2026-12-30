use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use clew_contracts::{parse_secrets_policy, SECRETS_POLICY_JSON};

use super::{render_secret_rules_ts, run_in_root, simple_read_verbs, TARGET_REL_PATHS};

const LEGACY_TS_READ_VERBS: &[&str] = &[
    "cat",
    "type",
    "gc",
    "get-content",
    "head",
    "tail",
    "less",
    "more",
    "bat",
    "select-string",
    "grep",
    "rg",
    "base64",
    "xxd",
    "od",
    "strings",
    "slice",
];

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "clew_gen_policy_ts_{tag}_{}_{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("임시 시험 폴더 생성 실패");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn preserves_all_legacy_ts_read_verbs_and_excludes_role_sensitive_tools() {
    let policy = parse_secrets_policy(SECRETS_POLICY_JSON).expect("내장 secrets.json 해석 실패");
    let verbs: BTreeSet<String> = simple_read_verbs(&policy).into_iter().collect();

    for &legacy in LEGACY_TS_READ_VERBS {
        assert!(
            verbs.contains(legacy),
            "기존 TS 읽기 동사가 simple 목록에서 빠짐: {legacy}"
        );
    }
    for &role_tool in &["cp", "copy", "mv", "move", "tar", "dd", "ln", "mklink"] {
        assert!(
            !verbs.contains(role_tool),
            "인자 역할 구별이 필요한 도구가 simple 목록에 들어감: {role_tool}"
        );
    }

    let rendered = render_secret_rules_ts(&policy);
    let read_line = rendered
        .lines()
        .find(|l| l.starts_with("const READ_VERB = "))
        .expect("READ_VERB 상수 줄 없음");
    let alternatives = |line: &str| -> BTreeSet<String> {
        line.split(['(', ')', '|'])
            .map(|s| s.replace('\\', ""))
            .collect()
    };
    let anywhere = alternatives(read_line);
    for &legacy in LEGACY_TS_READ_VERBS {
        assert!(
            anywhere.contains(legacy),
            "생성된 READ_VERB 정규식에서 기존 동사가 빠짐: {legacy}"
        );
    }

    // 보통 낱말로도 쓰이는 동사는 줄 어디서든 찾으면 안 된다 (`gh pr create`, `cargo fmt`).
    let first_line = rendered
        .lines()
        .find(|l| l.starts_with("const FIRST_READ_VERB = "))
        .expect("FIRST_READ_VERB 상수 줄 없음");
    let first = alternatives(first_line);
    for verb in ["pr", "sort", "fmt", "join", "column", "expand"] {
        assert!(
            !anywhere.contains(verb),
            "줄 어디서든 찾는 동사에 들어감: {verb}"
        );
        assert!(first.contains(verb), "첫 낱말 동사에서 빠짐: {verb}");
    }
}

#[test]
fn writes_lf_byte_identical_files_and_check_ignores_crlf_and_catches_drift() {
    let tmp = TempDirGuard::new("sync");
    run_in_root(&tmp.0, false).expect("임시 폴더 TS 생성 실패");

    let first_path = tmp.0.join(TARGET_REL_PATHS[0]);
    let second_path = tmp.0.join(TARGET_REL_PATHS[1]);
    let first_bytes = fs::read(&first_path).expect("첫째 파일 읽기 실패");
    let second_bytes = fs::read(&second_path).expect("둘째 파일 읽기 실패");

    assert_eq!(first_bytes, second_bytes, "두 생성 파일의 바이트가 다름");
    assert!(
        !first_bytes.contains(&b'\r'),
        "생성 파일에 CR(\\r)이 섞이면 안 됨"
    );

    let text = String::from_utf8(first_bytes).expect("UTF-8 아님");
    assert!(
        text.starts_with("// 생성물이다. `cargo xtask gen-policy-ts`로 다시 만든다.\n"),
        "첫 줄 생성물 주석 누락"
    );

    run_in_root(&tmp.0, true).expect("생성 직후 --check가 실패함");

    let crlf_text = text.replace('\n', "\r\n");
    fs::write(&second_path, crlf_text.as_bytes()).expect("CRLF 덮어쓰기 실패");
    run_in_root(&tmp.0, true).expect("--check가 CRLF 차이를 무시하지 못함");

    let drifted = text.replacen("\\.npmrc|", "", 1);
    assert_ne!(drifted, text, "드리프트 변형이 적용되지 않음");
    fs::write(&first_path, drifted.as_bytes()).expect("드리프트 파일 쓰기 실패");
    let err = run_in_root(&tmp.0, true).expect_err("이름 하나가 빠졌는데 --check가 통과함");
    assert!(
        err.contains(TARGET_REL_PATHS[0]),
        "오류 메시지에 어긋난 파일 경로가 없음: {err}"
    );
}
