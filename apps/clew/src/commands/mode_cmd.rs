//! `clew mode` 공용 스킬 풀 기반 상황별 모드 전환 + `clew mode safety [warn|deny|off]` (V5-06 · V5-17).

use std::env;
use std::io::{self, Write};
use std::path::Path;

use clew_consent::{classify_safety_mode_change, profile_head_sha_at, ApprovalTier, ConsentAction};
use clew_contracts::{Policy, SafetyMode};
use clew_install::detect_checkout_root_at;
use clew_kernel::profile::{apply_env_override, parse_mode_str};
use clew_kernel::profile_repo::{read_profile_repo_at, set_safety_gate_mode_at, ProfileRepoError};
use clew_kernel::py_err::format_python_os_error;
use clew_packs::{
    apply_modes_at, collect_to_pool_at, migrate_legacy_lenses_and_disabled_skills_at,
    DISABLED_SKILLS_DIR,
};
use clew_rules::mode_status_at;

use crate::cli::CliContext;
use crate::commands::consent_flow::{audit_new_profile_commits, confirm_with_consent};
use crate::commands::{is_help_token, write_argparse_error};

fn safety_mode_name(mode: SafetyMode) -> &'static str {
    match mode {
        SafetyMode::Off => "off",
        SafetyMode::Warn => "warn",
        SafetyMode::Deny => "deny",
    }
}

fn default_policy_safety_mode() -> SafetyMode {
    Policy::from_embedded()
        .map(|p| p.safety.default_mode)
        .unwrap_or(SafetyMode::Deny)
}

fn write_profile_repo_err_for_mode<WErr: Write>(err: ProfileRepoError, stderr: &mut WErr) -> i32 {
    match err {
        ProfileRepoError::MissingFile(p) => {
            let py_err = format_python_os_error(&io::Error::from(io::ErrorKind::NotFound), &p);
            let _ = writeln!(
                stderr,
                "mode 실패: {py_err} (profile이 없으면 `clew init`을 먼저 실행한다)"
            );
        }
        ProfileRepoError::Io { path, error } => {
            let py_err = format_python_os_error(&error, &path);
            let _ = writeln!(stderr, "mode 실패: {py_err}");
        }
        ProfileRepoError::Invalid(msg) => {
            let _ = writeln!(stderr, "mode 실패: {msg}");
        }
    }
    1
}

fn has_legacy_lens_artifacts(home: &Path) -> bool {
    if home.join(".clew").join("lenses.json").is_file() {
        return true;
    }
    for agent in clew_contracts::AgentId::ALL {
        if clew_agents::skills_dir_at(home, agent)
            .join(DISABLED_SKILLS_DIR)
            .is_dir()
        {
            return true;
        }
    }
    false
}

fn maybe_migrate_legacy_lenses<WOut: Write>(
    ctx: &CliContext,
    stdout: &mut WOut,
) -> Result<(), String> {
    if !ctx
        .home
        .join(".clew")
        .join("profile")
        .join("profile.json")
        .is_file()
        || !has_legacy_lens_artifacts(&ctx.home)
    {
        return Ok(());
    }
    let head_before = profile_head_sha_at(&ctx.home);
    let rep = migrate_legacy_lenses_and_disabled_skills_at(&ctx.home, ctx.test_now.as_deref())?;
    audit_new_profile_commits(
        &ctx.home,
        head_before.as_deref(),
        ApprovalTier::Tier1,
        "mode_switch",
        None,
        ctx.test_now.as_deref(),
    )?;
    for w in rep.warnings {
        let _ = writeln!(stdout, "경고: {w}");
    }
    if !rep.restored_skills.is_empty() {
        let list = rep
            .restored_skills
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            stdout,
            "안내: 옛 .clew-disabled-skills/에서 복구한 스킬: {list}"
        );
    }
    Ok(())
}

fn run_mode_safety<WOut: Write, WErr: Write>(
    rest: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew mode safety [-h] [--yes] [{warn,deny,off}]";
    const PROG: &str = "clew mode safety";

    let mut assume_yes = false;
    let mut target_raw: Option<&str> = None;
    let mut unrecognized = Vec::new();

    for arg in rest {
        if is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\npositional arguments:\n  {{warn,deny,off}}  설정할 안전 가드 모드 (생략 시 현재 모드 조회)\n\noptions:\n  -h, --help       show this help message and exit\n  --yes            무인 확인 옵션 (하향·off 등급 2에서는 항상 거부됨)\n"
            );
            return 0;
        }
        if arg == "--yes" {
            assume_yes = true;
            continue;
        }
        if !arg.starts_with('-') && target_raw.is_none() {
            target_raw = Some(arg.as_str());
            continue;
        }
        unrecognized.push(arg.as_str());
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let default_mode = default_policy_safety_mode();
    let env_raw = env::var("CLEW_SAFETY_MODE").ok();

    let Some(raw_target) = target_raw else {
        let configured = match read_profile_repo_at(&ctx.home) {
            Ok(prof) => prof.safety_gate_mode,
            Err(ProfileRepoError::MissingFile(_)) => None,
            Err(other) => return write_profile_repo_err_for_mode(other, stderr),
        };
        let base = configured.unwrap_or(default_mode);
        let effective = apply_env_override(base, env_raw.as_deref());
        let profile_desc = match configured {
            Some(m) => safety_mode_name(m).to_string(),
            None => format!("미설정(기본값 {})", safety_mode_name(default_mode)),
        };
        if effective != base {
            let _ = writeln!(
                stdout,
                "safety_gate_mode: {} (profile.json: {profile_desc}, CLEW_SAFETY_MODE 상향 반영)",
                safety_mode_name(effective)
            );
        } else {
            let _ = writeln!(
                stdout,
                "safety_gate_mode: {} (profile.json: {profile_desc})",
                safety_mode_name(effective)
            );
        }
        return 0;
    };

    let Some(target_mode) = parse_mode_str(raw_target) else {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!(
                "argument mode: invalid choice: '{raw_target}' (choose from 'warn', 'deny', 'off')"
            ),
        );
    };

    let loaded = match read_profile_repo_at(&ctx.home) {
        Ok(p) => p,
        Err(err) => return write_profile_repo_err_for_mode(err, stderr),
    };
    let current_effective = loaded.safety_gate_mode.unwrap_or(default_mode);
    let tier = classify_safety_mode_change(current_effective, target_mode);
    let action = ConsentAction::SafetyModeChange {
        from: current_effective,
        to: target_mode,
    };

    let preview_body = format!(
        "safety_gate_mode 변경: {} -> {}",
        safety_mode_name(current_effective),
        safety_mode_name(target_mode)
    );
    if tier >= ApprovalTier::Tier2 {
        let _ = writeln!(
            stdout,
            "safety_gate_mode 하향 예정: {} -> {} (보호 수준이 낮아지므로 등급 2 승인이 필요하다)",
            safety_mode_name(current_effective),
            safety_mode_name(target_mode)
        );
    }

    let Some(approval) = confirm_with_consent(
        ctx,
        &action,
        assume_yes,
        "clew mode safety",
        &preview_body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let head_before = profile_head_sha_at(&ctx.home);
    let write_res = set_safety_gate_mode_at(&ctx.home, target_mode, &approval);
    let audit_res = audit_new_profile_commits(
        &ctx.home,
        head_before.as_deref(),
        approval.tier(),
        approval.action(),
        Some(approval.method()),
        ctx.test_now.as_deref(),
    );
    let changed = match write_res {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "mode 실패: {msg}");
            return 1;
        }
    };
    if let Err(msg) = audit_res {
        let _ = writeln!(stderr, "mode 실패: {msg}");
        return 1;
    }

    if changed {
        let _ = writeln!(
            stdout,
            "safety_gate_mode 변경 완료: {} -> {}",
            safety_mode_name(current_effective),
            safety_mode_name(target_mode)
        );
    } else {
        let _ = writeln!(
            stdout,
            "이미 safety_gate_mode가 `{}`다.",
            safety_mode_name(target_mode)
        );
    }
    0
}

pub fn run_mode<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    if args.is_empty() {
        if let Err(err) = read_profile_repo_at(&ctx.home) {
            return write_profile_repo_err_for_mode(err, stderr);
        }
        return match mode_status_at(&ctx.home) {
            Ok(info) => {
                let _ = writeln!(stdout, "활성 모드: {}", info.active.join(", "));
                let _ = writeln!(
                    stdout,
                    "공용 스킬 풀 (~/.clew/skills/): {}개",
                    info.pool_count
                );
                let agent_str = info
                    .per_agent
                    .iter()
                    .map(|(a, n)| format!("{} {n}개", a.as_str()))
                    .collect::<Vec<_>>()
                    .join(" · ");
                let _ = writeln!(stdout, "에이전트별 활성 스킬: {agent_str}");
                let _ = writeln!(stdout, "사용 가능 모드:");
                let all_on = info.active.iter().any(|m| m == "all");
                for (name, count) in info.modes {
                    let mark = if all_on || info.active.contains(&name) {
                        "*"
                    } else {
                        " "
                    };
                    let _ = writeln!(stdout, "  {mark} {name:10} ({count}개 정의)");
                }
                let _ = writeln!(
                    stdout,
                    "예시: clew mode core | clew mode core +design | clew mode +docs | clew mode -docs | clew mode all"
                );
                if has_legacy_lens_artifacts(&ctx.home) {
                    let _ = writeln!(
                        stdout,
                        "안내: 옛 lenses.json 또는 .clew-disabled-skills/가 있다 (단순 조회에서는 자동 복구하지 않으며 모드 전환 시 백업 후 이관한다)."
                    );
                }
                0
            }
            Err(msg) => {
                let _ = writeln!(stderr, "mode 실패: {msg}");
                1
            }
        };
    }

    if is_help_token(&args[0]) {
        let _ = writeln!(
            stdout,
            "사용법: clew mode [collect [--include-synced] | safety [warn|deny|off] | <모드> [+모드] [-모드] | all]"
        );
        return 0;
    }

    if args[0] == "safety" {
        return run_mode_safety(&args[1..], ctx, stdout, stderr);
    }

    if args[0] == "collect" {
        let mut include_synced = false;
        for extra in &args[1..] {
            if extra == "--include-synced" {
                include_synced = true;
            } else {
                let _ = writeln!(stderr, "mode 실패: 알 수 없는 collect 인자: {extra}");
                return 1;
            }
        }
        if let Err(err) = read_profile_repo_at(&ctx.home) {
            return write_profile_repo_err_for_mode(err, stderr);
        }
        return match collect_to_pool_at(&ctx.home, include_synced, ctx.test_now.as_deref()) {
            Ok(res) => {
                let _ = writeln!(
                    stdout,
                    "공용 풀 수집 완료: 새로 수집 {}개 (건너뜀 {}개)",
                    res.collected.len(),
                    res.skipped.len()
                );
                for w in res.warnings {
                    let _ = writeln!(stdout, "경고: {w}");
                }
                0
            }
            Err(msg) => {
                if msg.starts_with("다른 clew 명령이 실행 중이다") {
                    let _ = writeln!(stderr, "{msg}");
                } else {
                    let _ = writeln!(stderr, "mode 실패: {msg}");
                }
                1
            }
        };
    }

    if let Err(err) = read_profile_repo_at(&ctx.home) {
        return write_profile_repo_err_for_mode(err, stderr);
    }
    if let Err(msg) = maybe_migrate_legacy_lenses(ctx, stdout) {
        let _ = writeln!(stderr, "mode 실패: {msg}");
        return 1;
    }

    let dev_repo_root = detect_checkout_root_at(&ctx.home);
    match apply_modes_at(
        &ctx.home,
        args,
        None,
        dev_repo_root.as_deref(),
        ctx.test_now.as_deref(),
    ) {
        Ok(res) => {
            let _ = writeln!(
                stdout,
                "활성 모드: {} (공용 풀 {}개 기준)",
                res.active.join(", "),
                res.pool_count
            );
            let _ = writeln!(
                stdout,
                "켜짐 반영: {}개 · 꺼짐 해제: {}개",
                res.activated.len(),
                res.deactivated.len()
            );
            for w in res.warnings {
                let _ = writeln!(stdout, "경고: {w}");
            }
            0
        }
        Err(msg) => {
            if msg.starts_with("다른 clew 명령이 실행 중이다") {
                let _ = writeln!(stderr, "{msg}");
            } else {
                let _ = writeln!(stderr, "mode 실패: {msg}");
            }
            1
        }
    }
}
