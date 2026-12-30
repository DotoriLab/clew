//! 스킬 팩 로컬 저장소 읽기: `.clew-pack.json` 표식 해석, SHA-256 해시, 무결성(`is_pristine`) 판정
//! (`clew/core/pack_store.py` 읽기 대응, ADR-31 · V4-03).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_contracts::serde_json::{self, Map, Value};
use clew_contracts::sha256_hex;

use crate::atomic::{is_link, strip_bom};
pub use crate::pack_store_write::{
    backup_folder_at, copy_skill_tree_with_mark, dispose_pack_folder_at, recover_interrupted_at,
    remove_pristine_tree, remove_tree, rename_into_at, rename_retry, unlink_writable,
    PackWriteMeta,
};

pub const MARK: &str = ".clew-pack.json";
pub const MAX_FILES: usize = 500;
pub const MAX_BYTES: usize = 5 * 1024 * 1024;

/// 링크 폴더가 아닌 유효한 clew 팩 폴더(`.clew-pack.json` 보유)인지 판정한다 (`pack_store.py:is_pack`).
pub fn is_pack(folder: &Path) -> bool {
    if is_link(folder) || !folder.is_dir() {
        return false;
    }
    let mark_path = folder.join(MARK);
    mark_path.is_file() && !is_link(&mark_path)
}

/// `.clew-pack.json`을 읽어 JSON 객체 맵으로 돌려준다. 없거나 깨졌거나 링크면 빈 맵 (`pack_store.py:read_mark`).
pub fn read_mark(folder: &Path) -> Map<String, Value> {
    let mark_path = folder.join(MARK);
    if is_link(folder) || is_link(&mark_path) || !mark_path.is_file() {
        return Map::new();
    }
    let Ok(bytes) = fs::read(&mark_path) else {
        return Map::new();
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Map::new();
    };
    match serde_json::from_str::<Value>(strip_bom(text)) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// 파일의 소문자 64자 SHA-256 해시를 계산한다. 링크 파일은 거부한다 (`pack_store.py:sha256` · `runtime.py:sha256_file`).
pub fn sha256_file(path: &Path) -> io::Result<String> {
    if is_link(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("링크 파일은 해시하지 않는다: {}", path.display()),
        ));
    }
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

/// 표식의 `"files"` 필드가 `{상대경로: sha256}` 문자열 맵이면 추출한다 (`pack_store.py:mark_files`).
pub fn mark_files(mark: &Map<String, Value>) -> Option<BTreeMap<String, String>> {
    let obj = mark.get("files")?.as_object()?;
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        out.insert(k.clone(), v.as_str()?.to_string());
    }
    Some(out)
}

fn rel_to_posix(rel: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        let s = comp.as_os_str().to_str()?;
        parts.push(s);
    }
    Some(parts.join("/"))
}

fn walk_pack_tree(
    root: &Path,
    current: &Path,
    recorded_dirs: &BTreeSet<String>,
    scanned: &mut BTreeMap<String, PathBuf>,
) -> bool {
    let Ok(rd) = fs::read_dir(current) else {
        return false;
    };
    for entry_res in rd {
        let Ok(entry) = entry_res else {
            return false;
        };
        let path = entry.path();
        if is_link(&path) {
            return false;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            return false;
        };
        let has_pycache = rel
            .components()
            .any(|c| c.as_os_str().to_str() == Some("__pycache__"));
        if has_pycache {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            return false;
        };
        if ft.is_dir() {
            let Some(rel_posix) = rel_to_posix(rel) else {
                return false;
            };
            if !recorded_dirs.contains(&rel_posix) {
                return false;
            }
            if !walk_pack_tree(root, &path, recorded_dirs, scanned) {
                return false;
            }
        } else if ft.is_file() {
            let Some(rel_posix) = rel_to_posix(rel) else {
                return false;
            };
            if rel_posix == MARK {
                continue;
            }
            scanned.insert(rel_posix, path);
        } else {
            return false;
        }
    }
    true
}

fn build_recorded_dirs(recorded: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut recorded_dirs = BTreeSet::new();
    for key in recorded.keys() {
        let mut cur = Path::new(key).parent();
        while let Some(parent) = cur {
            if parent.as_os_str().is_empty() {
                break;
            }
            if let Some(posix) = rel_to_posix(parent) {
                if !posix.is_empty() {
                    recorded_dirs.insert(posix);
                }
            }
            cur = parent.parent();
        }
    }
    recorded_dirs
}

fn tree_matches_recorded_hashes(folder: &Path, recorded: &BTreeMap<String, String>) -> bool {
    let recorded_dirs = build_recorded_dirs(recorded);
    let mut scanned = BTreeMap::new();
    if !walk_pack_tree(folder, folder, &recorded_dirs, &mut scanned) {
        return false;
    }
    if scanned.len() != recorded.len() {
        return false;
    }
    for (key, expected_hash) in recorded {
        let Some(actual_path) = scanned.get(key) else {
            return false;
        };
        let Ok(actual_hash) = sha256_file(actual_path) else {
            return false;
        };
        if &actual_hash != expected_hash {
            return false;
        }
    }
    true
}

/// 표식(`.clew-pack.json`)이 없는 로컬 스킬 폴더의 파일 목록 · SHA-256 해시가
/// 기준 팩(`reference_pack`)의 표식과 100% 일치하는지 검사한다 (`V5` 리뷰 치명 A).
pub fn unmarked_tree_matches_pack(unmarked_folder: &Path, reference_pack: &Path) -> bool {
    if is_link(unmarked_folder) || !unmarked_folder.is_dir() || !is_pack(reference_pack) {
        return false;
    }
    let mark = read_mark(reference_pack);
    let valid_v = mark.get("v").and_then(Value::as_i64) == Some(1);
    let valid_name = mark.get("name").is_some_and(Value::is_string);
    if !valid_v || !valid_name {
        return false;
    }
    let Some(recorded) = mark_files(&mark) else {
        return false;
    };
    tree_matches_recorded_hashes(unmarked_folder, &recorded)
}

/// 폴더가 설치된 그대로(표식 해시 · 파일 목록 일치, 링크 없음)인지 검사한다 (`pack_store.py:is_pristine`).
pub fn is_pristine(folder: &Path) -> bool {
    if !is_pack(folder) {
        return false;
    }
    let mark = read_mark(folder);
    let valid_v = mark.get("v").and_then(Value::as_i64) == Some(1);
    let valid_name = mark.get("name").is_some_and(Value::is_string);
    if !valid_v || !valid_name {
        return false;
    }
    let Some(recorded) = mark_files(&mark) else {
        return false;
    };
    tree_matches_recorded_hashes(folder, &recorded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_pristine_pack_ignores_pycache_and_detects_tampering() {
        let base = std::env::temp_dir().join(format!("clew-kern-pack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let pack_dir = base.join("demo");
        fs::create_dir_all(pack_dir.join("sub")).unwrap();

        let skill_md = pack_dir.join("SKILL.md");
        let helper_py = pack_dir.join("sub").join("run.py");
        fs::write(&skill_md, "---\nname: demo\n---\n# Demo\n").unwrap();
        fs::write(&helper_py, "print('ok')\n").unwrap();

        let h_skill = sha256_file(&skill_md).unwrap();
        let h_helper = sha256_file(&helper_py).unwrap();
        let mark_json = serde_json::json!({
            "v": 1,
            "name": "demo",
            "source": "local",
            "license": "MIT",
            "files": {
                "SKILL.md": h_skill,
                "sub/run.py": h_helper,
            }
        });
        fs::write(pack_dir.join(MARK), serde_json::to_vec(&mark_json).unwrap()).unwrap();

        assert!(is_pack(&pack_dir));
        assert!(is_pristine(&pack_dir));

        // __pycache__는 무결성 판정에서 무시한다.
        fs::create_dir_all(pack_dir.join("sub").join("__pycache__")).unwrap();
        fs::write(
            pack_dir.join("sub").join("__pycache__").join("run.pyc"),
            b"bytecode",
        )
        .unwrap();
        assert!(is_pristine(&pack_dir));

        // 기록되지 않은 빈 하위 폴더가 생기면 pristine이 아니다.
        fs::create_dir_all(pack_dir.join("extra-dir")).unwrap();
        assert!(!is_pristine(&pack_dir));
        fs::remove_dir(pack_dir.join("extra-dir")).unwrap();
        assert!(is_pristine(&pack_dir));

        // 파일 내용이 1바이트라도 바뀌면 pristine이 아니다.
        fs::write(&helper_py, "print('modified')\n").unwrap();
        assert!(!is_pristine(&pack_dir));

        let _ = fs::remove_dir_all(&base);
    }
}
