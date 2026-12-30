//! `clew doctor` 진단 코어: 훅·선택 기능·Orca 프로필·알림 상태 조회 및 안전 자동 복구 계획 (V4-09 · V7-02).

use std::path::{Path, PathBuf};

use clew_agents::{
    agent_event_commands, codex_rules_status, codex_rules_target_at, extra_hook_spec,
    extract_hook_kind, extras_spec, hook_settings_file_at, is_clew_hook_command,
    supports_turn_start_notice, verification_status, CodexRulesStatus,
};
use clew_contracts::{
    is_known_extra_name, AgentId, ValueKind, DEFAULT_EXTRAS, FILE_EXTRAS, UNVERIFIED_EXTRAS,
};
use clew_kernel::atomic::strip_bom;
use clew_kernel::clock::{now_utc, UtcDateTime};
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::state::collecting_at;
use clew_security::scan_secrets;
use serde_json::Value;

use crate::agent_defs::{agent_def_conflicts_at, agent_def_missing_at};
use crate::legacy::PROFILE_SETTINGS_MAX_BYTES;
use crate::query::{
    extra_claude_settings_at, extra_skip_reason_at, isolated_orca_profile_settings_at,
    profile_language_at,
};

pub const CORE_EVENTS: &[&str] = &["UserPromptSubmit", "PreToolUse", "Stop", "PreInvocation"];

const FALLBACK_LINE: &str =
    "  폴백: `clew pending`으로 대기 제안을 확인한다. Codex는 `/hooks`로 훅 신뢰를 승인해야 돈다.";

#[derive(Debug, Clone)]
pub struct DoctorEnv {
    pub home: PathBuf,
    pub local_root: PathBuf,
    pub now_utc: UtcDateTime,
    pub claude_config_dir: Option<String>,
    pub checkout_root: Option<PathBuf>,
}

impl DoctorEnv {
    pub fn from_os() -> Self {
        let home = home_dir();
        let checkout_root = crate::doctor_runtime::detect_checkout_root_at(&home);
        Self {
            home,
            local_root: local_dir(),
            now_utc: now_utc(),
            claude_config_dir: std::env::var("CLAUDE_CONFIG_DIR").ok(),
            checkout_root,
        }
    }

    pub fn is_checkout(&self) -> bool {
        if let Some(mode) = crate::doctor_runtime::runtime_install_mode_at(&self.home) {
            return mode == clew_contracts::InstallMode::Dev;
        }
        self.checkout_root
            .as_deref()
            .is_some_and(crate::doctor_runtime::is_checkout_dir)
    }

    pub fn repair_command(&self) -> String {
        if crate::doctor_runtime::runtime_install_mode_at(&self.home)
            == Some(clew_contracts::InstallMode::Slot)
        {
            "clew update --bundle <묶음 경로>".to_string()
        } else {
            "cargo xtask install".to_string()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DoctorLifecycleReport {
    pub judged: bool,
    pub evolve_days: usize,
    pub unused: Vec<String>,
    pub duplicates: Vec<(String, String, f64)>,
}

/// `layers.json` 경계 밖 도메인(`clew-signals` · `clew-queue` · `clew-evolve`) 조회를 상위(`apps/clew`)에서 주입받는 인터페이스.
pub trait DoctorExternalProbe {
    fn signal_span(
        &self,
        agent: AgentId,
    ) -> Result<(usize, Option<String>, Option<String>), String>;
    fn active_pending_count(&self) -> Result<usize, String>;
    fn lifecycle_candidates(&self) -> Result<DoctorLifecycleReport, String>;
}

pub(crate) const fn required_core_hooks(agent: AgentId) -> &'static [(&'static str, &'static str)] {
    match agent {
        AgentId::Claude | AgentId::Codex => &[
            ("UserPromptSubmit", "turn_start"),
            ("PreToolUse", "pre_tool"),
            ("Stop", "turn_end"),
        ],
        AgentId::Antigravity => &[
            ("PreInvocation", "turn_start"),
            ("PreToolUse", "pre_tool"),
            ("Stop", "turn_end"),
        ],
    }
}

pub(crate) fn native_consolidated_kind(event: &str) -> Option<&'static str> {
    match event {
        "UserPromptSubmit" | "PreInvocation" => Some("turn_start"),
        "PreToolUse" => Some("pre_tool"),
        "Stop" => Some("turn_end"),
        "SessionStart" => Some("session_start"),
        _ => None,
    }
}

pub(crate) fn is_native_clew_command(command: &str) -> bool {
    is_clew_hook_command(command)
        && !command.contains("clew-hook.py")
        && !command.contains("-m clew.hook")
}

pub(crate) fn profile_agents_at(home: &Path) -> Option<Vec<AgentId>> {
    if !home.join(".clew").join("profile").join(".git").is_dir() {
        return None;
    }
    read_profile_repo_at(home).ok().map(|p| p.agents)
}

pub(crate) fn profile_extras_split_at(home: &Path) -> (Vec<String>, Vec<String>) {
    let Ok(prof) = read_profile_repo_at(home) else {
        return (Vec::new(), Vec::new());
    };
    let Some(extras_val) = prof.raw.as_object().and_then(|o| o.get("extras")) else {
        return (
            DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect(),
            Vec::new(),
        );
    };
    let Some(items) = extras_val.as_array() else {
        return (
            Vec::new(),
            vec![crate::doctor_warnings::python_value_str(extras_val)],
        );
    };
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for item in items {
        if let Some(s) = item.as_str().filter(|name| is_known_extra_name(name)) {
            if !known.iter().any(|k| k == s) {
                known.push(s.to_string());
            }
        } else {
            unknown.push(crate::doctor_warnings::python_value_str(item));
        }
    }
    (known, unknown)
}

pub(crate) fn monitored_events_at(home: &Path) -> Vec<String> {
    let mut events: Vec<String> = CORE_EVENTS.iter().map(|s| (*s).to_string()).collect();
    let (known, _) = profile_extras_split_at(home);
    for name in known {
        if let Some(hook) = extra_hook_spec(&name) {
            if !events.contains(&hook.event) {
                events.push(hook.event.clone());
            }
        }
    }
    events
}

pub(crate) fn hook_installed_state(settings_path: &Path, agent: AgentId) -> &'static str {
    let cmds = agent_event_commands(settings_path, agent, CORE_EVENTS);
    let mut found = Vec::new();
    for (event, command) in cmds {
        if is_clew_hook_command(&command) {
            if let Some(kind) = extract_hook_kind(&command) {
                found.push((event, kind));
            }
        }
    }
    let all_present = required_core_hooks(agent)
        .iter()
        .all(|(ev, kd)| found.iter().any(|(fev, fkd)| fev == ev && fkd == kd));
    if all_present {
        "설치됨"
    } else {
        "없음"
    }
}

pub(crate) fn claude_file_state(path: &Path) -> &'static str {
    let Ok(meta) = std::fs::metadata(path) else {
        return "읽지 못함";
    };
    if !meta.is_file() || meta.len() > PROFILE_SETTINGS_MAX_BYTES {
        return "읽지 못함";
    }
    let Ok(raw_text) = std::fs::read_to_string(path) else {
        return "읽지 못함";
    };
    let Ok(val) = serde_json::from_str::<Value>(strip_bom(&raw_text)) else {
        return "읽지 못함";
    };
    if val.is_object() {
        hook_installed_state(path, AgentId::Claude)
    } else {
        "읽지 못함"
    }
}

fn mask_user_hook_command(command: &str) -> String {
    let has_secret = scan_secrets(command, &[]).into_iter().any(|hit| {
        matches!(
            hit.kind,
            ValueKind::Token | ValueKind::PrivateKey | ValueKind::SecretAssign
        )
    });
    if has_secret {
        "(비밀값 가림)".to_string()
    } else {
        command.to_string()
    }
}

/// clew가 쓰는 이벤트에 등록된 비-clew 훅 `(에이전트, 이벤트, 마스킹된 command)` 목록 (`doctor.py:other_hooks`).
pub fn other_hooks_at(home: &Path) -> Vec<(String, String, String)> {
    let events = monitored_events_at(home);
    let event_refs: Vec<&str> = events.iter().map(String::as_str).collect();
    let mut rows = Vec::new();
    for agent in AgentId::ALL {
        let settings = hook_settings_file_at(home, agent);
        for (event, command) in agent_event_commands(&settings, agent, &event_refs) {
            if !is_clew_hook_command(&command) {
                rows.push((
                    agent.as_str().to_string(),
                    event,
                    mask_user_hook_command(&command),
                ));
            }
        }
    }
    rows
}

/// 선택 훅마다 `(이름, 상태)` 목록을 돌려준다 (`doctor.py:extra_states`).
pub fn extra_states_at(home: &Path) -> Vec<(String, String)> {
    let enabled = profile_extras_split_at(home).0;
    let agents = profile_agents_at(home).unwrap_or_default();
    let language = profile_language_at(home);
    let spec = extras_spec();

    let mut states = Vec::new();
    for name in &spec.extra_names {
        let Some(hook) = spec.hook_entries.get(name.as_str()) else {
            continue;
        };
        if !enabled.contains(name) {
            states.push((name.clone(), "꺼짐".to_string()));
        } else if let Some(reason) = extra_skip_reason_at(home, name, &agents, &language) {
            states.push((name.clone(), format!("건너뜀 ({reason})")));
        } else {
            let settings = hook_settings_file_at(home, hook.agent);
            let cmds: Vec<(String, String)> =
                agent_event_commands(&settings, hook.agent, &[hook.event.as_str()])
                    .into_iter()
                    .filter(|(_, cmd)| is_clew_hook_command(cmd))
                    .collect();
            let direct_match = cmds.iter().any(|(ev, cmd)| {
                ev == &hook.event && extract_hook_kind(cmd).as_deref() == Some(hook.kind.as_str())
            });
            let consolidated_match =
                native_consolidated_kind(&hook.event).is_some_and(|cons_kind| {
                    cmds.iter().any(|(_, cmd)| {
                        is_native_clew_command(cmd)
                            && extract_hook_kind(cmd).as_deref() == Some(cons_kind)
                    })
                });
            let st = if direct_match || consolidated_match {
                "설치됨"
            } else {
                "없음"
            };
            states.push((name.clone(), st.to_string()));
        }
    }
    states
}

/// 선택 파일(`agents`, `codex-rules`)마다 `(이름, 상태)` 목록을 돌려준다 (`doctor.py:extra_file_states`).
pub fn extra_file_states_at(home: &Path) -> Result<Vec<(String, String)>, String> {
    let enabled = profile_extras_split_at(home).0;
    let agents = profile_agents_at(home).unwrap_or_default();
    let language = profile_language_at(home);

    let mut states = Vec::new();
    for &name in FILE_EXTRAS {
        if !enabled.iter().any(|e| e == name) {
            states.push((name.to_string(), "꺼짐".to_string()));
        } else if name == "codex-rules" {
            let reason = extra_skip_reason_at(home, name, &agents, &language);
            if reason.is_some() && !agents.contains(&AgentId::Codex) {
                continue;
            }
            let st = match reason {
                Some(r) => format!("건너뜀 ({r})"),
                None => {
                    if codex_rules_status(&codex_rules_target_at(home)) == CodexRulesStatus::Clew {
                        "설치됨".to_string()
                    } else {
                        "없음".to_string()
                    }
                }
            };
            states.push((name.to_string(), st));
        } else {
            let kept = agent_def_conflicts_at(home, &agents)?;
            let missing = agent_def_missing_at(home, &agents)?;
            let st = if !missing.is_empty() {
                "없음".to_string()
            } else if !kept.is_empty() {
                format!("설치됨 (건너뜀 {}개: clew 것이 아닌 같은 이름)", kept.len())
            } else {
                "설치됨".to_string()
            };
            states.push((name.to_string(), st));
        }
    }
    Ok(states)
}

/// 에이전트 · 선택 기능 · Orca 프로필별 훅 상태 줄 목록 (`doctor.py:hook_status`).
pub fn hook_status_at(env: &DoctorEnv) -> Vec<String> {
    let mut lines = Vec::new();
    for agent in AgentId::ALL {
        let inst = hook_installed_state(&hook_settings_file_at(&env.home, agent), agent);
        let ver = verification_status(agent);
        lines.push(format!("{}: 훅 {inst} · {ver}", agent.as_str()));
        if ver == "미검증" {
            lines.push(FALLBACK_LINE.to_string());
        }
    }

    let (known, unknown) = profile_extras_split_at(&env.home);
    if !unknown.is_empty() || known.iter().any(|n| extra_hook_spec(n).is_some()) {
        let items: Vec<String> = extra_states_at(&env.home)
            .into_iter()
            .map(|(name, st)| {
                let unver = if UNVERIFIED_EXTRAS.contains(&name.as_str()) && st != "꺼짐" {
                    " (미검증)"
                } else {
                    ""
                };
                format!("{name} {st}{unver}")
            })
            .collect();
        lines.push(format!("claude: 선택 훅 {}", items.join(" · ")));
    }

    if let Ok(files) = extra_file_states_at(&env.home) {
        if files.iter().any(|(_, st)| st != "꺼짐") {
            let items: Vec<String> = files
                .into_iter()
                .map(|(name, st)| format!("{name} {st}"))
                .collect();
            lines.push(format!("선택 파일 {}", items.join(" · ")));
        }
    }

    for orca_path in isolated_orca_profile_settings_at(&env.home) {
        lines.push(format!(
            "{}: 훅 {}",
            orca_path.display(),
            claude_file_state(&orca_path)
        ));
    }
    if let Some(extra) = extra_claude_settings_at(&env.home, env.claude_config_dir.as_deref()) {
        lines.push(format!(
            "{}: 훅 {} (정보: Orca가 동기화하지 않는다)",
            extra.display(),
            claude_file_state(&extra)
        ));
    }
    lines
}

/// 에이전트별 알림 방식 · 훅 발동 및 대기 제안 건수 줄 목록 (`doctor.py:notice_lines`).
pub fn notice_lines_at(env: &DoctorEnv, probe: &dyn DoctorExternalProbe) -> Vec<String> {
    let mut lines = Vec::new();
    let state_path = env.local_root.join("state.json");
    for agent in AgentId::ALL {
        let how = if supports_turn_start_notice(agent) {
            "훅 알림"
        } else {
            "폴백"
        };
        if verification_status(agent) == "미검증" {
            lines.push(format!("{}: 알림 {how} · 훅 미검증", agent.as_str()));
            continue;
        }
        match probe.signal_span(agent) {
            Ok((count, _, _)) => {
                let fired = if count > 0 {
                    "발동"
                } else if collecting_at(&state_path) {
                    "미발동"
                } else {
                    "알 수 없음 (수집 꺼짐)"
                };
                lines.push(format!("{}: 알림 {how} · 훅 {fired}", agent.as_str()));
            }
            Err(err) => {
                lines.push(format!("{}: 훅 상태를 읽지 못했다: {err}", agent.as_str()));
            }
        }
    }

    match probe.active_pending_count() {
        Ok(cnt) => lines.push(format!("대기 제안 {cnt}건")),
        Err(err) => lines.push(format!("대기 제안: 확인하지 못했다: {err}")),
    }
    lines
}

/// `~/.claude`에는 설치됐으나 아직 clew 훅이 없는 Orca 프로필 안내 (`doctor.py:orca_profile_notices`).
pub fn orca_profile_notices_at(home: &Path) -> Vec<String> {
    if claude_file_state(&hook_settings_file_at(home, AgentId::Claude)) != "설치됨" {
        return Vec::new();
    }
    let pending: Vec<String> = isolated_orca_profile_settings_at(home)
        .into_iter()
        .filter(|p| claude_file_state(p) == "없음")
        .map(|p| p.display().to_string())
        .collect();
    if pending.is_empty() {
        return Vec::new();
    }
    vec![
        format!(
            "안내: 아직 clew 훅이 없는 Orca 프로필이 있다: {}",
            pending.join(", ")
        ),
        "      Orca 세션을 새로 시작한다.".to_string(),
    ]
}

/// `doctor --fix`용 안전 자동 복구 항목 `(action_key, 설명)` 목록 (`commands/doctor.py:_safe_fix_plan`).
pub fn safe_fix_plan(
    problems: &[(String, String)],
    warnings: &[(String, String)],
) -> Vec<(&'static str, &'static str)> {
    let mut plan = Vec::new();
    let mut seen_sync = false;
    let mut seen_prune = false;
    let mut seen_salt = false;

    for (reason, fix) in problems.iter().chain(warnings.iter()) {
        if fix == "clew sync" && !seen_sync {
            seen_sync = true;
            plan.push(("sync", "관리 구간 동기화 (`clew sync`)"));
        } else if fix.starts_with("clew pending") && !seen_prune {
            seen_prune = true;
            plan.push(("prune", "60일 지난 신호 정리"));
        } else if reason.contains("salt가 없다") && !seen_salt {
            seen_salt = true;
            plan.push(("salt", "누락된 salt 생성 (`state.ensure_salt`)"));
        }
    }
    plan
}
