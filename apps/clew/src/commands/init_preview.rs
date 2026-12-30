//! `clew init` 미리보기 문자열 조립 · 역할 배정표(`--main-agent`, `--role`) 검증 · 대화형 미세 조정 도우미.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_defs_dir_at, bin_dir_at, clew_bin_file_at, codex_rules_target_at, dedupe_paths,
    evolve_skill_dir_at, extra_hook_spec, global_instruction_file_at, hook_bin_file_at,
    hook_settings_file_at,
};
use clew_contracts::{AgentId, DEFAULT_EXTRAS, ORCA_ROLES};
use clew_install::{
    agent_def_names, detect_checkout_root_at, has_usable_native_bin_at, is_quiet_skip_at,
    profile_language_at, resolve_bin_sources_at, split_extras_at,
};
use clew_kernel::atomic::display_path;
use clew_kernel::profile_repo::{build_roles_for_main, compute_next_extras, read_profile_repo_at};
use clew_kernel::region::has_marker;
use serde_json::Value;

const ROLE_MAX_CHARS: usize = 80;

fn is_python_printable(text: &str) -> bool {
    text.chars().all(|ch| {
        !ch.is_control()
            && !matches!(
                ch,
                '\u{2028}'
                    | '\u{2029}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            )
    })
}

pub fn check_orca_roles_map(roles: &BTreeMap<String, String>) -> Result<(), String> {
    for (role_key, val) in roles {
        if !ORCA_ROLES.contains(&role_key.as_str()) {
            return Err(
                "profile.json의 orca.roles의 역할은 ['총괄', '설계 · 조사', '구현', '리뷰 · 통합 검증', '화면 검증'] 중 하나여야 한다."
                    .to_string(),
            );
        }
        let len = val.chars().count();
        if !(1..=ROLE_MAX_CHARS).contains(&len) || !is_python_printable(val) {
            return Err(format!(
                "profile.json의 orca.roles.{role_key}은 출력 가능한 글자 1 ~ {ROLE_MAX_CHARS}자 문자열이어야 한다."
            ));
        }
        if has_marker(val) {
            return Err(format!(
                "profile.json의 orca.roles.{role_key}에 관리 구간 마커 문자열이 있다."
            ));
        }
    }
    Ok(())
}

pub fn parse_role_overrides(items: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut parsed = BTreeMap::new();
    for item in items {
        let Some((role, value)) = item.split_once('=') else {
            return Err(format!("--role 형식은 '역할=값'이어야 한다: {item}"));
        };
        parsed.insert(role.trim().to_string(), value.trim().to_string());
    }
    if !parsed.is_empty() {
        check_orca_roles_map(&parsed)?;
    }
    Ok(parsed)
}

pub fn plan_orca_roles_at(
    home: &Path,
    main_agent: Option<AgentId>,
    overrides: &BTreeMap<String, String>,
    agents: &[AgentId],
) -> Result<Option<BTreeMap<String, String>>, String> {
    if main_agent.is_none() && overrides.is_empty() {
        return Ok(None);
    }
    let mut roles = if let Some(main) = main_agent {
        build_roles_for_main(main, agents)
    } else if home
        .join(".clew")
        .join("profile")
        .join("profile.json")
        .exists()
    {
        read_profile_repo_at(home)
            .map(|p| p.orca_roles)
            .map_err(|e| e.to_string())?
    } else {
        BTreeMap::new()
    };
    for (k, v) in overrides {
        roles.insert(k.clone(), v.clone());
    }
    check_orca_roles_map(&roles)?;
    Ok(Some(roles))
}

fn append_roles_lines(out: &mut Vec<String>, roles: &BTreeMap<String, String>, header: &str) {
    out.push(header.to_string());
    for &role in ORCA_ROLES {
        if let Some(val) = roles.get(role) {
            out.push(format!("    - {role}: {val}"));
        }
    }
}

#[cfg(test)]
thread_local! {
    pub static TEST_ROLE_PROMPT_INPUT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

pub fn adjust_roles_interactively<WOut: Write, WErr: Write>(
    roles: &BTreeMap<String, String>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> BTreeMap<String, String> {
    #[cfg(test)]
    if let Some(scripted) = TEST_ROLE_PROMPT_INPUT.with(|slot| slot.borrow_mut().take()) {
        let mut cursor = io::Cursor::new(scripted.into_bytes());
        return adjust_roles_from_reader(roles, &mut cursor, stdout, stderr);
    }
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    adjust_roles_from_reader(roles, &mut reader, stdout, stderr)
}

pub fn adjust_roles_from_reader<R: BufRead, WOut: Write, WErr: Write>(
    roles: &BTreeMap<String, String>,
    reader: &mut R,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> BTreeMap<String, String> {
    let _ = write!(stdout, "배정표를 세부 조정할까? [y/N] ");
    let _ = stdout.flush();

    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) | Err(_) => return roles.clone(),
        Ok(_) => {}
    }
    if !line.trim().eq_ignore_ascii_case("y") {
        return roles.clone();
    }

    let mut updated = roles.clone();
    let _ = writeln!(stdout, "각 역할의 새 값을 입력한다 (그대로 두려면 Enter).");
    for &role in ORCA_ROLES {
        let current = updated.get(role).cloned().unwrap_or_default();
        loop {
            let _ = write!(stdout, "  {role} [{current}]: ");
            let _ = stdout.flush();
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return updated,
                Ok(_) => {}
            }
            let val = line.trim().to_string();
            if val.is_empty() {
                break;
            }
            let mut single = BTreeMap::new();
            single.insert(role.to_string(), val.clone());
            if let Err(err) = check_orca_roles_map(&single) {
                let _ = writeln!(stderr, "  잘못된 값: {err}");
                continue;
            }
            updated.insert(role.to_string(), val);
            break;
        }
    }
    let mut summary = Vec::new();
    append_roles_lines(&mut summary, &updated, "조정된 orca 역할 배정표:");
    for l in summary {
        let _ = writeln!(stdout, "{l}");
    }
    updated
}

fn compute_wanted_extras_at(home: &Path, add: &[String], drop: &[String]) -> Vec<String> {
    let existing = read_profile_repo_at(home)
        .ok()
        .and_then(|p| p.raw.get("extras").cloned());
    let base = existing.as_ref().and_then(Value::as_array).map(|arr| {
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    let defaults: Vec<String> = DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect();
    compute_next_extras(base.as_deref().unwrap_or(&defaults), add, drop)
}

fn extra_target_desc(home: &Path, name: &str, agents: &[AgentId]) -> String {
    if let Some(hook) = extra_hook_spec(name) {
        let note = if name == "token-gate-claude" {
            ". 모든 셸 호출 직전에 훅 1회 실행"
        } else {
            ""
        };
        return format!("{} {} 훅{note}", hook.agent.as_str(), hook.event);
    }
    if name == "codex-rules" {
        return format!(
            "{}. 확인만 더하는 규칙 4개",
            codex_rules_target_at(home).display()
        );
    }
    if name == "clew-sh" {
        return "관리 구간(`<!-- BEGIN CLEW -->`)에 초압축 `clew-sh` MCP 규칙 5줄 추가".to_string();
    }
    agents
        .iter()
        .map(|&a| {
            let folder = agent_defs_dir_at(home, a);
            let count = agent_def_names(a).map(|v| v.len()).unwrap_or(0);
            format!("{}에 정의 {count}개", folder.display())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[allow(clippy::too_many_arguments)]
pub fn build_init_preview(
    home: &Path,
    local_root: &Path,
    agents: &[AgentId],
    added: &[AgentId],
    orca: bool,
    vault: Option<&str>,
    with_extras: &[String],
    without_extras: &[String],
    allow_write_dirs: &[PathBuf],
    orca_roles: Option<&BTreeMap<String, String>>,
) -> String {
    let mut out = vec!["clew가 아래를 만들거나 바꾼다.".to_string()];
    if orca || vault.is_some() {
        let v_part = vault.map(|v| format!(" (vault = {v})")).unwrap_or_default();
        out.push(format!(
            "  * orca 설정 변경: profile.json의 orca 키{v_part}"
        ));
    }
    if let Some(roles) = orca_roles {
        append_roles_lines(
            &mut out,
            roles,
            "  * orca 역할 배정표 (profile.json의 orca.roles):",
        );
    }
    if !allow_write_dirs.is_empty() {
        let list = allow_write_dirs
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!(
            "  * clew-sh 쓰기 울타리 허용 경로 추가 (--allow-write): [{list}]"
        ));
    }

    let wanted = compute_wanted_extras_at(home, with_extras, without_extras);
    let language = profile_language_at(home);
    let (installed, skipped) = split_extras_at(home, &wanted, agents, &language);
    if !with_extras.is_empty() || !without_extras.is_empty() {
        out.push(format!(
            "  * 선택 기능 변경: profile.json의 extras = [{}]",
            wanted.join(", ")
        ));
    }
    for name in &installed {
        out.push(format!(
            "  - 선택 기능 {name} ({})",
            extra_target_desc(home, name, agents)
        ));
    }
    for (name, reason) in skipped {
        if !is_quiet_skip_at(home, &name, agents, &language) {
            out.push(format!("  - 선택 기능 {name}: 건너뜀 ({reason})"));
        }
    }
    for name in without_extras {
        let target_kind = if extra_hook_spec(name).is_some() {
            "clew 훅 항목"
        } else {
            "clew 표시가 있는 파일"
        };
        out.push(format!(
            "  - 선택 기능 {name}: 끈다 ({target_kind}을 지운다)"
        ));
    }

    let clew_bin = clew_bin_file_at(home);
    let hook_bin = hook_bin_file_at(home);
    let env_bin_src = std::env::var("CLEW_BIN_SRC_DIR").ok();
    let dev_repo_root = detect_checkout_root_at(home);
    let bin_sources = resolve_bin_sources_at(
        home,
        None,
        env_bin_src.as_deref(),
        None,
        dev_repo_root.as_deref(),
    );
    let has_clew_bin = bin_sources.contains_key("clew") || has_usable_native_bin_at(home, "clew");
    let has_hook_bin =
        bin_sources.contains_key("clew-hook") || has_usable_native_bin_at(home, "clew-hook");
    out.push(format!(
        "  - {} (로컬 git)",
        home.join(".clew").join("profile").display()
    ));
    out.push(format!(
        "  - {}",
        home.join(".clew").join("runtime.json").display()
    ));
    out.push(format!(
        "  - {} (신호의 프로젝트 해시용 salt)",
        local_root.join("state.json").display()
    ));
    if has_clew_bin {
        out.push(format!("  - {}", clew_bin.display()));
    }
    if has_hook_bin {
        out.push(format!("  - {}", hook_bin.display()));
    }
    out.push(format!(
        "  - 사용자 PATH에 {} 추가",
        bin_dir_at(home).display()
    ));
    for &agent in agents {
        out.push(format!(
            "  - {} (CLEW 관리 구간만)",
            display_path(&global_instruction_file_at(home, agent))
        ));
    }
    for path in dedupe_paths(agents.iter().map(|&a| hook_settings_file_at(home, a))) {
        out.push(format!("  - {} (clew 훅 항목만)", display_path(&path)));
    }
    for folder in dedupe_paths(agents.iter().map(|&a| evolve_skill_dir_at(home, a))) {
        out.push(format!("  - {} (evolve 스킬)", display_path(&folder)));
    }
    if let Some(v) = vault {
        out.push(format!(
            "  - {} (CLEW 관리 구간만)",
            display_path(&Path::new(v).join("AGENTS.md"))
        ));
    }
    if !added.is_empty() {
        let names = added
            .iter()
            .map(|a| a.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!("  agents에 추가: {names}"));
    }
    if agents.is_empty() {
        out.push("  (설정 폴더가 있는 에이전트가 없다)".to_string());
    }
    out.push(
        "Orca Claude 채팅은 새로 시작하는 세션부터 훅이 돈다 (Orca가 `~/.claude` 설정을 복사한다)"
            .to_string(),
    );
    out.join("\n")
}
