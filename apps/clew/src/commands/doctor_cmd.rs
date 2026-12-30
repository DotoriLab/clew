//! `clew doctor` 네이티브 핸들러: 진단 · 스냅샷 · 외부 변경 감시 · `--fix`(`clew.exe sync` 자식 실행) (V4-10).

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use clew_consent::{inspect_unapproved_commits_at, Approval, ConsentAction};
use clew_contracts::{parse_utc_timestamp_secs, AgentId};
use clew_install::{
    detect_checkout_root_at, diagnose_at, diff_snapshot_at, find_legacy_at, format_legacy_error,
    hook_status_at, notice_lines_at, orca_profile_notices_at, other_hooks_at, safe_fix_plan,
    save_snapshot_at, snapshot_file_at, sync_with_orca_at, translate_fix_en,
    translate_hook_line_en, translate_notice_line_en, translate_orca_notice_en,
    translate_reason_en, DoctorEnv, DoctorExternalProbe, DoctorLifecycleReport, OrcaSyncOptions,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::clock::from_unix_timestamp;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::state::ensure_salt_at;
use clew_observe::active_pending_count_lenient_at;
use clew_rules::{plan_sync_at, SyncPlanError, SyncWriteError};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::{is_help_token, write_argparse_error};

/// Python `clew/core/signal_store.py:span`과 동일하게(`v == 1`, `agent`/`proj` 문자열, `kind in _COUNTED`, 유효 `ts`) 신호 줄 범위만 읽는다.
fn raw_signal_span_at(sig_file: &Path) -> Result<(usize, Option<String>, Option<String>), String> {
    if is_link(sig_file) {
        return Err(format!("신호 파일이 링크다: {}", sig_file.display()));
    }
    let bytes = match fs::read(sig_file) {
        Ok(b) => b,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((0, None, None)),
        Err(err) => return Err(err.to_string()),
    };
    let mut count = 0usize;
    let mut first_secs: Option<i64> = None;
    let mut last_secs: Option<i64> = None;

    for raw_line in bytes.split(|&b| b == b'\n') {
        let Ok(line_str) = std::str::from_utf8(raw_line) else {
            continue;
        };
        let trimmed = strip_bom(line_str).trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(ts_secs) = map
            .get("ts")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
        else {
            continue;
        };
        let v_ok = map.get("v").and_then(Value::as_i64) == Some(1);
        let agent_ok = map.get("agent").is_some_and(Value::is_string);
        let kind_ok = map
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| matches!(k, "turn_start" | "turn_end" | "error"));
        let proj_ok = map.get("proj").is_some_and(Value::is_string);
        if !(v_ok && agent_ok && kind_ok && proj_ok) {
            continue;
        }
        count += 1;
        first_secs = Some(first_secs.map_or(ts_secs, |cur| cur.min(ts_secs)));
        last_secs = Some(last_secs.map_or(ts_secs, |cur| cur.max(ts_secs)));
    }

    if count == 0 {
        return Ok((0, None, None));
    }
    Ok((
        count,
        first_secs.map(|s| from_unix_timestamp(s, 0).format_iso_utc()),
        last_secs.map(|s| from_unix_timestamp(s, 0).format_iso_utc()),
    ))
}

struct AppDoctorProbe<'a> {
    ctx: &'a CliContext,
}

impl DoctorExternalProbe for AppDoctorProbe<'_> {
    fn signal_span(
        &self,
        agent: AgentId,
    ) -> Result<(usize, Option<String>, Option<String>), String> {
        let sig_file = self
            .ctx
            .local_root
            .join("signals")
            .join(format!("signals.{}.jsonl", agent.as_str()));
        raw_signal_span_at(&sig_file)
    }

    fn active_pending_count(&self) -> Result<usize, String> {
        let pending_dir = self.ctx.home.join(".clew").join("pending");
        if is_link(&pending_dir) {
            return Err(format!(
                "pending 폴더가 링크·정션이다: {}",
                pending_dir.display()
            ));
        }
        if pending_dir.exists() {
            fs::read_dir(&pending_dir).map_err(|e| e.to_string())?;
        }
        Ok(active_pending_count_lenient_at(
            &pending_dir,
            self.ctx.now_utc().unix_secs,
        ))
    }

    fn lifecycle_candidates(&self) -> Result<DoctorLifecycleReport, String> {
        let now = self.ctx.now_utc();
        let c = clew_evolve::candidates_at(
            &self.ctx.home.join(".clew").join("profile"),
            &self.ctx.local_root.join("rule_use.json"),
            &now,
        )
        .map_err(|e| e.to_string())?;
        Ok(DoctorLifecycleReport {
            judged: c.judged,
            evolve_days: c.evolve_days,
            unused: c.unused,
            duplicates: c.duplicates,
        })
    }
}

pub(crate) fn print_other_hooks<W: Write>(home: &Path, en: bool, stdout: &mut W) {
    let hooks = other_hooks_at(home);
    if hooks.is_empty() {
        return;
    }
    if en {
        let _ = writeln!(
            stdout,
            "Note: Non-clew hooks exist on the events below. clew will not modify them."
        );
        let _ = writeln!(
            stdout,
            "      Disable one manually if they duplicate functionality."
        );
    } else {
        let _ = writeln!(
            stdout,
            "안내: 아래 이벤트에 clew 것이 아닌 훅이 있다. clew는 고치지 않는다."
        );
        let _ = writeln!(stdout, "      같은 기능이면 직접 하나를 끈다.");
    }
    for (agent, event, command) in hooks {
        let _ = writeln!(stdout, "  - {agent} {event}: {command}");
    }
}

fn apply_sync_in_process<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    checkout_root: Option<&Path>,
    approval: &Approval,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> bool {
    let existing_vault = read_profile_repo_at(&ctx.home)
        .ok()
        .and_then(|p| p.orca_vault);
    let legacy_files = find_legacy_at(&ctx.home, existing_vault.as_deref().map(Path::new));
    if !legacy_files.is_empty() {
        let _ = writeln!(stderr, "sync 실패: {}", format_legacy_error(&legacy_files));
        return false;
    }
    let opts = OrcaSyncOptions {
        dev_repo_root: checkout_root,
        ..Default::default()
    };
    match sync_with_orca_at(&ctx.home, &opts, Some(approval), false) {
        Ok((changed, _)) => {
            for path in changed {
                let _ = writeln!(stdout, "갱신: {}", path.display());
            }
            true
        }
        Err(SyncWriteError::Plan(SyncPlanError::Other(msg) | SyncPlanError::Region(msg))) => {
            if msg.starts_with("파일이 없다 (") {
                let _ = writeln!(stderr, "sync 실패: {msg}. `clew init`을 먼저 실행한다.");
            } else {
                let _ = writeln!(stderr, "sync 실패: {msg}");
            }
            false
        }
        Err(err) => {
            let _ = writeln!(stderr, "sync 실패: {err}");
            false
        }
    }
}

pub fn run_doctor<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew doctor [-h] [--fix] [--yes] [--watch] [--snapshot]";
    const PROG: &str = "clew doctor";

    let mut fix = false;
    let mut assume_yes = false;
    let mut watch_mode = false;
    let mut snapshot_mode = false;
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
                    "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --fix       안전한 항목(sync · 만료 신호 · salt)을 미리보고 일괄 복구한다\n  --yes       --fix 확인을 묻지 않고 진행한다\n  --watch     기준 스냅샷 이후 외부에서 바뀐 에이전트 설정 파일을 확인한다\n  --snapshot  현재 에이전트 설정 해시를 기준 스냅샷으로 저장한다\n"
                );
                return 0;
            }
            match arg.as_str() {
                "--fix" => {
                    fix = true;
                    continue;
                }
                "--yes" => {
                    assume_yes = true;
                    continue;
                }
                "--watch" => {
                    watch_mode = true;
                    continue;
                }
                "--snapshot" => {
                    snapshot_mode = true;
                    continue;
                }
                _ => {}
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

    if snapshot_mode {
        return match save_snapshot_at(&ctx.home) {
            Ok(snap) => {
                let _ = writeln!(
                    stdout,
                    "스냅샷 저장함: {}개 파일 ({})",
                    snap.len(),
                    snapshot_file_at(&ctx.home).display()
                );
                0
            }
            Err(err) => {
                let _ = writeln!(stderr, "doctor 실패: {err}");
                1
            }
        };
    }

    if watch_mode {
        let (exists, changes) = diff_snapshot_at(&ctx.home);
        if !exists {
            return match save_snapshot_at(&ctx.home) {
                Ok(snap) => {
                    let _ = writeln!(
                        stdout,
                        "기준 스냅샷이 없어 새로 저장했다 ({}개 파일). 다음 실행부터 외부 변경을 비교한다.",
                        snap.len()
                    );
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "doctor 실패: {err}");
                    1
                }
            };
        }
        if changes.is_empty() {
            let _ = writeln!(stdout, "외부 설정 변경 없음");
            return 0;
        }
        let _ = writeln!(
            stdout,
            "외부 설정 변경 {}건 감지 (비밀값은 출력하지 않음):",
            changes.len()
        );
        for (kind, path) in changes {
            let _ = writeln!(stdout, "  - [{kind}] {path}");
        }
        let _ = writeln!(stdout, "기준 갱신: clew doctor --snapshot");
        return 1;
    }

    let claude_config_dir = if ctx.home == clew_kernel::paths::home_dir() {
        env::var("CLAUDE_CONFIG_DIR").ok()
    } else {
        None
    };
    let env = DoctorEnv {
        home: ctx.home.clone(),
        local_root: ctx.local_root.clone(),
        now_utc: ctx.now_utc(),
        claude_config_dir,
        checkout_root: detect_checkout_root_at(&ctx.home),
    };
    let probe = AppDoctorProbe { ctx };
    let en = ctx.lang().is_en();
    let (problems, mut warnings) = diagnose_at(&env, &probe);
    let audit_rep = clew_observe::audit_at(
        &ctx.home,
        &ctx.local_root,
        &ctx.audit_inputs(env.repair_command()),
    );
    warnings.extend(audit_rep.doctor_extra_warnings());

    if en {
        for (label, rows) in [("Issue", &problems), ("Warning", &warnings)] {
            for (reason, fix_cmd) in rows {
                let _ = writeln!(
                    stdout,
                    "{label}: {}\n  Fix: {}",
                    translate_reason_en(reason),
                    translate_fix_en(fix_cmd)
                );
            }
        }
        if problems.is_empty() {
            let _ = writeln!(stdout, "No issues");
        }
        for line in hook_status_at(&env) {
            let _ = writeln!(stdout, "{}", translate_hook_line_en(&line));
        }
        for line in notice_lines_at(&env, &probe) {
            let _ = writeln!(stdout, "{}", translate_notice_line_en(&line));
        }
        for line in orca_profile_notices_at(&ctx.home) {
            let _ = writeln!(stdout, "{}", translate_orca_notice_en(&line));
        }
    } else {
        for (label, rows) in [("문제", &problems), ("경고", &warnings)] {
            for (reason, fix_cmd) in rows {
                let _ = writeln!(stdout, "{label}: {reason}\n  고치는 명령: {fix_cmd}");
            }
        }
        if problems.is_empty() {
            let _ = writeln!(stdout, "문제 없음");
        }
        for line in hook_status_at(&env) {
            let _ = writeln!(stdout, "{line}");
        }
        for line in notice_lines_at(&env, &probe) {
            let _ = writeln!(stdout, "{line}");
        }
        for line in orca_profile_notices_at(&ctx.home) {
            let _ = writeln!(stdout, "{line}");
        }
    }
    print_other_hooks(&ctx.home, en, stdout);

    if fix {
        let plan = safe_fix_plan(&problems, &warnings);
        if plan.is_empty() {
            let _ = writeln!(
                stdout,
                "{}",
                if en {
                    "No safe auto-fix items."
                } else {
                    "자동 복구할 안전 항목이 없다."
                }
            );
            return if problems.is_empty() { 0 } else { 1 };
        }
        let mut preview_lines = vec![if en {
            "Auto-fix plan:".to_string()
        } else {
            "자동 복구 예정:".to_string()
        }];
        for (key, label) in &plan {
            preview_lines.push(format!("  - {label}"));
            if *key == "sync" {
                if let Ok(sync_plans) = plan_sync_at(&ctx.home, env.checkout_root.as_deref()) {
                    for (path, _) in sync_plans {
                        preview_lines.push(format!("    {}", path.display()));
                    }
                }
            }
        }
        let preview_body = preview_lines.join("\n");
        let _ = writeln!(stdout, "{preview_body}");

        let has_sync_item = plan.iter().any(|(k, _)| *k == "sync");
        let touches_rules = has_sync_item
            && inspect_unapproved_commits_at(&ctx.home)
                .map(|r| r.touches_rules)
                .unwrap_or(false);
        let action = if touches_rules {
            ConsentAction::SyncUnapprovedRules
        } else {
            ConsentAction::DoctorSafeFix
        };

        let Some(approval) = confirm_with_consent(
            ctx,
            &action,
            assume_yes,
            "clew doctor --fix",
            &preview_body,
            vec![ctx.home.join(".clew"), ctx.local_root.clone()],
            stdout,
            stderr,
        ) else {
            let _ = writeln!(
                stdout,
                "{}",
                if en {
                    "Cancelled."
                } else {
                    "취소했다. 바꾼 것이 없다."
                }
            );
            return 1;
        };

        let mut failed = 0usize;
        for (key, label) in &plan {
            match *key {
                "sync" => {
                    if !apply_sync_in_process(
                        ctx,
                        env.checkout_root.as_deref(),
                        &approval,
                        stdout,
                        stderr,
                    ) {
                        failed += 1;
                    }
                }
                "prune" => {
                    clew_signals::prune_at(
                        &ctx.local_root,
                        env.now_utc.unix_secs,
                        clew_signals::SIGNAL_RETENTION_DAYS,
                    );
                    let _ = writeln!(stdout, "복구함: {label}");
                }
                "salt" => match ensure_salt_at(&ctx.local_root.join("state.json")) {
                    Ok(_) => {
                        let _ = writeln!(stdout, "복구함: {label}");
                    }
                    Err(err) => {
                        let _ = writeln!(stderr, "salt 생성 실패: {err}");
                        failed += 1;
                    }
                },
                _ => {}
            }
        }
        if failed > 0 {
            return 1;
        }
        let (problems_after, _) = diagnose_at(&env, &probe);
        return if problems_after.is_empty() { 0 } else { 1 };
    }

    if problems.is_empty() {
        0
    } else {
        1
    }
}
