//! Rust 소유 31개 전체 CLI 명령(`status` ~ `shield`, V6-08 31 / 31 완료) 및
//! 내부 하위 명령 디스패치, `argparse` 호환 도우미.

mod allow_once_cmd;
mod audit_commit_cmd;
mod consent_cmd;
pub(crate) mod consent_flow;
mod cost_cmd;
mod doctor_cmd;
mod domain_cmds;
mod edit_cmd;
mod evolve_cmd;
mod init_args;
mod init_cmd;
pub(crate) mod init_preview;
mod lens_cmd;
mod lens_preset;
pub(crate) mod mcp_cmd;
mod mode_cmd;
mod obs_cmds;
mod packs_cmd;
mod packs_ext;
mod packs_install;
mod pending_cmd;
mod privacy_cmd;
mod probe_cmd;
pub(crate) mod profile_cmd;
pub(crate) mod project_cmd;
mod proof_cmd;
mod queue_cmds;
mod relay_cmd;
mod rollback_cmd;
mod shield_cmd;
mod status_cmd;
mod sync_cmd;
mod uninstall_cmd;
mod update_cmd;
mod vault_cmd;
mod weekly_cmd;

pub use allow_once_cmd::run_internal_allow_once;
pub use audit_commit_cmd::run_internal_audit_commit;
pub use consent_cmd::run_internal_consent;

use std::io::Write;
use std::process::{Command, Output, Stdio};

use clew_kernel::clock::TEST_NOW_ENV;
use clew_kernel::paths::{home_dir, is_temp_home_for, local_dir};

use crate::cli::CliContext;

pub fn is_help_token(arg: &str) -> bool {
    matches!(arg, "-h" | "--help")
}

/// `--flag=val` 또는 `--flag` 다음 인자에서 옵션 값을 꺼낸다.
pub fn match_opt_with_value<'a>(
    args: &'a [String],
    idx: usize,
    opt_name: &str,
) -> Result<Option<(&'a str, bool)>, ()> {
    let cur = args[idx].as_str();
    if cur == opt_name {
        match args.get(idx + 1) {
            Some(val) => Ok(Some((val.as_str(), true))),
            None => Err(()),
        }
    } else if let Some(after) = cur.strip_prefix(opt_name) {
        if let Some(val) = after.strip_prefix('=') {
            Ok(Some((val, false)))
        } else {
            Ok(None)
        }
    } else {
        Ok(None)
    }
}

pub fn write_argparse_error<W: Write>(
    stderr: &mut W,
    usage: &str,
    prog: &str,
    message: &str,
) -> i32 {
    let _ = writeln!(stderr, "usage: {usage}\n{prog}: error: {message}");
    2
}

fn configure_self_command(ctx: &CliContext, sub_args: &[&str]) -> Result<Command, String> {
    let Some(exe) = &ctx.self_exe else {
        return Err("clew 실행 파일 경로를 확인할 수 없다".to_string());
    };
    let mut cmd = Command::new(exe);
    cmd.args(sub_args).current_dir(&ctx.cwd);

    #[cfg(windows)]
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");

    if ctx.home != home_dir() {
        cmd.env("HOME", &ctx.home)
            .env("USERPROFILE", &ctx.home)
            .env("APPDATA", ctx.home.join("AppData").join("Roaming"))
            .env("XDG_CONFIG_HOME", &ctx.home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME");
    }
    if ctx.local_root != local_dir() {
        if let Some(parent) = ctx.local_root.parent() {
            cmd.env("LOCALAPPDATA", parent).env("XDG_DATA_HOME", parent);
        }
    }
    if let Some(lang) = &ctx.env_lang {
        cmd.env("CLEW_LANG", lang);
    }
    if let Some(now) = &ctx.test_now {
        if is_temp_home_for(&ctx.home, &[&ctx.home]) {
            cmd.env(TEST_NOW_ENV, now);
        }
    }
    if ctx.no_window {
        cmd.env("CLEW_NO_WINDOW", "1");
    }
    if let Some(path_ov) = &ctx.path_override {
        cmd.env("PATH", path_ov);
    }
    Ok(cmd)
}

/// 자기 자신(`clew.exe <sub_args...>`)을 표준 출력·오류 캡처 모드로 실행한다 (`weekly --deep`).
pub fn spawn_self_captured(ctx: &CliContext, sub_args: &[&str]) -> Result<Output, String> {
    let mut cmd = configure_self_command(ctx, sub_args)?;
    cmd.stdin(Stdio::null())
        .output()
        .map_err(|e| format!("자식 프로세스 실행 실패: {e}"))
}

pub fn run_rust_command<WOut: Write, WErr: Write>(
    cmd_name: &str,
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    match cmd_name {
        "approve" => queue_cmds::run_approve(args, ctx, stdout, stderr),
        "cost" => cost_cmd::run_cost(args, ctx, stdout, stderr),
        "doctor" => doctor_cmd::run_doctor(args, ctx, stdout, stderr),
        "edit" => edit_cmd::run_edit(args, ctx, stdout, stderr),
        "evolve" => evolve_cmd::run_evolve(args, ctx, stdout, stderr),
        "init" => init_cmd::run_init(args, ctx, stdout, stderr),
        "later" => queue_cmds::run_later(args, ctx, stdout, stderr),
        "lens" => lens_cmd::run_lens(args, ctx, stdout, stderr),
        "mcp" => mcp_cmd::run_mcp(args, ctx, stdout, stderr),
        "mode" => mode_cmd::run_mode(args, ctx, stdout, stderr),
        "packs" => packs_cmd::run_packs(args, ctx, stdout, stderr),
        "pending" => pending_cmd::run_pending(args, ctx, stdout, stderr),
        "privacy" => privacy_cmd::run_privacy(args, ctx, stdout, stderr),
        "probe" => probe_cmd::run_probe(args, ctx, stdout, stderr),
        "profile" => profile_cmd::run_profile(args, ctx, stdout, stderr),
        "project" => project_cmd::run_project(args, ctx, stdout, stderr),
        "proof" => proof_cmd::run_proof(args, ctx, stdout, stderr),
        "reject" => queue_cmds::run_reject(args, ctx, stdout, stderr),
        "relay" => relay_cmd::run_relay(args, ctx, stdout, stderr),
        "report" => obs_cmds::run_report(args, ctx, stdout, stderr),
        "rollback" => rollback_cmd::run_rollback(args, ctx, stdout, stderr),
        "rules" => domain_cmds::run_rules(args, ctx, stdout, stderr),
        "shield" => shield_cmd::run_shield(args, ctx, stdout, stderr),
        "skill" => domain_cmds::run_skill(args, ctx, stdout, stderr),
        "status" => status_cmd::run_status(args, ctx, stdout, stderr),
        "sync" => sync_cmd::run_sync(args, ctx, stdout, stderr),
        "title" => domain_cmds::run_title(args, ctx, stdout, stderr),
        "uninstall" => uninstall_cmd::run_uninstall(args, ctx, stdout, stderr),
        "update" => update_cmd::run_update(args, ctx, stdout, stderr),
        "vault" => vault_cmd::run_vault(args, ctx, stdout, stderr),
        "weekly" => weekly_cmd::run_weekly(args, ctx, stdout, stderr),
        other => {
            let _ = writeln!(stderr, "아직 Rust 핸들러가 구현되지 않은 명령이다: {other}");
            2
        }
    }
}
