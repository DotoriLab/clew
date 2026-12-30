//! V6-06 `clew profile export / import` 스냅샷 생성 · 검증 · 미리보기 도메인
//! (`clew/commands/profile.py` 대응, `PLAN_v2.md` 4.3 · 6장 V6-06).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use clew_contracts::{has_region_marker, ValueKind};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::read_mark;
use clew_kernel::profile_repo::{read_profile_repo_at, ProfileRepoError};
use clew_kernel::py_err::{format_python_json_decode_error, format_python_os_error};
use clew_security::scan_secrets;
use serde_json::{Map, Value};

use crate::store_read::all_installed_folders_at;

pub use crate::profile_import::{import_profile_snapshot_locked_at, ProfileImportOutcome};

pub const MAX_PROFILE_IMPORT_BYTES: u64 = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedProfileSnapshot {
    pub profile: Map<String, Value>,
    pub rules: BTreeMap<String, String>,
    pub packs: Vec<String>,
}

pub fn is_safe_profile_rule_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_guard_scan_kind(kind: ValueKind) -> bool {
    matches!(
        kind,
        ValueKind::Email
            | ValueKind::Token
            | ValueKind::PrivateKey
            | ValueKind::SecretAssign
            | ValueKind::HomePath
            | ValueKind::Username
    )
}

pub fn scan_profile_guard_issues(text: &str, label: &str) -> Vec<String> {
    scan_secrets(text, &[])
        .into_iter()
        .filter(|hit| is_guard_scan_kind(hit.kind))
        .map(|hit| format!("{label}:{}: {}", hit.line, hit.kind.korean_label()))
        .collect()
}

pub(crate) fn format_profile_repo_err(err: ProfileRepoError) -> String {
    match err {
        ProfileRepoError::MissingFile(p) => {
            format_python_os_error(&io::Error::from(io::ErrorKind::NotFound), &p)
        }
        ProfileRepoError::Io { path, error } => format_python_os_error(&error, &path),
        ProfileRepoError::Invalid(msg) => msg,
    }
}

pub(crate) fn py_repr_json_key(s: &str) -> String {
    let use_double = s.contains('\'') && !s.contains('"');
    let quote = if use_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for ch in s.chars() {
        if ch == '\\' {
            out.push_str("\\\\");
        } else if ch == quote {
            out.push('\\');
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.push(quote);
    out
}

/// 현재 `profile.json` · `rules/*.md` · 설치된 팩 목록에서 `orca.vault` 개인 경로를 뺀 스냅샷 JSON 객체를 만든다.
pub fn build_profile_snapshot_at(home: &Path) -> Result<(Value, usize, usize), String> {
    let loaded = read_profile_repo_at(home).map_err(format_profile_repo_err)?;
    let raw_obj = loaded.raw.as_object();

    let agents_val = raw_obj
        .and_then(|m| m.get("agents"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let lang_val = raw_obj
        .and_then(|m| m.get("language"))
        .cloned()
        .unwrap_or_else(|| Value::String("ko".to_string()));
    let extras_val = raw_obj
        .and_then(|m| m.get("extras"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut clean_profile = Map::new();
    clean_profile.insert("agents".to_string(), Value::Array(agents_val));
    clean_profile.insert("language".to_string(), lang_val);
    clean_profile.insert("extras".to_string(), Value::Array(extras_val));
    if let Some(orca_obj) = raw_obj
        .and_then(|m| m.get("orca"))
        .and_then(Value::as_object)
    {
        let mut clean_orca = orca_obj.clone();
        clean_orca.remove("vault");
        if !clean_orca.is_empty() {
            clean_profile.insert("orca".to_string(), Value::Object(clean_orca));
        }
    }

    let rules_root = home.join(".clew").join("profile").join("rules");
    let mut rules_map = Map::new();
    if rules_root.is_dir() && !is_link(&rules_root) {
        if let Ok(rd) = fs::read_dir(&rules_root) {
            let mut files: Vec<_> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
            files.sort();
            for path in files {
                let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !is_link(&path) && path.is_file() && is_safe_profile_rule_filename(fname) {
                    let bytes = fs::read(&path).map_err(|e| format_python_os_error(&e, &path))?;
                    let txt = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
                    rules_map.insert(fname.to_string(), Value::String(strip_bom(txt).to_string()));
                }
            }
        }
    }

    let (folders, _) = all_installed_folders_at(home);
    let mut installed_packs = BTreeSet::new();
    for folder in folders {
        let mark = read_mark(&folder);
        if let Some(name) = mark.get("name").and_then(Value::as_str) {
            if !name.is_empty() {
                installed_packs.insert(name.to_string());
            }
        }
    }
    let packs_vec: Vec<Value> = installed_packs.into_iter().map(Value::String).collect();
    let rule_count = rules_map.len();
    let pack_count = packs_vec.len();

    let mut root = Map::new();
    root.insert("v".to_string(), Value::from(1));
    root.insert("profile".to_string(), Value::Object(clean_profile));
    root.insert("rules".to_string(), Value::Object(rules_map));
    root.insert("packs".to_string(), Value::Array(packs_vec));
    Ok((Value::Object(root), rule_count, pack_count))
}

/// 스냅샷 파일을 읽고 크기(1MB) · 비밀값 · 스키마(`v == 1`, 안전 규칙 파일명, 관리 구간 마커 금지)를 검증한다.
pub fn load_and_validate_profile_snapshot(src: &Path) -> Result<ValidatedProfileSnapshot, String> {
    if is_link(src) || !src.is_file() {
        return Err(format!(
            "읽을 수 없거나 1MB를 넘는 파일이다: {}",
            src.display()
        ));
    }
    let meta = fs::metadata(src)
        .map_err(|_| format!("읽을 수 없거나 1MB를 넘는 파일이다: {}", src.display()))?;
    if meta.len() > MAX_PROFILE_IMPORT_BYTES {
        return Err(format!(
            "읽을 수 없거나 1MB를 넘는 파일이다: {}",
            src.display()
        ));
    }
    let bytes = fs::read(src).map_err(|e| format_python_os_error(&e, src))?;
    let utf8 = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let raw = strip_bom(utf8);

    let label = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("snapshot.json");
    let mut issues = scan_profile_guard_issues(raw, label);
    let parsed: Value =
        serde_json::from_str(raw).map_err(|e| format_python_json_decode_error(raw, &e))?;

    let v_ok = parsed
        .as_object()
        .and_then(|m| m.get("v"))
        .is_some_and(|v| !v.is_boolean() && v.as_i64() == Some(1));
    if !v_ok {
        if !issues.is_empty() {
            let top5 = issues.into_iter().take(5).collect::<Vec<_>>().join(", ");
            return Err(format!(
                "비밀값 또는 개인 경로가 포함돼 가져오기를 차단했다: {top5}"
            ));
        }
        return Err("지원하지 않는 스냅샷 형식이다 (v=1 필요)".to_string());
    }

    if issues.is_empty() {
        if let Some(rules_obj) = parsed
            .as_object()
            .and_then(|m| m.get("rules"))
            .and_then(Value::as_object)
        {
            for (rname, rval) in rules_obj {
                if let Some(rbody) = rval.as_str() {
                    issues.extend(scan_profile_guard_issues(rbody, rname));
                }
            }
        }
    }
    if !issues.is_empty() {
        let top5 = issues.into_iter().take(5).collect::<Vec<_>>().join(", ");
        return Err(format!(
            "비밀값 또는 개인 경로가 포함돼 가져오기를 차단했다: {top5}"
        ));
    }

    let root = parsed.as_object().expect("checked v==1 object");
    let (Some(prof_obj), Some(rules_obj)) = (
        root.get("profile").and_then(Value::as_object),
        root.get("rules").and_then(Value::as_object),
    ) else {
        return Err("profile 또는 rules 필드가 올바르지 않다".to_string());
    };

    let mut rules = BTreeMap::new();
    for (name, body_val) in rules_obj {
        let Some(body_str) = body_val.as_str() else {
            return Err(format!(
                "허용되지 않는 규칙 파일 이름 또는 본문: {}",
                py_repr_json_key(name)
            ));
        };
        if !is_safe_profile_rule_filename(name) {
            return Err(format!(
                "허용되지 않는 규칙 파일 이름 또는 본문: {}",
                py_repr_json_key(name)
            ));
        }
        if has_region_marker(body_str) {
            return Err(format!(
                "규칙 본문에 관리 구간 마커 문자열이 있다: {}",
                py_repr_json_key(name)
            ));
        }
        rules.insert(name.clone(), body_str.to_string());
    }

    let packs = match root.get("packs").and_then(Value::as_array) {
        Some(arr) => arr
            .iter()
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect(),
        None => Vec::new(),
    };

    Ok(ValidatedProfileSnapshot {
        profile: prof_obj.clone(),
        rules,
        packs,
    })
}

/// `profile import` 미리보기 문자열: 규칙별 신규/덮어쓰기 여부 및 `extras` · `orca` 설정 병합 항목을 표시한다.
pub fn describe_profile_import_preview_at(
    home: &Path,
    raw_file: &str,
    snap: &ValidatedProfileSnapshot,
) -> String {
    let rules_root = home.join(".clew").join("profile").join("rules");
    let rules_label = if snap.rules.is_empty() {
        "(없음)".to_string()
    } else {
        snap.rules
            .keys()
            .map(|name| {
                let state = if rules_root.join(name).exists() {
                    "덮어쓰기"
                } else {
                    "신규"
                };
                format!("{name} ({state})")
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    let cur_obj = read_profile_repo_at(home)
        .ok()
        .and_then(|l| l.raw.as_object().cloned());
    let cur_extras = cur_obj
        .as_ref()
        .and_then(|m| m.get("extras"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let cur_orca = cur_obj
        .as_ref()
        .and_then(|m| m.get("orca"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let mut merge_parts = Vec::new();
    if let Some(inc_extras) = snap.profile.get("extras").and_then(Value::as_array) {
        let added: Vec<String> = inc_extras
            .iter()
            .filter(|v| !cur_extras.contains(v))
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
            .collect();
        if !added.is_empty() {
            merge_parts.push(format!("extras 추가({})", added.join(", ")));
        }
    }
    if let Some(inc_orca) = snap.profile.get("orca").and_then(Value::as_object) {
        let mut keys: Vec<&str> = inc_orca
            .iter()
            .filter(|(k, v)| k.as_str() != "vault" && cur_orca.get(*k) != Some(*v))
            .map(|(k, _)| k.as_str())
            .collect();
        keys.sort_unstable();
        if !keys.is_empty() {
            merge_parts.push(format!("orca 반영({})", keys.join(", ")));
        }
    }
    let merge_label = if merge_parts.is_empty() {
        "(변경 없음)".to_string()
    } else {
        merge_parts.join(" · ")
    };

    let mut lines = vec![
        format!("가져올 스냅샷: {raw_file}"),
        format!("  규칙 파일 {}개: {rules_label}", snap.rules.len()),
        format!("  설정 병합: {merge_label}"),
    ];
    if !snap.packs.is_empty() {
        lines.push(format!(
            "  참고 팩 목록 ({}개, 별도 설치): {}",
            snap.packs.len(),
            snap.packs.join(", ")
        ));
    }
    lines.join("\n")
}
