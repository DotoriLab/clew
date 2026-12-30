//! `~/.clew/profile/profile.json` 읽기: `safety_gate_mode`(`CLEW_SAFETY_MODE` 상향만 허용),
//! `extras`, `language` 1회 조회 스냅샷(`HookProfile`) 및 V2-03 엄격 검증(`read_profile_strict`).

use std::env;
use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use clew_contracts::serde_json::{self, Value};
use clew_contracts::{
    is_known_extra_name, parse_profile_file, AgentId, ContractError, HookExtraFeature, ProfileFile,
    SafetyMode, DEFAULT_EXTRAS,
};

use crate::atomic::{is_link, strip_bom};
use crate::paths::{home_dir, profile_file};

pub const HOOK_PROFILE_MAX_BYTES: usize = 1024 * 1024;
pub const STRICT_PROFILE_MAX_BYTES: usize = 65_536;

#[derive(Debug)]
pub enum ProfileLoadError {
    NotFound,
    Io(String),
    Contract(ContractError),
}

impl fmt::Display for ProfileLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("profile.json 파일이 없다"),
            Self::Io(msg) => write!(f, "profile.json 읽기 실패: {msg}"),
            Self::Contract(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ProfileLoadError {}

/// 훅 디스패처가 `profile.json`을 단 1번만 읽어 얻는 런타임 설정 스냅샷.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookProfile {
    pub safety_mode: SafetyMode,
    pub language: String,
    pub extras: Vec<String>,
    pub extras_key_present: bool,
    /// 파일이 존재했으나 읽거나 해석하지 못했을 때 `hook_errors`에 남길 오류 분류명.
    pub load_error: Option<&'static str>,
}

impl HookProfile {
    pub fn has_extra(&self, extra_name: &str) -> bool {
        self.extras.iter().any(|x| x == extra_name)
    }

    pub fn has_hook_extra(&self, agent: AgentId, feature: HookExtraFeature) -> bool {
        feature
            .extra_name_for(agent)
            .is_some_and(|name| self.has_extra(name))
    }

    /// `extras` 키가 없었을 때는 `DEFAULT_EXTRAS`를, 있었을 때는(빈 배열 포함) 저장된 아는 이름 목록을 돌려준다.
    pub fn effective_known_extras(&self) -> Vec<String> {
        if !self.extras_key_present {
            return DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect();
        }
        split_known_extras(&self.extras).0
    }
}

pub fn parse_mode_str(raw: &str) -> Option<SafetyMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(SafetyMode::Off),
        "warn" => Some(SafetyMode::Warn),
        "deny" => Some(SafetyMode::Deny),
        _ => None,
    }
}

pub fn parse_profile_mode(json_text: &str, default_mode: SafetyMode) -> SafetyMode {
    let trimmed = strip_bom(json_text);
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
        return default_mode;
    };
    obj.get("safety_gate_mode")
        .and_then(Value::as_str)
        .and_then(parse_mode_str)
        .unwrap_or(default_mode)
}

/// `CLEW_SAFETY_MODE`로 가드를 끄거나 낮추는 우회를 막기 위해 강화 방향(`Off < Warn < Deny`)만 반영한다.
pub fn apply_env_override(base: SafetyMode, env_val: Option<&str>) -> SafetyMode {
    match env_val.and_then(parse_mode_str) {
        Some(env_mode) if env_mode > base => env_mode,
        _ => base,
    }
}

enum ReadTextOutcome {
    Missing,
    Text(String),
    Error(&'static str),
}

fn read_profile_text(path: &Path, max_bytes: usize) -> ReadTextOutcome {
    if is_link(path) {
        return ReadTextOutcome::Error("OSError");
    }
    let file = match File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == ErrorKind::NotFound => return ReadTextOutcome::Missing,
        Err(_) => return ReadTextOutcome::Error("OSError"),
    };
    let mut buf = Vec::new();
    if file
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .is_err()
    {
        return ReadTextOutcome::Error("OSError");
    }
    if buf.len() > max_bytes {
        return ReadTextOutcome::Error("ValueError");
    }
    match String::from_utf8(buf) {
        Ok(s) => ReadTextOutcome::Text(s),
        Err(_) => ReadTextOutcome::Error("UnicodeDecodeError"),
    }
}

pub fn read_hook_profile_at_path(
    profile_path: Option<&Path>,
    safety_env: Option<&str>,
    default_mode: SafetyMode,
) -> HookProfile {
    let mut base_mode = default_mode;
    let mut language = "ko".to_string();
    let mut extras = Vec::new();
    let mut extras_key_present = false;
    let mut load_error = None;

    if let Some(path) = profile_path {
        match read_profile_text(path, HOOK_PROFILE_MAX_BYTES) {
            ReadTextOutcome::Missing => {}
            ReadTextOutcome::Error(kind) => {
                load_error = Some(kind);
            }
            ReadTextOutcome::Text(text) => match serde_json::from_str::<Value>(strip_bom(&text)) {
                Ok(Value::Object(obj)) => {
                    if let Some(mode_val) = obj.get("safety_gate_mode").and_then(Value::as_str) {
                        if let Some(parsed) = parse_mode_str(mode_val) {
                            base_mode = parsed;
                        }
                    }
                    if let Some(lang_val) = obj.get("language").and_then(Value::as_str) {
                        if !lang_val.is_empty() {
                            language = lang_val.to_string();
                        }
                    }
                    if let Some(raw_extras) = obj.get("extras") {
                        extras_key_present = true;
                        if let Some(arr) = raw_extras.as_array() {
                            for item in arr {
                                if let Some(s) = item.as_str() {
                                    extras.push(s.to_string());
                                }
                            }
                        }
                    }
                }
                Ok(_) => {
                    load_error = Some("AttributeError");
                }
                Err(_) => {
                    load_error = Some("JSONDecodeError");
                }
            },
        }
    }

    HookProfile {
        safety_mode: apply_env_override(base_mode, safety_env),
        language,
        extras,
        extras_key_present,
        load_error,
    }
}

pub fn read_hook_profile_with(
    home: Option<&Path>,
    safety_env: Option<&str>,
    default_mode: SafetyMode,
) -> HookProfile {
    let path = home.map(|dir| dir.join(".clew").join("profile").join("profile.json"));
    read_hook_profile_at_path(path.as_deref(), safety_env, default_mode)
}

pub fn read_hook_profile(default_mode: SafetyMode) -> HookProfile {
    let home = home_dir();
    let env_val = env::var("CLEW_SAFETY_MODE").ok();
    read_hook_profile_with(Some(&home), env_val.as_deref(), default_mode)
}

pub fn resolve_safety_mode_with(
    home: Option<&Path>,
    safety_env: Option<&str>,
    default_mode: SafetyMode,
) -> SafetyMode {
    read_hook_profile_with(home, safety_env, default_mode).safety_mode
}

pub fn resolve_safety_mode(default_mode: SafetyMode) -> SafetyMode {
    read_hook_profile(default_mode).safety_mode
}

pub(crate) fn read_profile_language_at_home(home: &Path) -> String {
    let path = home.join(".clew").join("profile").join("profile.json");
    read_hook_profile_at_path(Some(&path), None, SafetyMode::Warn).language
}

/// `extras` 배열을 `(순서 유지·중복 제거된 아는 이름, 모르는 이름)`으로 분리한다 (`profile_repo.py:extras_of`).
pub fn split_known_extras(items: &[String]) -> (Vec<String>, Vec<String>) {
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for item in items {
        if is_known_extra_name(item) {
            if !known.contains(item) {
                known.push(item.clone());
            }
        } else {
            unknown.push(item.clone());
        }
    }
    (known, unknown)
}

/// V2-03 `ProfileFile` 계약을 엄격히 검증해 읽는다.
pub fn read_profile_strict_at(path: &Path) -> Result<ProfileFile, ProfileLoadError> {
    match read_profile_text(path, STRICT_PROFILE_MAX_BYTES) {
        ReadTextOutcome::Missing => Err(ProfileLoadError::NotFound),
        ReadTextOutcome::Error(kind) => Err(ProfileLoadError::Io(kind.to_string())),
        ReadTextOutcome::Text(text) => {
            parse_profile_file(strip_bom(&text)).map_err(ProfileLoadError::Contract)
        }
    }
}

pub fn read_profile_strict() -> Result<ProfileFile, ProfileLoadError> {
    read_profile_strict_at(&profile_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn hook_profile_reads_once_and_enforces_upward_only_safety_mode() {
        let dir = std::env::temp_dir().join(format!("clew-kern-prof-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let prof_dir = dir.join(".clew").join("profile");
        fs::create_dir_all(&prof_dir).unwrap();
        let prof_path = prof_dir.join("profile.json");

        // 미존재 파일: 기본 모드 + 기본 extras("codex-rules")
        let missing = read_hook_profile_with(Some(&dir), None, SafetyMode::Warn);
        assert_eq!(missing.safety_mode, SafetyMode::Warn);
        assert_eq!(missing.language, "ko");
        assert!(missing.extras.is_empty());
        assert_eq!(missing.effective_known_extras(), vec!["codex-rules"]);
        assert_eq!(missing.load_error, None);

        // BOM + 공백·대문자 모드 + extras + 상향 전용 CLEW_SAFETY_MODE
        fs::write(
            &prof_path,
            "\u{feff}{\"agents\":[\"claude\"],\"language\":\"en\",\"safety_gate_mode\":\" WARN \",\"extras\":[\"token-gate-claude\",\"future-extra\",\"token-gate-claude\"]}",
        )
        .unwrap();

        let lowered = read_hook_profile_with(Some(&dir), Some("off"), SafetyMode::Warn);
        assert_eq!(lowered.safety_mode, SafetyMode::Warn);
        assert_eq!(lowered.language, "en");
        assert!(lowered.has_hook_extra(AgentId::Claude, HookExtraFeature::TokenGate));
        assert!(!lowered.has_hook_extra(AgentId::Codex, HookExtraFeature::TokenGate));

        let raised = read_hook_profile_with(Some(&dir), Some("deny"), SafetyMode::Warn);
        assert_eq!(raised.safety_mode, SafetyMode::Deny);

        let (known, unknown) = split_known_extras(&raised.extras);
        assert_eq!(known, vec!["token-gate-claude"]);
        assert_eq!(unknown, vec!["future-extra"]);

        // 손상된 JSON은 기본값으로 폴백하고 load_error에 JSONDecodeError를 남긴다.
        fs::write(&prof_path, "{broken").unwrap();
        let broken = read_hook_profile_with(Some(&dir), None, SafetyMode::Warn);
        assert_eq!(broken.safety_mode, SafetyMode::Warn);
        assert_eq!(broken.load_error, Some("JSONDecodeError"));

        let _ = fs::remove_dir_all(&dir);
    }
}
