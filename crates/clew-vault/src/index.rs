//! Obsidian 볼트(`orca.vault`) 읽기 전용 스캐너 및 구형 SQLite 파생 캐시 정리 (`reindex`, V6-05 · V6-09).

use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use clew_kernel::atomic::is_link;
use clew_kernel::paths::{home_dir, local_dir};

use crate::search::{validate_vault_dir, VaultSearchError};
use crate::{extract_note_title, resolve_vault_at, INDEX_FILENAME, MAX_FILE_BYTES, TARGET_DIRS};

pub const LEGACY_INDEX_FILENAMES: &[&str] = &[
    INDEX_FILENAME,
    "vault_index.sqlite3-journal",
    "vault_index.sqlite3-wal",
    "vault_index.sqlite3-shm",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReindexReport {
    pub total_docs: usize,
    pub skipped: usize,
    pub removed_cache_files: Vec<PathBuf>,
    pub message: String,
}

impl ReindexReport {
    pub fn removed_any(&self) -> bool {
        !self.removed_cache_files.is_empty()
    }
}

impl fmt::Display for ReindexReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

pub(crate) struct VaultDoc {
    pub(crate) rel_path: String,
    pub(crate) title: String,
    pub(crate) body: String,
}

fn walk_target_subdir(vault: &Path, folder: &Path, docs: &mut Vec<VaultDoc>, skipped: &mut usize) {
    let Ok(rd) = fs::read_dir(folder) else {
        *skipped += 1;
        return;
    };
    let mut entries = Vec::new();
    for item in rd {
        match item {
            Ok(entry) => entries.push(entry.path()),
            Err(_) => *skipped += 1,
        }
    }
    entries.sort();

    for entry_path in entries {
        if is_link(&entry_path) {
            *skipped += 1;
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
            *skipped += 1;
            continue;
        };
        if meta.is_dir() {
            walk_target_subdir(vault, &entry_path, docs, skipped);
        } else if meta.is_file() {
            let is_md = entry_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.to_ascii_lowercase().ends_with(".md"));
            if !is_md {
                continue;
            }
            if meta.len() > MAX_FILE_BYTES as u64 || is_link(&entry_path) {
                *skipped += 1;
                continue;
            }
            let Ok(file) = File::open(&entry_path) else {
                *skipped += 1;
                continue;
            };
            let mut raw = Vec::new();
            if file
                .take((MAX_FILE_BYTES + 1) as u64)
                .read_to_end(&mut raw)
                .is_err()
                || raw.len() > MAX_FILE_BYTES
            {
                *skipped += 1;
                continue;
            }
            let raw_no_bom = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&raw);
            let body = String::from_utf8_lossy(raw_no_bom).into_owned();
            let Ok(rel) = entry_path.strip_prefix(vault) else {
                *skipped += 1;
                continue;
            };
            let rel_path = rel.to_string_lossy().replace('\\', "/");
            let stem = entry_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let title = extract_note_title(&body, &stem);
            docs.push(VaultDoc {
                rel_path,
                title,
                body,
            });
        }
    }
}

/// 대상 하위 폴더(`wiki`, `project`, `archive`)의 `.md` 파일을 읽기 전용으로 스캔한다 (`vault_search.py:_scan_vault`).
pub(crate) fn scan_vault_docs(vault: &Path) -> (Vec<VaultDoc>, usize) {
    let mut docs = Vec::new();
    let mut skipped = 0usize;
    for &dir_name in TARGET_DIRS {
        let sub = vault.join(dir_name);
        if is_link(&sub) {
            skipped += 1;
            continue;
        }
        match fs::symlink_metadata(&sub) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                skipped += 1;
                continue;
            }
            Ok(meta) if !meta.is_dir() => {
                skipped += 1;
                continue;
            }
            Ok(_) => walk_target_subdir(vault, &sub, &mut docs, &mut skipped),
        }
    }
    docs.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (docs, skipped)
}

/// 기존 파생 캐시(`vault_index.sqlite3` 및 `-journal`/`-wal`/`-shm`)를 안전하게 정리하고 직접 훑기 안내를 돌려준다 (V6-09).
pub fn reindex_vault_at(
    vault: &Path,
    local_root: &Path,
) -> Result<ReindexReport, VaultSearchError> {
    validate_vault_dir(vault)?;
    if is_link(local_root) {
        return Err(VaultSearchError::Io(format!(
            "인덱스 폴더가 심볼릭 링크 · 정션이다: {}",
            local_root.display()
        )));
    }

    let mut removed_cache_files = Vec::new();
    for &fname in LEGACY_INDEX_FILENAMES {
        let candidate = local_root.join(fname);
        if is_link(&candidate) {
            return Err(VaultSearchError::Io(format!(
                "인덱스 DB 경로가 심볼릭 링크다: {}",
                candidate.display()
            )));
        }
        match fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_file() => {
                fs::remove_file(&candidate).map_err(|e| {
                    VaultSearchError::Io(format!(
                        "파생 인덱스 캐시 정리 실패 ({}): {e}",
                        candidate.display()
                    ))
                })?;
                removed_cache_files.push(candidate);
            }
            Ok(meta) if meta.is_dir() => {
                return Err(VaultSearchError::Io(format!(
                    "인덱스 DB 경로가 폴더다: {}",
                    candidate.display()
                )));
            }
            Ok(_) | Err(_) => {}
        }
    }

    let (docs, skipped) = scan_vault_docs(vault);
    let total_docs = docs.len();
    let message = if removed_cache_files.is_empty() {
        format!("직접 훑기 검색 모드다 (별도 파생 인덱스를 쓰지 않음, 볼트 문서 {total_docs}개).")
    } else {
        format!(
            "구형 볼트 파생 인덱스 캐시 {}개를 정리했다. 직접 훑기 검색 모드다 (볼트 문서 {total_docs}개).",
            removed_cache_files.len()
        )
    };

    Ok(ReindexReport {
        total_docs,
        skipped,
        removed_cache_files,
        message,
    })
}

pub fn reindex_at(home: &Path, local_root: &Path) -> Result<ReindexReport, VaultSearchError> {
    let vault = resolve_vault_at(home)?;
    reindex_vault_at(&vault, local_root)
}

pub fn reindex() -> Result<ReindexReport, VaultSearchError> {
    reindex_at(&home_dir(), &local_dir())
}
