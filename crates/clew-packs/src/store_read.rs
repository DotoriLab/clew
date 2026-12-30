//! 로컬 스킬 팩 설치 폴더 · 공용 풀 상태 조회 (`clew/core/packs.py` 저장소 읽기 대응, V4-04).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{dedupe_paths, skills_dir_at};
use clew_contracts::AgentId;
use clew_kernel::atomic::is_link;
use clew_kernel::pack_store::{is_pack, read_mark};
use clew_kernel::profile_repo::read_profile_repo_at;
use serde_json::Value;

pub use crate::manifest::{is_valid_pack_name, load_manifest_at, PackManifestItem, PackReadError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackInstallState {
    Installed,
    Missing,
    DifferentCommit,
    NonClewFolder,
}

impl PackInstallState {
    pub const fn as_korean(self) -> &'static str {
        match self {
            Self::Installed => "설치됨",
            Self::Missing => "없음",
            Self::DifferentCommit => "다른 커밋",
            Self::NonClewFolder => "비-clew 폴더",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledExternalPack {
    pub name: String,
    pub source: String,
    pub commit: String,
    pub path: Option<String>,
    pub bundle: bool,
    pub license: String,
    pub folders: Vec<PathBuf>,
}

fn skill_roots_at(home: &Path) -> Vec<PathBuf> {
    dedupe_paths(AgentId::ALL.iter().map(|&a| skills_dir_at(home, a)))
}

fn path_lexists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn targets_for_pack_at(home: &Path, pack: &PackManifestItem) -> Vec<PathBuf> {
    let Ok(profile) = read_profile_repo_at(home) else {
        return Vec::new();
    };
    let paths = profile
        .agents
        .into_iter()
        .filter(|a| pack.agents.contains(a))
        .map(|a| skills_dir_at(home, a).join(&pack.name));
    dedupe_paths(paths)
}

pub fn pack_state_at(pack: &PackManifestItem, folder: &Path) -> PackInstallState {
    if !path_lexists(folder) {
        return PackInstallState::Missing;
    }
    if !is_pack(folder) {
        return PackInstallState::NonClewFolder;
    }
    let mark = read_mark(folder);
    let name_matches = mark.get("name").and_then(Value::as_str) == Some(pack.name.as_str());
    let mark_commit = mark.get("commit").and_then(Value::as_str);
    let commit_matches = mark_commit == pack.commit.as_deref();
    if name_matches && commit_matches {
        PackInstallState::Installed
    } else {
        PackInstallState::DifferentCommit
    }
}

pub fn pool_folders_for_at(pool_root: &Path, name: &str) -> Vec<PathBuf> {
    if !is_valid_pack_name(name) || !pool_root.is_dir() || is_link(pool_root) {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(pool_root) else {
        return Vec::new();
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    let mut matched = Vec::new();
    for entry in entries {
        if !is_pack(&entry) {
            continue;
        }
        let mark = read_mark(&entry);
        let matches_name = mark.get("name").and_then(Value::as_str) == Some(name);
        let matches_bundle = mark.get("bundle").and_then(Value::as_str) == Some(name);
        if matches_name || matches_bundle {
            matched.push(entry);
        }
    }
    matched
}

pub fn installed_folders_at(home: &Path, name: &str) -> Vec<PathBuf> {
    if !is_valid_pack_name(name) {
        return Vec::new();
    }
    let rm_prefix = format!(".{name}.clew-rm-");
    let roots = skill_roots_at(home);
    let mut candidates = Vec::new();
    for root in &roots {
        candidates.push(root.join(name));
        if let Ok(rd) = fs::read_dir(root) {
            let mut sub: Vec<PathBuf> = rd
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(&rm_prefix))
                })
                .collect();
            sub.sort();
            candidates.extend(sub);
        }
    }

    let mut matched = Vec::new();
    for folder in candidates {
        if !is_pack(&folder) {
            continue;
        }
        let mark = read_mark(&folder);
        let same_name = mark.get("name").and_then(Value::as_str) == Some(name);
        let same_bundle = mark.get("bundle").and_then(Value::as_str) == Some(name);
        if mark.is_empty() || same_name || same_bundle {
            matched.push(folder);
        }
    }
    for root in &roots {
        let Ok(rd) = fs::read_dir(root) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            if is_pack(&entry)
                && read_mark(&entry).get("bundle").and_then(Value::as_str) == Some(name)
            {
                matched.push(entry);
            }
        }
    }
    dedupe_paths(matched)
}

pub fn all_installed_folders_at(home: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut found = Vec::new();
    let mut errors = Vec::new();
    for root in skill_roots_at(home) {
        if !root.is_dir() {
            continue;
        }
        match fs::read_dir(&root) {
            Ok(rd) => {
                let mut entries: Vec<PathBuf> =
                    rd.filter_map(Result::ok).map(|e| e.path()).collect();
                entries.sort();
                found.extend(entries.into_iter().filter(|p| is_pack(p)));
            }
            Err(err) => errors.push(format!("{}: {err}", root.display())),
        }
    }
    (dedupe_paths(found), errors)
}

pub fn pack_summary_state_at(home: &Path, pack: &PackManifestItem) -> String {
    let mut states: BTreeSet<PackInstallState> = targets_for_pack_at(home, pack)
        .iter()
        .map(|folder| pack_state_at(pack, folder))
        .collect();
    if states.is_empty() {
        states.insert(PackInstallState::Missing);
    }
    if states.len() == 1 && states.contains(&PackInstallState::Missing) {
        let bundle_folders: Vec<PathBuf> = installed_folders_at(home, &pack.name)
            .into_iter()
            .filter(|f| read_mark(f).get("bundle").and_then(Value::as_str) == Some(&pack.name))
            .collect();
        if !bundle_folders.is_empty() {
            let all_match = bundle_folders.iter().all(|f| {
                read_mark(f).get("commit").and_then(Value::as_str) == pack.commit.as_deref()
            });
            return if all_match {
                "설치됨".to_string()
            } else {
                "다른 커밋".to_string()
            };
        }
        let pool_entries = pool_folders_for_at(&home.join(".clew").join("skills"), &pack.name);
        if !pool_entries.is_empty() {
            let all_match = pool_entries.iter().all(|f| {
                read_mark(f).get("commit").and_then(Value::as_str) == pack.commit.as_deref()
            });
            return if all_match {
                "설치됨 (풀)".to_string()
            } else {
                "다른 커밋 (풀)".to_string()
            };
        }
    }
    if states.len() == 1 {
        states.into_iter().next().unwrap().as_korean().to_string()
    } else {
        "일부".to_string()
    }
}

pub fn installed_external_packs_at(home: &Path) -> Vec<InstalledExternalPack> {
    let (mut folders, _) = all_installed_folders_at(home);
    let pool = home.join(".clew").join("skills");
    if pool.is_dir() && !is_link(&pool) {
        if let Ok(rd) = fs::read_dir(&pool) {
            let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
            entries.sort();
            folders.extend(entries.into_iter().filter(|p| is_pack(p)));
            folders = dedupe_paths(folders);
        }
    }

    let mut grouped: BTreeMap<String, InstalledExternalPack> = BTreeMap::new();
    for folder in folders {
        if folder
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        let mark = read_mark(&folder);
        let Some(source) = mark.get("source").and_then(Value::as_str) else {
            continue;
        };
        if source.is_empty() || matches!(source, "local" | "synced") {
            continue;
        }
        if !["https://", "http://", "file://", "git@"]
            .iter()
            .any(|p| source.starts_with(p))
        {
            continue;
        }
        let bundle_name = mark
            .get("bundle")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(key) = bundle_name.or_else(|| {
            mark.get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        }) else {
            continue;
        };
        let entry = grouped.entry(key.to_string()).or_insert_with(|| {
            let path_key = if bundle_name.is_some() {
                "bundle_path"
            } else {
                "path"
            };
            let path_val = mark
                .get(path_key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let commit = mark
                .get("commit")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let license = mark
                .get("license")
                .and_then(Value::as_str)
                .unwrap_or("unknown (외부 GitHub)")
                .to_string();
            InstalledExternalPack {
                name: key.to_string(),
                source: source.to_string(),
                commit,
                path: path_val,
                bundle: bundle_name.is_some(),
                license,
                folders: Vec::new(),
            }
        });
        entry.folders.push(folder);
    }
    grouped.into_values().collect()
}
