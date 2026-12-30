use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use crate::conformance_sandbox::Sandbox;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamCommit {
    pub message: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitInitDetailed {
    pub dir: String,
    #[serde(default)]
    pub initial_message: Option<String>,
    #[serde(default)]
    pub commit_files: Vec<String>,
    #[serde(default)]
    pub extra_commits: Vec<UpstreamCommit>,
    #[serde(default)]
    pub annotated_tags: Vec<String>,
    #[serde(default)]
    pub delete_after_commit: Vec<String>,
    #[serde(default)]
    pub second_commit_files: BTreeMap<String, String>,
    #[serde(default)]
    pub stage_after_commit: BTreeMap<String, String>,
    #[serde(default)]
    pub write_after_commit: BTreeMap<String, String>,
    #[serde(default)]
    pub write_after_commit_hex: BTreeMap<String, String>,
    #[serde(default)]
    pub upstream_name: Option<String>,
    #[serde(default)]
    pub upstream_commits: Vec<UpstreamCommit>,
    #[serde(default)]
    pub git_exclude: Vec<String>,
    #[serde(default)]
    pub detach_head: bool,
    #[serde(default)]
    pub override_remote_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum GitInitEntry {
    Simple(String),
    Detailed(Box<GitInitDetailed>),
}

pub fn apply_git_inits_for_sandbox(
    sandbox: &Sandbox,
    entries: &[GitInitEntry],
) -> Result<(), String> {
    for entry in entries {
        match entry {
            GitInitEntry::Simple(dir) => {
                let repo = sandbox.resolve_virtual_rel(Path::new(dir))?;
                run_git_cmd(&repo, &["init", "-b", "main"])?;
                configure_git_identity(&repo)?;
            }
            GitInitEntry::Detailed(spec) => {
                let GitInitDetailed {
                    dir,
                    initial_message,
                    commit_files,
                    extra_commits,
                    annotated_tags,
                    delete_after_commit,
                    second_commit_files,
                    stage_after_commit,
                    write_after_commit,
                    write_after_commit_hex,
                    upstream_name,
                    upstream_commits,
                    git_exclude,
                    detach_head,
                    override_remote_url,
                } = &**spec;
                let repo = sandbox.resolve_virtual_rel(Path::new(dir))?;
                run_git_cmd(&repo, &["init", "-b", "main"])?;
                configure_git_identity(&repo)?;
                if !commit_files.is_empty() {
                    let mut add_args = vec!["add", "--"];
                    let refs: Vec<&str> = commit_files.iter().map(String::as_str).collect();
                    add_args.extend(refs);
                    run_git_cmd(&repo, &add_args)?;
                    let msg = initial_message.as_deref().unwrap_or("initial");
                    run_git_cmd(&repo, &["commit", "-m", msg])?;
                }
                for ec in extra_commits {
                    crate::conformance::conformance_v6::apply_extra_commit(
                        &repo,
                        &ec.message,
                        &ec.files,
                    )?;
                }
                for tag in annotated_tags {
                    run_git_cmd(&repo, &["tag", "-a", tag, "-m", tag])?;
                }
                if let Some(up_name) = upstream_name {
                    setup_local_bare_upstream(sandbox, &repo, up_name, upstream_commits)?;
                }
                for del_rel in delete_after_commit {
                    let target = repo.join(del_rel);
                    let _ = fs::remove_file(target);
                }
                if !git_exclude.is_empty() {
                    let excl_path = repo.join(".git").join("info").join("exclude");
                    if let Some(parent) = excl_path.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|e| format!("git info 폴더 생성 실패: {e}"))?;
                    }
                    let mut body = fs::read_to_string(&excl_path).unwrap_or_default();
                    if !body.is_empty() && !body.ends_with('\n') {
                        body.push('\n');
                    }
                    for pat in git_exclude {
                        body.push_str(pat);
                        body.push('\n');
                    }
                    fs::write(&excl_path, body.as_bytes())
                        .map_err(|e| format!("git exclude 쓰기 실패: {e}"))?;
                }
                crate::conformance_tree::apply_post_commit_ops(
                    &repo,
                    second_commit_files,
                    stage_after_commit,
                    write_after_commit,
                    write_after_commit_hex,
                )?;
                if *detach_head {
                    run_git_cmd(&repo, &["checkout", "--detach"])?;
                }
                if let Some(raw_url) = override_remote_url {
                    let url = raw_url.replace("<HOME>", &sandbox.home_forward());
                    run_git_cmd(&repo, &["remote", "set-url", "origin", &url])?;
                }
            }
        }
    }
    Ok(())
}

fn setup_local_bare_upstream(
    sandbox: &Sandbox,
    repo: &Path,
    up_name: &str,
    upstream_commits: &[UpstreamCommit],
) -> Result<(), String> {
    let up_root = sandbox.base.join("git_upstreams");
    fs::create_dir_all(&up_root).map_err(|e| format!("git_upstreams 폴더 생성 실패: {e}"))?;
    let bare_dir = up_root.join(up_name);
    let repo_str = repo.to_string_lossy().into_owned();
    let bare_str = bare_dir.to_string_lossy().into_owned();
    run_git_cmd(&up_root, &["clone", "--bare", &repo_str, &bare_str])?;
    run_git_cmd(repo, &["remote", "add", "origin", &bare_str])?;
    run_git_cmd(repo, &["fetch", "origin"])?;
    run_git_cmd(repo, &["branch", "--set-upstream-to=origin/main", "main"])?;

    if !upstream_commits.is_empty() {
        let pusher = up_root.join(format!("{up_name}_pusher"));
        let pusher_str = pusher.to_string_lossy().into_owned();
        run_git_cmd(&up_root, &["clone", &bare_str, &pusher_str])?;
        configure_git_identity(&pusher)?;
        for uc in upstream_commits {
            for (rel, content) in &uc.files {
                let dst = pusher.join(rel);
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("upstream 커밋 폴더 생성 실패: {e}"))?;
                }
                fs::write(&dst, content.as_bytes())
                    .map_err(|e| format!("upstream 커밋 파일 쓰기 실패: {e}"))?;
            }
            let mut add_args = vec!["add", "--"];
            let refs: Vec<&str> = uc.files.keys().map(String::as_str).collect();
            add_args.extend(refs);
            run_git_cmd(&pusher, &add_args)?;
            run_git_cmd(&pusher, &["commit", "-m", &uc.message])?;
        }
        run_git_cmd(&pusher, &["push", "origin", "main"])?;
        let _ = fs::remove_dir_all(&pusher);
    }
    Ok(())
}

fn configure_git_identity(repo: &Path) -> Result<(), String> {
    run_git_cmd(repo, &["config", "user.name", "Test"])?;
    run_git_cmd(repo, &["config", "user.email", "noreply@example.invalid"])?;
    run_git_cmd(repo, &["config", "core.autocrlf", "false"])?;
    run_git_cmd(repo, &["config", "commit.gpgsign", "false"])?;
    Ok(())
}

pub fn run_git_cmd(repo: &Path, args: &[&str]) -> Result<(), String> {
    fs::create_dir_all(repo)
        .map_err(|e| format!("git 대상 폴더 생성 실패 ({}): {e}", repo.display()))?;
    let null_cfg = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    let out = cmd
        .env("GIT_CONFIG_GLOBAL", null_cfg)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "user.useConfigOnly")
        .env("GIT_CONFIG_VALUE_0", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .args(args)
        .current_dir(repo)
        .output()
        .map_err(|e| format!("git 실행 실패 ({:?}): {e}", args))?;
    if !out.status.success() {
        return Err(format!(
            "git {:?} 실패: {}",
            args,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}
