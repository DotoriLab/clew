//! `clew doctor` 환경 · `runtime.json` · 바이너리 해시 · `git` 실행 점검기 (V4-09 · V7-02).

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_agents::{
    agent_event_commands, bin_dir_at, clew_bin_file_at, clew_sh_bin_file_at, exe_name,
    hook_bin_file_at, hook_settings_file_at,
};
use clew_contracts::{AgentId, InstallMode};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::sha256_file;
use clew_kernel::runtime::RUNTIME_MAX_BYTES;
use clew_kernel::settings_edit::extract_ordered_top_keys;
use clew_platform::{resolve_in_path, run_process, ProcessSpec};
use serde_json::{Map, Value};

use crate::doctor::{is_native_clew_command, monitored_events_at, profile_agents_at, DoctorEnv};
use crate::query::is_clew_shim;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEV_INSTALL_MODE_REASON: &str = "개발 직결 모드(install_mode=dev)로 설치되어 있다";
pub const DEV_INSTALL_MODE_FIX: &str =
    "정식 로컬 사본으로 전환하려면 cargo xtask install을 실행한다";

/// `runtime.json`에 유효한 `install_mode` 키가 있으면 그 값을 돌려준다 (`None`이면 미기록 또는 읽기 불가).
pub fn runtime_install_mode_at(home: &Path) -> Option<InstallMode> {
    let (obj, _) = read_raw_runtime_map_with_hash_order(home)?;
    match obj.get("install_mode")?.as_str()? {
        "local" => Some(InstallMode::Local),
        "dev" => Some(InstallMode::Dev),
        "slot" => Some(InstallMode::Slot),
        _ => None,
    }
}

/// `install_mode == "dev"`일 때 `doctor`가 항상 출력할 경고 행 (`V5-08`).
pub fn dev_install_mode_warnings_at(env: &DoctorEnv) -> Vec<(String, String)> {
    if runtime_install_mode_at(&env.home) == Some(InstallMode::Dev) {
        vec![(
            DEV_INSTALL_MODE_REASON.to_string(),
            DEV_INSTALL_MODE_FIX.to_string(),
        )]
    } else {
        Vec::new()
    }
}

fn is_sha256_hex_lower(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn runs_command(exe: &Path, args: &[&str]) -> bool {
    let mut spec = ProcessSpec::new(exe.to_path_buf());
    spec.args = args.iter().map(OsString::from).collect();
    spec.timeout = PROBE_TIMEOUT;
    run_process(&spec).is_ok_and(|o| o.success())
}

pub fn is_checkout_dir(candidate: &Path) -> bool {
    candidate.is_absolute()
        && !is_link(candidate)
        && candidate.is_dir()
        && candidate.join("Cargo.toml").is_file()
        && candidate.join("crates").join("clew-contracts").is_dir()
}

fn find_checkout_in_ancestors(start: &Path) -> Option<PathBuf> {
    for anc in start.ancestors().take(6) {
        if is_checkout_dir(anc) {
            return Some(anc.to_path_buf());
        }
    }
    None
}

/// 빌드 머신 경로(`CARGO_MANIFEST_DIR`)를 바이너리에 박지 않고 `runtime.json`의 `dev_repo_root`,
/// 실행 파일·작업 폴더 상위 경로 순으로 개발 트리 루트를 찾는다.
pub fn detect_checkout_root_at(home: &Path) -> Option<PathBuf> {
    if let Some((obj, _)) = read_raw_runtime_map_with_hash_order(home) {
        if obj.get("install_mode").and_then(Value::as_str) == Some("slot") {
            return None;
        }
        if let Some(dev_raw) = obj
            .get("dev_repo_root")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let candidate = PathBuf::from(dev_raw);
            if is_checkout_dir(&candidate) {
                return Some(candidate);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(found) = find_checkout_in_ancestors(&exe) {
            return Some(found);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(found) = find_checkout_in_ancestors(&cwd) {
            return Some(found);
        }
    }
    if let Ok(env_root) = std::env::var("CLEW_DEV_REPO_ROOT") {
        let candidate = PathBuf::from(env_root);
        if is_checkout_dir(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn runtime_problem_at(env: &DoctorEnv) -> Option<String> {
    let path = env.home.join(".clew").join("runtime.json");
    if is_link(&path) {
        return Some(format!("runtime.json이 링크다: {}", path.display()));
    }
    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Some("runtime.json이 없다".to_string())
        }
        Err(_) => return Some("runtime.json을 읽지 못했다".to_string()),
    };
    let mut raw = Vec::new();
    if file
        .by_ref()
        .take((RUNTIME_MAX_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() > RUNTIME_MAX_BYTES
    {
        return Some("runtime.json을 읽지 못했다".to_string());
    }
    let Ok(text) = std::str::from_utf8(&raw) else {
        return Some("runtime.json을 읽지 못했다".to_string());
    };
    let Ok(val) = serde_json::from_str::<Value>(strip_bom(text)) else {
        return Some("runtime.json을 읽지 못했다".to_string());
    };

    let Some(obj) = val.as_object() else {
        return Some("runtime.json을 읽지 못했다".to_string());
    };
    let explicit_install_mode = match obj.get("install_mode") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s == "local" => Some(InstallMode::Local),
        Some(Value::String(s)) if s == "dev" => Some(InstallMode::Dev),
        Some(Value::String(s)) if s == "slot" => Some(InstallMode::Slot),
        Some(_) => return Some("runtime.json의 install_mode 형식이 틀렸다".to_string()),
    };
    if explicit_install_mode == Some(InstallMode::Slot) && obj.contains_key("dev_repo_root") {
        return Some("runtime.json의 slot 모드에는 dev_repo_root를 둘 수 없다".to_string());
    }
    let requires_dev_repo_root = match explicit_install_mode {
        Some(mode) => mode == InstallMode::Dev,
        None => env.is_checkout(),
    };
    if let Some(dev_val) = obj.get("dev_repo_root") {
        let Some(dev_root) = dev_val.as_str().filter(|s| !s.is_empty()) else {
            return Some("runtime.json에 dev_repo_root 경로가 없다".to_string());
        };
        let root_path = Path::new(dev_root);
        if !root_path.is_absolute() {
            return Some(format!(
                "runtime.json의 dev_repo_root가 절대 경로가 아니다: {dev_root}"
            ));
        }
        if is_link(root_path) {
            return Some(format!(
                "runtime.json의 dev_repo_root가 링크 · 정션이다: {dev_root}"
            ));
        }
        let valid_tree = is_checkout_dir(root_path);
        if !valid_tree {
            return Some(format!(
                "runtime.json의 dev_repo_root가 유효한 개발 트리가 아니다: {dev_root}"
            ));
        }
    } else if requires_dev_repo_root {
        return Some("runtime.json에 dev_repo_root 경로가 없다".to_string());
    }
    None
}

fn scan_json_string_end(bytes: &[u8], start_quote: usize) -> usize {
    let mut i = start_quote + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i] == b'"' {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn extract_nested_object_ordered_keys(json_text: &str, top_key: &str) -> Vec<String> {
    let bytes = json_text.as_bytes();
    let mut result = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let end = scan_json_string_end(bytes, i);
                if depth == 1 {
                    let mut j = end;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if bytes.get(j) == Some(&b':')
                        && serde_json::from_str::<String>(&json_text[i..end])
                            .is_ok_and(|k| k == top_key)
                    {
                        let mut k = j + 1;
                        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        if bytes.get(k) == Some(&b'{') {
                            let obj_start = k;
                            let mut obj_depth = 0usize;
                            let mut m = k;
                            while m < bytes.len() {
                                match bytes[m] {
                                    b'{' | b'[' => {
                                        obj_depth += 1;
                                        m += 1;
                                    }
                                    b'}' | b']' => {
                                        obj_depth = obj_depth.saturating_sub(1);
                                        m += 1;
                                        if obj_depth == 0 {
                                            break;
                                        }
                                    }
                                    b'"' => m = scan_json_string_end(bytes, m),
                                    _ => m += 1,
                                }
                            }
                            result = extract_ordered_top_keys(&json_text[obj_start..m]);
                            i = m;
                            continue;
                        }
                    }
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    result
}

fn read_raw_runtime_map_with_hash_order(home: &Path) -> Option<(Map<String, Value>, Vec<String>)> {
    let path = home.join(".clew").join("runtime.json");
    if is_link(&path) {
        return None;
    }
    let file = File::open(&path).ok()?;
    let mut raw = Vec::new();
    file.take((RUNTIME_MAX_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > RUNTIME_MAX_BYTES {
        return None;
    }
    let text = strip_bom(std::str::from_utf8(&raw).ok()?);
    match serde_json::from_str::<Value>(text).ok()? {
        Value::Object(m) if !m.is_empty() => {
            let order = extract_nested_object_ordered_keys(text, "bin_hashes");
            Some((m, order))
        }
        _ => None,
    }
}

fn uses_native_hook_entry(home: &Path) -> bool {
    let events = monitored_events_at(home);
    let ev_refs: Vec<&str> = events.iter().map(String::as_str).collect();
    let agents = profile_agents_at(home).unwrap_or_else(|| AgentId::ALL.to_vec());
    for agent in agents {
        for (_, cmd) in agent_event_commands(&hook_settings_file_at(home, agent), agent, &ev_refs) {
            if is_native_clew_command(&cmd) {
                return true;
            }
        }
    }
    false
}

fn bin_path_for(home: &Path, name: &str) -> PathBuf {
    match name {
        "clew-hook" => hook_bin_file_at(home),
        "clew-sh" => clew_sh_bin_file_at(home),
        "clew" => clew_bin_file_at(home),
        other => {
            let fname = if other.contains('.') {
                other.to_string()
            } else {
                exe_name(other)
            };
            bin_dir_at(home).join(fname)
        }
    }
}

pub fn bin_problems_at(env: &DoctorEnv) -> Vec<(String, String)> {
    let Some((data, mut ordered_names)) = read_raw_runtime_map_with_hash_order(&env.home) else {
        return Vec::new();
    };
    let fix = env.repair_command();
    if data.get("install_mode").and_then(Value::as_str) == Some("slot") {
        return crate::slot_doctor::slot_bin_problems_at(&env.home, &fix);
    }
    let bin_folder = bin_dir_at(&env.home);
    if is_link(&bin_folder) {
        return vec![(
            format!(
                "~/.clew/bin 폴더가 링크 · 정션이다: {}",
                bin_folder.display()
            ),
            fix,
        )];
    }

    let empty_hashes = Map::new();
    let hashes = match data.get("bin_hashes") {
        None | Some(Value::Null) => &empty_hashes,
        Some(Value::Object(m)) => m,
        Some(_) => return vec![("runtime.json의 bin_hashes 형식이 틀렸다".to_string(), fix)],
    };

    let mut problems = Vec::new();
    let hook_bin = hook_bin_file_at(&env.home);
    if !hashes.contains_key("clew-hook") {
        if fs::symlink_metadata(&hook_bin).is_ok() {
            problems.push((
                "runtime.json에 clew-hook 해시가 없다".to_string(),
                fix.clone(),
            ));
        } else if uses_native_hook_entry(&env.home) {
            problems.push((
                format!("설치된 실행 파일이 없다: {}", hook_bin.display()),
                fix.clone(),
            ));
        }
    }

    let sh_bin = clew_sh_bin_file_at(&env.home);
    if !hashes.contains_key("clew-sh") && fs::symlink_metadata(&sh_bin).is_ok() {
        problems.push((
            "runtime.json에 clew-sh 해시가 없다".to_string(),
            fix.clone(),
        ));
    }

    let clew_bin = clew_bin_file_at(&env.home);
    if !hashes.contains_key("clew")
        && fs::symlink_metadata(&clew_bin).is_ok()
        && !is_clew_shim(&clew_bin)
    {
        problems.push(("runtime.json에 clew 해시가 없다".to_string(), fix.clone()));
    }

    for key in hashes.keys() {
        if !ordered_names.contains(key) {
            ordered_names.push(key.clone());
        }
    }

    for name in &ordered_names {
        let Some(expected_val) = hashes.get(name.as_str()) else {
            continue;
        };
        if name.is_empty() {
            problems.push((
                "runtime.json의 bin_hashes 형식이 틀렸다".to_string(),
                fix.clone(),
            ));
            continue;
        }
        let Some(expected) = expected_val.as_str().filter(|s| is_sha256_hex_lower(s)) else {
            problems.push((
                format!("runtime.json의 {name} 해시 형식이 틀렸다"),
                fix.clone(),
            ));
            continue;
        };
        let target = bin_path_for(&env.home, name);
        if is_link(&target) {
            problems.push((
                format!("설치된 실행 파일이 링크다: {}", target.display()),
                fix.clone(),
            ));
            continue;
        }
        if !target.is_file() {
            problems.push((
                format!("설치된 실행 파일이 없다: {}", target.display()),
                fix.clone(),
            ));
            continue;
        }
        match sha256_file(&target) {
            Ok(actual) => {
                if actual != expected {
                    problems.push((
                        format!(
                            "실행 파일 해시가 runtime.json과 다르다 ({name}): {}",
                            target.display()
                        ),
                        fix.clone(),
                    ));
                }
            }
            Err(err) => problems.push((
                format!(
                    "설치된 실행 파일을 읽지 못했다 ({name}): {} ({err})",
                    target.display()
                ),
                fix.clone(),
            )),
        }
    }
    problems
}

pub fn git_problem() -> Option<String> {
    let ok = resolve_in_path("git").is_some_and(|g| runs_command(&g, &["--version"]));
    if ok {
        None
    } else {
        Some("git을 실행하지 못했다".to_string())
    }
}
