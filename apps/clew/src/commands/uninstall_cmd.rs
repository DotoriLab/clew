//! `clew uninstall` 네이티브 핸들러: 미리보기 → 등급 2(OS 인증) 확인 → 부분 실패 복원·`.old` 퇴거 제거 (V5-06).

use std::collections::BTreeSet;
use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_agents::{
    agent_event_commands, clew_bin_file_at, dedupe_paths, extra_hook_spec,
    global_instruction_file_at, hook_settings_file_at, orca_profile_targets_at,
};
use clew_consent::ConsentAction;
use clew_contracts::{AgentId, EXTRA_NAMES};
use clew_install::{
    clew_files_at, is_clew_shim, resolve_user_path_backend_for, shim_file_at, uninstall_at,
    CORE_EVENTS, TEST_USER_PATH_FILE_ENV,
};
use clew_kernel::atomic::display_path;
use clew_kernel::settings_edit::{hook_command_kind, is_clew_command};
use clew_kernel::state::read_pause_at;
use clew_packs::all_installed_folders_at;
use clew_rules::recorded_vaults_at;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::{is_help_token, write_argparse_error};

fn collect_clew_hook_entries_at(home: &Path) -> Vec<(PathBuf, String, String)> {
    let mut events: Vec<String> = Vec::new();
    for a in AgentId::ALL {
        let evs: &[&str] = match a {
            AgentId::Claude | AgentId::Codex => &["UserPromptSubmit", "PreToolUse", "Stop"],
            AgentId::Antigravity => &["PreInvocation", "PreToolUse", "Stop"],
        };
        for &ev in evs {
            if !events.iter().any(|x| x == ev) {
                events.push(ev.to_string());
            }
        }
    }
    for &extra in EXTRA_NAMES {
        if let Some(spec) = extra_hook_spec(extra) {
            if !events.iter().any(|x| x == &spec.event) {
                events.push(spec.event.clone());
            }
        }
    }
    for &ev in CORE_EVENTS {
        if !events.iter().any(|x| x == ev) {
            events.push(ev.to_string());
        }
    }
    let ev_refs: Vec<&str> = events.iter().map(String::as_str).collect();

    let mut rows = Vec::new();
    let mut seen_paths = BTreeSet::new();
    for agent in AgentId::ALL {
        let path = hook_settings_file_at(home, agent);
        let key = if cfg!(windows) {
            path.to_string_lossy().to_lowercase()
        } else {
            path.to_string_lossy().into_owned()
        };
        if !seen_paths.insert(key) {
            continue;
        }
        for (ev, cmd) in agent_event_commands(&path, agent, &ev_refs) {
            if is_clew_command(&cmd) {
                let kind = hook_command_kind(&cmd).unwrap_or_else(|| "None".to_string());
                rows.push((path.clone(), ev, kind));
            }
        }
    }
    rows
}

pub fn run_uninstall<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew uninstall [-h] [--yes]";
    const PROG: &str = "clew uninstall";

    let mut assume_yes = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in args {
        if !after_dd && arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd {
            if is_help_token(arg) {
                let _ = write!(
                    stdout,
                    "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --yes       묻지 않고 진행한다\n"
                );
                return 0;
            }
            if arg == "--yes" {
                assume_yes = true;
                continue;
            }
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

    let clew_bin = clew_bin_file_at(&ctx.home);
    let clew_bin_name = clew_bin
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    let mut preview_lines = vec![format!(
        "clew 훅 항목, evolve 스킬, CLEW 관리 구간, {clew_bin_name}, clew.cmd, run.py, 사용자 PATH의 clew 폴더, .clew-bak 백업을 지운다. 수집을 멈춤으로 둔다."
    )];
    if clew_bin.exists() && !is_clew_shim(&clew_bin) {
        preview_lines.push(format!(
            "  - {} (clew CLI 실행 파일)",
            display_path(&clew_bin)
        ));
    }
    for (path, event, kind) in collect_clew_hook_entries_at(&ctx.home) {
        preview_lines.push(format!("  - {} ({event} 훅 {kind})", display_path(&path)));
    }
    for path in clew_files_at(&ctx.home).unwrap_or_default() {
        preview_lines.push(format!(
            "  - {} (clew 표시가 있는 파일: Codex 규칙 · 에이전트 정의)",
            display_path(&path)
        ));
    }
    let existing_globals = dedupe_paths(
        AgentId::ALL
            .into_iter()
            .map(|a| global_instruction_file_at(&ctx.home, a))
            .filter(|p| p.exists()),
    );
    for path in existing_globals {
        preview_lines.push(format!(
            "  - {} (CLEW 관리 구간만 지움)",
            display_path(&path)
        ));
    }
    for path in recorded_vaults_at(&ctx.home) {
        preview_lines.push(format!(
            "  - {} (볼트: CLEW 관리 구간만 지움)",
            display_path(&path)
        ));
    }
    let (pack_folders, pack_errors) = all_installed_folders_at(&ctx.home);
    for path in pack_folders {
        preview_lines.push(format!("  - {} (설치된 팩)", display_path(&path)));
    }
    for error in pack_errors {
        preview_lines.push(format!("  - (설치된 팩 확인 실패: {error})"));
    }
    let (orca_write, orca_skipped) = orca_profile_targets_at(&ctx.home);
    for path in orca_write {
        preview_lines.push(format!(
            "  - {} (Orca 프로필: clew 훅 항목만, 백업 없음)",
            path.display()
        ));
    }
    for path in orca_skipped {
        preview_lines.push(format!(
            "  - {} (Orca 프로필: 건너뛴다 (링크이거나 폴더가 링크이거나 ~/.claude/settings.json과 같은 파일))",
            path.display()
        ));
    }
    let profile_dir = ctx.home.join(".clew").join("profile");
    let backup_dir = ctx.home.join(".clew").join("backup");
    preview_lines.push(format!(
        "남긴다: {} · {} (팩 · 사용자가 고친 설치 파일의 사본)",
        profile_dir.display(),
        backup_dir.display()
    ));

    let preview_body = preview_lines.join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::Uninstall,
        assume_yes,
        "clew uninstall",
        &preview_body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let env_path_file = env::var(TEST_USER_PATH_FILE_ENV).ok();
    let mut backend = resolve_user_path_backend_for(&ctx.home, env_path_file.as_deref());
    let outcome = match uninstall_at(
        &ctx.home,
        &ctx.local_root,
        None,
        &approval,
        backend.as_mut(),
        ctx.test_now.as_deref(),
    ) {
        Ok(out) => out,
        Err(err) => {
            let _ = writeln!(stderr, "오류: {err}");
            return 1;
        }
    };

    for path in outcome.changed {
        let _ = writeln!(stdout, "고쳤다: {}", path.display());
    }
    for warning in outcome.warnings {
        let _ = writeln!(stdout, "경고: {warning}");
    }
    for error in &outcome.errors {
        let _ = writeln!(stderr, "오류: {error}");
    }

    if !outcome.errors.is_empty() {
        if shim_file_at(&ctx.home).exists() || clew_bin_file_at(&ctx.home).exists() {
            let _ = writeln!(
                stderr,
                "clew 명령은 남겼다. 위 파일을 고친 뒤 `clew uninstall`을 다시 실행한다."
            );
        } else {
            let _ = writeln!(
                stderr,
                "clew 명령은 이미 제거됐다. 위 파일은 직접 확인한다."
            );
        }
        if read_pause_at(&ctx.local_root.join("state.json")) {
            let _ = writeln!(
                stderr,
                "수집은 멈춤으로 두었다. 다시 켜려면: clew privacy resume"
            );
        } else {
            let _ = writeln!(stderr, "수집을 멈추지 못했다.");
        }
        return 1;
    }

    let _ = writeln!(stdout, "제거 끝.");
    0
}
