//! 스킬 팩 `manifest.json` 검증 및 파싱 (`clew/core/packs.py:67-134` 대응, V4-04).

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::Path;

use clew_contracts::AgentId;
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::py_err::{format_python_json_decode_error, format_python_os_error};
use clew_kernel::rule_file::is_valid_rule_slug;
use serde_json::Value;

pub const SHIPPED_MANIFEST_JSON: &str = include_str!("../../../packs/manifest.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackManifestItem {
    pub name: String,
    pub kind: String,
    pub description: String,
    pub source: String,
    pub commit: Option<String>,
    pub path: Option<String>,
    pub license: String,
    pub agents: Vec<AgentId>,
    pub bundle: Option<String>,
    pub bundle_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackReadError(pub String);

impl fmt::Display for PackReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PackReadError {}

pub fn is_valid_pack_name(name: &str) -> bool {
    is_valid_rule_slug(name)
}

pub fn is_printable_line_str(s: &str, limit: usize) -> bool {
    let count = s.chars().count();
    if !(1..=limit).contains(&count) {
        return false;
    }
    s.chars().all(|ch| {
        !ch.is_control()
            && !(ch.is_whitespace() && ch != ' ')
            && !matches!(
                ch,
                '\u{2028}'
                    | '\u{2029}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
                    | '\u{FFF9}'..='\u{FFFB}'
            )
    })
}

fn is_printable_line(val: Option<&Value>, limit: usize) -> Option<&str> {
    let s = val?.as_str()?;
    is_printable_line_str(s, limit).then_some(s)
}

pub fn is_safe_rel_subpath_str(s: &str) -> bool {
    if !is_printable_line_str(s, 200) {
        return false;
    }
    if s.contains('\\') || s.contains(':') || s.starts_with('/') {
        return false;
    }
    !s.split('/').any(|seg| seg == ".." || seg == ".")
}

fn is_safe_rel_subpath(val: Option<&Value>) -> Option<&str> {
    let s = val?.as_str()?;
    is_safe_rel_subpath_str(s).then_some(s)
}

pub fn is_40_hex(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_pack_entry(raw: &Value, allow_file: bool) -> Result<PackManifestItem, &'static str> {
    let Some(obj) = raw.as_object() else {
        return Err("항목");
    };
    let Some(name) = obj.get("name").and_then(Value::as_str) else {
        return Err("name");
    };
    if !is_valid_pack_name(name) || name == "evolve" {
        return Err("name");
    }
    if obj.get("kind").and_then(Value::as_str) != Some("skill") {
        return Err("kind");
    }
    let Some(description) = is_printable_line(obj.get("description"), 200) else {
        return Err("description");
    };
    let Some(source) = obj.get("source").and_then(Value::as_str) else {
        return Err("source");
    };

    let (commit, subpath) = if source == "local" {
        if obj.contains_key("commit") || obj.contains_key("path") {
            return Err("commit · path (local에는 없어야 한다)");
        }
        (None, None)
    } else {
        let Some(src_str) = is_printable_line(obj.get("source"), 500) else {
            return Err("source");
        };
        let scheme_ok =
            src_str.starts_with("https://") || (allow_file && src_str.starts_with("file://"));
        if !scheme_ok {
            return Err("source");
        }
        let Some(c) = obj.get("commit").and_then(Value::as_str) else {
            return Err("commit");
        };
        if !is_40_hex(c) {
            return Err("commit");
        }
        let p = if obj.contains_key("path") {
            let Some(valid_p) = is_safe_rel_subpath(obj.get("path")) else {
                return Err("path");
            };
            Some(valid_p.to_string())
        } else {
            None
        };
        (Some(c.to_string()), p)
    };

    let Some(license) = is_printable_line(obj.get("license"), 64) else {
        return Err("license");
    };
    let Some(agents_arr) = obj.get("agents").and_then(Value::as_array) else {
        return Err("agents");
    };
    if agents_arr.is_empty() {
        return Err("agents");
    }
    let mut agents = Vec::with_capacity(agents_arr.len());
    for item in agents_arr {
        let Some(agent) = item.as_str().and_then(AgentId::parse) else {
            return Err("agents");
        };
        out_push(&mut agents, agent);
    }

    Ok(PackManifestItem {
        name: name.to_string(),
        kind: "skill".to_string(),
        description: description.to_string(),
        source: source.to_string(),
        commit,
        path: subpath,
        license: license.to_string(),
        agents,
        bundle: None,
        bundle_path: None,
    })
}

fn out_push(agents: &mut Vec<AgentId>, agent: AgentId) {
    agents.push(agent);
}

pub fn parse_manifest_str(
    text: &str,
    label: &str,
    allow_file: bool,
) -> Result<Vec<PackManifestItem>, PackReadError> {
    let stripped = strip_bom(text);
    let val: Value = serde_json::from_str(stripped).map_err(|e| {
        PackReadError(format!(
            "{label}을 읽지 못했다: {}",
            format_python_json_decode_error(stripped, &e)
        ))
    })?;

    let valid_top = val.as_object().and_then(|obj| {
        let v_ok = obj.get("v").and_then(Value::as_i64) == Some(1);
        let arr = obj.get("packs")?.as_array()?;
        v_ok.then_some(arr)
    });
    let Some(packs_arr) = valid_top else {
        return Err(PackReadError(format!(
            "{label}: 최상위는 {{\"v\": 1, \"packs\": [...]}}여야 한다"
        )));
    };

    let mut seen_names = BTreeSet::new();
    let mut items = Vec::with_capacity(packs_arr.len());
    for (idx, raw_pack) in packs_arr.iter().enumerate() {
        let num = idx + 1;
        match validate_pack_entry(raw_pack, allow_file) {
            Ok(item) => {
                if !seen_names.insert(item.name.clone()) {
                    return Err(PackReadError(format!(
                        "{label}: {num}번째 팩의 name (겹친다)이 틀렸다"
                    )));
                }
                items.push(item);
            }
            Err(problem) => {
                return Err(PackReadError(format!(
                    "{label}: {num}번째 팩의 {problem}이 틀렸다"
                )));
            }
        }
    }
    Ok(items)
}

/// `manifest.json` 전체를 검증해 읽는다. 하나라도 틀리면 전체를 거부한다 (`packs.py:load_manifest`).
pub fn load_manifest_at(
    path: &Path,
    allow_file: bool,
) -> Result<Vec<PackManifestItem>, PackReadError> {
    if is_link(path) {
        return Err(PackReadError(format!(
            "{}이 심볼릭 링크 · 정션이라 읽지 않는다",
            path.display()
        )));
    }
    let bytes = fs::read(path).map_err(|e| {
        PackReadError(format!(
            "{}을 읽지 못했다: {}",
            path.display(),
            format_python_os_error(&e, path)
        ))
    })?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| PackReadError(format!("{}을 읽지 못했다: {e}", path.display())))?;
    parse_manifest_str(text, &path.display().to_string(), allow_file)
}

pub fn load_shipped_manifest() -> Result<Vec<PackManifestItem>, PackReadError> {
    parse_manifest_str(SHIPPED_MANIFEST_JSON, "packs/manifest.json", false)
}

/// [중대 2B-2] `install_manifest_pack_at`에 전달된 `pack`이 실제 공식 매니페스트 항목과 완전히 일치하는지 검증한다.
/// 실제 계정 HOME에서는 내장 정본(`packs/manifest.json`, `allow_file=false`)만 인정하고,
/// 격리된 임시 HOME 시험에서만 `packs_root/manifest.json` 오버라이드를 허용한다.
pub fn verify_official_manifest_entry_at(
    home: &Path,
    packs_root: Option<&Path>,
    pack: &PackManifestItem,
    allow_file: bool,
) -> Result<(), PackReadError> {
    if pack.bundle.is_some() || pack.bundle_path.is_some() {
        return Err(PackReadError(format!(
            "합성 번들 하위 팩은 매니페스트 등급 1 경로로 직접 설치할 수 없다: {}",
            pack.name
        )));
    }
    if allow_file && !is_temp_home_for(home, &[home]) {
        return Err(PackReadError(
            "실제 계정 HOME에서는 file:// 출처(allow_file)를 허용하지 않는다".to_string(),
        ));
    }
    let active_slot_packs = crate::slot_packs::active_slot_packs_root_at(home);
    let official_entries = match packs_root {
        Some(root)
            if (is_temp_home_for(home, &[home, root])
                || (!allow_file && active_slot_packs.as_deref() == Some(root)))
                && root.join("manifest.json").is_file() =>
        {
            if is_link(root) {
                return Err(PackReadError(format!(
                    "packs_root가 심볼릭 링크 · 정션이다: {}",
                    root.display()
                )));
            }
            load_manifest_at(&root.join("manifest.json"), allow_file)?
        }
        _ => load_shipped_manifest()?,
    };

    if official_entries.iter().any(|entry| entry == pack) {
        Ok(())
    } else {
        Err(PackReadError(format!(
            "공식 매니페스트에 등록된 항목과 일치하지 않는 팩은 등급 1로 설치할 수 없다: {}",
            pack.name
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_manifest_entries_and_rejects_evolve_or_unpinned_remote() {
        let dir = std::env::temp_dir().join(format!("clew-packs-man-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let man_path = dir.join("manifest.json");

        fs::write(
            &man_path,
            r#"{"v":1,"packs":[
                {"name":"spec","kind":"skill","description":"명세 합의","source":"local","license":"MIT","agents":["claude"]},
                {"name":"ext","kind":"skill","description":"외부","source":"https://example.invalid/repo.git","commit":"0123456789abcdef0123456789abcdef01234567","license":"Apache-2.0","agents":["claude","codex"]}
            ]}"#,
        )
        .unwrap();
        let loaded = load_manifest_at(&man_path, false).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "spec");
        assert_eq!(loaded[1].agents.len(), 2);

        fs::write(
            &man_path,
            r#"{"v":1,"packs":[{"name":"evolve","kind":"skill","description":"x","source":"local","license":"MIT","agents":["claude"]}]}"#,
        )
        .unwrap();
        assert!(load_manifest_at(&man_path, false).is_err());

        fs::write(
            &man_path,
            r#"{"v":1,"packs":[{"name":"ext","kind":"skill","description":"x","source":"https://example.invalid/r.git","commit":"main","license":"MIT","agents":["claude"]}]}"#,
        )
        .unwrap();
        assert!(load_manifest_at(&man_path, false).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shipped_manifest_includes_senior_workflow_and_35_packs() {
        let shipped = load_shipped_manifest().expect("내장 packs/manifest.json 로드");
        assert_eq!(shipped.len(), 36);
        let local_count = shipped.iter().filter(|p| p.source == "local").count();
        let remote_count = shipped.iter().filter(|p| p.source != "local").count();
        assert_eq!(local_count, 27);
        assert_eq!(remote_count, 9);
        for required in ["senior-workflow", "loupe"] {
            let entry = shipped
                .iter()
                .find(|p| p.name == required)
                .unwrap_or_else(|| panic!("{required} 매니페스트 등록"));
            assert_eq!(entry.source, "local");
            let skill_md = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../packs/{required}/SKILL.md"));
            assert!(skill_md.is_file(), "packs/{required}/SKILL.md 존재");
        }
    }
}
