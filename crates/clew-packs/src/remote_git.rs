//! V6-03 격리 `git` 절대 경로 실행, 40자 commit SHA 고정 다운로드, git 심볼릭 링크 차단 및 업스트림 점검
//! (`clew/core/packs.py:_download` · `resolve_remote_head` · `check_updates` 대응).

use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_kernel::atomic::is_link;
use clew_platform::{
    os_temp_candidates, real_account_home, resolve_in_path_with_cwd, run_process, ProcessSpec,
};

use crate::manifest::{is_safe_rel_subpath_str, PackManifestItem};
use crate::remote::{
    is_valid_commit_sha, validate_commit_sha, validate_remote_url, PackError, PackUpdateRow,
    PackUpdateStatus,
};
use crate::store_read::installed_external_packs_at;

fn scrub_cwd_from_path(path_var: Option<&OsStr>, extra_cwd: Option<&Path>) -> Option<OsString> {
    let raw = path_var?;
    let proc_cwd = env::current_dir().ok();
    let norm = |p: &Path| -> String {
        let base = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let s = base.to_string_lossy();
        if cfg!(windows) {
            s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
        } else {
            s.trim_end_matches('/').to_string()
        }
    };
    let proc_key = proc_cwd.as_deref().map(&norm);
    let extra_key = extra_cwd.map(&norm);
    let kept: Vec<PathBuf> = env::split_paths(raw)
        .filter(|dir| {
            if dir.as_os_str().is_empty() || !dir.is_absolute() {
                return false;
            }
            let key = norm(dir);
            proc_key.as_deref() != Some(key.as_str()) && extra_key.as_deref() != Some(key.as_str())
        })
        .collect();
    env::join_paths(kept).ok()
}

/// 상대 `PATH` 항목, 현재 프로세스 작업 폴더, 대상 `cwd`를 모두 배제하고 절대 경로 `git`만 찾는다.
pub fn resolve_isolated_git_exe(
    path_var: Option<&OsStr>,
    pathext_var: Option<&OsStr>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    let filtered = scrub_cwd_from_path(path_var, cwd)?;
    let git_exe = resolve_in_path_with_cwd("git", Some(filtered.as_os_str()), pathext_var, cwd)?;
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
                let mingw_git = git_root.join("mingw64").join("bin").join("git.exe");
                if !is_link(&mingw_git) && mingw_git.is_file() {
                    return Some(mingw_git);
                }
            }
        }
    }
    Some(git_exe)
}

fn first_git_subcommand<'a>(args: &'a [&'a str]) -> &'a str {
    let mut i = 0usize;
    while args.get(i) == Some(&"-c") {
        i += 2;
    }
    args.get(i).copied().unwrap_or("")
}

pub fn run_isolated_git_with_env(
    folder: &Path,
    args: &[&str],
    timeout: Duration,
    path_override: Option<&OsStr>,
    pathext_override: Option<&OsStr>,
) -> Result<String, PackError> {
    let env_path = env::var_os("PATH");
    let env_pathext = env::var_os("PATHEXT");
    let effective_path = path_override.or(env_path.as_deref());
    let effective_pathext = pathext_override.or(env_pathext.as_deref());
    let git_exe = resolve_isolated_git_exe(effective_path, effective_pathext, Some(folder))
        .ok_or_else(|| {
            PackError("git을 실행하지 못했다: PATH에서 안전한 절대 경로 git을 찾을 수 없다".into())
        })?;

    let mut spec = ProcessSpec::new(git_exe);
    spec.args.push(OsString::from("-C"));
    spec.args.push(folder.as_os_str().to_os_string());
    for arg in args {
        spec.args.push(OsString::from(arg));
    }
    spec.cwd = Some(folder.to_path_buf());
    spec.timeout = timeout;
    spec.remove_env_prefixes = vec!["GIT_".to_string()];
    spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];

    let out = run_process(&spec).map_err(|e| PackError(format!("git을 실행하지 못했다: {e}")))?;
    if !out.success() {
        let sub = first_git_subcommand(args);
        let err_txt = out.stderr_utf8_lossy();
        let detail = if !err_txt.trim().is_empty() {
            err_txt.trim().to_string()
        } else {
            out.stdout_utf8_lossy().trim().to_string()
        };
        return Err(PackError(format!("git {sub} 실패:{detail}")));
    }
    Ok(out.stdout_utf8_lossy())
}

pub(crate) fn os_safe_temp_root() -> PathBuf {
    let raw = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(env::temp_dir);
    #[cfg(unix)]
    {
        fs::canonicalize(&raw).unwrap_or(raw)
    }
    #[cfg(not(unix))]
    {
        raw
    }
}

/// `clew packs check`용 원격 저장소 기본 브랜치(`HEAD`) 40자 commit SHA 조회 (`packs.py:resolve_remote_head`).
pub fn resolve_remote_head_with(
    url: &str,
    allow_file: bool,
    timeout: Duration,
) -> Result<String, PackError> {
    validate_remote_url(url, allow_file)?;
    let temp_root = os_safe_temp_root();
    let output = run_isolated_git_with_env(
        &temp_root,
        &[
            "-c",
            "core.hooksPath=.git/clew-no-hooks",
            "ls-remote",
            "--",
            url,
            "HEAD",
        ],
        timeout,
        None,
        None,
    )
    .map_err(|e| PackError(format!("{url}: 원격 HEAD를 조회하지 못했다. {e}")))?;

    for line in output.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some("HEAD")) = (parts.next(), parts.next()) {
            if is_valid_commit_sha(sha) {
                return Ok(sha.to_string());
            }
        }
    }
    Err(PackError(format!(
        "{url}: 원격 HEAD 커밋 SHA를 찾지 못했다"
    )))
}

/// 체크아웃한 git 트리 범위 안에 git 심볼릭 링크(`120000`) 또는 서브모듈(`160000`)이 있으면 차단한다.
pub fn ensure_no_git_links_in_scope(
    repo: &Path,
    rel_scope: Option<&str>,
    timeout: Duration,
) -> Result<(), PackError> {
    let mut args = vec!["ls-tree", "-r", "-z", "HEAD"];
    if let Some(scope) = rel_scope.filter(|s| !s.is_empty()) {
        args.push("--");
        args.push(scope);
    }
    let out = run_isolated_git_with_env(repo, &args, timeout, None, None)?;
    for entry in out.split('\0').filter(|s| !s.is_empty()) {
        if entry.starts_with("120000 ") || entry.starts_with("160000 ") {
            return Err(PackError(format!(
                "심볼릭 링크 또는 서브모듈이 포함된 팩은 설치할 수 없다: {entry}"
            )));
        }
    }
    Ok(())
}

/// 고정된 40자 `commit`을 depth 1 · blob:none · (선택) `--no-cone` sparse-checkout으로 받아 `HEAD` SHA를 대조한다 (`packs.py:_download`).
pub fn download_pack_repo(
    pack: &PackManifestItem,
    temp_dir: &Path,
    allow_file: bool,
    timeout: Duration,
) -> Result<PathBuf, PackError> {
    validate_remote_url(&pack.source, allow_file)?;
    let expected_sha = validate_commit_sha(pack.commit.as_deref().unwrap_or(""))?;
    if let Some(sub) = &pack.path {
        if !is_safe_rel_subpath_str(sub) || sub.trim_matches('/').is_empty() {
            return Err(PackError(format!("path가 규칙에 맞지 않는다: {sub}")));
        }
    }
    if is_link(temp_dir) {
        return Err(PackError(format!(
            "스테이징 임시 폴더가 심볼릭 링크 · 정션이다: {}",
            temp_dir.display()
        )));
    }
    let repo = temp_dir.join("repo");
    fs::create_dir(&repo).map_err(|e| PackError(format!("{}: 내려받지 못했다. {e}", pack.name)))?;

    let run = |args: &[&str]| -> Result<String, PackError> {
        run_isolated_git_with_env(&repo, args, timeout, None, None)
            .map_err(|e| PackError(format!("{}: 내려받지 못했다. {e}", pack.name)))
    };

    run(&[
        "-c",
        "core.symlinks=false",
        "-c",
        "core.hooksPath=.git/clew-no-hooks",
        "init",
        "-q",
    ])?;
    run(&[
        "-c",
        "core.hooksPath=.git/clew-no-hooks",
        "remote",
        "add",
        "origin",
        "--",
        &pack.source,
    ])?;
    run(&[
        "-c",
        "core.symlinks=false",
        "-c",
        "core.hooksPath=.git/clew-no-hooks",
        "fetch",
        "--quiet",
        "--depth",
        "1",
        "--filter=blob:none",
        "--no-tags",
        "origin",
        expected_sha,
    ])?;
    if let Some(sub) = pack
        .path
        .as_deref()
        .map(|s| s.trim_matches('/'))
        .filter(|s| !s.is_empty())
    {
        let pattern = format!("/{sub}/");
        run(&["sparse-checkout", "init", "--no-cone"])?;
        run(&["sparse-checkout", "set", "--", &pattern])?;
    }
    run(&[
        "-c",
        "core.symlinks=false",
        "-c",
        "core.hooksPath=.git/clew-no-hooks",
        "checkout",
        "--quiet",
        "--detach",
        "FETCH_HEAD",
    ])?;
    let obj_type = run(&["cat-file", "-t", "HEAD"])?;
    let head = run(&["rev-parse", "HEAD"])?;
    let head_trimmed = head.trim();
    if obj_type.trim() != "commit" || head_trimmed != expected_sha {
        return Err(PackError(format!(
            "{}: 받은 커밋 {head_trimmed}이 매니페스트의 {expected_sha}와 다르다",
            pack.name
        )));
    }
    Ok(repo)
}

/// 설치된 외부 원격 팩의 업스트림 `HEAD` 커밋을 조회해 현재 커밋과 비교한다 (`packs.py:check_updates`).
pub fn check_updates_at(
    home: &Path,
    names: Option<&[String]>,
    allow_file: bool,
    timeout: Duration,
) -> Vec<PackUpdateRow> {
    let mut installed = installed_external_packs_at(home);
    if let Some(filter) = names {
        installed.retain(|item| filter.iter().any(|w| w == &item.name));
    }
    let mut head_cache: BTreeMap<String, Result<String, String>> = BTreeMap::new();
    let mut rows = Vec::with_capacity(installed.len());

    for item in installed {
        let cached = head_cache
            .entry(item.source.clone())
            .or_insert_with(|| {
                resolve_remote_head_with(&item.source, allow_file, timeout).map_err(|e| e.0)
            })
            .clone();
        let (latest, error, status) = match cached {
            Ok(sha) if sha == item.commit => (sha, String::new(), PackUpdateStatus::UpToDate),
            Ok(sha) => (sha, String::new(), PackUpdateStatus::UpdateAvailable),
            Err(err) => (String::new(), err, PackUpdateStatus::CheckFailed),
        };
        rows.push(PackUpdateRow {
            name: item.name,
            source: item.source,
            current: item.commit,
            latest,
            status,
            error,
            path: item.path,
            bundle: item.bundle,
            license: item.license,
        });
    }
    rows
}
