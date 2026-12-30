//! `clew doctor` 문제 10종 점검기 (V4-09 · V7-02).

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{global_instruction_file_at, hook_settings_file_at};
use clew_contracts::{AgentId, REGION_BEGIN_MARKER, REGION_END_MARKER};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::profile_repo::{parse_profile_repo_json, read_profile_repo_at};
pub use clew_kernel::py_err::format_python_json_decode_error;
use clew_kernel::state::read_salt_at;
use clew_rules::plan_apply_region_bytes;
use serde_json::Value;

use crate::doctor::{
    claude_file_state, extra_file_states_at, extra_states_at, hook_installed_state,
    profile_agents_at, DoctorEnv,
};
use crate::doctor_runtime::{bin_problems_at, git_problem, runtime_problem_at};
use crate::legacy::{find_legacy_at, DOCTOR_FIX, DOCTOR_PROBLEM};

fn check_environment(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let mut rows = Vec::new();
    if usize::BITS != 64 {
        rows.push((
            "64비트 실행 환경이 필요하다 (지금은 32비트)".to_string(),
            env.repair_command(),
        ));
    }
    if let Some(rt_prob) = runtime_problem_at(env) {
        rows.push((rt_prob, env.repair_command()));
    }
    if let Some(g_prob) = git_problem() {
        rows.push((g_prob, "winget install Git.Git".to_string()));
    }
    rows.extend(bin_problems_at(env));
    Ok(rows)
}

fn check_profile(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let prof_dir = env.home.join(".clew").join("profile");
    if !prof_dir.join(".git").is_dir() {
        return Ok(vec![(
            "profile 저장소가 없다".to_string(),
            "clew init".to_string(),
        )]);
    }
    let prof_file = prof_dir.join("profile.json");
    if is_link(&prof_file) {
        return Ok(vec![(
            "profile.json 형식이 틀렸다: profile.json이 링크다".to_string(),
            format!("{}에서 오류가 가리키는 키를 고친다", prof_file.display()),
        )]);
    }
    let raw_bytes = match fs::read(&prof_file) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(vec![(
                "profile.json이 없다".to_string(),
                "clew init".to_string(),
            )]);
        }
        Err(err) => {
            return Ok(vec![(
                format!("profile.json 형식이 틀렸다: {err}"),
                format!("{}에서 오류가 가리키는 키를 고친다", prof_file.display()),
            )]);
        }
    };
    let Ok(raw_text) = std::str::from_utf8(&raw_bytes) else {
        return Ok(vec![(
            "profile.json 형식이 틀렸다: UTF-8 인코딩 오류".to_string(),
            format!("{}에서 오류가 가리키는 키를 고친다", prof_file.display()),
        )]);
    };
    let stripped = strip_bom(raw_text);
    if let Err(json_err) = serde_json::from_str::<Value>(stripped) {
        let py_err = format_python_json_decode_error(stripped, &json_err);
        let fix = format!(
            "먼저 `git -C \"{}\" diff HEAD -- profile.json`으로 확인한 뒤 `git -C \"{}\" checkout HEAD -- profile.json`",
            prof_dir.display(),
            prof_dir.display()
        );
        return Ok(vec![(format!("profile.json이 깨졌다: {py_err}"), fix)]);
    }
    if let Err(schema_err) = parse_profile_repo_json(&env.home, stripped) {
        return Ok(vec![(
            format!("profile.json 형식이 틀렸다: {schema_err}"),
            format!("{}에서 오류가 가리키는 키를 고친다", prof_file.display()),
        )]);
    }
    Ok(Vec::new())
}

fn check_salt(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    if read_salt_at(&env.local_root.join("state.json")).is_none() {
        Ok(vec![(
            "state.json에 salt가 없다 (훅이 신호를 모두 버린다)".to_string(),
            "clew init".to_string(),
        )])
    } else {
        Ok(Vec::new())
    }
}

fn check_hooks(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let mut rows = Vec::new();
    for agent in profile_agents_at(&env.home).unwrap_or_default() {
        if hook_installed_state(&hook_settings_file_at(&env.home, agent), agent) == "없음" {
            rows.push((
                format!("{}: clew 훅 항목이 없다", agent.as_str()),
                "clew init".to_string(),
            ));
        }
    }
    Ok(rows)
}

fn check_extra_hooks(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    Ok(extra_states_at(&env.home)
        .into_iter()
        .filter(|(_, st)| st == "없음")
        .map(|(name, _)| (format!("선택 훅 {name}이 없다"), "clew init".to_string()))
        .collect())
}

fn check_extra_files(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    Ok(extra_file_states_at(&env.home)?
        .into_iter()
        .filter(|(_, st)| st == "없음")
        .map(|(name, _)| {
            (
                format!("선택 기능 {name} 파일이 없다"),
                "clew init".to_string(),
            )
        })
        .collect())
}

fn check_orca_profiles(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    if claude_file_state(&hook_settings_file_at(&env.home, AgentId::Claude)) != "없음" {
        return Ok(Vec::new());
    }
    let leftover: Vec<String> = crate::query::isolated_orca_profile_settings_at(&env.home)
        .into_iter()
        .filter(|p| claude_file_state(p) == "설치됨")
        .map(|p| p.display().to_string())
        .collect();
    if leftover.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![(
        format!("Orca 프로필에 clew 훅이 남아 있다: {}", leftover.join(", ")),
        "clew uninstall을 다시 실행한다".to_string(),
    )])
}

pub(crate) fn profile_vault_file_at(home: &Path) -> Option<PathBuf> {
    let _ = profile_agents_at(home)?;
    let prof = read_profile_repo_at(home).ok()?;
    prof.orca_vault.map(|v| {
        let normalized = if cfg!(windows) {
            v.replace('/', "\\")
        } else {
            v
        };
        PathBuf::from(normalized).join("AGENTS.md")
    })
}

fn check_vault(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let Some(vault_md) = profile_vault_file_at(&env.home) else {
        return Ok(Vec::new());
    };
    let Some(parent) = vault_md.parent() else {
        return Ok(Vec::new());
    };
    if parent.is_dir() {
        return Ok(Vec::new());
    }
    Ok(vec![(
        format!(
            "볼트 폴더가 없다 (볼트 파일은 sync에서 건너뛴다): {}",
            parent.display()
        ),
        "clew init --orca-vault <새 경로>".to_string(),
    )])
}

fn check_markers(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let mut targets: Vec<PathBuf> = profile_agents_at(&env.home)
        .unwrap_or_default()
        .into_iter()
        .map(|a| global_instruction_file_at(&env.home, a))
        .collect();
    if let Some(v) = profile_vault_file_at(&env.home) {
        targets.push(v);
    }
    let mut found = Vec::new();
    for path in targets {
        if !path.exists() {
            continue;
        }
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Err(err) = plan_apply_region_bytes(&bytes, "") {
            let fix = format!(
                "{}에서 {REGION_BEGIN_MARKER} · {REGION_END_MARKER} 줄을 1쌍으로 고친 뒤 clew sync",
                path.display()
            );
            found.push((format!("{}: {err}", path.display()), fix));
        }
    }
    Ok(found)
}

fn check_legacy(env: &DoctorEnv) -> Result<Vec<(String, String)>, String> {
    let found = find_legacy_at(&env.home, None);
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let files: Vec<String> = found.into_iter().map(|p| p.display().to_string()).collect();
    Ok(vec![(
        format!("{DOCTOR_PROBLEM}: {}", files.join(", ")),
        DOCTOR_FIX.to_string(),
    )])
}

pub(crate) fn push_check_result(
    name: &str,
    fallback_fix: &str,
    res: Result<Vec<(String, String)>, String>,
    rows: &mut Vec<(String, String)>,
    failures: &mut Vec<(String, String)>,
) {
    match res {
        Ok(items) => rows.extend(items),
        Err(err) => failures.push((
            format!("점검 실패 ({name}): {err}"),
            fallback_fix.to_string(),
        )),
    }
}

/// 문제 점검 10종을 실행한다 (`doctor.py:check`).
pub fn check_problems_at(env: &DoctorEnv) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    push_check_result(
        "environment",
        "cargo xtask install을 다시 실행한다",
        check_environment(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "profile",
        "clew init",
        check_profile(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "salt",
        "clew init",
        check_salt(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "hooks",
        "clew init",
        check_hooks(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "extra_hooks",
        "clew init",
        check_extra_hooks(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "extra_files",
        "clew init",
        check_extra_files(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "orca_profiles",
        "clew uninstall",
        check_orca_profiles(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "vault",
        "clew init --orca-vault <새 경로>",
        check_vault(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "markers",
        "clew sync",
        check_markers(env),
        &mut rows,
        &mut failures,
    );
    push_check_result(
        "legacy",
        DOCTOR_FIX,
        check_legacy(env),
        &mut rows,
        &mut failures,
    );
    rows.extend(failures);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_multibyte_json_decode_column_in_unicode_chars_not_utf8_bytes() {
        // `{"한글": bad}` -> 문자 기준 'b'의 위치는 column 8 (char 7): `{`(1) `"`(2) `한`(3) `글`(4) `"`(5) `:`(6) ` `(7) `b`(8)
        let broken = "{\"한글\": bad}";
        let err = serde_json::from_str::<Value>(broken).unwrap_err();
        assert_eq!(
            format_python_json_decode_error(broken, &err),
            "Expecting value: line 1 column 8 (char 7)"
        );
    }
}
