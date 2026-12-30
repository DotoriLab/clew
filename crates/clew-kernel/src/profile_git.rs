//! `~/.clew/profile/` git 읽기 실행기: 절대 경로 `git`(`GIT_*` 환경 정리, `GIT_TERMINAL_PROMPT=0`),
//! `ls-tree -z`, `git cat-file --batch` 단 1회 배치 조회 (`clew/core/profile_repo.py` git 부분, V4-03).

#[cfg(windows)]
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_platform::{resolve_in_path, run_process, ProcessOutput, ProcessSpec};

use crate::atomic::is_link;

pub const PROFILE_GIT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError(pub String);

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GitError {}

#[derive(Debug)]
pub enum HeadBlobError {
    Git(GitError),
    Value(String),
}

impl fmt::Display for HeadBlobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(e) => write!(f, "{e}"),
            Self::Value(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for HeadBlobError {}

fn first_git_subcommand<'a>(args: &'a [&'a str]) -> &'a str {
    let mut i = 0usize;
    while args.get(i) == Some(&"-c") {
        i += 2;
    }
    args.get(i).copied().unwrap_or("")
}

/// Windows Git for Windows에서 `cmd\git.exe` 래퍼의 이중 프로세스 기동을 피하고 본체 `mingw64\bin\git.exe`를 직접 찾는다.
fn resolve_git_exe_and_path() -> Option<(PathBuf, Option<OsString>)> {
    let git_exe = resolve_in_path("git")?;
    #[cfg(windows)]
    {
        let is_cmd_shim = git_exe
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("git.exe"))
            && git_exe
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("cmd"));
        if is_cmd_shim {
            if let Some(git_root) = git_exe.parent().and_then(Path::parent) {
                let mingw_bin = git_root.join("mingw64").join("bin");
                let mingw_git = mingw_bin.join("git.exe");
                if !is_link(&mingw_git) && mingw_git.is_file() {
                    let mut paths = vec![mingw_bin];
                    let usr_bin = git_root.join("usr").join("bin");
                    if usr_bin.is_dir() {
                        paths.push(usr_bin);
                    }
                    if let Some(cur_path) = env::var_os("PATH") {
                        paths.extend(env::split_paths(&cur_path));
                    }
                    let joined = env::join_paths(paths).ok();
                    return Some((mingw_git, joined));
                }
            }
        }
    }
    Some((git_exe, None))
}

/// `.git/HEAD`가 아직 커밋이 없는 빈 브랜치(`ref: ...` 미생성)를 가리키는지 `.git` 직접 읽기로 빠르게 판별한다.
fn is_unborn_head(git_dir: &Path) -> bool {
    let head_path = git_dir.join("HEAD");
    if is_link(&head_path) {
        return false;
    }
    let Ok(raw) = fs::read_to_string(&head_path) else {
        return false;
    };
    let trimmed = raw.trim();
    let Some(symref) = trimmed.strip_prefix("ref:") else {
        return false;
    };
    let rel = symref.trim();
    if rel.is_empty() || rel.contains("..") {
        return false;
    }
    !git_dir.join(rel).is_file()
        && !git_dir.join("packed-refs").is_file()
        && !git_dir.join("commondir").is_file()
}

/// `folder`에서 절대 경로 `git`을 `GIT_*` 환경 정리 + `GIT_TERMINAL_PROMPT=0`으로 실행한다 (`profile_repo.py:git_at`).
pub fn git_at_raw(
    folder: &Path,
    args: &[&str],
    stdin_bytes: Option<Vec<u8>>,
    timeout: Duration,
) -> Result<ProcessOutput, GitError> {
    let (git_exe, fast_path_env) = resolve_git_exe_and_path().ok_or_else(|| {
        GitError("git을 실행하지 못했다: PATH에서 git을 찾을 수 없다".to_string())
    })?;
    let mut spec = ProcessSpec::new(git_exe);
    spec.args.push(OsString::from("-C"));
    spec.args.push(folder.as_os_str().to_os_string());
    for arg in args {
        spec.args.push(OsString::from(arg));
    }
    spec.stdin_bytes = stdin_bytes;
    spec.timeout = timeout;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
    if let Some(joined_path) = fast_path_env {
        spec.set_envs.push((OsString::from("PATH"), joined_path));
    }

    let out = run_process(&spec).map_err(|e| GitError(format!("git을 실행하지 못했다: {e}")))?;
    if !out.success() {
        let sub = first_git_subcommand(args);
        let err_txt = out.stderr_utf8_lossy();
        let detail = if !err_txt.trim().is_empty() {
            err_txt.trim().to_string()
        } else {
            out.stdout_utf8_lossy().trim().to_string()
        };
        return Err(GitError(format!("git {sub} 실패:{detail}")));
    }
    Ok(out)
}

pub fn run_profile_git_at(
    profile_root: &Path,
    args: &[&str],
    stdin_bytes: Option<Vec<u8>>,
) -> Result<ProcessOutput, GitError> {
    if !profile_root.join(".git").is_dir() {
        return Err(GitError(
            "profile 저장소가 없다. `clew init`을 먼저 실행한다.".to_string(),
        ));
    }
    git_at_raw(profile_root, args, stdin_bytes, PROFILE_GIT_TIMEOUT)
}

/// `HEAD` 트리에서 `pathspec`(예: `"rules/"`) 아래 파일 상대 경로 목록을 `ls-tree -z` 1회로 읽는다.
pub fn list_head_tree_names_at(
    profile_root: &Path,
    pathspec: &str,
) -> Result<Vec<String>, GitError> {
    if !profile_root.exists() {
        return Ok(Vec::new());
    }
    let git_dir = profile_root.join(".git");
    if !git_dir.is_dir() {
        return Err(GitError(
            "profile 저장소가 없다. `clew init`을 먼저 실행한다.".to_string(),
        ));
    }
    if is_unborn_head(&git_dir) {
        return Err(GitError("git ls-tree 실패:HEAD 커밋이 없다".to_string()));
    }
    let out = run_profile_git_at(
        profile_root,
        &["ls-tree", "-z", "--name-only", "HEAD", "--", pathspec],
        None,
    )?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// `git cat-file --batch` 출력 스트림(`<oid> <type> <size>\n<content>\n...`)을 파싱한다.
pub fn parse_cat_file_batch_output(
    profile_root: &Path,
    rel_paths: &[String],
    raw: &[u8],
) -> Result<Vec<(String, String)>, HeadBlobError> {
    let mut cursor = 0usize;
    let mut results = Vec::with_capacity(rel_paths.len());
    for name in rel_paths {
        let Some(nl_rel) = raw[cursor..].iter().position(|&b| b == b'\n') else {
            return Err(HeadBlobError::Git(GitError(format!(
                "git cat-file 실패: {name} 헤더 줄이 끊겼다"
            ))));
        };
        let header = std::str::from_utf8(&raw[cursor..cursor + nl_rel])
            .map_err(|_| HeadBlobError::Git(GitError("git cat-file 헤더 인코딩 오류".into())))?
            .trim_end_matches('\r');
        cursor += nl_rel + 1;

        if header.ends_with(" missing") {
            return Err(HeadBlobError::Git(GitError(format!(
                "git cat-file 실패: HEAD:{name} 객체가 없다"
            ))));
        }
        let Some(size_str) = header.rsplit(' ').next() else {
            return Err(HeadBlobError::Git(GitError(format!(
                "git cat-file 실패: 잘못된 헤더 ({header})"
            ))));
        };
        let size: usize = size_str.parse().map_err(|_| {
            HeadBlobError::Git(GitError(format!(
                "git cat-file 실패: 잘못된 크기 ({header})"
            )))
        })?;
        let Some(blob) = raw.get(cursor..cursor + size) else {
            return Err(HeadBlobError::Git(GitError(format!(
                "git cat-file 실패: {name} 본문 바이트가 부족하다"
            ))));
        };
        cursor += size;
        if raw.get(cursor) == Some(&b'\n') {
            cursor += 1;
        } else if raw.get(cursor..cursor + 2) == Some(b"\r\n") {
            cursor += 2;
        }

        let text = std::str::from_utf8(blob).map_err(|_| {
            HeadBlobError::Value(format!(
                "{}: UTF-8이 아니다.",
                profile_root.join(name).display()
            ))
        })?;
        results.push((name.clone(), text.to_string()));
    }
    Ok(results)
}

/// 여러 `HEAD:<rel_path>` 항목을 **`git cat-file --batch` 단 1회 프로세스**로 일괄 조회한다 (V4-03).
pub fn read_head_blobs_batch_at(
    profile_root: &Path,
    rel_paths: &[String],
) -> Result<Vec<(String, String)>, HeadBlobError> {
    if rel_paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut stdin_buf = String::new();
    for rel in rel_paths {
        stdin_buf.push_str("HEAD:");
        stdin_buf.push_str(rel);
        stdin_buf.push('\n');
    }
    let out = run_profile_git_at(
        profile_root,
        &["cat-file", "--batch"],
        Some(stdin_buf.into_bytes()),
    )
    .map_err(HeadBlobError::Git)?;
    parse_cat_file_batch_output(profile_root, rel_paths, &out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_multiple_blobs_in_single_git_cat_file_batch() {
        let dir = std::env::temp_dir().join(format!("clew-kern-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join(".clew").join("profile");
        fs::create_dir_all(repo.join("rules")).unwrap();

        git_at_raw(&repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.name", "clew"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.email", "clew@localhost"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let r1 = "rules/20261204T010000Z-aaaaaa.md";
        let r2 = "rules/20261204T020000Z-bbbbbb.md";
        fs::write(repo.join(r1), "agents: all\n\n첫 규칙\n").unwrap();
        fs::write(repo.join(r2), "agents: claude\n\n둘째 규칙\n").unwrap();
        git_at_raw(&repo, &["add", "--", r1, r2], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &repo,
            &["commit", "-q", "-m", "seed"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let names = list_head_tree_names_at(&repo, "rules/").unwrap();
        assert_eq!(names, vec![r1.to_string(), r2.to_string()]);

        let blobs = read_head_blobs_batch_at(&repo, &names).unwrap();
        assert_eq!(blobs.len(), 2);
        assert_eq!(blobs[0].1, "agents: all\n\n첫 규칙\n");
        assert_eq!(blobs[1].1, "agents: claude\n\n둘째 규칙\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
