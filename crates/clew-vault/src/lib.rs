#![forbid(unsafe_code)]
//! clew L2 볼트(`orca.vault`) 도메인: 볼트 경로 검증·해석(`resolve_vault`),
//! 순수 Rust 직접 훑기 검색·캐시 정리(`search`, V6-05 · V6-09),
//! 노트 제목 추출, 읽기 전용 주간 볼트 위생(노후·고아 노트) 스캔 (`clew/core/vault_search.py` · `weekly_audit.py` 볼트 부분).

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use clew_kernel::atomic::is_link;
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::profile_repo::{read_profile_repo_at, ProfileRepoError};
use regex::Regex;

pub mod index;
pub mod search;

pub use search::{
    clean_snippet, format_search_output, reindex, reindex_at, reindex_vault_at, search_at,
    search_cli_at, search_in_vault, search_vault, validate_vault_dir, ReindexReport, SearchHit,
    VaultSearchError, DEFAULT_SEARCH_LIMIT, LEGACY_INDEX_FILENAMES, SNIPPET_RADIUS_CHARS,
};

pub const TARGET_DIRS: &[&str] = &["wiki", "project", "archive"];
pub const MAX_FILE_BYTES: usize = 512 * 1024;
pub const INDEX_FILENAME: &str = "vault_index.sqlite3";

const IGNORE_HYGIENE_DIRS: &[&str] =
    &[".git", ".obsidian", ".trash", "node_modules", "__pycache__"];
const ROOT_HUB_STEMS: &[&str] = &["index", "readme", "agents", "handoff"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultHygiene {
    pub vault_path: String,
    pub total_notes: usize,
    pub stale_notes: Vec<String>,
    pub orphan_notes: Vec<String>,
}

#[derive(Debug)]
pub enum VaultResolveError {
    /// `orca.vault` 미설정, 비-절대경로, 링크/정션, 폴더 부재, `profile.json` 값/문법 오류(`ValueError` 대응).
    Value(String),
    /// `profile.json` 파일 부재 또는 I/O 실패(`OSError` 대응).
    Io(ProfileRepoError),
}

impl fmt::Display for VaultResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(msg) => f.write_str(msg),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for VaultResolveError {}

pub fn index_db_path_at(local_root: &Path) -> PathBuf {
    local_root.join(INDEX_FILENAME)
}

pub fn index_db_path() -> PathBuf {
    index_db_path_at(&local_dir())
}

/// `profile.json`의 `orca.vault` 폴더를 검증해 돌려준다 (`vault_search.py:resolve_vault`).
pub fn resolve_vault_at(home: &Path) -> Result<PathBuf, VaultResolveError> {
    let profile = match read_profile_repo_at(home) {
        Ok(p) => p,
        Err(ProfileRepoError::Invalid(msg)) => return Err(VaultResolveError::Value(msg)),
        Err(other) => return Err(VaultResolveError::Io(other)),
    };
    let Some(raw) = profile.orca_vault.as_deref().filter(|s| !s.is_empty()) else {
        return Err(VaultResolveError::Value(
            "orca.vault가 설정되지 않았다. `clew init --vault <폴더>`로 볼트를 지정한다."
                .to_string(),
        ));
    };
    let vault = PathBuf::from(raw);
    if is_link(&vault) {
        return Err(VaultResolveError::Value(format!(
            "심볼릭 링크 · 정션인 볼트 폴더는 지원하지 않는다: {}",
            vault.display()
        )));
    }
    if !vault.is_dir() {
        return Err(VaultResolveError::Value(format!(
            "볼트 폴더가 없다: {}",
            vault.display()
        )));
    }
    Ok(vault)
}

pub fn resolve_vault() -> Result<PathBuf, VaultResolveError> {
    resolve_vault_at(&home_dir())
}

/// 마크다운 첫 H1 제목(`# ...`), 없으면 frontmatter `title`, 없으면 `fallback`을 추출한다 (`vault_search.py:_extract_title`).
pub fn extract_note_title(text: &str, fallback: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0usize;
    let mut fm_title: Option<String> = None;

    if lines.first().is_some_and(|l| l.trim() == "---") {
        idx = 1;
        while idx < lines.len() {
            let stripped = lines[idx].trim();
            if stripped == "---" || stripped == "..." {
                idx += 1;
                break;
            }
            if fm_title.is_none()
                && stripped
                    .as_bytes()
                    .get(..6)
                    .is_some_and(|b| b.eq_ignore_ascii_case(b"title:"))
            {
                let val = stripped[6..].trim().trim_matches(['"', '\'']);
                if !val.is_empty() {
                    fm_title = Some(val.to_string());
                }
            }
            idx += 1;
        }
    }

    let mut in_fence = false;
    for &line in &lines[idx..] {
        let stripped = line.trim();
        if stripped.starts_with("```") || stripped.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(rest) = stripped.strip_prefix("# ") {
            let heading = rest.trim().trim_end_matches('#').trim();
            if !heading.is_empty() {
                return heading.to_string();
            }
        }
    }
    fm_title.unwrap_or_else(|| fallback.to_string())
}

fn wikilink_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[\[([^\]|#]+)").expect("wikilink regex"))
}

fn walk_hygiene_dir(
    vault_root: &Path,
    cur_dir: &Path,
    notes: &mut Vec<(String, String, f64)>,
    linked_targets: &mut BTreeSet<String>,
) {
    let Ok(rd) = fs::read_dir(cur_dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();

    for path in entries {
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_link(&path) {
            continue;
        }
        if path.is_dir() {
            if fname.starts_with('.') || IGNORE_HYGIENE_DIRS.contains(&fname) {
                continue;
            }
            walk_hygiene_dir(vault_root, &path, notes, linked_targets);
        } else if fname.ends_with(".md") && path.is_file() {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let mtime = match modified.duration_since(UNIX_EPOCH) {
                Ok(dur) => dur.as_secs_f64(),
                Err(before) => -(before.duration().as_secs_f64()),
            };
            let Ok(raw_bytes) = fs::read(&path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&raw_bytes);
            let Ok(rel_path) = path.strip_prefix(vault_root) else {
                continue;
            };
            let rel = rel_path.to_string_lossy().replace('\\', "/");
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            notes.push((rel, stem, mtime));

            for cap in wikilink_regex().captures_iter(&text) {
                let raw_target = cap[1].trim().trim_end_matches(['/', '\\']);
                if raw_target.is_empty() {
                    continue;
                }
                if let Some(t_stem) = Path::new(raw_target).file_stem() {
                    let lowered = t_stem.to_string_lossy().to_lowercase();
                    if !lowered.is_empty() {
                        linked_targets.insert(lowered);
                    }
                }
            }
        }
    }
}

/// 볼트 마크다운을 읽기 전용으로 훑어 노후 노트(`mtime < now - stale_days*86400`)와 인링크 0 고아 노트를 집계한다
/// (`weekly_audit.py:scan_vault_hygiene`).
pub fn scan_vault_hygiene(vault: &Path, stale_days: u32, now_secs_f64: f64) -> VaultHygiene {
    let cutoff = now_secs_f64 - f64::from(stale_days) * 86_400.0;
    let mut notes = Vec::new();
    let mut linked_targets = BTreeSet::new();

    if vault.is_dir() && !is_link(vault) {
        walk_hygiene_dir(vault, vault, &mut notes, &mut linked_targets);
    }

    let mut stale: Vec<String> = notes
        .iter()
        .filter(|(_, _, mtime)| *mtime < cutoff)
        .map(|(rel, _, _)| rel.clone())
        .collect();
    stale.sort();

    let mut orphans: Vec<String> = notes
        .iter()
        .filter(|(_, stem, _)| {
            !linked_targets.contains(stem) && !ROOT_HUB_STEMS.contains(&stem.as_str())
        })
        .map(|(rel, _, _)| rel.clone())
        .collect();
    orphans.sort();

    VaultHygiene {
        vault_path: vault.to_string_lossy().into_owned(),
        total_notes: notes.len(),
        stale_notes: stale,
        orphan_notes: orphans,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_vault_hygiene_orphans_stale_notes_and_extracts_titles() {
        let dir = std::env::temp_dir().join(format!("clew-vault-hyg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".obsidian")).unwrap();

        fs::write(dir.join("index.md"), "See [[linked#sec|alias]]\n").unwrap();
        fs::write(
            dir.join("linked.md"),
            "---\ntitle: FM\n---\n# Heading One\n",
        )
        .unwrap();
        fs::write(dir.join("orphan.md"), "# Orphan\n").unwrap();
        fs::write(dir.join(".obsidian").join("hidden.md"), "# Ignored\n").unwrap();

        assert_eq!(
            extract_note_title("---\ntitle: FM\n---\n# Heading One\n", "fb"),
            "Heading One"
        );
        assert_eq!(
            extract_note_title("---\ntitle: \"FM Only\"\n---\nbody\n", "fb"),
            "FM Only"
        );

        let future_now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            + 90.0 * 86_400.0;
        let hyg = scan_vault_hygiene(&dir, 60, future_now);
        assert_eq!(hyg.total_notes, 3);
        assert_eq!(hyg.orphan_notes, vec!["orphan.md".to_string()]);
        assert_eq!(hyg.stale_notes.len(), 3);

        let _ = fs::remove_dir_all(&dir);
    }
}
