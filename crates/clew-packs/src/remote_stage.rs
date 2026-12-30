//! V6-03 원격 · 로컬 스킬 팩 스테이징, 멀티스킬 번들 탐색, 파일별 SHA-256 해시 · 링크 · 경로 이탈 검증
//! (`clew/core/packs.py:stage_pack_bundle` · `pack_store.py:source_files` 대응).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use clew_kernel::atomic::is_link;
use clew_kernel::pack_store::{remove_tree, sha256_file, MARK, MAX_BYTES, MAX_FILES};
use serde_json::{Map, Value};

use crate::manifest::{is_safe_rel_subpath_str, is_valid_pack_name, PackManifestItem};
use crate::remote::{PackError, GIT_TIMEOUT};
use crate::remote_git::{download_pack_repo, ensure_no_git_links_in_scope, os_safe_temp_root};

static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedPack {
    pub source: PathBuf,
    pub files: Vec<PathBuf>,
    pub hashes: BTreeMap<String, String>,
}

/// 임시 스테이징 폴더(`clew-pack-*`) 수명 관리 핸들. 거부·오류·Drop 시 자동 삭제한다.
#[derive(Debug)]
pub struct StagedPackBundle {
    temp_dir: Option<PathBuf>,
    pub items: Vec<(PackManifestItem, StagedPack)>,
}

impl StagedPackBundle {
    pub fn temp_dir(&self) -> Option<&Path> {
        self.temp_dir.as_deref()
    }

    pub fn cleanup(&mut self, warnings: &mut Vec<String>) {
        if let Some(dir) = self.temp_dir.take() {
            if fs::symlink_metadata(&dir).is_ok() {
                if let Err(err) = remove_tree(&dir) {
                    warnings.push(format!(
                        "{}: 임시 폴더를 지우지 못했다: {err}",
                        dir.display()
                    ));
                }
            }
        }
    }
}

impl Drop for StagedPackBundle {
    fn drop(&mut self) {
        if let Some(dir) = self.temp_dir.take() {
            let _ = remove_tree(&dir);
        }
    }
}

fn create_unique_stage_temp_dir(custom_root: Option<&Path>) -> Result<PathBuf, PackError> {
    let base = match custom_root {
        Some(r) => r.to_path_buf(),
        None => os_safe_temp_root(),
    };
    if is_link(&base) {
        return Err(PackError(format!(
            "임시 루트가 심볼릭 링크 · 정션이다: {}",
            base.display()
        )));
    }
    fs::create_dir_all(&base).map_err(|e| PackError(format!("임시 폴더 준비 실패: {e}")))?;
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = base.join(format!("clew-pack-{pid}-{seq}"));
        match fs::create_dir(&cand) {
            Ok(()) => return Ok(cand),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(PackError(format!("임시 스테이징 폴더 생성 실패: {e}"))),
        }
    }
    Err(PackError(
        "임시 스테이징 폴더 이름을 확보하지 못했다".into(),
    ))
}

pub(crate) fn rel_to_posix(rel: &Path) -> Result<String, PackError> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => {
                let txt = s
                    .to_str()
                    .ok_or_else(|| PackError("유효하지 않은 UTF-8 파일 이름이다".into()))?;
                parts.push(txt);
            }
            _ => {
                return Err(PackError(format!(
                    "경로 이탈 구성요소가 포함돼 있다: {}",
                    rel.display()
                )))
            }
        }
    }
    if parts.is_empty() {
        return Err(PackError("빈 상대 경로다".into()));
    }
    Ok(parts.join("/"))
}

fn ensure_no_intermediate_links(repo: &Path, target: &Path) -> Result<(), PackError> {
    if is_link(repo) || is_link(target) {
        return Err(PackError(format!(
            "심볼릭 링크 · 정션 경로는 허용하지 않는다: {}",
            target.display()
        )));
    }
    if let Ok(rel) = target.strip_prefix(repo) {
        let mut cur = repo.to_path_buf();
        for comp in rel.components() {
            match comp {
                Component::Normal(seg) => {
                    cur.push(seg);
                    if is_link(&cur) {
                        return Err(PackError(format!(
                            "심볼릭 링크 · 정션 하위 폴더는 허용하지 않는다: {}",
                            cur.display()
                        )));
                    }
                }
                Component::CurDir => {}
                _ => {
                    return Err(PackError(format!(
                        "원본 폴더가 없거나 저장소 밖이다: {}",
                        target.display()
                    )))
                }
            }
        }
    }
    Ok(())
}

fn walk_skill_files(
    root: &Path,
    cur: &Path,
    files: &mut Vec<PathBuf>,
    total_bytes: &mut usize,
    max_files: usize,
    max_bytes: usize,
) -> Result<(), PackError> {
    let rd = fs::read_dir(cur).map_err(|e| PackError(format!("{}: {e}", cur.display())))?;
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if is_link(&path) {
            return Err(PackError(format!(
                "심볼릭 링크 · 정션이 포함된 팩은 설치할 수 없다: {}",
                path.display()
            )));
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Err(PackError(
                "유효하지 않은 UTF-8 파일 이름이 포함돼 있다".into(),
            ));
        };
        if name.eq_ignore_ascii_case(".git") || name == "__pycache__" || name == MARK {
            continue;
        }
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| PackError(format!("{}: {e}", path.display())))?;
        if meta.is_dir() {
            walk_skill_files(root, &path, files, total_bytes, max_files, max_bytes)?;
        } else if meta.is_file() {
            *total_bytes = total_bytes.saturating_add(meta.len() as usize);
            let rel = path
                .strip_prefix(root)
                .map_err(|e| PackError(e.to_string()))?
                .to_path_buf();
            let _ = rel_to_posix(&rel)?;
            files.push(rel);
            if files.len() > max_files || *total_bytes > max_bytes {
                return Err(PackError(format!(
                    "팩이 너무 크다 (파일 {max_files}개 · 5MB까지)"
                )));
            }
        } else {
            return Err(PackError(format!(
                "일반 파일이 아닌 항목이 포함돼 있다: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

/// 원본 저장소(`repo`) 안의 스킬 폴더(`origin`)를 검증하고 복사할 파일 상대 경로와 SHA-256 해시를 수집한다 (`pack_store.py:source_files`).
pub fn collect_source_files_with_limits(
    repo: &Path,
    origin: &Path,
    max_files: usize,
    max_bytes: usize,
) -> Result<StagedPack, PackError> {
    let origin_name = origin
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    ensure_no_intermediate_links(repo, origin)?;
    let repo_root = fs::canonicalize(repo)
        .map_err(|_| PackError(format!("원본 폴더가 없거나 저장소 밖이다: {origin_name}")))?;
    let folder = fs::canonicalize(origin)
        .map_err(|_| PackError(format!("원본 폴더가 없거나 저장소 밖이다: {origin_name}")))?;
    if !folder.starts_with(&repo_root) || !folder.is_dir() {
        return Err(PackError(format!(
            "원본 폴더가 없거나 저장소 밖이다: {origin_name}"
        )));
    }
    let skill_md = folder.join("SKILL.md");
    if !skill_md.is_file() || is_link(&skill_md) {
        return Err(PackError("원본 폴더에 SKILL.md가 없다".to_string()));
    }

    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    walk_skill_files(
        &folder,
        &folder,
        &mut files,
        &mut total_bytes,
        max_files,
        max_bytes,
    )?;

    let mut hashes = BTreeMap::new();
    for rel in &files {
        let key = rel_to_posix(rel)?;
        let digest = sha256_file(&folder.join(rel)).map_err(|e| PackError(e.to_string()))?;
        hashes.insert(key, digest);
    }
    Ok(StagedPack {
        source: folder,
        files,
        hashes,
    })
}

fn discover_bundle_skills(repo: &Path, origin: &Path) -> Result<Vec<(String, PathBuf)>, PackError> {
    ensure_no_intermediate_links(repo, origin)?;
    let Ok(repo_root) = fs::canonicalize(repo) else {
        return Ok(Vec::new());
    };
    let Ok(folder) = fs::canonicalize(origin) else {
        return Ok(Vec::new());
    };
    if !folder.starts_with(&repo_root) || !folder.is_dir() {
        return Ok(Vec::new());
    }

    let mut candidates = Vec::new();
    let skills_dir = folder.join("skills");
    if is_link(&skills_dir) {
        return Err(PackError(format!(
            "심볼릭 링크 · 정션이 포함된 팩은 설치할 수 없다: {}",
            skills_dir.display()
        )));
    }
    if skills_dir.is_dir() {
        if let Ok(real_skills) = fs::canonicalize(&skills_dir) {
            if real_skills.starts_with(&repo_root) {
                candidates.push(real_skills);
            }
        }
    } else if folder.file_name().and_then(|n| n.to_str()) == Some("skills") {
        candidates.push(folder);
    }

    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for parent in candidates {
        let Ok(rd) = fs::read_dir(&parent) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if is_link(&child) {
                return Err(PackError(format!(
                    "심볼릭 링크 · 정션이 포함된 팩은 설치할 수 없다: {}",
                    child.display()
                )));
            }
            if !child.is_dir() {
                continue;
            }
            let Some(raw_name) = child.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = raw_name.to_ascii_lowercase();
            if !is_valid_pack_name(&name) || name == "evolve" || seen.contains(&name) {
                continue;
            }
            let skill_md = child.join("SKILL.md");
            if is_link(&skill_md) {
                return Err(PackError(format!(
                    "심볼릭 링크 · 정션이 포함된 팩은 설치할 수 없다: {}",
                    skill_md.display()
                )));
            }
            if skill_md.is_file() {
                seen.insert(name.clone());
                found.push((name, child));
            }
        }
    }
    Ok(found)
}

fn join_validated_subpath(repo: &Path, subpath: Option<&str>) -> Result<PathBuf, PackError> {
    let Some(raw) = subpath else {
        return Ok(repo.to_path_buf());
    };
    if !is_safe_rel_subpath_str(raw) {
        return Err(PackError(format!("path가 규칙에 맞지 않는다: {raw}")));
    }
    let mut out = repo.to_path_buf();
    for seg in raw.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
        out.push(seg);
    }
    Ok(out)
}

/// 단일 팩 또는 외부 플러그인 `skills/*` 묶음을 임시 스테이징 폴더에 내려받아 파일별 SHA-256을 계산한다 (`packs.py:stage_pack_bundle`).
pub fn stage_pack_bundle_with_options(
    packs_root: Option<&Path>,
    pack: &PackManifestItem,
    allow_file: bool,
    max_files: usize,
    max_bytes: usize,
    timeout: Duration,
    custom_temp_root: Option<&Path>,
) -> Result<StagedPackBundle, PackError> {
    let temp_dir = create_unique_stage_temp_dir(custom_temp_root)?;
    let mut guard = StagedPackBundle {
        temp_dir: Some(temp_dir.clone()),
        items: Vec::new(),
    };

    let (repo, origin, is_remote) = if pack.source == "local" {
        if pack.commit.is_some() || pack.path.is_some() {
            return Err(PackError(
                "local 출처 팩에는 commit · path를 지정할 수 없다".to_string(),
            ));
        }
        let root = packs_root
            .ok_or_else(|| PackError("로컬 팩 루트 경로(packs_root)가 없다".to_string()))?;
        (root.to_path_buf(), root.join(&pack.name), false)
    } else {
        let dl_repo = download_pack_repo(pack, &temp_dir, allow_file, timeout)?;
        let orig = join_validated_subpath(&dl_repo, pack.path.as_deref())?;
        (dl_repo, orig, true)
    };

    ensure_no_intermediate_links(&repo, &origin)?;
    let repo_canon = fs::canonicalize(&repo)
        .map_err(|e| PackError(format!("저장소 경로 해석 실패 ({}): {e}", repo.display())))?;

    let is_single_skill = fs::canonicalize(&origin).ok().is_some_and(|f| {
        let sm = f.join("SKILL.md");
        f.starts_with(&repo_canon) && f.is_dir() && sm.is_file() && !is_link(&sm)
    });

    if is_single_skill {
        if is_remote {
            let scope = pack.path.as_deref().map(|s| s.trim_matches('/'));
            ensure_no_git_links_in_scope(&repo, scope, timeout)?;
        }
        let staged = collect_source_files_with_limits(&repo, &origin, max_files, max_bytes)?;
        guard.items.push((pack.clone(), staged));
        return Ok(guard);
    }

    if is_link(&origin.join("SKILL.md")) {
        return Err(PackError(
            "심볼릭 링크 · 정션인 SKILL.md는 설치할 수 없다".to_string(),
        ));
    }

    let discovered = discover_bundle_skills(&repo, &origin)?;
    if discovered.is_empty() {
        return Err(PackError("원본 폴더에 SKILL.md가 없다".to_string()));
    }

    for (skill_name, skill_dir) in discovered {
        let rel = skill_dir
            .strip_prefix(&repo_canon)
            .map_err(|e| PackError(e.to_string()))?;
        let rel_posix = rel_to_posix(rel)?;
        if is_remote {
            ensure_no_git_links_in_scope(&repo, Some(&rel_posix), timeout)?;
        }
        let staged = collect_source_files_with_limits(&repo, &skill_dir, max_files, max_bytes)?;
        let sub_pack = PackManifestItem {
            name: skill_name,
            kind: pack.kind.clone(),
            description: pack.description.clone(),
            source: pack.source.clone(),
            commit: pack.commit.clone(),
            path: Some(rel_posix),
            license: pack.license.clone(),
            agents: pack.agents.clone(),
            bundle: Some(pack.name.clone()),
            bundle_path: pack.path.clone(),
        };
        guard.items.push((sub_pack, staged));
    }
    Ok(guard)
}

pub fn stage_pack_bundle_at(
    packs_root: Option<&Path>,
    pack: &PackManifestItem,
    allow_file: bool,
) -> Result<StagedPackBundle, PackError> {
    stage_pack_bundle_with_options(
        packs_root,
        pack,
        allow_file,
        MAX_FILES,
        MAX_BYTES,
        GIT_TIMEOUT,
        None,
    )
}

/// 설치 직전 스테이징 폴더의 링크 · 파일 목록 · 파일별 SHA-256 해시가 스테이징 시점과 100% 일치하는지 재검증한다.
pub fn verify_staged_pack(staged: &StagedPack) -> Result<Map<String, Value>, PackError> {
    let rechecked =
        collect_source_files_with_limits(&staged.source, &staged.source, MAX_FILES, MAX_BYTES)?;
    if rechecked.hashes != staged.hashes {
        return Err(PackError(
            "스테이징된 파일 목록 또는 SHA-256 해시가 검증 시점과 다르다".to_string(),
        ));
    }
    let mut map = Map::new();
    for (k, v) in &staged.hashes {
        map.insert(k.clone(), Value::String(v.clone()));
    }
    Ok(map)
}
