//! V2-03 파일 계약 스키마 메타데이터, 공통 식별자, 순수 형식·해시 검증 도우미.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ContractError;

pub const STATE_SCHEMA_JSON: &str = include_str!("../data/schemas/state.json");
pub const PROFILE_SCHEMA_JSON: &str = include_str!("../data/schemas/profile.json");
pub const RUNTIME_SCHEMA_JSON: &str = include_str!("../data/schemas/runtime.json");
pub const SIGNALS_SCHEMA_JSON: &str = include_str!("../data/schemas/signals.json");
pub const NOTIFIED_SCHEMA_JSON: &str = include_str!("../data/schemas/notified.json");
pub const PENDING_QUEUE_SCHEMA_JSON: &str = include_str!("../data/schemas/pending_queue.json");
pub const HOOK_ERRORS_SCHEMA_JSON: &str = include_str!("../data/schemas/hook_errors.json");
pub const WARN_LOG_SCHEMA_JSON: &str = include_str!("../data/schemas/warn_log.json");
pub const ALLOW_ONCE_SCHEMA_JSON: &str = include_str!("../data/schemas/allow_once.json");
pub const REGION_AND_IO_SCHEMA_JSON: &str = include_str!("../data/schemas/region_and_io.json");
pub const SNAPSHOT_SCHEMA_JSON: &str = include_str!("../data/schemas/snapshot.json");
pub const AUDIT_SCHEMA_JSON: &str = include_str!("../data/schemas/audit.json");

pub const ALL_SCHEMA_JSONS: &[(&str, &str)] = &[
    ("state", STATE_SCHEMA_JSON),
    ("profile", PROFILE_SCHEMA_JSON),
    ("runtime", RUNTIME_SCHEMA_JSON),
    ("signals", SIGNALS_SCHEMA_JSON),
    ("notified", NOTIFIED_SCHEMA_JSON),
    ("pending_queue", PENDING_QUEUE_SCHEMA_JSON),
    ("hook_errors", HOOK_ERRORS_SCHEMA_JSON),
    ("warn_log", WARN_LOG_SCHEMA_JSON),
    ("allow_once", ALLOW_ONCE_SCHEMA_JSON),
    ("region_and_io", REGION_AND_IO_SCHEMA_JSON),
    ("snapshot", SNAPSHOT_SCHEMA_JSON),
    ("audit", AUDIT_SCHEMA_JSON),
];

pub const REGION_BEGIN_MARKER: &str = "<!-- BEGIN CLEW -->";
pub const REGION_END_MARKER: &str = "<!-- END CLEW -->";

pub const ORCA_ROLES: &[&str] = &[
    "총괄",
    "설계 · 조사",
    "구현",
    "리뷰 · 통합 검증",
    "화면 검증",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentId {
    Claude,
    Codex,
    Antigravity,
}

impl AgentId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Local,
    Dev,
    Slot,
}

impl InstallMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Dev => "dev",
            Self::Slot => "slot",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConsentValue {
    Yes,
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalOp {
    Append,
    Replace,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    TurnStart,
    TurnEnd,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaFieldSpec {
    #[serde(rename = "type")]
    pub field_type: String,
    pub required: bool,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub enum_values: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionMarkersSpec {
    pub begin: String,
    pub end: String,
    pub standalone_line_only: bool,
    pub preserve_crlf_and_bom: bool,
    pub preserve_outside_bytes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsEditSpec {
    pub json_scopes: Vec<String>,
    pub created_sentinel: String,
    pub entry_tokens: Vec<String>,
    pub preserve_untouched_bytes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockContractSpec {
    pub global_lock_path: String,
    pub signal_lock_path: String,
    pub windows_primitive: String,
    pub posix_primitive: String,
    pub refuse_symlink_junction_hardlink: bool,
    pub keep_file_on_unlock: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtomicWriteContractSpec {
    pub refuse_symlink_junction_hardlink: bool,
    pub refuse_readonly: bool,
    pub create_new_sibling_temp: bool,
    pub fsync_before_replace: bool,
    pub preserve_permissions: bool,
}

/// `crates/clew-contracts/data/schemas/*.json` 규격 문서 메타데이터.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileContractSchema {
    pub version: u32,
    pub contract_id: String,
    pub path_pattern: String,
    #[serde(default)]
    pub lock_path_pattern: Option<String>,
    #[serde(default)]
    pub inbox_path_pattern: Option<String>,
    #[serde(default)]
    pub rotated_path_pattern: Option<String>,
    pub format: String,
    pub preserve_unknown_fields: bool,
    #[serde(default)]
    pub max_bytes: Option<usize>,
    #[serde(default)]
    pub rotation_max_bytes: Option<usize>,
    #[serde(default)]
    pub retention_days: Option<u32>,
    #[serde(default)]
    pub queue_cap: Option<usize>,
    #[serde(default)]
    pub expire_days: Option<u32>,
    #[serde(default)]
    pub snooze_max_days: Option<u32>,
    #[serde(default)]
    pub tmp_stale_secs: Option<u64>,
    #[serde(default)]
    pub inbox_stale_secs: Option<u64>,
    #[serde(default)]
    pub default_ttl_secs: Option<u64>,
    #[serde(default)]
    pub max_ttl_secs: Option<u64>,
    #[serde(default)]
    pub consume_once: Option<bool>,
    #[serde(default)]
    pub region_markers: Option<RegionMarkersSpec>,
    #[serde(default)]
    pub settings_edit: Option<SettingsEditSpec>,
    #[serde(default)]
    pub lock_spec: Option<LockContractSpec>,
    #[serde(default)]
    pub atomic_write_spec: Option<AtomicWriteContractSpec>,
    pub fields: BTreeMap<String, SchemaFieldSpec>,
    pub rules: Vec<String>,
}

impl FileContractSchema {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.version != 1 {
            return Err(ContractError::Validation(format!(
                "지원하지 않는 파일 스키마 version ({}): {}",
                self.contract_id, self.version
            )));
        }
        crate::validate_non_empty("contract_id", &self.contract_id)?;
        crate::validate_non_empty("path_pattern", &self.path_pattern)?;
        if !matches!(self.format.as_str(), "json" | "jsonl" | "spec") {
            return Err(ContractError::Validation(format!(
                "알 수 없는 스키마 format ({}): {}",
                self.contract_id, self.format
            )));
        }
        if self.format != "spec" && self.fields.is_empty() {
            return Err(ContractError::Validation(format!(
                "{} 스키마에 fields가 비어 있음",
                self.contract_id
            )));
        }
        if self.rules.is_empty() {
            return Err(ContractError::Validation(format!(
                "{} 스키마에 rules가 비어 있음",
                self.contract_id
            )));
        }
        for (name, field) in &self.fields {
            crate::validate_non_empty("fields.key", name)?;
            crate::validate_non_empty("fields.type", &field.field_type)?;
            crate::validate_non_empty("fields.description", &field.description)?;
        }
        Ok(())
    }
}

pub fn parse_file_schema(json: &str) -> Result<FileContractSchema, ContractError> {
    crate::queue_obs_contracts::ensure_no_duplicate_json_keys(json)?;
    let spec: FileContractSchema =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    spec.validate()?;
    Ok(spec)
}

pub fn parse_all_file_schemas() -> Result<BTreeMap<String, FileContractSchema>, ContractError> {
    let mut map = BTreeMap::new();
    for &(expected_id, raw) in ALL_SCHEMA_JSONS {
        let parsed = parse_file_schema(raw)?;
        if parsed.contract_id != expected_id {
            return Err(ContractError::Validation(format!(
                "스키마 contract_id 불일치: 기대={expected_id}, 실제={}",
                parsed.contract_id
            )));
        }
        map.insert(parsed.contract_id.clone(), parsed);
    }
    Ok(map)
}

pub fn is_hex_lower(s: &str, expected_len: usize) -> bool {
    s.len() == expected_len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn is_hex_any(s: &str, expected_len: usize) -> bool {
    s.len() == expected_len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn valid_ymd_hms(year: u32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> bool {
    if !(1..=12).contains(&month) || hour > 23 || min > 59 || sec > 59 {
        return false;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

/// `YYYY-MM-DDTHH:MM:SSZ` 문자열을 Unix epoch 초(`i64`)로 변환한다.
pub fn parse_utc_timestamp_secs(s: &str) -> Option<i64> {
    if !is_utc_timestamp(s) {
        return None;
    }
    let year = s[0..4].parse::<i64>().ok()?;
    let month = s[5..7].parse::<u32>().ok()?;
    let day = s[8..10].parse::<u32>().ok()?;
    let hour = s[11..13].parse::<i64>().ok()?;
    let min = s[14..16].parse::<i64>().ok()?;
    let sec = s[17..19].parse::<i64>().ok()?;
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + i64::from(doe) - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

/// `YYYY-MM-DDTHH:MM:SSZ` 형식 검증.
pub fn is_utc_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return false;
    }
    let Ok(year) = s[0..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = s[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = s[8..10].parse::<u32>() else {
        return false;
    };
    let Ok(hour) = s[11..13].parse::<u32>() else {
        return false;
    };
    let Ok(min) = s[14..16].parse::<u32>() else {
        return false;
    };
    let Ok(sec) = s[17..19].parse::<u32>() else {
        return false;
    };
    valid_ymd_hms(year, month, day, hour, min, sec)
}

/// `YYYYMMDDTHHMMSSZ-xxxxxx` (`clew/core/rules.py` `RULE_ID_RE`) 검증.
pub fn is_rule_id(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 23 || b[8] != b'T' || b[15] != b'Z' || b[16] != b'-' {
        return false;
    }
    if !s[0..8].bytes().all(|c| c.is_ascii_digit())
        || !s[9..15].bytes().all(|c| c.is_ascii_digit())
        || !is_hex_lower(&s[17..23], 6)
    {
        return false;
    }
    let Ok(year) = s[0..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = s[4..6].parse::<u32>() else {
        return false;
    };
    let Ok(day) = s[6..8].parse::<u32>() else {
        return false;
    };
    let Ok(hour) = s[9..11].parse::<u32>() else {
        return false;
    };
    let Ok(min) = s[11..13].parse::<u32>() else {
        return false;
    };
    let Ok(sec) = s[13..15].parse::<u32>() else {
        return false;
    };
    valid_ymd_hms(year, month, day, hour, min, sec)
}

pub fn has_region_marker(text: &str) -> bool {
    text.contains(REGION_BEGIN_MARKER) || text.contains(REGION_END_MARKER)
}

pub fn is_bidi_char(ch: char) -> bool {
    matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub fn has_control_or_bidi(text: &str, allow_lf_tab: bool) -> bool {
    text.chars().any(|ch| {
        is_bidi_char(ch) || (ch.is_control() && !(allow_lf_tab && matches!(ch, '\n' | '\t')))
    })
}

/// POSIX(`/...`) 또는 Windows 드라이브(`C:/...`, `C:\...`) · UNC(`\\server\share`) 절대 경로 모양 판정.
pub fn is_portable_abs_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.is_empty() {
        return false;
    }
    if b[0] == b'/' {
        return true;
    }
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\') {
        return true;
    }
    b.len() >= 4 && b[0] == b'\\' && b[1] == b'\\' && b[2] != b'\\'
}

/// FIPS 180-4 순수 Rust SHA-256 소문자 64자 16진수 해시 (외부 크레이트 무의존).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, &word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// 1회 허용 표식용 명령 해시(`CRLF -> LF` 및 앞뒤 ASCII 공백 제거 후 UTF-8 SHA-256).
pub fn compute_command_hash(command: &str) -> String {
    let normalized = command.replace("\r\n", "\n");
    let trimmed = normalized.trim_matches(|c: char| c.is_ascii_whitespace());
    sha256_hex(trimmed.as_bytes())
}
