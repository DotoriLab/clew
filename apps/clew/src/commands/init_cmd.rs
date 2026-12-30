//! `clew init` 네이티브 핸들러: 미리보기 → 승인 등급 검증(1/2) → 설치 + PATH 격리 + 커밋 감사 기록 (V5-06 · V5-09).

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_agents::{bin_dir_at, clew_bin_file_at, global_instruction_file_at};
use clew_consent::{
    classify_tier, inspect_unapproved_commits_at, profile_head_sha_at, Approval, ApprovalTier,
    ConsentAction,
};
use clew_contracts::{AgentId, ConsentValue};
use clew_install::{
    add_to_path_at, consent_notice_at, consent_text_at, detect_checkout_root_at, find_legacy_at,
    format_legacy_error, git_problem, install_with_warnings_at, planned_agents_at,
    posix_path_hint_at, record_consent_at, resolve_user_path_backend_for,
    shadowing_clew_command_with, validate_allow_write_dirs_at, InstallOptions,
    TEST_USER_PATH_FILE_ENV,
};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_repo::{check_extra_names, set_orca_roles_at};
use clew_kernel::state::{read_consent_at, read_pause_at};
use clew_observe::collection_text_at;
use clew_rules::{check_vault_dir_at, no_regions_at, sync_all_at, SyncWriteError};

use crate::cli::CliContext;
use crate::commands::consent_flow::{
    ask_privacy_consent, audit_new_profile_commits, confirm_with_consent, is_tty_for_role_prompt,
};
use crate::commands::doctor_cmd::print_other_hooks;
use crate::commands::init_args::parse_init_args;
use crate::commands::init_preview::{
    adjust_roles_interactively, build_init_preview, parse_role_overrides, plan_orca_roles_at,
};

fn is_bin_on_env_path(home: &Path, path_override: Option<&OsStr>) -> bool {
    let target = bin_dir_at(home).to_string_lossy().into_owned();
    let t_clean = target.trim_end_matches(['/', '\\']);
    let raw_os = path_override
        .map(OsStr::to_os_string)
        .or_else(|| env::var_os("PATH"))
        .unwrap_or_default();
    let raw = raw_os.to_string_lossy();
    let sep = if cfg!(windows) { ';' } else { ':' };
    raw.split(sep).filter(|p| !p.is_empty()).any(|part| {
        let p_clean = part.trim_end_matches(['/', '\\']);
        if cfg!(windows) {
            p_clean
                .replace('/', "\\")
                .eq_ignore_ascii_case(&t_clean.replace('/', "\\"))
        } else {
            p_clean == t_clean
        }
    })
}

fn offer_consent_after_init<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    assume_yes: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) {
    let state_path = ctx.local_root.join("state.json");
    if read_consent_at(&state_path).is_some() {
        return;
    }
    if assume_yes {
        let _ = writeln!(stdout, "수집은 꺼져 있다. 켜기: clew privacy consent");
        return;
    }
    let notice = consent_notice_at(&ctx.local_root);
    let _ = writeln!(stdout, "{notice}");
    if ask_privacy_consent(ctx, &notice, stdout, stderr).is_none() {
        let _ = writeln!(stdout, "수집은 꺼져 있다. 켜기: clew privacy consent");
        return;
    }
    let now_iso = ctx.now_utc().format_iso_utc();
    match record_consent_at(&ctx.local_root, ConsentValue::Yes, Some(&now_iso)) {
        Ok(()) => {
            let _ = writeln!(stdout, "동의: {}", consent_text_at(&ctx.local_root));
            let _ = writeln!(stdout, "수집: {}", collection_text_at(&state_path));
        }
        Err(err) => {
            let _ = writeln!(
                stderr,
                "동의를 기록하지 못했다: {err}. 다시 하기: clew privacy consent"
            );
        }
    }
}

pub fn run_init<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    run_init_with_options(args, ctx, None, false, stdout, stderr)
}

/// 슬롯 설치(`clew update --bundle --with-init`)와 1회 통합 동의를 공유하는 내부 진입점.
/// 등급 2가 필요한 작업(`--allow-write`, `--without`, 미승인 규칙 커밋)은
/// 선행 승인이 등급 2 미만이면 별도 등급 2 확인을 반드시 요구한다.
pub(crate) fn run_init_with_options<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    preapproved: Option<&Approval>,
    skip_privacy_prompt: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let parsed = match parse_init_args(args, stdout, stderr) {
        Ok(p) => p,
        Err(code) => return code,
    };

    let env_problem = if usize::BITS != 64 {
        Some("64비트 실행 환경이 필요하다 (지금은 32비트)".to_string())
    } else {
        git_problem()
    };
    if let Some(prob) = env_problem {
        let _ = writeln!(stderr, "설치를 시작하지 않는다: {prob}");
        return 1;
    }

    let legacy_files = find_legacy_at(&ctx.home, parsed.orca_vault.as_deref().map(Path::new));
    if !legacy_files.is_empty() {
        let _ = writeln!(stderr, "{}", format_legacy_error(&legacy_files));
        return 1;
    }

    let env_path_file = env::var(TEST_USER_PATH_FILE_ENV).ok();
    let mut path_backend = resolve_user_path_backend_for(&ctx.home, env_path_file.as_deref());
    let mut collected_warnings: Vec<String> = Vec::new();
    let mut sync_deferred = false;

    let install_step: Result<bool, String> = (|| {
        let dev_repo_root = detect_checkout_root_at(&ctx.home);

        if let Some(v) = &parsed.orca_vault {
            check_vault_dir_at(&ctx.home, dev_repo_root.as_deref(), v)?;
        }
        let role_overrides = parse_role_overrides(&parsed.role_raws)?;
        let mut all_extras = parsed.with_extras.clone();
        all_extras.extend(parsed.without_extras.clone());
        check_extra_names(&all_extras)?;
        let with_set: BTreeSet<&str> = parsed.with_extras.iter().map(String::as_str).collect();
        if parsed
            .without_extras
            .iter()
            .any(|w| with_set.contains(w.as_str()))
        {
            return Err("--with와 --without에 같은 이름이 있다".to_string());
        }
        let allow_write_dirs = validate_allow_write_dirs_at(&parsed.raw_allow_writes, &ctx.cwd)?;

        let first_install = no_regions_at(&ctx.home);
        let (agents, added) = planned_agents_at(&ctx.home, dev_repo_root.as_deref())?;
        let mut planned_roles =
            plan_orca_roles_at(&ctx.home, parsed.main_agent, &role_overrides, &agents)?;
        let orca_enabled =
            parsed.orca_flag || parsed.main_agent.is_some() || !role_overrides.is_empty();

        let mut preview_body = build_init_preview(
            &ctx.home,
            &ctx.local_root,
            &agents,
            &added,
            orca_enabled,
            parsed.orca_vault.as_deref(),
            &parsed.with_extras,
            &parsed.without_extras,
            &allow_write_dirs,
            planned_roles.as_ref(),
        );
        let _ = writeln!(stdout, "{preview_body}");

        if parsed.main_agent.is_some() && !parsed.assume_yes && is_tty_for_role_prompt(ctx) {
            if let Some(roles) = &planned_roles {
                let adjusted = adjust_roles_interactively(roles, stdout, stderr);
                let changed_roles = &adjusted != roles;
                planned_roles = Some(adjusted);
                if changed_roles {
                    preview_body = build_init_preview(
                        &ctx.home,
                        &ctx.local_root,
                        &agents,
                        &added,
                        orca_enabled,
                        parsed.orca_vault.as_deref(),
                        &parsed.with_extras,
                        &parsed.without_extras,
                        &allow_write_dirs,
                        planned_roles.as_ref(),
                    );
                }
            }
        }

        let mut temp_targets: Vec<PathBuf> = AgentId::ALL
            .into_iter()
            .map(|a| global_instruction_file_at(&ctx.home, a))
            .collect();
        temp_targets.push(ctx.home.join(".clew"));
        if let Some(v) = &parsed.orca_vault {
            temp_targets.push(PathBuf::from(v));
        }
        temp_targets.extend(allow_write_dirs.iter().cloned());

        let unapproved_rules = inspect_unapproved_commits_at(&ctx.home)
            .map(|r| r.touches_rules)
            .unwrap_or(false);
        let action = if !allow_write_dirs.is_empty() {
            ConsentAction::AllowWritePath
        } else if !parsed.without_extras.is_empty() {
            ConsentAction::DisableExtra
        } else if unapproved_rules {
            ConsentAction::SyncUnapprovedRules
        } else if first_install {
            ConsentAction::InitFirstInstall
        } else {
            ConsentAction::InitStandard
        };

        let approval = match preapproved {
            Some(pre) if pre.tier() >= classify_tier(&action) => pre.clone(),
            _ => match confirm_with_consent(
                ctx,
                &action,
                parsed.assume_yes,
                "clew init",
                &preview_body,
                temp_targets,
                stdout,
                stderr,
            ) {
                Some(a) => a,
                None => {
                    let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                    return Ok(false);
                }
            },
        };

        let sync_approval = if approval.tier() >= ApprovalTier::Tier2
            || !parsed.assume_yes
            || is_temp_home_for(&ctx.home, &[&ctx.home])
        {
            Some(&approval)
        } else {
            None
        };

        let head_before = profile_head_sha_at(&ctx.home);
        let env_bin_src = env::var("CLEW_BIN_SRC_DIR").ok();
        let opts = InstallOptions {
            agents,
            orca: orca_enabled,
            orca_vault: parsed.orca_vault.clone(),
            with_extras: parsed.with_extras.clone(),
            without_extras: parsed.without_extras.clone(),
            allow_write_dirs,
            approval: sync_approval,
            first_install,
            bin_src_dir: None,
            env_bin_src_dir: env_bin_src,
            dev_repo_root: dev_repo_root.clone(),
            cmd_prefix_override: None,
            orca_profiles_override: None,
            local_data_dir: ctx.local_root.clone(),
            test_now: ctx.test_now.clone(),
        };

        let apply_res: Result<clew_install::InstallOutcome, String> = (|| {
            let mut outcome = install_with_warnings_at(
                &ctx.home,
                &opts,
                path_backend.as_mut(),
                &mut collected_warnings,
            )?;
            if outcome.sync_deferred {
                sync_deferred = true;
            }

            if let Some(roles) = &planned_roles {
                set_orca_roles_at(&ctx.home, roles)?;
                match sync_all_at(
                    &ctx.home,
                    dev_repo_root.as_deref(),
                    sync_approval,
                    first_install,
                ) {
                    Ok((more_paths, more_warns)) => {
                        collected_warnings.extend(more_warns);
                        for p in more_paths {
                            if !outcome.changed.contains(&p) {
                                outcome.changed.push(p);
                            }
                        }
                    }
                    Err(
                        SyncWriteError::ConfirmRequired { .. }
                        | SyncWriteError::InsufficientTier { .. },
                    ) => {
                        sync_deferred = true;
                    }
                    Err(other) => return Err(other.to_string()),
                }
            }
            Ok(outcome)
        })();

        let audit_res = audit_new_profile_commits(
            &ctx.home,
            head_before.as_deref(),
            approval.tier(),
            approval.action(),
            Some(approval.method()),
            ctx.test_now.as_deref(),
        );
        let outcome = apply_res?;
        audit_res?;

        for path in outcome.changed {
            let _ = writeln!(stdout, "썼다: {}", path.display());
        }
        for warning in &collected_warnings {
            let _ = writeln!(stdout, "경고: {warning}");
        }
        if parsed.orca_vault.is_some() {
            let _ = writeln!(
                stdout,
                "안내: 볼트 안의 Claude도 이 양식을 받게 하려면 볼트 `CLAUDE.md`에 `@AGENTS.md` 한 줄을 직접 넣는다 (clew는 그 파일을 쓰지 않는다)."
            );
            let _ = writeln!(
                stdout,
                "안내: 백업 `.AGENTS.md.clew-bak`이 볼트 안에 생긴다. 볼트가 git · 동기화 폴더면 `.*.clew-bak`을 무시 목록에 넣는다."
            );
        }
        if planned_roles.is_some() {
            let _ = writeln!(
                stdout,
                "배정표는 ~/.clew/profile/profile.json의 orca.roles 또는 `clew init --main-agent ... --role ...`로 언제든 바꿀 수 있다."
            );
        }
        Ok(true)
    })();

    match install_step {
        Ok(false) => return 1,
        Ok(true) => {}
        Err(error) => {
            for warning in &collected_warnings {
                let _ = writeln!(stdout, "경고: {warning}");
            }
            let _ = writeln!(stderr, "설치 실패: {error}");
            let _ = writeln!(
                stderr,
                "원인을 고친 뒤 `clew init`을 다시 실행한다 (다시 실행해도 결과는 같다)."
            );
            return 1;
        }
    }

    match add_to_path_at(&ctx.home, path_backend.as_mut()) {
        Ok(added_path) => {
            if !added_path
                && !cfg!(windows)
                && !is_bin_on_env_path(&ctx.home, ctx.path_override.as_deref())
            {
                let _ = writeln!(stdout, "{}", posix_path_hint_at(&ctx.home));
            }
            let _ = writeln!(stdout, "설치 끝. 새 터미널에서 `clew doctor`를 실행한다.");
        }
        Err(err) => {
            let _ = writeln!(stdout, "PATH에 추가하지 못했다: {err}");
            let entry = clew_bin_file_at(&ctx.home);
            let _ = writeln!(stdout, "이렇게 실행한다: \"{}\" doctor", entry.display());
        }
    }

    let user_path = path_backend.read_user_path().ok().map(|(v, _)| v);
    let env_path = ctx
        .path_override
        .clone()
        .or_else(|| env::var_os("PATH"))
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let Some(shadow) = shadowing_clew_command_with(&ctx.home, &env_path, user_path.as_deref()) {
        let _ = writeln!(
            stdout,
            "경고: PATH 앞쪽에 다른 clew 명령이 있다: {} (새 터미널에서 이 명령이 먼저 실행될 수 있다)",
            shadow.display()
        );
    }

    print_other_hooks(&ctx.home, ctx.lang().is_en(), stdout);
    offer_consent_after_init(
        ctx,
        parsed.assume_yes || skip_privacy_prompt,
        stdout,
        stderr,
    );
    if read_pause_at(&ctx.local_root.join("state.json")) {
        let _ = writeln!(
            stdout,
            "주의: 수집이 멈춤 상태다. 다시 켜기: clew privacy resume"
        );
    }
    if sync_deferred {
        let _ = writeln!(stderr, "규칙 반영 보류: 사람이 `clew sync`를 실행한다");
        return 1;
    }
    0
}
