//! `xtask pre-commit` 전용 `GIT_*` 격리 및 64MiB 상한 절단 fail-closed git 실행기.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_platform::{resolve_in_path, resolve_in_path_with_cwd, run_process, ProcessSpec};

use super::DIFF_TRUNCATED_ERR;

const GIT_GUARD_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct GitRepoRunner {
    pub(crate) git_exe: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) scoped_index_file: Option<PathBuf>,
    pub(crate) max_output_bytes: usize,
}

fn resolve_scoped_index_file(start_dir: &Path, git_dir: &Path) -> Option<PathBuf> {
    let raw = env::var_os("GIT_INDEX_FILE").filter(|v| !v.is_empty())?;
    let p = PathBuf::from(raw);
    let candidate = if p.is_absolute() {
        p
    } else {
        start_dir.join(p)
    };
    let canon_git = fs::canonicalize(git_dir).unwrap_or_else(|_| git_dir.to_path_buf());
    let cand_parent = candidate.parent()?;
    let canon_parent = fs::canonicalize(cand_parent).ok()?;
    canon_parent.starts_with(&canon_git).then_some(candidate)
}

impl GitRepoRunner {
    pub(crate) fn resolve_for_dir(
        start_dir: &Path,
        max_output_bytes: usize,
    ) -> Result<Self, String> {
        let git_exe = resolve_in_path("git")
            .or_else(|| {
                let path_var = env::var_os("PATH");
                let pathext_var = env::var_os("PATHEXT");
                resolve_in_path_with_cwd(
                    "git",
                    path_var.as_deref(),
                    pathext_var.as_deref(),
                    Some(start_dir),
                )
            })
            .ok_or_else(|| "PATH에서 git 실행 파일을 찾을 수 없습니다".to_string())?;
        let rev_bytes = Self::exec_git(
            &git_exe,
            start_dir,
            &["rev-parse", "--show-toplevel", "--absolute-git-dir"],
            None,
            max_output_bytes,
        )?;
        let rev_text = String::from_utf8_lossy(&rev_bytes);
        let mut lines = rev_text.lines().map(str::trim).filter(|s| !s.is_empty());
        let Some(top_str) = lines.next() else {
            return Err("git 저장소 루트를 확인할 수 없습니다".to_string());
        };
        let git_dir = lines
            .next()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(top_str).join(".git"));
        let scoped_index_file = resolve_scoped_index_file(start_dir, &git_dir);
        Ok(Self {
            git_exe,
            root: PathBuf::from(top_str),
            scoped_index_file,
            max_output_bytes,
        })
    }

    fn exec_git(
        git_exe: &Path,
        cwd: &Path,
        args: &[&str],
        scoped_index: Option<&Path>,
        max_output_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        let mut spec = ProcessSpec::new(git_exe.to_path_buf());
        spec.cwd = Some(cwd.to_path_buf());
        spec.timeout = GIT_GUARD_TIMEOUT;
        spec.max_output_bytes = max_output_bytes;
        spec.remove_env_prefixes = vec!["GIT_".to_string()];
        spec.set_envs = vec![(OsString::from("GIT_TERMINAL_PROMPT"), OsString::from("0"))];
        if let Some(idx) = scoped_index {
            spec.set_envs.push((
                OsString::from("GIT_INDEX_FILE"),
                idx.as_os_str().to_os_string(),
            ));
        }
        spec.args.push(OsString::from("-c"));
        spec.args.push(OsString::from("core.quotepath=false"));
        for a in args {
            spec.args.push(OsString::from(a));
        }
        let out = run_process(&spec).map_err(|e| format!("git 실행 실패 ({args:?}): {e}"))?;
        if !out.success() {
            return Err(format!(
                "git 명령 실패 ({}): {}",
                args.join(" "),
                out.stderr_utf8_lossy().trim()
            ));
        }
        if out.stdout_truncated {
            return Err(DIFF_TRUNCATED_ERR.to_string());
        }
        Ok(out.stdout)
    }

    pub(crate) fn run_raw(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        Self::exec_git(
            &self.git_exe,
            &self.root,
            args,
            self.scoped_index_file.as_deref(),
            self.max_output_bytes,
        )
    }

    pub(crate) fn has_object(&self, sha: &str) -> bool {
        Self::exec_git(
            &self.git_exe,
            &self.root,
            &["cat-file", "-e", sha],
            None,
            self.max_output_bytes,
        )
        .is_ok()
    }

    pub(crate) fn fields_z(&self, args: &[&str]) -> Result<Vec<String>, String> {
        let mut full_args = Vec::with_capacity(args.len() + 1);
        full_args.extend_from_slice(args);
        full_args.push("-z");
        let raw = self.run_raw(&full_args)?;
        let decoded = String::from_utf8_lossy(&raw);
        Ok(decoded
            .split('\0')
            .map(|f| f.trim_start_matches('\n'))
            .filter(|f| !f.trim_matches('\n').is_empty())
            .map(str::to_string)
            .collect())
    }
}
