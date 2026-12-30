//! 개발 저장소 전용 개인정보 · 비밀값 · 금지 파일 가드 (`tools/pre_commit.py` 이관, V7-03).
//!
//! - 인자 없음         : 스테이징된 변경(`git diff --cached`)의 추가 줄과 금지 파일명을 검사한다.
//! - `--all`           : 추적 중인 파일 전체(`git ls-files`)를 검사한다.
//! - `--push <원격>`   : stdin으로 받은 ref 목록에서 원격에 없는 커밋마다 추가 줄과 금지 파일명을 검사한다.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clew_contracts::ValueKind;
use clew_kernel::paths::home_dir;
use clew_security::{is_forbidden_repo_path, scan_secrets, ValueHit};

#[path = "pre_commit_git.rs"]
mod pre_commit_git;
use pre_commit_git::GitRepoRunner;

#[cfg(test)]
#[path = "pre_commit_tests.rs"]
mod tests;

pub const FORBIDDEN_LABEL: &str = "금지 파일";
pub const DIFF_TRUNCATED_ERR: &str = "diff가 64MiB 상한을 초과해 비밀값 검사를 완료할 수 없다";
const USAGE: &str = "사용법: cargo xtask pre-commit [--all | --push <원격>]";
pub const MAX_GIT_GUARD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreCommitMode {
    Staged,
    All,
    Push { remote: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFinding {
    pub path: String,
    pub line: Option<usize>,
    pub kind: &'static str,
}

pub fn parse_args(args: &[String]) -> Result<PreCommitMode, String> {
    match args {
        [] => Ok(PreCommitMode::Staged),
        [flag] if flag == "--all" => Ok(PreCommitMode::All),
        [flag, remote] if flag == "--push" && !remote.trim().is_empty() => {
            Ok(PreCommitMode::Push {
                remote: remote.clone(),
            })
        }
        _ => Err(USAGE.to_string()),
    }
}

/// `guard.py:scan`과 동일한 저장소 가드 6종(`이메일` · `토큰` · `개인키` · `비밀 대입` · `개인 경로` · `사용자명`)만 걸러낸다.
pub const fn is_guard_value_kind(kind: ValueKind) -> bool {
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

pub fn has_utf16_bom(data: &[u8]) -> bool {
    data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff])
}

/// UTF-16 BOM이 있으면 UTF-16으로 풀고, 그 밖에는 UTF-8 손실 복원 뒤 NUL을 제거해 BOM 없는 UTF-16 ASCII도 읽는다.
pub fn decode_bytes(data: &[u8]) -> String {
    if let Some(rest) = data.strip_prefix(&[0xff, 0xfe]) {
        decode_utf16_pairs(rest, true)
    } else if let Some(rest) = data.strip_prefix(&[0xfe, 0xff]) {
        decode_utf16_pairs(rest, false)
    } else {
        String::from_utf8_lossy(data).replace('\0', "")
    }
}

fn decode_utf16_pairs(bytes: &[u8], little_endian: bool) -> String {
    let (pairs, rem) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs
        .iter()
        .map(|&pair| {
            if little_endian {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        })
        .collect();
    if !rem.is_empty() {
        units.push(0xFFFD);
    }
    String::from_utf16_lossy(&units)
}

pub fn parse_hunk_new_start(line: &str) -> Option<usize> {
    let rest = line.strip_prefix("@@ -")?;
    let (_, after_old) = rest.split_once(' ')?;
    let plus = after_old.strip_prefix('+')?;
    let digits: String = plus.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<usize>().ok()
}

/// unified diff(`-U0`)에서 추가된 줄을 `(경로, 새 줄 번호, 내용)` 목록으로 푼다.
pub fn added_lines(diff: &str) -> Vec<(String, usize, String)> {
    let mut out = Vec::new();
    let mut path = String::new();
    let mut number = 0usize;
    let mut in_hunk = false;
    for raw_line in diff.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.starts_with("diff --git ") {
            in_hunk = false;
        } else if line.starts_with("@@") {
            if let Some(start) = parse_hunk_new_start(line) {
                number = start;
                in_hunk = true;
            }
        } else if in_hunk {
            if let Some(added) = line.strip_prefix('+') {
                out.push((path.clone(), number, added.replace('\0', "")));
                number += 1;
            }
        } else if let Some(rel) = line.strip_prefix("+++ b/") {
            path = rel.trim_end_matches('\t').to_string();
        }
    }
    out
}

pub fn scan_text_guard(text: &str, users: &[&str]) -> Vec<ValueHit> {
    let normalized = text.replace("\r\n", "\n");
    scan_secrets(&normalized, users)
        .into_iter()
        .filter(|h| is_guard_value_kind(h.kind))
        .collect()
}

pub fn os_users() -> Vec<String> {
    let mut set = BTreeSet::new();
    for key in ["USERNAME", "USER"] {
        if let Ok(val) = env::var(key) {
            if !val.is_empty() {
                set.insert(val);
            }
        }
    }
    if let Some(name) = home_dir().file_name().and_then(|n| n.to_str()) {
        if !name.is_empty() {
            set.insert(name.to_string());
        }
    }
    set.into_iter().collect()
}

fn binary_paths(git: &GitRepoRunner, command: &[&str]) -> Result<Vec<String>, String> {
    let mut args = command.to_vec();
    args.extend(["--numstat", "--no-renames", "--diff-filter=d"]);
    let fields = git.fields_z(&args)?;
    Ok(fields
        .into_iter()
        .filter_map(|f| f.strip_prefix("-\t-\t").map(str::to_string))
        .collect())
}

fn change_findings(
    git: &GitRepoRunner,
    users: &[&str],
    command: &[&str],
    tree: &str,
) -> Result<Vec<RepoFinding>, String> {
    let mut findings = Vec::new();
    let mut name_args = command.to_vec();
    name_args.extend(["--name-only", "--diff-filter=d"]);
    for path in git.fields_z(&name_args)? {
        if is_forbidden_repo_path(&path) {
            findings.push(RepoFinding {
                path,
                line: None,
                kind: FORBIDDEN_LABEL,
            });
        }
    }

    let mut whole = BTreeSet::new();
    for path in binary_paths(git, command)? {
        let spec = format!("{tree}:{path}");
        let blob = git.run_raw(&["cat-file", "blob", &spec])?;
        if has_utf16_bom(&blob) {
            whole.insert(path.clone());
            for hit in scan_text_guard(&decode_bytes(&blob), users) {
                findings.push(RepoFinding {
                    path: path.clone(),
                    line: Some(hit.line),
                    kind: hit.kind.korean_label(),
                });
            }
        }
    }

    let mut diff_args = command.to_vec();
    diff_args.extend([
        "-p",
        "--text",
        "-U0",
        "-M",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ]);
    let diff_bytes = git.run_raw(&diff_args)?;
    let diff = String::from_utf8_lossy(&diff_bytes);
    for (path, number, text) in added_lines(&diff) {
        if !whole.contains(&path) {
            for hit in scan_text_guard(&text, users) {
                findings.push(RepoFinding {
                    path: path.clone(),
                    line: Some(number),
                    kind: hit.kind.korean_label(),
                });
            }
        }
    }
    Ok(findings)
}

fn outgoing_commits(
    git: &GitRepoRunner,
    remote: &str,
    refs_stdin: &str,
) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    let mut commits = Vec::new();
    let remote_opt = format!("--remotes={remote}");
    for line in refs_stdin.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        let &[_, local_sha, _, old_sha] = parts.as_slice() else {
            return Err(format!("잘못된 pre-push ref 줄: {line}"));
        };
        if local_sha.chars().all(|c| c == '0') {
            continue;
        }
        let mut args = vec!["rev-list", "--reverse", local_sha, "--not", &remote_opt];
        if !old_sha.chars().all(|c| c == '0') && git.has_object(old_sha) {
            args.push(old_sha);
        }
        let out = git.run_raw(&args)?;
        for sha in String::from_utf8_lossy(&out).split_whitespace() {
            if seen.insert(sha.to_string()) {
                commits.push(sha.to_string());
            }
        }
    }
    Ok(commits)
}

fn push_findings(
    git: &GitRepoRunner,
    users: &[&str],
    remote: &str,
    refs_stdin: &str,
) -> Result<Vec<RepoFinding>, String> {
    let mut findings = Vec::new();
    for sha in outgoing_commits(git, remote, refs_stdin)? {
        let cmd = ["show", "--format=", "--diff-merges=remerge", sha.as_str()];
        let short = &sha[..sha.len().min(7)];
        for mut f in change_findings(git, users, &cmd, &sha)? {
            f.path = format!("{short} {}", f.path);
            findings.push(f);
        }
    }
    Ok(findings)
}

fn all_findings(git: &GitRepoRunner, users: &[&str]) -> Result<Vec<RepoFinding>, String> {
    let mut findings = Vec::new();
    for path in git.fields_z(&["ls-files"])? {
        if is_forbidden_repo_path(&path) {
            findings.push(RepoFinding {
                path,
                line: None,
                kind: FORBIDDEN_LABEL,
            });
            continue;
        }
        let full = git.root.join(&path);
        if !full.is_file() {
            continue;
        }
        let bytes = fs::read(&full).map_err(|e| format!("{} 읽기 실패: {e}", full.display()))?;
        for hit in scan_text_guard(&decode_bytes(&bytes), users) {
            findings.push(RepoFinding {
                path: path.clone(),
                line: Some(hit.line),
                kind: hit.kind.korean_label(),
            });
        }
    }
    Ok(findings)
}

#[cfg(test)]
pub fn collect_findings_in_dir(
    start_dir: &Path,
    mode: &PreCommitMode,
    users: &[String],
    push_stdin: Option<&str>,
) -> Result<Vec<RepoFinding>, String> {
    collect_findings_in_dir_with_cap(start_dir, mode, users, push_stdin, MAX_GIT_GUARD_BYTES)
}

pub fn collect_findings_in_dir_with_cap(
    start_dir: &Path,
    mode: &PreCommitMode,
    users: &[String],
    push_stdin: Option<&str>,
    max_output_bytes: usize,
) -> Result<Vec<RepoFinding>, String> {
    let mut git = GitRepoRunner::resolve_for_dir(start_dir, max_output_bytes)?;
    if !matches!(mode, PreCommitMode::Staged) {
        git.scoped_index_file = None;
    }
    let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
    match mode {
        PreCommitMode::Staged => change_findings(&git, &user_refs, &["diff", "--cached"], ""),
        PreCommitMode::All => all_findings(&git, &user_refs),
        PreCommitMode::Push { remote } => {
            let refs = match push_stdin {
                Some(s) => s.to_string(),
                None => {
                    let mut buf = Vec::new();
                    std::io::stdin()
                        .read_to_end(&mut buf)
                        .map_err(|e| format!("pre-push stdin 읽기 실패: {e}"))?;
                    String::from_utf8_lossy(&buf).into_owned()
                }
            };
            push_findings(&git, &user_refs, remote, &refs)
        }
    }
}

pub fn run_in_dir(start_dir: &Path, args: &[String]) -> ExitCode {
    run_in_dir_with_cap(start_dir, args, MAX_GIT_GUARD_BYTES)
}

pub fn run_in_dir_with_cap(start_dir: &Path, args: &[String], max_output_bytes: usize) -> ExitCode {
    let mode = match parse_args(args) {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let users = os_users();
    let findings =
        match collect_findings_in_dir_with_cap(start_dir, &mode, &users, None, max_output_bytes) {
            Ok(list) => list,
            Err(err) => {
                eprintln!("xtask pre-commit 오류: {err}");
                return ExitCode::from(1);
            }
        };
    for f in &findings {
        match f.line {
            None => println!("{}: {}", f.path, f.kind),
            Some(line) => println!("{}:{line}: {}", f.path, f.kind),
        }
    }
    if !findings.is_empty() {
        println!(
            "개인정보 가드: {}건 발견. 값을 지우거나 <user> 같은 자리표시로 바꾼다.",
            findings.len()
        );
        if findings.iter().any(|f| f.kind == FORBIDDEN_LABEL) {
            println!("금지 파일은 `git rm --cached <파일>`로 커밋에서 뺀다.");
        }
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

pub fn run(args: &[String]) -> ExitCode {
    let target_dir = match env::var_os("CLEW_HOOK_REPO").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => match env::current_dir() {
            Ok(d) => d,
            Err(err) => {
                eprintln!("현재 작업 폴더를 읽지 못함: {err}");
                return ExitCode::from(1);
            }
        },
    };
    run_in_dir(&target_dir, args)
}
