use crate::clew_guard::non_bak_only_secret;
use crate::shell::preprocess::{compile_param_glob, param_glob_matches, GlobTok};
use clew_security::WalkRequest;
use std::path::Path;

pub(crate) enum Walk {
    Secret(String),
    Clean,
    TooBig,
}

const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "__pycache__"];
const WALK_GUIDE: &str = "내장 rg나 grep -r를 쓰거나 --exclude=이름으로 그 파일을 빼세요.";
pub(crate) const MAX_WALK_ENTRIES: usize = 50_000;
pub(crate) const MAX_TOTAL_WALK_ENTRIES: usize = 200_000;

std::thread_local! {
    /// 맨 바깥 가드 판정 1회 동안 폴더 순회가 보는 항목 합계를 200,000개로 제한한다.
    static WALK_BUDGET: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

pub(crate) struct WalkScope(bool);

impl WalkScope {
    pub(crate) fn enter() -> Self {
        Self(WALK_BUDGET.with(|b| {
            (b.get() == usize::MAX)
                .then(|| b.set(MAX_TOTAL_WALK_ENTRIES))
                .is_some()
        }))
    }
}

impl Drop for WalkScope {
    fn drop(&mut self) {
        if self.0 {
            WALK_BUDGET.with(|b| b.set(usize::MAX));
        }
    }
}

/// 엔진이 요청한 폴더 순회 목록(`walks`)을 차례로 확인하고 비밀 파일 발견이나 한도 초과 시 `secret-dir` 거부 문구를 돌려준다.
pub(crate) fn check_walks(walks: &[WalkRequest]) -> Result<(), String> {
    if walks.is_empty() {
        return Ok(());
    }
    let _scope = WalkScope::enter();
    for req in walks {
        let inc = compile_globs_low(&req.include);
        let exc = compile_globs_low(&req.exclude);
        let dir_path = Path::new(&req.dir);
        match find_secret(dir_path, req.recursive, |name| {
            matches_inc_exc(name, &inc, &exc)
        }) {
            Walk::Clean => {}
            Walk::Secret(hit) => {
                return Err(format!(
                    "[clew-guard:secret-dir] 폴더에 비밀 파일이 있어 통째 읽기가 차단되었습니다. {WALK_GUIDE} ({hit})"
                ));
            }
            Walk::TooBig => {
                let ev = dir_evidence_label(&req.dir);
                return Err(format!(
                    "[clew-guard:secret-dir] 폴더가 너무 커서 비밀 파일이 있는지 확인하지 못했습니다. {WALK_GUIDE} ({ev})"
                ));
            }
        }
    }
    Ok(())
}

fn dir_evidence_label(dir: &str) -> &str {
    let trimmed = dir.trim_end_matches(['/', '\\']);
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
    if leaf.is_empty() {
        "."
    } else {
        leaf
    }
}

fn compile_globs_low(pats: &[String]) -> Vec<Vec<GlobTok>> {
    pats.iter()
        .map(|p| {
            let s = p.trim_matches(['\'', '"']);
            let leaf = s.rsplit(['/', '\\']).next().unwrap_or(s);
            compile_param_glob(&leaf.to_ascii_lowercase())
        })
        .collect()
}

fn matches_inc_exc(name: &str, inc: &[Vec<GlobTok>], exc: &[Vec<GlobTok>]) -> bool {
    let low = name.to_ascii_lowercase();
    (inc.is_empty() || inc.iter().any(|g| param_glob_matches(g, &low)))
        && !exc.iter().any(|g| param_glob_matches(g, &low))
}

/// 외부 통째 읽기·넓은 글롭 명령이 비밀 파일을 건드리는지 폴더를 훑어 확인한다.
pub(crate) fn find_secret(dir: &Path, recursive: bool, mut keep: impl FnMut(&str) -> bool) -> Walk {
    #[cfg(test)]
    {
        WALK_CALLS.with(|c| c.set(c.get() + 1));
        if dir.parent().is_none() {
            return Walk::TooBig;
        }
    }
    if WALK_BUDGET.with(|b| b.get() == 0) {
        return Walk::TooBig;
    }
    let Ok(root_meta) = std::fs::symlink_metadata(dir) else {
        return Walk::Clean;
    };
    if !root_meta.is_dir() || crate::shell::fence::is_reparse_or_symlink(&root_meta) {
        return Walk::Clean;
    }
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0usize;
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        let in_clew_bak = non_bak_only_secret(&cur.join("a").to_string_lossy()).is_some();
        for entry in rd.flatten() {
            seen += 1;
            let rem = WALK_BUDGET.with(|b| {
                let r = b.get();
                b.set(if r < usize::MAX {
                    r.saturating_sub(1)
                } else {
                    r
                });
                r
            });
            if rem == 0 || seen > MAX_WALK_ENTRIES {
                return Walk::TooBig;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if crate::shell::fence::is_reparse_or_symlink(&meta) {
                continue;
            }
            let os_name = entry.file_name();
            let name = os_name.to_string_lossy();
            if meta.is_dir() {
                if recursive && !SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s)) {
                    stack.push(entry.path());
                }
            } else {
                let full = (in_clew_bak
                    || name.eq_ignore_ascii_case("credentials")
                    || name.eq_ignore_ascii_case("auth.json"))
                .then(|| entry.path().to_string_lossy().into_owned());
                if let Some(h) =
                    non_bak_only_secret(full.as_deref().unwrap_or(&name)).filter(|_| keep(&name))
                {
                    return Walk::Secret(h);
                }
            }
        }
    }
    Walk::Clean
}

#[cfg(test)]
std::thread_local! {
    static WALK_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_thread_walk_calls() -> usize {
    WALK_CALLS.with(|c| c.replace(0))
}

#[cfg(test)]
pub(crate) fn set_thread_walk_budget(n: usize) -> usize {
    WALK_BUDGET.with(|b| b.replace(n))
}
