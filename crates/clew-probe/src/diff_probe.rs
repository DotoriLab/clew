//! 0-토큰 결정론적 git diff 사전 위험 센서 (`clew/core/diff_probe.py` 대응, V4-09).
//! 비밀값·개인정보 탐지는 `clew_security::scan_secrets`를 부른다.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use clew_contracts::ValueKind;
use clew_platform::{resolve_in_path, run_process, ProcessSpec};
use clew_security::scan_secrets;
use regex::Regex;

pub const MAX_DIFF_BYTES: usize = 512 * 1024;
pub const LARGE_DELETE_LINES: usize = 100;
const GIT_DIFF_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffReport {
    pub tier: &'static str,
    pub files: usize,
    pub added: usize,
    pub deleted: usize,
    pub secrets: Vec<String>,
    pub test_weakening: Vec<String>,
    pub swallowed_errors: Vec<String>,
    pub large_deletions: Vec<String>,
    pub truncated: bool,
}

fn hunk_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^@@ -\S+ \+(\d+)").expect("hunk regex"))
}

fn skip_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"@(?:unittest|pytest\.mark)\.skip|\bpytest\.skip\s*\(").expect("skip regex")
    })
}

fn assert_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\bassert(?:Equal|True|False|In|NotIn|Raises|Less|Greater)?\b")
            .expect("assert regex")
    })
}

fn except_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\s*except(?:\s+Exception)?\s*:\s*(?:#.*)?$").expect("except regex")
    })
}

fn pass_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*pass\s*(?:#.*)?$").expect("pass regex"))
}

fn is_test_file_path(cur_file: &str) -> bool {
    let basename = cur_file.rsplit('/').next().unwrap_or(cur_file);
    cur_file.starts_with("tests/") || cur_file.contains("/tests/") || basename.starts_with("test_")
}

fn is_guard_value_kind(kind: ValueKind) -> bool {
    matches!(
        kind,
        ValueKind::Email
            | ValueKind::Token
            | ValueKind::PrivateKey
            | ValueKind::SecretAssign
            | ValueKind::HomePath
            | ValueKind::Username
    )
}

/// 통합 diff 문자열을 순수 계산으로 분석해 위험 등급(`T0`/`T1`/`T2`)과 발견 목록을 돌려준다 (`diff_probe.py:analyze_diff`).
pub fn analyze_diff(diff_text: &str, truncated: bool) -> DiffReport {
    let mut cur_file = String::new();
    let mut line_no: usize = 0;
    let mut in_hunk = false;
    let mut prev_added_except = false;

    let mut files_seen: BTreeSet<String> = BTreeSet::new();
    let mut total_add: usize = 0;
    let mut total_del: usize = 0;
    let mut del_per_file: BTreeMap<String, usize> = BTreeMap::new();
    let mut assert_delta: BTreeMap<String, isize> = BTreeMap::new();

    let mut secrets = Vec::new();
    let mut weakening = Vec::new();
    let mut swallowed = Vec::new();

    for raw in diff_text.lines() {
        if raw.starts_with("diff --git ") {
            in_hunk = false;
            prev_added_except = false;
            continue;
        }
        if let Some(after) = raw.strip_prefix("+++ b/") {
            cur_file = after.trim_end_matches('\t').to_string();
            files_seen.insert(cur_file.clone());
            continue;
        }
        if raw.starts_with("@@") {
            line_no = hunk_re()
                .captures(raw)
                .and_then(|c| c.get(1)?.as_str().parse::<usize>().ok())
                .unwrap_or(1);
            in_hunk = true;
            prev_added_except = false;
            continue;
        }
        if !in_hunk {
            continue;
        }

        let is_test = is_test_file_path(&cur_file);
        if let Some(content) = raw.strip_prefix('+').filter(|_| !raw.starts_with("+++")) {
            total_add += 1;
            for hit in scan_secrets(content, &[]) {
                if is_guard_value_kind(hit.kind) {
                    secrets.push(format!(
                        "{cur_file}:{line_no}: Finding(line={}, kind='{}')",
                        hit.line,
                        hit.kind.korean_label()
                    ));
                }
            }
            if is_test && skip_re().is_match(content) {
                weakening.push(format!("{cur_file}:{line_no}: 테스트 skip 추가"));
            }
            if is_test && assert_re().is_match(content) {
                *assert_delta.entry(cur_file.clone()).or_insert(0) += 1;
            }
            if prev_added_except && pass_re().is_match(content) {
                swallowed.push(format!("{cur_file}:{line_no}: 광범위 except: pass"));
            }
            prev_added_except = except_re().is_match(content);
            line_no += 1;
        } else if let Some(content) = raw.strip_prefix('-').filter(|_| !raw.starts_with("---")) {
            total_del += 1;
            *del_per_file.entry(cur_file.clone()).or_insert(0) += 1;
            if is_test && assert_re().is_match(content) {
                *assert_delta.entry(cur_file.clone()).or_insert(0) -= 1;
            }
            prev_added_except = false;
        } else {
            prev_added_except = false;
            line_no += 1;
        }
    }

    for (path, delta) in &assert_delta {
        if *delta < 0 {
            weakening.push(format!("{path}: assertion 순감소 ({delta})"));
        }
    }

    let large_deletions: Vec<String> = del_per_file
        .into_iter()
        .filter(|(_, n)| *n >= LARGE_DELETE_LINES)
        .map(|(p, n)| format!("{p}: -{n}줄"))
        .collect();

    let tier = if !secrets.is_empty() || !weakening.is_empty() {
        "T2"
    } else if !swallowed.is_empty() || !large_deletions.is_empty() || truncated {
        "T1"
    } else {
        "T0"
    };

    DiffReport {
        tier,
        files: files_seen.len(),
        added: total_add,
        deleted: total_del,
        secrets,
        test_weakening: weakening,
        swallowed_errors: swallowed,
        large_deletions,
        truncated,
    }
}

/// `cwd`에서 `git diff`를 절대 경로 `git`으로 실행하고 최대 512KB까지 읽어 `(diff_text, truncated)`를 돌려준다 (`diff_probe.py:run_git_diff`).
pub fn run_git_diff(
    cwd: &Path,
    staged: bool,
    base: Option<&str>,
) -> Result<(String, bool), String> {
    let git_exe =
        resolve_in_path("git").ok_or_else(|| "PATH에서 git 실행 파일을 찾지 못했다".to_string())?;
    let mut spec = ProcessSpec::new(git_exe);
    spec.args = vec![
        OsString::from("-c"),
        OsString::from("core.quotepath=false"),
        OsString::from("diff"),
        OsString::from("--no-ext-diff"),
        OsString::from("--no-textconv"),
        OsString::from("-U1"),
    ];
    if staged {
        spec.args.push(OsString::from("--cached"));
    } else if let Some(b) = base.filter(|s| !s.is_empty()) {
        spec.args.push(OsString::from(format!("{b}...HEAD")));
    }
    spec.cwd = Some(cwd.to_path_buf());
    spec.timeout = GIT_DIFF_TIMEOUT;
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];

    let out = run_process(&spec).map_err(|e| e.to_string())?;
    if !out.success() {
        let err_txt = out.stderr_utf8_lossy();
        let trimmed = err_txt.trim();
        if !trimmed.is_empty() {
            return Err(trimmed.to_string());
        }
        let code = out.exit_code.unwrap_or(1);
        return Err(format!("git diff 실패 (exit {code})"));
    }

    let truncated = out.stdout.len() > MAX_DIFF_BYTES;
    let slice = &out.stdout[..out.stdout.len().min(MAX_DIFF_BYTES)];
    let text = String::from_utf8_lossy(slice).into_owned();
    Ok((text, truncated))
}

/// `DiffReport`를 사람이 읽는 요약 보고 문자열로 포맷한다 (`diff_probe.py:format_report`).
pub fn format_report(rep: &DiffReport) -> String {
    if rep.tier == "T0" {
        return format!(
            "PASS (T0) · 파일 {}개 (+{} / -{})\n- 비밀값·테스트 훼손·광범위 except:pass·대량 삭제 없음\n- 출하 진행 가능",
            rep.files, rep.added, rep.deleted
        );
    }
    let mut lines = vec![format!(
        "주의 ({}) · 파일 {}개 (+{} / -{})",
        rep.tier, rep.files, rep.added, rep.deleted
    )];
    if rep.truncated {
        lines.push("- [불완전] diff가 512KB를 넘어 앞부분만 검사했다".to_string());
    }
    for (label, bucket) in [
        ("비밀값/개인정보", &rep.secrets),
        ("테스트 훼손", &rep.test_weakening),
        ("오류 삼킴", &rep.swallowed_errors),
        ("대량 삭제", &rep.large_deletions),
    ] {
        for item in bucket.iter().take(10) {
            lines.push(format!("- [{label}] {item}"));
        }
        if bucket.len() > 10 {
            lines.push(format!("- [{label}] 외 {}건", bucket.len() - 10));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_clean_and_risky_diffs_with_exact_tier_and_labels() {
        let clean = "diff --git a/clew/a.py b/clew/a.py\n+++ b/clew/a.py\n@@ -1,2 +1,3 @@\n x = 1\n+y = 2\n";
        let rep0 = analyze_diff(clean, false);
        assert_eq!(rep0.tier, "T0");
        assert!(format_report(&rep0).starts_with("PASS (T0)"));

        let risky = concat!(
            "diff --git a/tests/test_demo.py b/tests/test_demo.py\n",
            "+++ b/tests/test_demo.py\n",
            "@@ -1,4 +1,4 @@\n",
            "+@unittest.skip('later')\n",
            "-self.assertEqual(1, 1)\n",
            "diff --git a/clew/b.py b/clew/b.py\n",
            "+++ b/clew/b.py\n",
            "@@ -1,2 +1,4 @@\n",
            "+except Exception:\n",
            "+    pass\n",
        );
        let rep2 = analyze_diff(risky, false);
        assert_eq!(rep2.tier, "T2");
        assert!(rep2.test_weakening.iter().any(|s| s.contains("skip")));
        assert!(rep2
            .test_weakening
            .iter()
            .any(|s| s.contains("assertion 순감소 (-1)")));
        assert_eq!(rep2.swallowed_errors.len(), 1);
    }
}
