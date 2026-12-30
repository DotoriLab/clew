//! 에이전트 설정 파일 해시 스냅샷 및 외부 변경 감지 (`clew/core/watch.py` · `clew doctor --watch / --snapshot`, V4-09).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_agents::global_instruction_file_at;
use clew_contracts::{sha256_hex, AgentId};
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use serde_json::Value;

const MAX_HASH_BYTES: u64 = 5 * 1024 * 1024;

pub fn snapshot_file_at(home: &Path) -> PathBuf {
    home.join(".clew").join("snapshots.json")
}

pub fn tracked_paths_at(home: &Path) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = AgentId::ALL
        .into_iter()
        .map(|a| global_instruction_file_at(home, a))
        .collect();
    candidates.push(home.join(".claude").join("settings.json"));
    candidates.push(home.join(".codex").join("hooks.json"));
    candidates.push(home.join(".codex").join("config.toml"));
    candidates.push(home.join(".gemini").join("config").join("hooks.json"));
    candidates
}

fn file_digest_short(path: &Path) -> Option<String> {
    if !path.is_file() || is_link(path) {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_HASH_BYTES {
        return Some("oversized".to_string());
    }
    let bytes = fs::read(path).ok()?;
    let full_hex = sha256_hex(&bytes);
    Some(full_hex[..16].to_string())
}

pub fn capture_at(home: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in tracked_paths_at(home) {
        if let Some(digest) = file_digest_short(&path) {
            out.push((path.to_string_lossy().into_owned(), digest));
        }
    }
    out
}

pub fn save_snapshot_at(home: &Path) -> io::Result<Vec<(String, String)>> {
    let snap = capture_at(home);
    let encoded = if snap.is_empty() {
        "{\n  \"v\": 1,\n  \"files\": {}\n}\n".to_string()
    } else {
        let mut entries = Vec::with_capacity(snap.len());
        for (p, digest) in &snap {
            let kj = serde_json::to_string(p)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            let vj = serde_json::to_string(digest)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            entries.push(format!("    {kj}: {vj}"));
        }
        format!(
            "{{\n  \"v\": 1,\n  \"files\": {{\n{}\n  }}\n}}\n",
            entries.join(",\n")
        )
    };
    write_atomic_bytes(&snapshot_file_at(home), encoded.as_bytes(), true)?;
    Ok(snap)
}

/// `(기준 스냅샷 존재 여부, [(상태: 추가됨|사라짐|바뀜, 경로)])` (`watch.py:diff_snapshot`).
pub fn diff_snapshot_at(home: &Path) -> (bool, Vec<(&'static str, String)>) {
    let path = snapshot_file_at(home);
    if !path.is_file() {
        return (false, Vec::new());
    }
    let Ok(raw_text) = fs::read_to_string(&path) else {
        return (false, Vec::new());
    };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(strip_bom(&raw_text)) else {
        return (false, Vec::new());
    };
    let Some(old_obj) = obj.get("files").and_then(Value::as_object) else {
        return (false, Vec::new());
    };

    let cur_list = capture_at(home);
    let cur_map: std::collections::BTreeMap<&str, &str> = cur_list
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let mut all_keys: BTreeSet<&str> = old_obj.keys().map(String::as_str).collect();
    for (k, _) in &cur_list {
        all_keys.insert(k.as_str());
    }

    let mut changes = Vec::new();
    for k in all_keys {
        let old_val = old_obj.get(k).and_then(Value::as_str);
        let cur_val = cur_map.get(k).copied();
        match (old_val, cur_val) {
            (None, Some(_)) => changes.push(("추가됨", k.to_string())),
            (Some(_), None) => changes.push(("사라짐", k.to_string())),
            (Some(o), Some(c)) if o != c => changes.push(("바뀜", k.to_string())),
            _ => {}
        }
    }
    (true, changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_diffs_tracked_agent_settings_snapshots() {
        let home = std::env::temp_dir().join(format!("clew-inst-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".claude")).unwrap();

        assert_eq!(diff_snapshot_at(&home), (false, Vec::new()));
        let settings = home.join(".claude").join("settings.json");
        fs::write(&settings, "{\"hooks\":{}}\n").unwrap();

        let saved = save_snapshot_at(&home).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(diff_snapshot_at(&home), (true, Vec::new()));

        fs::write(&settings, "{\"hooks\":{\"Stop\":[]}}\n").unwrap();
        let (exists, changes) = diff_snapshot_at(&home);
        assert!(exists);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].0, "바뀜");

        let _ = fs::remove_dir_all(&home);
    }
}
