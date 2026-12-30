//! 읽기 전용 관측. 집계 지표는 `clew-observe` · `clew-rules` · `clew-queue` 도메인 크레이트를 직접 호출해
//! `clew status --json`과 100% 일치시킨다 (V7-04).

mod clew;
mod hooks;
mod mcp;
mod plugins;
mod skills;

use crate::mask;
use crate::model::{
    resolve_local_app_data, Agent, AgentTokenCost, ModeInfo, Origin, PendingProposal, ScanReport,
    ScanWarning,
};
use clew_agents::global_instruction_file_at;
use clew_contracts::{parse_utc_timestamp_secs, AgentId};
use clew_kernel::atomic;
use clew_kernel::clock::{resolve_now_for, TEST_NOW_ENV};
use clew_kernel::tokens::{estimate_tokens, estimate_tokens_bytes};
use clew_observe::{extract_yaml_description, skill_description_cost_at, status_snapshot_at};
use clew_queue::{list_raw_v1_at, EXPIRE_DAYS, QUEUE_CAP};
use clew_rules::{load_modes_at, pool_skills_at};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const SUMMARY_CHARS: usize = 120;
const COST_READ_LIMIT: u64 = 1024 * 1024;
const SKILL_DESC_LIMIT: u64 = 64 * 1024;

pub fn scan_home(home: &Path, local_app_data: Option<&Path>) -> ScanReport {
    let env_now = std::env::var(TEST_NOW_ENV).ok();
    scan_home_with_now(home, local_app_data, env_now.as_deref())
}

pub fn scan_home_with_now(
    home: &Path,
    local_app_data: Option<&Path>,
    test_now: Option<&str>,
) -> ScanReport {
    let now = resolve_now_for(home, test_now);
    let local_clew = local_app_data
        .map(|d| d.join("clew"))
        .unwrap_or_else(|| resolve_local_app_data(home).join("clew"));

    let mut context = ScanContext {
        home,
        report: ScanReport::default(),
    };
    clew::scan_extras(&mut context);
    if let Some(local) = local_app_data {
        clew::scan_privacy(&mut context, &local.join("clew/state.json"));
    }
    skills::scan(&mut context);
    plugins::scan(&mut context);
    mcp::scan(&mut context);
    hooks::scan(&mut context);

    apply_domain_status_snapshot(&mut context, &local_clew, now.unix_secs);
    scan_pending_proposals(&mut context, now.unix_secs);
    scan_mode_infos(&mut context);
    context.report
}

fn apply_domain_status_snapshot(context: &mut ScanContext, local_clew: &Path, now_secs: i64) {
    match status_snapshot_at(context.home, local_clew, now_secs) {
        Ok(snap) => {
            context.report.v = snap.v;
            context.report.pending_count = snap.pending_count;
            context.report.rule_count = snap.rule_count;
            context.report.last_signal = snap.last_signal;
            context.report.collection = snap.collection;
            context.report.signals = snap.signals;
            context.report.active_modes = snap.active_modes;
            context.report.available_modes = snap.available_modes;
            context.report.pool_skill_count = snap.pool_skill_count;
            if !snap.token_costs.is_empty() {
                context.report.token_costs = snap
                    .token_costs
                    .into_iter()
                    .map(|row| AgentTokenCost {
                        agent: Agent::from(row.agent),
                        region_bytes: row.region_bytes as u64,
                        region_tokens: row.region_tokens as u64,
                        file_bytes: row.file_bytes as u64,
                        file_tokens: row.file_tokens as u64,
                        skill_tokens: row.skill_tokens as u64,
                        agent_tokens: row.agent_tokens as u64,
                        total_tokens: row.total_tokens as u64,
                        synced: row.synced,
                    })
                    .collect();
                return;
            }
        }
        Err(err) => {
            context.warn(local_clew, format!("상태 스냅샷 읽기 실패: {err}"));
        }
    }
    // `clew init` 전이거나 `profile.json`이 부분 파일인 경우에도 에이전트별 파일·스킬 토큰을 도메인 크레이트로 계산한다.
    context.report.token_costs = fallback_token_costs(context.home);
}

fn fallback_token_costs(home: &Path) -> Vec<AgentTokenCost> {
    AgentId::ALL
        .into_iter()
        .map(|agent| {
            let path = global_instruction_file_at(home, agent);
            let (file_bytes, file_tokens) = if path.is_file() && !atomic::is_link(&path) {
                let mut bytes = Vec::new();
                match fs::File::open(&path)
                    .and_then(|f| f.take(COST_READ_LIMIT).read_to_end(&mut bytes))
                {
                    Ok(_) => (bytes.len() as u64, estimate_tokens_bytes(&bytes) as u64),
                    Err(_) => (0, 0),
                }
            } else {
                (0, 0)
            };
            let desc = skill_description_cost_at(home, agent);
            let skill_tokens = desc.skill_tokens as u64;
            let agent_tokens = desc.agent_tokens as u64;
            AgentTokenCost {
                agent: Agent::from(agent),
                region_bytes: 0,
                region_tokens: 0,
                file_bytes,
                file_tokens,
                skill_tokens,
                agent_tokens,
                total_tokens: file_tokens
                    .saturating_add(skill_tokens)
                    .saturating_add(agent_tokens),
                synced: false,
            }
        })
        .collect()
}

fn extract_pool_skill_tokens(skill_dir: &Path) -> u64 {
    let md = skill_dir.join("SKILL.md");
    if !md.is_file() || atomic::is_link(&md) {
        return 0;
    }
    let mut bytes = Vec::new();
    if fs::File::open(&md)
        .and_then(|f| f.take(SKILL_DESC_LIMIT).read_to_end(&mut bytes))
        .is_err()
    {
        return 0;
    }
    let text = String::from_utf8_lossy(&bytes);
    extract_yaml_description(atomic::strip_bom(&text))
        .map(|desc| estimate_tokens(&desc) as u64)
        .unwrap_or(0)
}

fn scan_mode_infos(context: &mut ScanContext) {
    let pool_dir = context.home.join(".clew").join("skills");
    let pool_map = pool_skills_at(&pool_dir);
    let pool_tokens: HashMap<String, u64> = pool_map
        .into_iter()
        .map(|(name, path)| (name, extract_pool_skill_tokens(&path)))
        .collect();

    let mode_map = load_modes_at(context.home);
    context.report.mode_infos = mode_map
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
}

fn scan_pending_proposals(context: &mut ScanContext, now_secs: i64) {
    let clew_dir = context.home.join(".clew");
    let dir = clew_dir.join("pending");
    if atomic::is_link(&clew_dir) || atomic::is_link(&dir) {
        context.warn(&dir, "링크 폴더라 건너뛴다");
        return;
    }
    let Ok((entries, _)) = list_raw_v1_at(&dir) else {
        return;
    };
    let oldest = now_secs - i64::from(EXPIRE_DAYS) * 86_400;
    let mut proposals = Vec::new();

    for raw in entries.into_iter().take(QUEUE_CAP) {
        let get_str = |k: &str| raw.map.get(k).and_then(Value::as_str).unwrap_or_default();
        let id = get_str("id");
        if id.is_empty() {
            continue;
        }
        let created = get_str("created");
        if let Some(created_secs) = parse_utc_timestamp_secs(created) {
            if created_secs < oldest {
                continue;
            }
        }
        proposals.push(PendingProposal {
            id: id.to_string(),
            kind: get_str("kind").to_string(),
            agent: get_str("agent").to_string(),
            created: created.to_string(),
            summary: mask::text(get_str("summary")),
            preview: mask::text(get_str("preview")),
            snoozed_until: raw
                .map
                .get("snoozed_until")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    context.report.pending_proposals = proposals;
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
            Ok(text) => Some(atomic::strip_bom(&text).to_string()),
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
            let link = atomic::is_link(&dir.path);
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
