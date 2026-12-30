//! 최상위 인자 해석 및 31개 네이티브 Rust 명령 분기 (V7-02 순수 Rust 단일화).

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

use clew_kernel::clock::{resolve_now_for, resolve_today_for, UtcDateTime, TEST_NOW_ENV};
use clew_kernel::i18n::{current_lang_for_home, Lang};
use clew_kernel::paths::{home_dir, local_dir};

use crate::commands::run_rust_command;

/// 최상위 CLI 도움말 및 명령 분기 정본 순서(31개 공개 명령).
pub const COMMANDS_ORDER: &[&str] = &[
    "init",
    "doctor",
    "uninstall",
    "sync",
    "rollback",
    "evolve",
    "pending",
    "approve",
    "reject",
    "edit",
    "later",
    "privacy",
    "report",
    "cost",
    "update",
    "packs",
    "mode",
    "skill",
    "status",
    "mcp",
    "vault",
    "project",
    "profile",
    "lens",
    "relay",
    "rules",
    "proof",
    "shield",
    "probe",
    "weekly",
    "title",
];

#[derive(Debug, Clone)]
pub struct CliContext {
    pub home: PathBuf,
    pub local_root: PathBuf,
    pub cwd: PathBuf,
    pub env_lang: Option<String>,
    pub test_now: Option<String>,
    pub self_exe: Option<PathBuf>,
    pub path_override: Option<OsString>,
    pub no_window: bool,
    pub stdin_is_tty: Option<bool>,
}

impl CliContext {
    pub fn from_env() -> Self {
        Self {
            home: home_dir(),
            local_root: local_dir(),
            cwd: env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            env_lang: env::var("CLEW_LANG").ok(),
            test_now: env::var(TEST_NOW_ENV).ok(),
            self_exe: env::current_exe().ok(),
            path_override: None,
            no_window: env::var("CLEW_NO_WINDOW").ok().as_deref() == Some("1"),
            stdin_is_tty: None,
        }
    }

    pub fn lang(&self) -> Lang {
        current_lang_for_home(&self.home, self.env_lang.as_deref())
    }

    pub fn now_utc(&self) -> UtcDateTime {
        resolve_now_for(&self.home, self.test_now.as_deref())
    }

    pub fn today_yy_mm_dd(&self) -> String {
        let (year, month, day) = resolve_today_for(&self.home, self.test_now.as_deref());
        format!("{:02}-{:02}-{:02}", year.rem_euclid(100), month, day)
    }

    pub fn audit_inputs(&self, repair_cmd: String) -> clew_observe::AuditInputs {
        let path_os = self.path_override.clone().or_else(|| env::var_os("PATH"));
        let py_check_disabled = clew_platform::resolve_python_in_path_with_cwd(
            path_os.as_deref(),
            env::var_os("PATHEXT").as_deref(),
            Some(self.cwd.as_path()),
        )
        .is_none();
        let raw_path = path_os
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        let shadowed_clew = clew_install::isolated_shadowing_clew_command_at(&self.home, &raw_path);
        clew_observe::AuditInputs {
            py_check_disabled,
            shadowed_clew,
            repair_cmd,
        }
    }
}

pub fn usage_line() -> String {
    format!("사용법: clew <{}>", COMMANDS_ORDER.join(" | "))
}

/// CLI 호출을 31개 네이티브 Rust 핸들러 및 내부 보조 명령으로 직접 분기 실행한다.
pub fn dispatch_cli<WOut, WErr>(
    argv: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32
where
    WOut: Write,
    WErr: Write,
{
    let Some(cmd_name) = argv.first().map(String::as_str) else {
        let _ = writeln!(stderr, "{}", usage_line());
        return 2;
    };
    if cmd_name == "_consent" {
        return crate::commands::run_internal_consent(&argv[1..], ctx, stdout, stderr);
    }
    if cmd_name == "_audit-commit" {
        return crate::commands::run_internal_audit_commit(&argv[1..], ctx, stdout, stderr);
    }
    if cmd_name == "_allow-once" {
        return crate::commands::run_internal_allow_once(&argv[1..], ctx, stdout, stderr);
    }
    if !COMMANDS_ORDER.contains(&cmd_name) {
        let _ = writeln!(stderr, "{}", usage_line());
        return 2;
    }
    run_rust_command(cmd_name, &argv[1..], ctx, stdout, stderr)
}

pub fn run_main(argv: &[String]) -> i32 {
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let ctx = CliContext::from_env();
    let code = dispatch_cli(argv, &ctx, &mut stdout, &mut stderr);
    let _ = stdout.flush();
    let _ = stderr.flush();
    code
}
