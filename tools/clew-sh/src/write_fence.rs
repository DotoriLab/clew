mod log_record;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_mcp;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use clap::ValueEnum;
use parking_lot::{Mutex, RwLock};

use log_record::detect_home_and_usernames;
#[cfg(test)]
pub(crate) use log_record::write_fence_path_from;
#[cfg(test)]
pub(crate) use log_record::MAX_WRITE_FENCE_BYTES;
pub(crate) use log_record::{append_fence_record, format_target_for_log, write_fence_path};

use crate::shell::fence::{
    canonicalize_clean, is_reparse_or_symlink, normalize_lexical_components,
    normalize_windows_path, path_starts_with_ci, raw_win32_trailing_dot_or_space_segment,
    PathAccess,
};

const MAX_SYMLINK_HOPS: u8 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum WriteFenceMode {
    Off,
    Log,
    #[default]
    #[value(alias = "deny")]
    Enforce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FenceVerdict {
    Allow,
    Log,
}

enum ResolveOutcome {
    Resolved(PathBuf),
    UnresolvedLink(PathBuf),
}

pub struct WriteFence {
    mode: WriteFenceMode,
    allow_write: Vec<PathBuf>,
    temp_dir: PathBuf,
    home_dir: Option<PathBuf>,
    usernames: Vec<String>,
    log_path_override: Option<PathBuf>,
    root_cache: RwLock<HashMap<String, PathBuf>>,
    #[cfg(test)]
    git_walk_count: AtomicUsize,
}

impl WriteFence {
    fn build(mode: WriteFenceMode, allow_write: Vec<PathBuf>) -> Self {
        let (home_dir, usernames) = detect_home_and_usernames();
        Self {
            mode,
            allow_write,
            temp_dir: resolve_fence_dir(&std::env::temp_dir()),
            home_dir,
            usernames,
            log_path_override: None,
            root_cache: RwLock::new(HashMap::new()),
            #[cfg(test)]
            git_walk_count: AtomicUsize::new(0),
        }
    }

    pub fn from_cli(mode: WriteFenceMode, allow_write_raw: &[String]) -> anyhow::Result<Self> {
        let base = if allow_write_raw.is_empty() {
            PathBuf::new()
        } else {
            std::env::current_dir()?
        };
        Self::from_cli_with_base(mode, allow_write_raw, &base)
    }

    pub(crate) fn from_cli_with_base(
        mode: WriteFenceMode,
        allow_write_raw: &[String],
        base: &Path,
    ) -> anyhow::Result<Self> {
        let mut allow_write = Vec::with_capacity(allow_write_raw.len());
        for raw in allow_write_raw {
            allow_write.push(validate_allow_write_dir(raw, base)?);
        }
        Ok(Self::build(mode, allow_write))
    }

    pub fn default_log() -> Arc<Self> {
        static DEFAULT_FENCE: OnceLock<Arc<WriteFence>> = OnceLock::new();
        Arc::clone(DEFAULT_FENCE.get_or_init(|| {
            // 격리되지 않은 단위 시험이 실환경 `%LOCALAPPDATA%`에 쓰는 일을 막는다.
            #[cfg(test)]
            let mode = std::env::var("LOCALAPPDATA")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .filter(|s| {
                    let local = resolve_fence_dir(Path::new(s.trim()));
                    path_starts_with_ci(&local, &resolve_fence_dir(&std::env::temp_dir()))
                })
                .map_or(WriteFenceMode::Off, |_| WriteFenceMode::Log);
            #[cfg(not(test))]
            let mode = WriteFenceMode::Log;
            Arc::new(Self::build(mode, Vec::new()))
        }))
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        mode: WriteFenceMode,
        allow: Vec<PathBuf>,
        temp: PathBuf,
        home: Option<PathBuf>,
        users: Vec<String>,
        log: PathBuf,
    ) -> Arc<Self> {
        let mut s = Self::build(mode, allow.iter().map(|p| resolve_fence_dir(p)).collect());
        s.temp_dir = resolve_fence_dir(&temp);
        s.home_dir = home.map(|p| resolve_fence_dir(&p));
        s.usernames = users;
        s.log_path_override = Some(log);
        Arc::new(s)
    }

    #[cfg(test)]
    pub(crate) fn allow_write(&self) -> &[PathBuf] {
        &self.allow_write
    }

    #[cfg(test)]
    pub(crate) fn git_walks(&self) -> usize {
        self.git_walk_count.load(Ordering::Relaxed)
    }

    pub(crate) fn bind_session(
        self: &Arc<Self>,
        root: Option<&Path>,
        cwd: &Path,
    ) -> WriteFenceExec {
        if self.mode == WriteFenceMode::Off {
            return WriteFenceExec(None);
        }
        let session_root = root.map_or_else(|| self.root_for_cwd(cwd), resolve_fence_dir);
        WriteFenceExec(Some(WriteFenceRun {
            fence: Arc::clone(self),
            session_root,
            seen: Arc::new(Mutex::new(HashSet::new())),
            cmd: "builtin",
        }))
    }

    pub(crate) fn root_for_cwd(&self, cwd: &Path) -> PathBuf {
        let clean_cwd = resolve_fence_dir(cwd);
        let key = clean_cwd.to_string_lossy().to_lowercase();
        if let Some(cached) = self.root_cache.read().get(&key) {
            return cached.clone();
        }
        let mut guard = self.root_cache.write();
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
        #[cfg(test)]
        self.git_walk_count.fetch_add(1, Ordering::Relaxed);
        let found = discover_git_root(&clean_cwd);
        guard.insert(key, found.clone());
        found
    }
}

fn validate_allow_write_dir(raw: &str, base: &Path) -> anyhow::Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("--allow-write path cannot be empty");
    }
    if let Some(bad) = raw_win32_trailing_dot_or_space_segment(trimmed) {
        anyhow::bail!(
            "--allow-write path contains trailing dot or space segment '{bad}': '{trimmed}'"
        );
    }
    let norm = normalize_windows_path(trimmed);
    let has_pref = matches!(norm.components().next(), Some(Component::Prefix(_)));
    if has_pref && !norm.has_root() {
        anyhow::bail!("--allow-write path must not be drive-relative: '{trimmed}'");
    }
    let (mut cur, comps_path) = if norm.is_absolute() || has_pref {
        (PathBuf::new(), std::path::absolute(&norm)?)
    } else {
        let clean_base = canonicalize_clean(base)?;
        if !clean_base.is_dir() {
            anyhow::bail!(
                "--allow-write base path is not a directory: '{}'",
                clean_base.display()
            );
        }
        (clean_base, norm)
    };

    for comp in comps_path.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => cur.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() {
                    anyhow::bail!("--allow-write path escapes root: '{trimmed}'");
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if is_reparse_or_symlink(&meta) {
                            anyhow::bail!(
                                "--allow-write path must not contain a symlink or junction: '{trimmed}' (at '{}')",
                                cur.display()
                            );
                        }
                        if !meta.is_dir() {
                            anyhow::bail!(
                                "--allow-write path must be a directory, not a file: '{trimmed}' ('{}')",
                                cur.display()
                            );
                        }
                        cur = canonicalize_clean(&cur)?;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        anyhow::bail!("--allow-write path cannot be inspected ('{trimmed}'): {e}");
                    }
                }
            }
        }
    }
    Ok(normalize_lexical_components(&cur))
}

#[derive(Clone)]
pub(crate) struct WriteFenceExec(Option<WriteFenceRun>);

#[derive(Clone)]
struct WriteFenceRun {
    fence: Arc<WriteFence>,
    session_root: PathBuf,
    seen: Arc<Mutex<HashSet<(String, String)>>>,
    cmd: &'static str,
}

impl WriteFenceExec {
    #[cfg(test)]
    pub(crate) const fn off() -> Self {
        Self(None)
    }

    pub(crate) fn with_cmd(&self, cmd: &'static str) -> Self {
        // `test -L`과 `[ -L`은 링크 역참조를 피하려고 `Unlink`를 쓰므로 쓰기 기록에서 뺀다.
        if matches!(cmd, "test" | "[") {
            return Self(None);
        }
        Self(self.0.as_ref().map(|r| {
            let mut next = r.clone();
            next.cmd = cmd;
            next
        }))
    }

    pub(crate) fn inspect(
        &self,
        _cwd: &Path,
        raw: &str,
        cand: &Path,
        access: PathAccess,
        root_opt: Option<&Path>,
        cmd_opt: Option<&str>,
    ) -> Result<(), String> {
        let Some(ref run) = self.0 else {
            return Ok(());
        };
        let f = &run.fence;
        let cmd = cmd_opt.unwrap_or(run.cmd);
        let root = root_opt.map_or_else(|| run.session_root.clone(), resolve_fence_dir);
        let (target, unresolved_link) =
            match resolve_path_for_fence(cand, access == PathAccess::Unlink, 0) {
                ResolveOutcome::Resolved(p) => (p, false),
                ResolveOutcome::UnresolvedLink(p) => (p, true),
            };
        if !unresolved_link
            && judge_write_target(raw, &target, &root, &f.allow_write, &f.temp_dir)
                == FenceVerdict::Allow
        {
            return Ok(());
        }
        let redacted = format_target_for_log(&target, f.home_dir.as_deref(), &f.usernames);
        if run.seen.lock().insert((cmd.to_string(), redacted.clone())) {
            let log_path = f.log_path_override.clone().unwrap_or_else(write_fence_path);
            append_fence_record(&log_path, cmd, &redacted);
        }
        // PLAN_v2.md 4.8절 · C3 D-08: clew-sh는 1회 허용 표식을 읽지 않고 Enforce 모드에서 항상 거부한다.
        if f.mode == WriteFenceMode::Enforce {
            return Err(format!(
                "[blocked by write-fence ({cmd}): '{raw}' escapes workspace root '{}' (register --allow-write <DIR> or run via host shell)]",
                root.display()
            ));
        }
        Ok(())
    }
}

/// 파일 시스템이나 환경 변수를 읽지 않는 순수 판정 함수.
pub(crate) fn judge_write_target(
    raw: &str,
    target: &Path,
    root: &Path,
    allow: &[PathBuf],
    temp: &Path,
) -> FenceVerdict {
    let t = raw.trim();
    if t == "/dev/null" || t.eq_ignore_ascii_case("NUL") || t.eq_ignore_ascii_case(r"\\.\NUL") {
        return FenceVerdict::Allow;
    }
    let norm = normalize_lexical_components(target);
    if path_starts_with_ci(&norm, &normalize_lexical_components(root))
        || path_starts_with_ci(&norm, &normalize_lexical_components(temp))
        || allow
            .iter()
            .any(|a| path_starts_with_ci(&norm, &normalize_lexical_components(a)))
    {
        return FenceVerdict::Allow;
    }
    FenceVerdict::Log
}

/// `git`을 실행하지 않고 위로 올라가며 `.git`(폴더 또는 worktree 파일)을 찾는다.
pub(crate) fn discover_git_root(clean_cwd: &Path) -> PathBuf {
    let mut cur = clean_cwd;
    loop {
        if fs::symlink_metadata(cur.join(".git")).is_ok() {
            return canonicalize_clean(cur).unwrap_or_else(|_| cur.to_path_buf());
        }
        let Some(p) = cur
            .parent()
            .filter(|p| *p != cur && !p.as_os_str().is_empty())
        else {
            break;
        };
        cur = p;
    }
    clean_cwd.to_path_buf()
}

pub(crate) fn resolve_fence_dir(path: &Path) -> PathBuf {
    match resolve_path_for_fence(path, false, 0) {
        ResolveOutcome::Resolved(p) | ResolveOutcome::UnresolvedLink(p) => p,
    }
}

fn resolve_path_for_fence(path: &Path, unlink_leaf: bool, hops: u8) -> ResolveOutcome {
    let raw_abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let abs = normalize_lexical_components(&raw_abs);
    if unlink_leaf && fs::symlink_metadata(&abs).is_ok_and(|m| is_reparse_or_symlink(&m)) {
        // 링크 자체 삭제는 대상 폴더가 아니라 링크가 놓인 부모 폴더를 바꾼다.
        if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
            return match resolve_path_for_fence(parent, false, hops) {
                ResolveOutcome::Resolved(p) => ResolveOutcome::Resolved(p.join(name)),
                ResolveOutcome::UnresolvedLink(p) => ResolveOutcome::UnresolvedLink(p.join(name)),
            };
        }
    }
    let mut missing: Vec<OsString> = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(canon) = canonicalize_clean(cur) {
            return ResolveOutcome::Resolved(attach_suffix(canon, missing));
        }
        if fs::symlink_metadata(cur).is_ok_and(|m| is_reparse_or_symlink(&m)) {
            if hops < MAX_SYMLINK_HOPS {
                if let Ok(target) = fs::read_link(cur) {
                    let base = cur.parent().unwrap_or_else(|| Path::new("."));
                    let next = if target.is_absolute() {
                        target
                    } else {
                        base.join(target)
                    };
                    return resolve_path_for_fence(&attach_suffix(next, missing), false, hops + 1);
                }
            }
            return ResolveOutcome::UnresolvedLink(attach_suffix(cur.to_path_buf(), missing));
        }
        let Some(name) = cur.file_name() else {
            return ResolveOutcome::Resolved(abs);
        };
        missing.push(name.to_os_string());
        let Some(parent) = cur.parent().filter(|p| *p != cur) else {
            return ResolveOutcome::Resolved(abs);
        };
        cur = parent;
    }
}

fn attach_suffix(base: PathBuf, missing: Vec<OsString>) -> PathBuf {
    let joined = missing.into_iter().rev().fold(base, |mut acc, seg| {
        acc.push(seg);
        acc
    });
    normalize_lexical_components(&joined)
}
