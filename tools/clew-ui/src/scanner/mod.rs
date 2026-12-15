//! 읽기 전용 관측. 이 모듈은 디스크를 바꾸지 않는다.
//! 파일 하나가 없거나 깨져도 경고로 남기고 나머지를 계속 읽는다.
//! 자산 종류를 늘리려면 모듈 1개를 만들고 `scan_home`에 1줄을 넣는다.

mod clew;
mod hooks;
mod mcp;
mod plugins;
mod skills;

use crate::fs_safe;
use crate::mask;
use crate::model::{
    Agent, AgentTokenCost, ModeInfo, Origin, PendingProposal, ScanReport, ScanWarning,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const SUMMARY_CHARS: usize = 120;
const COST_READ_LIMIT: u64 = 1024 * 1024;
const PENDING_READ_LIMIT: u64 = 64 * 1024;

/// `clew/core/cost.py`의 `estimate_tokens`와 같은 근사 공식 (ASCII 4자 = 1토큰, 그 밖 1자 = 1토큰).
pub(crate) fn estimate_tokens(text: &str) -> u64 {
    let mut ascii: u64 = 0;
    let mut non_ascii: u64 = 0;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ascii.div_ceil(4) + non_ascii
}

pub fn scan_home(home: &Path, local_app_data: Option<&Path>) -> ScanReport {
    let mut context = ScanContext {
        home,
        report: ScanReport::default(),
    };
    clew::scan_extras(&mut context);
    if let Some(local) = local_app_data {
        clew::scan_privacy(&mut context, &local.join("clew/state.json"));
    }
    let skill_tokens = skills::scan(&mut context);
    plugins::scan(&mut context);
    mcp::scan(&mut context);
    hooks::scan(&mut context);
    scan_token_costs(&mut context, skill_tokens);
    scan_pending(&mut context);
    scan_modes(&mut context);
    context.report
}

/// Python `clew/core/modes.json` 단일 정본 스키마를 컴파일 타임에 내장한다.
const MODES_SCHEMA_JSON: &str = include_str!("../../../../clew/core/modes.json");

fn default_mode_skills() -> Vec<(String, Vec<String>)> {
    let Ok(val) = serde_json::from_str::<Value>(MODES_SCHEMA_JSON) else {
        return Vec::new();
    };
    val.get("modes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    let name = entry.get("name")?.as_str()?.to_string();
                    let skills = entry
                        .get("skills")?
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                    Some((name, skills))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_skill_desc_tokens(skill_dir: &Path) -> u64 {
    let md = skill_dir.join("SKILL.md");
    if !md.is_file() || fs_safe::is_link(&md) {
        return 0;
    }
    let mut bytes = Vec::new();
    if fs::File::open(&md)
        .and_then(|f| f.take(16 * 1024).read_to_end(&mut bytes))
        .is_err()
    {
        return 0;
    }
    let text = String::from_utf8_lossy(&bytes);
    estimate_tokens(&skills::frontmatter_description(&text))
}

fn scan_modes(context: &mut ScanContext) {
    let clew_dir = context.home.join(".clew");
    let mut mode_map = default_mode_skills();

    // 1. 공용 스킬 풀 개수 및 스킬별 description 토큰 캐시 (~/.clew/skills/)
    let pool_dir = clew_dir.join("skills");
    let mut pool_tokens: HashMap<String, u64> = HashMap::new();
    if !fs_safe::is_link(&clew_dir) && !fs_safe::is_link(&pool_dir) {
        if let Ok(entries) = fs::read_dir(&pool_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && !fs_safe::is_link(&p) {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        if !name.starts_with('.') {
                            pool_tokens.insert(name.to_string(), extract_skill_desc_tokens(&p));
                        }
                    }
                }
            }
        }
    }
    context.report.pool_skill_count = pool_tokens.len();

    // 2. 현재 활성 모드 (~/.clew/mode.json)
    let mode_file = clew_dir.join("mode.json");
    let mut active: Vec<String> = Vec::new();
    if !fs_safe::is_link(&clew_dir) && mode_file.is_file() && !fs_safe::is_link(&mode_file) {
        let mut bytes = Vec::new();
        if fs::File::open(&mode_file)
            .and_then(|f| f.take(PENDING_READ_LIMIT).read_to_end(&mut bytes))
            .is_ok()
        {
            let text = fs_safe::strip_bom(&String::from_utf8_lossy(&bytes)).to_string();
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if let Some(arr) = val.get("active").and_then(Value::as_array) {
                    active = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
            }
        }
    }
    if active.is_empty() {
        active.push("all".to_string());
    }

    // 3. 사용자 정의 모드 (~/.clew/profile/profile.json의 modes 키)
    let profile_file = clew_dir.join("profile/profile.json");
    if !fs_safe::is_link(&clew_dir) && profile_file.is_file() && !fs_safe::is_link(&profile_file) {
        let mut bytes = Vec::new();
        if fs::File::open(&profile_file)
            .and_then(|f| f.take(PENDING_READ_LIMIT).read_to_end(&mut bytes))
            .is_ok()
        {
            let text = fs_safe::strip_bom(&String::from_utf8_lossy(&bytes)).to_string();
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if let Some(map) = val.get("modes").and_then(Value::as_object) {
                    for (key, list) in map {
                        if key.is_empty() || key == "all" {
                            continue;
                        }
                        let Some(arr) = list.as_array() else {
                            continue;
                        };
                        let skills: Vec<String> = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                        if let Some(existing) = mode_map.iter_mut().find(|(k, _)| k == key) {
                            existing.1 = skills;
                        } else {
                            mode_map.push((key.clone(), skills));
                        }
                    }
                }
            }
        }
    }

    let available: Vec<String> = mode_map.iter().map(|(k, _)| k.clone()).collect();
    let mode_infos: Vec<ModeInfo> = mode_map
        .into_iter()
        .map(|(name, skills)| {
            let mut present = 0usize;
            let mut tok = 0u64;
            for s in &skills {
                if let Some(&t) = pool_tokens.get(s) {
                    present += 1;
                    tok += t;
                }
            }
            ModeInfo {
                name,
                skill_count: if pool_tokens.is_empty() {
                    skills.len()
                } else {
                    present
                },
                estimated_tokens: tok,
                skills,
            }
        })
        .collect();

    context.report.active_modes = active;
    context.report.available_modes = available;
    context.report.mode_infos = mode_infos;
}

fn scan_pending(context: &mut ScanContext) {
    let clew_dir = context.home.join(".clew");
    let dir = clew_dir.join("pending");
    if fs_safe::is_link(&clew_dir) || fs_safe::is_link(&dir) {
        context.warn(&dir, "링크 폴더라 건너뛴다");
        return;
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && !fs_safe::is_link(p)
                && p.extension().and_then(|s| s.to_str()) == Some("json")
                && !p
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with('.'))
                    .unwrap_or(true)
        })
        .collect();
    paths.sort();

    let mut proposals = Vec::new();
    for path in &paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let mut bytes = Vec::new();
        let Ok(_) =
            fs::File::open(path).and_then(|f| f.take(PENDING_READ_LIMIT).read_to_end(&mut bytes))
        else {
            continue;
        };
        let text = fs_safe::strip_bom(&String::from_utf8_lossy(&bytes)).to_string();
        let Ok(val) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if val.get("v").and_then(Value::as_i64) != Some(1) {
            continue;
        }
        let Some(id) = val.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id != stem {
            continue;
        }
        let get_str = |k: &str| val.get(k).and_then(Value::as_str).unwrap_or_default();
        proposals.push(PendingProposal {
            id: id.to_string(),
            kind: get_str("kind").to_string(),
            agent: get_str("agent").to_string(),
            created: get_str("created").to_string(),
            summary: mask::text(get_str("summary")),
            preview: mask::text(get_str("preview")),
            snoozed_until: val
                .get("snoozed_until")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    context.report.pending_count = proposals.len();
    context.report.pending_proposals = proposals;
}

fn scan_token_costs(context: &mut ScanContext, skill_tokens_by_agent: [u64; 3]) {
    let targets = [
        (0usize, Agent::Claude, ".claude/CLAUDE.md"),
        (1usize, Agent::Codex, ".codex/AGENTS.md"),
        (2usize, Agent::Antigravity, ".gemini/config/GEMINI.md"),
    ];
    for (idx, agent, rel) in targets {
        let path = context.home.join(rel);
        let file_tokens = if path.is_file() && !fs_safe::is_link(&path) {
            let mut bytes = Vec::new();
            match fs::File::open(&path)
                .and_then(|f| f.take(COST_READ_LIMIT).read_to_end(&mut bytes))
            {
                Ok(_) => estimate_tokens(fs_safe::strip_bom(&String::from_utf8_lossy(&bytes))),
                Err(_) => 0,
            }
        } else {
            0
        };
        let skill_tokens = skill_tokens_by_agent[idx];
        context.report.token_costs.push(AgentTokenCost {
            agent,
            file_tokens,
            skill_tokens,
            total_tokens: file_tokens + skill_tokens,
        });
    }
}

/// 자산 스캐너가 공유하는 입력(HOME)과 출력(보고서).
struct ScanContext<'a> {
    home: &'a Path,
    report: ScanReport,
}

struct ChildDir {
    name: String,
    path: PathBuf,
}

impl ScanContext<'_> {
    fn warn(&mut self, path: &Path, message: impl Into<String>) {
        self.report.warnings.push(ScanWarning {
            source_path: path.to_path_buf(),
            message: message.into(),
        });
    }

    fn read_text(&mut self, path: &Path) -> Option<String> {
        match fs::read_to_string(path) {
            Ok(text) => Some(fs_safe::strip_bom(&text).to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.warn(path, "파일 없음");
                None
            }
            Err(error) => {
                self.warn(path, format!("읽기 실패: {}", error.kind()));
                None
            }
        }
    }

    fn read_json(&mut self, path: &Path) -> Option<Value> {
        let text = self.read_text(path)?;
        match serde_json::from_str::<Value>(&text) {
            Ok(value) if value.is_object() => Some(value),
            Ok(_) => {
                self.warn(path, "최상위가 객체가 아니다");
                None
            }
            Err(error) => {
                self.warn(path, format!("JSON 파싱 실패 ({}번째 줄)", error.line()));
                None
            }
        }
    }

    /// 하위 폴더를 이름순으로. 점으로 시작하는 폴더(.trash · 격리 폴더)는 뺀다.
    /// 링크 폴더는 경고만 남기고 건너뛴다.
    fn child_dirs(&mut self, parent: &Path) -> Vec<ChildDir> {
        let entries = match fs::read_dir(parent) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    self.warn(parent, format!("폴더 읽기 실패: {}", error.kind()));
                }
                return Vec::new();
            }
        };
        let mut dirs: Vec<ChildDir> = entries
            .flatten()
            .filter_map(|entry| {
                let kind = entry.file_type().ok()?;
                let name = entry.file_name().into_string().ok()?;
                let usable = !name.starts_with('.') && (kind.is_dir() || kind.is_symlink());
                usable.then(|| ChildDir {
                    name,
                    path: entry.path(),
                })
            })
            .collect();
        dirs.sort_by(|a, b| a.name.cmp(&b.name));
        dirs.retain(|dir| {
            let link = fs_safe::is_link(&dir.path);
            if link
                && !matches!(
                    dir.name.as_str(),
                    "orca-cli" | "orca-computer-use" | "orchestration"
                )
            {
                self.warn(&dir.path, "링크 폴더라 건너뛴다");
            }
            !link
        });
        dirs
    }
}

fn origin(managed: bool) -> Origin {
    if managed {
        Origin::ClewManaged
    } else {
        Origin::UserAdded
    }
}
