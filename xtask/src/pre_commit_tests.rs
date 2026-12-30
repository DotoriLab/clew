use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use clew_contracts::ValueKind;
use clew_platform::{resolve_in_path, run_process, ProcessSpec};

use super::{
    added_lines, collect_findings_in_dir, collect_findings_in_dir_with_cap, decode_bytes,
    is_guard_value_kind, parse_args, parse_hunk_new_start, run_in_dir_with_cap, PreCommitMode,
    RepoFinding, DIFF_TRUNCATED_ERR, FORBIDDEN_LABEL,
};

static NEXT_REPO_ID: AtomicUsize = AtomicUsize::new(1);

struct TempGitRepo {
    base: PathBuf,
    repo: PathBuf,
    git_exe: PathBuf,
}

impl TempGitRepo {
    fn new(tag: &str) -> Self {
        let id = NEXT_REPO_ID.fetch_add(1, Ordering::Relaxed);
        let base = env::temp_dir().join(format!(
            "clew-xtask-precommit-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        fs::create_dir_all(&repo).unwrap();
        let git_exe = resolve_in_path("git").expect("git in PATH");
        let helper = Self {
            base,
            repo,
            git_exe,
        };
        helper.git(&["init", "-q"]);
        helper.git(&["config", "user.name", "t"]);
        helper.git(&["config", "user.email", "noreply@example.invalid"]);
        helper.git(&["config", "core.autocrlf", "false"]);
        helper.git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        helper
    }

    fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let null_cfg = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let mut spec = ProcessSpec::new(self.git_exe.clone());
        spec.cwd = Some(dir.to_path_buf());
        spec.timeout = Duration::from_secs(15);
        spec.remove_env_prefixes = vec!["GIT_".to_string()];
        spec.set_envs = vec![
            (
                OsString::from("GIT_CONFIG_GLOBAL"),
                OsString::from(null_cfg),
            ),
            (OsString::from("GIT_CONFIG_NOSYSTEM"), OsString::from("1")),
            (OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0")),
        ];
        for a in args {
            spec.args.push(OsString::from(a));
        }
        let out = run_process(&spec).unwrap();
        assert!(
            out.success(),
            "git {args:?} failed: {}",
            out.stderr_utf8_lossy()
        );
        out.stdout_utf8_lossy().trim().to_string()
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.repo, args)
    }
}

impl Drop for TempGitRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn sample_secret_token() -> String {
    // 리터럴 비밀 패턴이 소스 스캔에 걸리지 않도록 실행 시점에 조립한다.
    format!("ghp_{}", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6")
}

fn sample_personal_email() -> String {
    format!("alice{}@{}", ".dev", "corp-sample.org")
}

#[test]
fn parses_cli_arguments_and_rejects_invalid_flags() {
    assert_eq!(parse_args(&[]), Ok(PreCommitMode::Staged));
    assert_eq!(parse_args(&["--all".into()]), Ok(PreCommitMode::All));
    assert_eq!(
        parse_args(&["--push".into(), "origin".into()]),
        Ok(PreCommitMode::Push {
            remote: "origin".into()
        })
    );
    assert!(parse_args(&["--push".into()]).is_err());
    assert!(parse_args(&["--push".into(), "  ".into()]).is_err());
    assert!(parse_args(&["--unknown".into()]).is_err());
}

#[test]
fn filters_guard_six_kinds_and_excludes_privacy_only_kinds() {
    assert!(is_guard_value_kind(ValueKind::Email));
    assert!(is_guard_value_kind(ValueKind::Token));
    assert!(is_guard_value_kind(ValueKind::PrivateKey));
    assert!(is_guard_value_kind(ValueKind::SecretAssign));
    assert!(is_guard_value_kind(ValueKind::HomePath));
    assert!(is_guard_value_kind(ValueKind::Username));

    assert!(!is_guard_value_kind(ValueKind::DrivePath));
    assert!(!is_guard_value_kind(ValueKind::UncPath));
    assert!(!is_guard_value_kind(ValueKind::SessionId));
}

#[test]
fn decodes_utf16_bom_and_strips_nul_bytes_for_bomless_utf16() {
    let text = "첫줄\n둘째줄";
    let mut le = vec![0xff, 0xfe];
    for u in text.encode_utf16() {
        le.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(decode_bytes(&le), text);

    let mut be = vec![0xfe, 0xff];
    for u in text.encode_utf16() {
        be.extend_from_slice(&u.to_be_bytes());
    }
    assert_eq!(decode_bytes(&be), text);

    let bomless_ascii: Vec<u8> = "a\nb".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(decode_bytes(&bomless_ascii), "a\nb");
}

#[test]
fn parses_unified_diff_hunks_and_ignores_fake_header_inside_hunk() {
    assert_eq!(parse_hunk_new_start("@@ -0,0 +1,2 @@"), Some(1));
    assert_eq!(parse_hunk_new_start("@@ -12 +34 @@ fn main"), Some(34));
    assert_eq!(parse_hunk_new_start("@@ invalid @@"), None);

    let diff = "\
diff --git a/a.txt b/a.txt
new file mode 100644
--- /dev/null
+++ b/a.txt
@@ -0,0 +1,2 @@
+++ b/other
+real_second_line
";
    let lines = added_lines(diff);
    assert_eq!(
        lines,
        vec![
            ("a.txt".to_string(), 1, "++ b/other".to_string()),
            ("a.txt".to_string(), 2, "real_second_line".to_string()),
        ]
    );
}

#[test]
fn detects_staged_secrets_utf16_bom_forbidden_files_and_allows_deletion() {
    let tmp = TempGitRepo::new("staged");
    let users = vec!["customacct".to_string()];
    let email = sample_personal_email();

    // 1) 스테이징된 blob을 검사하고 작업 트리 덮어쓰기에 속지 않는다
    let a_path = tmp.repo.join("한글 문서.md");
    fs::write(&a_path, format!("첫 줄\n{email}\n")).unwrap();
    tmp.git(&["add", "--", "한글 문서.md"]);
    fs::write(&a_path, "clean worktree\n").unwrap();

    // 2) 금지 파일명 추가 및 UTF-16 BOM 비밀값
    fs::write(tmp.repo.join("oauth_creds.json"), "{}").unwrap();
    let mut utf16_blob = vec![0xff, 0xfe];
    for u in "customacct".encode_utf16() {
        utf16_blob.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(tmp.repo.join("u16.txt"), utf16_blob).unwrap();
    tmp.git(&["add", "--", "oauth_creds.json", "u16.txt"]);

    let findings =
        collect_findings_in_dir(&tmp.repo, &PreCommitMode::Staged, &users, None).unwrap();
    assert!(findings.contains(&RepoFinding {
        path: "oauth_creds.json".into(),
        line: None,
        kind: FORBIDDEN_LABEL,
    }));
    assert!(findings.contains(&RepoFinding {
        path: "한글 문서.md".into(),
        line: Some(2),
        kind: "이메일",
    }));
    assert!(findings.contains(&RepoFinding {
        path: "u16.txt".into(),
        line: Some(1),
        kind: "사용자명",
    }));

    // 3) 금지 파일 삭제 커밋은 통과시킨다
    tmp.git(&["reset", "-q"]);
    let _ = fs::remove_file(&a_path);
    let _ = fs::remove_file(tmp.repo.join("u16.txt"));
    tmp.git(&["add", "--", "oauth_creds.json"]);
    tmp.git(&["commit", "-qm", "seed forbidden", "--no-verify"]);
    tmp.git(&["rm", "-qf", "oauth_creds.json"]);
    let del_findings =
        collect_findings_in_dir(&tmp.repo, &PreCommitMode::Staged, &users, None).unwrap();
    assert!(del_findings.is_empty(), "{del_findings:?}");
}

#[test]
fn scans_all_tracked_files_and_outgoing_push_history() {
    let tmp = TempGitRepo::new("push");
    let bare = tmp.base.join("remote.git");
    tmp.git_in(
        &tmp.base,
        &["init", "-q", "--bare", &bare.to_string_lossy()],
    );
    let bare_posix = bare.to_string_lossy().replace('\\', "/");
    tmp.git(&["remote", "add", "origin", &bare_posix]);

    fs::write(tmp.repo.join("clean.md"), "정상 noreply@example.com\n").unwrap();
    tmp.git(&["add", "--", "clean.md"]);
    tmp.git(&["commit", "-qm", "base"]);
    tmp.git(&["push", "-q", "origin", "main"]);
    let old_sha = tmp.git(&["rev-parse", "HEAD"]);

    // --all 깨끗한 상태 통과
    let users = vec!["customacct".to_string()];
    assert!(
        collect_findings_in_dir(&tmp.repo, &PreCommitMode::All, &users, None)
            .unwrap()
            .is_empty()
    );

    // 이전 커밋에 토큰을 넣었다가 다음 커밋에서 지워도 --push 이력 검사가 잡아낸다
    let tok = sample_secret_token();
    fs::write(tmp.repo.join("leak.txt"), format!("{tok}\n")).unwrap();
    tmp.git(&["add", "--", "leak.txt"]);
    tmp.git(&["commit", "-qm", "sneak", "--no-verify"]);
    let leak_sha = tmp.git(&["rev-parse", "HEAD"]);

    tmp.git(&["rm", "-q", "leak.txt"]);
    tmp.git(&["commit", "-qm", "remove leak"]);
    let new_sha = tmp.git(&["rev-parse", "HEAD"]);

    // 작업 트리에선 사라졌으므로 --all은 0건이지만 --push는 이력의 leak 커밋을 탐지한다
    assert!(
        collect_findings_in_dir(&tmp.repo, &PreCommitMode::All, &users, None)
            .unwrap()
            .is_empty()
    );

    let refs = format!("refs/heads/main {new_sha} refs/heads/main {old_sha}\n");
    let push_hits = collect_findings_in_dir(
        &tmp.repo,
        &PreCommitMode::Push {
            remote: "origin".into(),
        },
        &users,
        Some(&refs),
    )
    .unwrap();
    assert_eq!(
        push_hits,
        vec![RepoFinding {
            path: format!("{} leak.txt", &leak_sha[..7]),
            line: Some(1),
            kind: "토큰",
        }]
    );
}

#[test]
fn external_git_dir_never_pollutes_outer_repo_head_bare_or_user_name() {
    let outer = TempGitRepo::new("outer_canary");
    outer.git(&["symbolic-ref", "HEAD", "refs/heads/canary-branch"]);
    outer.git(&["config", "user.name", "CanaryOwner"]);
    fs::write(outer.repo.join("seed.txt"), "seed\n").unwrap();
    outer.git(&["add", "--", "seed.txt"]);
    outer.git(&["commit", "-qm", "seed"]);

    let head_ref_before = outer.git(&["symbolic-ref", "HEAD"]);
    let head_sha_before = outer.git(&["rev-parse", "HEAD"]);
    let bare_before = outer.git(&["config", "--get", "core.bare"]);
    let user_before = outer.git(&["config", "--get", "user.name"]);
    assert_eq!(head_ref_before, "refs/heads/canary-branch");
    assert_eq!(bare_before, "false");
    assert_eq!(user_before, "CanaryOwner");

    let outer_git_dir = outer.repo.join(".git");
    let test_exe = env::current_exe().expect("current test binary");
    for case in [
        "pre_commit::tests::detects_staged_secrets_utf16_bom_forbidden_files_and_allows_deletion",
        "pre_commit::tests::scans_all_tracked_files_and_outgoing_push_history",
    ] {
        let mut spec = ProcessSpec::new(test_exe.clone());
        spec.timeout = Duration::from_secs(30);
        spec.args = vec![
            OsString::from(case),
            OsString::from("--exact"),
            OsString::from("--nocapture"),
        ];
        spec.set_envs = vec![
            (
                OsString::from("GIT_DIR"),
                outer_git_dir.as_os_str().to_os_string(),
            ),
            (
                OsString::from("GIT_WORK_TREE"),
                outer.repo.as_os_str().to_os_string(),
            ),
            (
                OsString::from("GIT_COMMON_DIR"),
                outer_git_dir.as_os_str().to_os_string(),
            ),
            (
                OsString::from("GIT_INDEX_FILE"),
                outer_git_dir.join("index").into_os_string(),
            ),
            (
                OsString::from("GIT_OBJECT_DIRECTORY"),
                outer_git_dir.join("objects").into_os_string(),
            ),
        ];
        let out = run_process(&spec).expect("child test process");
        assert!(
            out.success(),
            "child test `{case}` failed under external GIT_DIR:\nstdout={}\nstderr={}",
            out.stdout_utf8_lossy(),
            out.stderr_utf8_lossy()
        );
    }

    assert_eq!(outer.git(&["symbolic-ref", "HEAD"]), head_ref_before);
    assert_eq!(outer.git(&["rev-parse", "HEAD"]), head_sha_before);
    assert_eq!(outer.git(&["config", "--get", "core.bare"]), bare_before);
    assert_eq!(outer.git(&["config", "--get", "user.name"]), user_before);
}

#[test]
fn fails_closed_when_staged_diff_exceeds_output_cap() {
    let tmp = TempGitRepo::new("trunc_cap");
    let tok = sample_secret_token();
    // 앞쪽 패딩으로 작은 상한(512B)을 넘긴 뒤 꼬리에 비밀 토큰을 두어도 통과(0건)하지 않고 즉시 실패-닫힘 거부해야 한다.
    let mut body = "safe_padding_line_0123456789abcdef\n".repeat(40);
    body.push_str(&tok);
    body.push('\n');
    fs::write(tmp.repo.join("big.txt"), body).unwrap();
    tmp.git(&["add", "--", "big.txt"]);

    let err = collect_findings_in_dir_with_cap(&tmp.repo, &PreCommitMode::Staged, &[], None, 512)
        .expect_err("상한 초과 diff는 반드시 오류로 거부해야 한다");
    assert_eq!(err, DIFF_TRUNCATED_ERR);
    assert_eq!(run_in_dir_with_cap(&tmp.repo, &[], 512), ExitCode::from(1));
}
