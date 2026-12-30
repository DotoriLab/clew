//! 결정 D10 `.py` AST 심볼 체크리스트 패커 & 누락 검증기 (`clew/core/symbol_pack.py` 대응, V4-09).
//! `clew-platform::process`로 `PATH` Python(`-I -X utf8 -B`, `PYTHON*` 환경 제거)에 내장 AST 스크립트를 전달하고,
//! `PATH`에 Python이 없으면 1줄 안내 후 건너뛴다 (`SymbolPackOutcome::SkippedNoPython`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use clew_kernel::paths::resolve_existing_or_lexical;
use clew_platform::{resolve_python_in_path, run_process, ProcessSpec};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PYTHON_NO_INSTALL_NOTICE: &str = "안내: PATH에 Python이 없어 .py 심볼 검사를 건너뛴다.";
const PYTHON_AST_TIMEOUT: Duration = Duration::from_secs(15);

const PYTHON_AST_EXTRACT_SCRIPT: &str = r#"import ast, json, pathlib, sys
results = {}
for rel, full, mode in json.load(sys.stdin):
    p = pathlib.Path(full)
    try:
        source = p.read_text(encoding="utf-8-sig", errors="replace")
        tree = ast.parse(source, filename=str(p))
    except SyntaxError as err:
        if mode == "verify":
            results[rel] = {"error": err.msg or "invalid syntax"}
        else:
            results[rel] = {"symbols": [{"kind": "syntax_error", "name": f"<SyntaxError: {err.msg}>", "line": err.lineno or 0}]}
        continue
    syms = []
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            syms.append({"kind": "func", "name": node.name, "line": node.lineno})
        elif isinstance(node, ast.ClassDef):
            syms.append({"kind": "class", "name": node.name, "line": node.lineno})
            for child in node.body:
                if isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    syms.append({"kind": "method", "name": f"{node.name}.{child.name}", "line": child.lineno})
    results[rel] = {"symbols": syms}
sys.stdout.write(json.dumps(results, ensure_ascii=False))
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolEntry {
    pub kind: String,
    pub name: String,
    pub line: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSnapshot {
    pub v: u32,
    /// 입력 순서를 유지하는 `(rel_path, symbols)` 목록 (`Python dict` 삽입 순서 보존).
    pub files: Vec<(String, Vec<SymbolEntry>)>,
}

impl PackSnapshot {
    pub fn total_symbols(&self) -> usize {
        self.files.iter().map(|(_, syms)| syms.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolPackOutcome<T> {
    Completed(T),
    SkippedNoPython,
}

#[derive(Debug, Deserialize)]
struct RawAstFileOutcome {
    #[serde(default)]
    symbols: Vec<SymbolEntry>,
    #[serde(default)]
    error: Option<String>,
}

fn has_pycache_component(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::Normal(seg) if seg == "__pycache__"))
}

fn collect_py_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_py_files_recursive(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("py") {
            out.push(path);
        }
    }
}

fn relative_posix_or_name(path: &Path, resolved_root: &Path) -> String {
    let resolved = resolve_existing_or_lexical(path).unwrap_or_else(|| path.to_path_buf());
    if let Ok(sub) = resolved.strip_prefix(resolved_root) {
        return sub.to_string_lossy().replace('\\', "/");
    }
    if cfg!(windows) {
        let root_str = resolved_root
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_string();
        let path_str = resolved.to_string_lossy().replace('\\', "/");
        let root_low = root_str.to_lowercase();
        let path_low = path_str.to_lowercase();
        if path_low.len() > root_low.len()
            && path_low.starts_with(&root_low)
            && path_str.as_bytes().get(root_str.len()) == Some(&b'/')
        {
            return path_str[root_str.len() + 1..].to_string();
        }
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn run_batch_ast(
    py_exe: &Path,
    requests: &[(String, PathBuf, &'static str)],
) -> Result<BTreeMap<String, RawAstFileOutcome>, String> {
    if requests.is_empty() {
        return Ok(BTreeMap::new());
    }
    let payload: Vec<(&str, String, &str)> = requests
        .iter()
        .map(|(rel, full, mode)| (rel.as_str(), full.to_string_lossy().into_owned(), *mode))
        .collect();
    let stdin_bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;

    let mut spec = ProcessSpec::new(py_exe.to_path_buf());
    spec.args = vec![
        OsString::from("-I"),
        OsString::from("-X"),
        OsString::from("utf8"),
        OsString::from("-B"),
        OsString::from("-c"),
        OsString::from(PYTHON_AST_EXTRACT_SCRIPT),
    ];
    spec.stdin_bytes = Some(stdin_bytes);
    spec.timeout = PYTHON_AST_TIMEOUT;
    spec.remove_env_prefixes = vec!["PYTHON".to_string()];

    let out = run_process(&spec).map_err(|e| e.to_string())?;
    if !out.success() {
        let err = out.stderr_utf8_lossy();
        return Err(format!("Python AST 추출 실패: {}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("Python AST 응답 해석 실패: {e}"))
}

/// 지정한 `py_exe`(`None`이면 `SkippedNoPython`)로 대상 경로들의 `.py` 심볼 스냅샷을 1회 호출로 추출한다 (`symbol_pack.py:pack_paths`).
pub fn pack_paths_with_exe(
    py_exe: Option<&Path>,
    paths: &[PathBuf],
    base_dir: &Path,
) -> Result<SymbolPackOutcome<PackSnapshot>, String> {
    let Some(py) = py_exe else {
        return Ok(SymbolPackOutcome::SkippedNoPython);
    };
    let root = resolve_existing_or_lexical(base_dir).unwrap_or_else(|| base_dir.to_path_buf());
    let mut ordered_rels: Vec<String> = Vec::new();
    let mut requests: Vec<(String, PathBuf, &'static str)> = Vec::new();

    for raw in paths {
        let target = if raw.is_absolute() {
            raw.clone()
        } else {
            root.join(raw)
        };
        let mut candidates = Vec::new();
        if target.is_dir() {
            collect_py_files_recursive(&target, &mut candidates);
            candidates.sort();
        } else {
            candidates.push(target);
        }
        for path in candidates {
            if !path.is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("py")
                || has_pycache_component(&path)
            {
                continue;
            }
            let rel = relative_posix_or_name(&path, &root);
            if !ordered_rels.contains(&rel) {
                ordered_rels.push(rel.clone());
            }
            if let Some(existing) = requests.iter_mut().find(|(r, _, _)| r == &rel) {
                existing.1 = path;
            } else {
                requests.push((rel, path, "pack"));
            }
        }
    }

    let mut extracted = run_batch_ast(py, &requests)?;
    let mut files = Vec::with_capacity(ordered_rels.len());
    for rel in ordered_rels {
        let syms = extracted
            .remove(&rel)
            .map(|o| o.symbols)
            .unwrap_or_default();
        files.push((rel, syms));
    }

    Ok(SymbolPackOutcome::Completed(PackSnapshot { v: 1, files }))
}

pub fn pack_paths_at(
    paths: &[PathBuf],
    base_dir: &Path,
) -> Result<SymbolPackOutcome<PackSnapshot>, String> {
    let py = resolve_python_in_path();
    pack_paths_with_exe(py.as_deref(), paths, base_dir)
}

fn validate_snapshot_files(snapshot: &Value) -> Result<&Map<String, Value>, String> {
    let Some(top_obj) = snapshot.as_object() else {
        return Err("스냅샷 최상위는 JSON 객체여야 한다.".to_string());
    };
    let Some(files_obj) = top_obj.get("files").and_then(Value::as_object) else {
        return Err("스냅샷의 `files` 필드는 JSON 객체여야 한다.".to_string());
    };
    for (rel, expected_val) in files_obj {
        let Some(arr) = expected_val.as_array() else {
            return Err(format!(
                "스냅샷의 `files[{rel:?}]` 값은 심볼 배열이어야 한다."
            ));
        };
        for sym in arr {
            let Some(sym_obj) = sym.as_object() else {
                return Err(format!(
                    "스냅샷의 `files[{rel:?}]` 원소는 심볼 객체여야 한다."
                ));
            };
            let valid_name = sym_obj
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            if !valid_name {
                return Err(format!(
                    "스냅샷의 `files[{rel:?}]` 심볼 항목에 비어 있지 않은 문자열 `name`이 필요하다."
                ));
            }
        }
    }
    Ok(files_obj)
}

/// 저장된 스냅샷 JSON 대비 사라진 파일 · 구문 오류 · 누락 심볼을 모두 검증한다 (`symbol_pack.py:verify_pack`).
/// 스냅샷 JSON 구조가 잘못되었으면 `Err`를 돌려주고, Python 미설치(`py_exe == None`) 시에도 삭제된 파일 존재 여부는 먼저 검사한다.
pub fn verify_pack_with_exe(
    py_exe: Option<&Path>,
    snapshot: &Value,
    base_dir: &Path,
) -> Result<SymbolPackOutcome<Vec<String>>, String> {
    let files_obj = validate_snapshot_files(snapshot)?;
    let root = resolve_existing_or_lexical(base_dir).unwrap_or_else(|| base_dir.to_path_buf());

    let mut sorted_entries: Vec<(&String, &Value)> = files_obj.iter().collect();
    sorted_entries.sort_by_key(|(a, _)| *a);

    let mut requests = Vec::new();
    let mut missing_only = Vec::new();
    for (rel, _) in &sorted_entries {
        let path = root.join(rel.as_str());
        if path.is_file() {
            requests.push(((*rel).clone(), path, "verify"));
        } else {
            missing_only.push(format!("{rel}: 파일 사라짐"));
        }
    }

    let Some(py) = py_exe else {
        if !missing_only.is_empty() {
            return Ok(SymbolPackOutcome::Completed(missing_only));
        }
        if requests.is_empty() {
            return Ok(SymbolPackOutcome::Completed(Vec::new()));
        }
        return Ok(SymbolPackOutcome::SkippedNoPython);
    };

    let extracted = run_batch_ast(py, &requests)?;
    let mut missing = Vec::new();

    for (rel, expected_val) in sorted_entries {
        let path = root.join(rel.as_str());
        if !path.is_file() {
            missing.push(format!("{rel}: 파일 사라짐"));
            continue;
        }
        let Some(outcome) = extracted.get(rel.as_str()) else {
            continue;
        };
        if let Some(err_msg) = &outcome.error {
            missing.push(format!("{rel}: 구문 오류 ({err_msg})"));
            continue;
        }
        let current: BTreeSet<&str> = outcome.symbols.iter().map(|s| s.name.as_str()).collect();
        if let Some(expected_arr) = expected_val.as_array() {
            for sym in expected_arr {
                let Some(sym_obj) = sym.as_object() else {
                    continue;
                };
                let name = sym_obj.get("name").and_then(Value::as_str).unwrap_or("");
                if !name.is_empty() && !current.contains(name) {
                    let line_disp = match sym_obj.get("line") {
                        Some(Value::Number(n)) => n.to_string(),
                        Some(Value::String(s)) => s.clone(),
                        _ => "?".to_string(),
                    };
                    missing.push(format!("{rel}: 심볼 누락 `{name}` (원래 L{line_disp})"));
                }
            }
        }
    }

    Ok(SymbolPackOutcome::Completed(missing))
}

pub fn verify_pack_at(
    snapshot: &Value,
    base_dir: &Path,
) -> Result<SymbolPackOutcome<Vec<String>>, String> {
    let py = resolve_python_in_path();
    verify_pack_with_exe(py.as_deref(), snapshot, base_dir)
}

/// Python `json.dumps(snap, ensure_ascii=False, indent=2) + "\n"`과 키 순서(`v` -> `files`, `kind` -> `name` -> `line`, 파일 삽입 순서)까지 바이트 단위로 동일하게 직렬화한다.
pub fn encode_snapshot_pretty(snap: &PackSnapshot) -> Result<String, String> {
    fn serialize_ordered_files<S>(
        files: &[(String, Vec<SymbolEntry>)],
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(files.len()))?;
        for (rel, syms) in files {
            map.serialize_entry(rel, syms)?;
        }
        map.end()
    }

    #[derive(Serialize)]
    struct OrderedSnapshot<'a> {
        v: u32,
        #[serde(serialize_with = "serialize_ordered_files")]
        files: &'a [(String, Vec<SymbolEntry>)],
    }

    let mut text = serde_json::to_string_pretty(&OrderedSnapshot {
        v: snap.v,
        files: &snap.files,
    })
    .map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_platform::resolve_python_in_path_with;
    use std::ffi::OsStr;

    #[test]
    fn packs_verifies_symbols_and_skips_cleanly_when_python_is_absent() {
        let dir = std::env::temp_dir().join(format!("clew-probe-pack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mod_py = dir.join("mod.py");
        fs::write(
            &mod_py,
            "class A:\n    def keep(self): pass\n    async def drop(self): pass\n\ndef top(): pass\n",
        )
        .unwrap();

        // D10: PATH에 Python이 없는 환경에서는 SkippedNoPython으로 건너뛴다.
        let no_py = resolve_python_in_path_with(Some(OsStr::new("")), None);
        assert!(no_py.is_none());
        assert_eq!(
            pack_paths_with_exe(None, std::slice::from_ref(&mod_py), &dir).unwrap(),
            SymbolPackOutcome::SkippedNoPython
        );

        let py = resolve_python_in_path().expect("테스트용 Python");
        let SymbolPackOutcome::Completed(snap) =
            pack_paths_with_exe(Some(&py), std::slice::from_ref(&mod_py), &dir).unwrap()
        else {
            panic!("Completed 기대");
        };
        assert_eq!(snap.total_symbols(), 4);

        let encoded = encode_snapshot_pretty(&snap).unwrap();
        let parsed: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(
            verify_pack_with_exe(Some(&py), &parsed, &dir).unwrap(),
            SymbolPackOutcome::Completed(Vec::new())
        );

        fs::write(
            &mod_py,
            "class A:\n    def keep(self): pass\n\ndef top(): pass\n",
        )
        .unwrap();
        let SymbolPackOutcome::Completed(missing) =
            verify_pack_with_exe(Some(&py), &parsed, &dir).unwrap()
        else {
            panic!("Completed 기대");
        };
        assert_eq!(
            missing,
            vec!["mod.py: 심볼 누락 `A.drop` (원래 L3)".to_string()]
        );

        // [경미 B-2]: 잘못된 스냅샷 JSON 형식(배열/null/숫자/문자열/files 누락·비객체/심볼 비객체)은 Err를 반환해야 한다.
        for bad in [
            serde_json::json!([]),
            serde_json::json!(null),
            serde_json::json!(42),
            serde_json::json!("str"),
            serde_json::json!({}),
            serde_json::json!({"v": 1, "files": []}),
            serde_json::json!({"v": 1, "files": {"mod.py": "not-array"}}),
            serde_json::json!({"v": 1, "files": {"mod.py": [123]}}),
            serde_json::json!({"v": 1, "files": {"mod.py": [{"kind": "func"}]}}),
        ] {
            assert!(verify_pack_with_exe(Some(&py), &bad, &dir).is_err());
            assert!(verify_pack_with_exe(None, &bad, &dir).is_err());
        }

        // [경미 B-10]: Python 미설치(None) 환경에서도 파일이 존재하면 AST만 건너뛰고(SkippedNoPython),
        // 파일이 삭제되었으면 즉시 `파일 사라짐`을 감지해야 한다.
        assert_eq!(
            verify_pack_with_exe(None, &parsed, &dir).unwrap(),
            SymbolPackOutcome::SkippedNoPython
        );
        fs::remove_file(&mod_py).unwrap();
        assert_eq!(
            verify_pack_with_exe(None, &parsed, &dir).unwrap(),
            SymbolPackOutcome::Completed(vec!["mod.py: 파일 사라짐".to_string()])
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
