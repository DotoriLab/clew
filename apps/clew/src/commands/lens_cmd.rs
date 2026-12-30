//! `clew lens {list,save,use}` 네이티브 CLI 핸들러: `mode` 사용자 프리셋 통합 및 옛 `lenses.json` ·
//! `.clew-disabled-skills/` 백업 이관 (`PLAN_v2.md` 6장 V5-06 ① · ③, `V5_spec.md` 2.4절).

use std::io::Write;

use clew_agents::skills_dir_at;
use clew_consent::{profile_head_sha_at, ApprovalTier, ConsentAction};
use clew_contracts::AgentId;
use clew_install::detect_checkout_root_at;
use clew_kernel::profile_repo::{set_custom_mode_at, RESERVED_MODE_NAMES};
use clew_packs::{
    apply_modes_at, migrate_legacy_lenses_and_disabled_skills_at, DISABLED_SKILLS_DIR,
};
use clew_rules::load_modes_at;

use crate::cli::CliContext;
use crate::commands::consent_flow::{audit_new_profile_commits, confirm_with_consent};
use crate::commands::lens_preset::{
    ensure_profile_initialized_for_modes, is_valid_preset_name, plan_preset_transitions_at,
    scan_active_and_stashed_skills_at, seed_agent_skills_into_pool_for_mode_switch,
    unified_presets_at,
};
use crate::commands::{is_help_token, write_argparse_error};

const USAGE_LENS: &str = "clew lens [-h] {list,save,use} ...";
const PROG_LENS: &str = "clew lens";

pub fn run_lens<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let Some(sub) = args.first().map(String::as_str) else {
        return write_argparse_error(
            stderr,
            USAGE_LENS,
            PROG_LENS,
            "the following arguments are required: action",
        );
    };
    if is_help_token(sub) {
        let _ = write!(
            stdout,
            "usage: {USAGE_LENS}\n\npositional arguments:\n  {{list,save,use}}\n\noptions:\n  -h, --help       show this help message and exit\n"
        );
        return 0;
    }

    let rest = &args[1..];
    match sub {
        "list" => {
            if rest.iter().any(|a| is_help_token(a)) {
                let _ = write!(
                    stdout,
                    "usage: clew lens list [-h]\n\noptions:\n  -h, --help  show this help message and exit\n"
                );
                return 0;
            }
            if !rest.is_empty() {
                return write_argparse_error(
                    stderr,
                    "clew lens list [-h]",
                    "clew lens list",
                    &format!("unrecognized arguments: {}", rest.join(" ")),
                );
            }
            for (name, is_custom, skills) in unified_presets_at(&ctx.home) {
                let tag = if is_custom { "사용자" } else { "기본" };
                let _ = writeln!(stdout, "{name:12} [{tag}]  {}", skills.join(", "));
            }
            0
        }
        "save" => run_lens_save(rest, ctx, stdout, stderr),
        "use" => run_lens_use(rest, ctx, stdout, stderr),
        other => write_argparse_error(
            stderr,
            USAGE_LENS,
            PROG_LENS,
            &format!(
                "argument action: invalid choice: '{other}' (choose from 'list', 'save', 'use')"
            ),
        ),
    }
}

fn run_lens_save<WOut: Write, WErr: Write>(
    rest: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew lens save [-h] name";
    const PROG: &str = "clew lens save";
    if rest.iter().any(|a| is_help_token(a)) {
        let _ = write!(
            stdout,
            "usage: {USAGE}\n\npositional arguments:\n  name        프리셋 이름\n\noptions:\n  -h, --help  show this help message and exit\n"
        );
        return 0;
    }
    if rest.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            "the following arguments are required: name",
        );
    }
    if rest.len() > 1 {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", rest[1..].join(" ")),
        );
    }
    let name = &rest[0];
    if !is_valid_preset_name(name) || RESERVED_MODE_NAMES.contains(&name.as_str()) {
        let _ = writeln!(stderr, "허용되지 않는 프리셋 이름: {name}");
        return 1;
    }

    let (active_set, _) = scan_active_and_stashed_skills_at(&ctx.home);
    let sorted_active: Vec<String> = active_set.into_iter().collect();

    let res: Result<(), String> = (|| {
        ensure_profile_initialized_for_modes(ctx)?;
        let head_before = profile_head_sha_at(&ctx.home);
        let mig = migrate_legacy_lenses_and_disabled_skills_at(&ctx.home, ctx.test_now.as_deref())?;
        for w in mig.warnings {
            let _ = writeln!(stdout, "경고: {w}");
        }
        set_custom_mode_at(&ctx.home, name, &sorted_active)?;
        audit_new_profile_commits(
            &ctx.home,
            head_before.as_deref(),
            ApprovalTier::Tier1,
            "mode_switch",
            None,
            ctx.test_now.as_deref(),
        )?;
        Ok(())
    })();
    if let Err(err) = res {
        let _ = writeln!(stderr, "lens save 실패: {err}");
        return 1;
    }
    let _ = writeln!(stdout, "저장함: {name} ({}개 스킬)", sorted_active.len());
    0
}

fn run_lens_use<WOut: Write, WErr: Write>(
    rest: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew lens use [-h] [--yes] name";
    const PROG: &str = "clew lens use";
    let mut assume_yes = false;
    let mut name_opt: Option<&str> = None;
    let mut unrecognized = Vec::new();
    for arg in rest {
        if is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\npositional arguments:\n  name        프리셋 이름\n\noptions:\n  -h, --help  show this help message and exit\n  --yes       묻지 않고 전환한다\n"
            );
            return 0;
        }
        if arg == "--yes" {
            assume_yes = true;
            continue;
        }
        if !arg.starts_with('-') && name_opt.is_none() {
            name_opt = Some(arg.as_str());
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
    let Some(name) = name_opt else {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            "the following arguments are required: name",
        );
    };

    let presets = unified_presets_at(&ctx.home);
    let Some((_, _, preset_skills)) = presets.iter().find(|(k, _, _)| k == name) else {
        let _ = writeln!(
            stderr,
            "알 수 없는 프리셋: {name} (`clew lens list`로 확인)"
        );
        return 1;
    };

    let has_legacy = ctx.home.join(".clew").join("lenses.json").is_file()
        || AgentId::ALL.into_iter().any(|a| {
            skills_dir_at(&ctx.home, a)
                .join(DISABLED_SKILLS_DIR)
                .is_dir()
        });
    let moves = plan_preset_transitions_at(&ctx.home, preset_skills);
    if moves.is_empty() && !has_legacy {
        let _ = writeln!(stdout, "이미 `{name}` 프리셋 상태다.");
        return 0;
    }

    let mut preview_lines = vec![format!(
        "프리셋 `{name}` 전환 예정 ({}건, `clew mode {name}` 통합):",
        moves.len()
    )];
    for (root, skill_name, want) in &moves {
        let verb = if *want {
            "켜기"
        } else {
            "끄기(풀 전환)"
        };
        preview_lines.push(format!("  - [{verb}] {skill_name} ({})", root.display()));
    }
    if has_legacy {
        preview_lines.push(
            "  * 옛 lenses.json · .clew-disabled-skills/를 ~/.clew/backup/lens/에 백업한 뒤 통합 모드로 이관한다"
                .to_string(),
        );
    }
    let preview_body = preview_lines.join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::ModeOrPresetSwitch,
        assume_yes,
        "clew lens use",
        &preview_body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let dev_repo_root = detect_checkout_root_at(&ctx.home);
    let apply_res: Result<(usize, Vec<String>), String> = (|| {
        ensure_profile_initialized_for_modes(ctx)?;
        let head_before = profile_head_sha_at(&ctx.home);
        let mut mig =
            migrate_legacy_lenses_and_disabled_skills_at(&ctx.home, ctx.test_now.as_deref())?;
        audit_new_profile_commits(
            &ctx.home,
            head_before.as_deref(),
            approval.tier(),
            approval.action(),
            Some(approval.method()),
            ctx.test_now.as_deref(),
        )?;

        if name != "all" && !load_modes_at(&ctx.home).iter().any(|(k, _)| k == name) {
            let hb2 = profile_head_sha_at(&ctx.home);
            set_custom_mode_at(&ctx.home, name, preset_skills)?;
            audit_new_profile_commits(
                &ctx.home,
                hb2.as_deref(),
                approval.tier(),
                approval.action(),
                Some(approval.method()),
                ctx.test_now.as_deref(),
            )?;
        }

        seed_agent_skills_into_pool_for_mode_switch(
            &ctx.home,
            &mut mig.warnings,
            ctx.test_now.as_deref(),
        )?;
        let mode_res = apply_modes_at(
            &ctx.home,
            &[name.to_string()],
            Some(&approval),
            dev_repo_root.as_deref(),
            ctx.test_now.as_deref(),
        )?;
        let mut warns = mig.warnings;
        warns.extend(mode_res.warnings);
        let total_changed = mode_res.activated.len() + mode_res.deactivated.len();
        Ok((total_changed, warns))
    })();

    match apply_res {
        Ok((changed, warns)) => {
            for w in warns {
                let _ = writeln!(stdout, "경고: {w}");
            }
            let _ = writeln!(
                stdout,
                "전환 끝: 활성 모드 `{name}` ({changed}개 스킬 변경, `clew mode all` 또는 `clew lens use all`로 모두 복원)"
            );
            0
        }
        Err(msg) => {
            let _ = writeln!(stderr, "lens use 실패: {msg}");
            1
        }
    }
}
