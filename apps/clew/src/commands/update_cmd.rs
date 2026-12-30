//! `clew update` 네이티브 핸들러:
//! - `--bundle <path> [--sha256 <hex>]`: 로컬 슬롯 묶음 검증 + 6단계 슬롯 설치 (`V8-08`, 등급 1 확인 · 임시 HOME `--yes` 허용).
//! - `--rollback`: 이전 보존 슬롯으로 3~6단계 교체 (`V8-08`, 확정점 동일).
//! - 인자 없음(`local`/`dev` 모드): 개발 트리 fast-forward 뒤 `cargo xtask install` 안내 유지 (`V5-06` ②).

use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};

use clew_consent::ConsentAction;
use clew_contracts::InstallMode;
use clew_install::{
    apply_update_at, check_update_at, find_rollback_target_at, install_desktop_ui_shortcut_at,
    install_slot_bundle_at, preview_slot_bundle_at, rollback_slot_at, runtime_install_mode_at,
};
use clew_kernel::atomic::is_link;
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::runtime::read_runtime_at;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TEST_UPDATE_REPO_ENV: &str = "CLEW_TEST_UPDATE_REPO";
const LEGACY_USAGE: &str = "clew update [-h] [--yes] [--with-gui]";
const SLOT_USAGE: &str =
    "clew update [-h] [--yes] [--with-gui] [--bundle PATH] [--sha256 HEX] [--rollback]";
const PROG: &str = "clew update";

fn is_clew_repo_root(candidate: &Path) -> bool {
    !is_link(candidate)
        && candidate.is_dir()
        && candidate.join("Cargo.toml").is_file()
        && candidate.join("crates").join("clew-contracts").is_dir()
}

fn find_clew_checkout_in_ancestors(start: &Path) -> Option<PathBuf> {
    for anc in start.ancestors().take(6) {
        if anc.join(".git").exists() && is_clew_repo_root(anc) {
            return Some(anc.to_path_buf());
        }
    }
    None
}

fn resolve_update_repo_root(ctx: &CliContext) -> Result<PathBuf, String> {
    if let Ok(raw) = env::var(TEST_UPDATE_REPO_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let cand = PathBuf::from(trimmed);
            if is_temp_home_for(&ctx.home, &[&ctx.home, cand.as_path()]) {
                return Ok(cand);
            }
        }
    }
    let rt = read_runtime_at(&ctx.home.join(".clew").join("runtime.json"));
    if let Some(dev_root) = rt.dev_repo_root.filter(|s| !s.trim().is_empty()) {
        let cand = PathBuf::from(dev_root);
        if cand.join(".git").exists() && !is_clew_repo_root(&cand) {
            return Err(format!("clew 개발 저장소가 아니다: {}", cand.display()));
        }
        return Ok(cand);
    }
    if let Some(exe) = ctx.self_exe.as_deref() {
        if let Some(found) = find_clew_checkout_in_ancestors(exe) {
            return Ok(found);
        }
    }
    if let Some(found) = find_clew_checkout_in_ancestors(&ctx.cwd) {
        return Ok(found);
    }
    if let Ok(env_root) = env::var("CLEW_DEV_REPO_ROOT") {
        let cand = PathBuf::from(env_root.trim());
        if cand.join(".git").exists() && is_clew_repo_root(&cand) {
            return Ok(cand);
        }
    }
    if ctx.cwd.join(".git").exists() {
        return Err(format!(
            "clew 개발 저장소가 아니다: {} (임의 git 저장소는 갱신하지 않는다)",
            ctx.cwd.display()
        ));
    }
    Ok(ctx.cwd.clone())
}

fn resolve_bundle_arg_path(ctx: &CliContext, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        ctx.cwd.join(p)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_slot_bundle_update<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    bundle_raw: &str,
    sha256_opt: Option<&str>,
    assume_yes: bool,
    with_init: bool,
    init_args: &[String],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let bundle_path = resolve_bundle_arg_path(ctx, bundle_raw);
    let (prev_ver, manifest) = match preview_slot_bundle_at(&ctx.home, &bundle_path, sha256_opt) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            return 1;
        }
    };

    let from_label = prev_ver.as_deref().unwrap_or("(없음)");
    let init_note = if with_init {
        "\n  후속 작업: 에이전트 지침 · 훅 · PATH 초기 설정(`clew init`)을 함께 반영한다"
    } else {
        ""
    };
    let preview_body = format!(
        "슬롯 묶음 설치:\n  이전 버전: {from_label}\n  대상 버전: {}\n  플랫폼: {}-{}\n  묶음 경로: {}\n  검증된 파일: {}개 (실행 파일 {}개){init_note}",
        manifest.version,
        manifest.os,
        manifest.arch,
        bundle_path.display(),
        manifest.files.len(),
        manifest.bin_hashes.len()
    );
    let _ = writeln!(stdout, "{preview_body}");

    let action = if with_init && prev_ver.is_none() {
        ConsentAction::InitFirstInstall
    } else {
        ConsentAction::UpdateFastForward
    };
    let title = if with_init {
        "clew 설치 (슬롯 + init)"
    } else {
        "clew update --bundle"
    };
    let Some(approval) = confirm_with_consent(
        ctx,
        &action,
        assume_yes,
        title,
        &preview_body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    match install_slot_bundle_at(&ctx.home, &bundle_path, sha256_opt, &approval) {
        Ok(out) => {
            let _ = writeln!(
                stdout,
                "슬롯 설치 완료: {} ({})",
                out.active_version,
                out.slot_dir.display()
            );
            if !out.pruned_slots.is_empty() {
                let _ = writeln!(stdout, "정리한 이전 슬롯: {}", out.pruned_slots.join(", "));
            }
            match install_desktop_ui_shortcut_at(&ctx.home) {
                Ok(Some(lnk)) => {
                    let _ = writeln!(stdout, "바탕화면 바로가기: {}", lnk.display());
                }
                Ok(None) => {}
                Err(err) => {
                    let _ = writeln!(stderr, "경고: 바탕화면 바로가기 생략 ({err})");
                }
            }
            if with_init {
                return crate::commands::init_cmd::run_init_with_options(
                    init_args,
                    ctx,
                    Some(&approval),
                    true,
                    stdout,
                    stderr,
                );
            }
            0
        }
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            1
        }
    }
}

fn run_slot_rollback<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    assume_yes: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let (cur_ver, target_ver, manifest) = match find_rollback_target_at(&ctx.home) {
        Ok(t) => t,
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            return 1;
        }
    };

    let preview_body = format!(
        "슬롯 되돌리기:\n  현재 버전: {cur_ver}\n  되돌릴 버전: {target_ver}\n  실행 파일: {}개",
        manifest.bin_hashes.len()
    );
    let _ = writeln!(stdout, "{preview_body}");

    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::UpdateFastForward,
        assume_yes,
        "clew update --rollback",
        &preview_body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    match rollback_slot_at(&ctx.home, &approval) {
        Ok(out) => {
            let _ = writeln!(
                stdout,
                "슬롯을 되돌렸다: {} -> {}",
                out.previous_version.as_deref().unwrap_or(&cur_ver),
                out.active_version
            );
            0
        }
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            1
        }
    }
}

pub fn run_update<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let mut assume_yes = false;
    let mut with_gui = false;
    let mut with_init = false;
    let mut bundle_opt: Option<String> = None;
    let mut sha256_opt: Option<String> = None;
    let mut rollback = false;
    let mut init_args: Vec<String> = Vec::new();
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = args[idx].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(arg) {
                let _ = write!(
                    stdout,
                    "usage: {SLOT_USAGE}\n\noptions:\n  -h, --help     show this help message and exit\n  --yes          묻지 않고 진행한다 (임시 HOME 전용)\n  --with-gui     실행 파일(`clew-ui` 포함) 재설치 안내를 함께 출력한다\n  --bundle PATH  로컬 슬롯 묶음(폴더 · .zip · .tar.gz)을 검증해 설치한다\n  --sha256 HEX   로컬 슬롯 묶음의 기대 SHA-256(64자 16진수)\n  --rollback     보존된 직전 슬롯 버전으로 되돌린다\n"
                );
                return 0;
            }
            match match_opt_with_value(args, idx, "--bundle") {
                Ok(Some((val, consumed))) => {
                    bundle_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SLOT_USAGE,
                        PROG,
                        "argument --bundle: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(args, idx, "--sha256") {
                Ok(Some((val, consumed))) => {
                    sha256_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SLOT_USAGE,
                        PROG,
                        "argument --sha256: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match arg {
                "--yes" => {
                    assume_yes = true;
                    idx += 1;
                    continue;
                }
                "--with-gui" => {
                    with_gui = true;
                    idx += 1;
                    continue;
                }
                "--with-init" => {
                    with_init = true;
                    idx += 1;
                    continue;
                }
                "--rollback" => {
                    rollback = true;
                    idx += 1;
                    continue;
                }
                _ => {}
            }
        }
        if after_dd && with_init {
            init_args.push(arg.to_string());
            idx += 1;
            continue;
        }
        unrecognized.push(arg);
        idx += 1;
    }

    let is_slot_mode = runtime_install_mode_at(&ctx.home) == Some(InstallMode::Slot);
    let slot_flags_used = bundle_opt.is_some() || sha256_opt.is_some() || rollback || with_init;
    if !unrecognized.is_empty() {
        let usage = if slot_flags_used || is_slot_mode {
            SLOT_USAGE
        } else {
            LEGACY_USAGE
        };
        return write_argparse_error(
            stderr,
            usage,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    if bundle_opt.is_some() && rollback {
        return write_argparse_error(
            stderr,
            SLOT_USAGE,
            PROG,
            "argument --rollback: not allowed with argument --bundle",
        );
    }
    if sha256_opt.is_some() && bundle_opt.is_none() {
        return write_argparse_error(
            stderr,
            SLOT_USAGE,
            PROG,
            "argument --sha256: requires --bundle",
        );
    }

    if with_init && bundle_opt.is_none() {
        return write_argparse_error(
            stderr,
            SLOT_USAGE,
            PROG,
            "argument --with-init: requires --bundle",
        );
    }

    if let Some(bundle_raw) = bundle_opt.as_deref() {
        return run_slot_bundle_update(
            ctx,
            bundle_raw,
            sha256_opt.as_deref(),
            assume_yes,
            with_init,
            &init_args,
            stdout,
            stderr,
        );
    }
    if rollback {
        return run_slot_rollback(ctx, assume_yes, stdout, stderr);
    }
    if is_slot_mode {
        let _ = writeln!(
            stderr,
            "update 실패: 슬롯 설치 모드(install_mode=slot)에서는 `--bundle <경로>` 또는 `--rollback`을 지정한다 (릴리스 내려받기는 설치 스크립트를 사용한다)"
        );
        return 1;
    }

    let repo_root = match resolve_update_repo_root(ctx) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            return 1;
        }
    };
    let info = match check_update_at(&repo_root) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(stderr, "update 실패: {msg}");
            return 1;
        }
    };

    if info.old_head == info.new_head {
        let _ = writeln!(stdout, "최신이다");
        if with_gui {
            let _ = writeln!(
                stdout,
                "안내: 실행 파일(`clew-ui` 포함) 재설치는 `cargo xtask install`을 다시 실행한다."
            );
        }
        return 0;
    }

    let mut preview_lines = Vec::with_capacity(info.log.len() + 5);
    preview_lines.push("받는 커밋:".to_string());
    for line in &info.log {
        preview_lines.push(format!("  {line}"));
    }
    preview_lines.push(info.stat.clone());
    if info.fragments {
        preview_lines.push("관리 구간 조각이 바뀐다".to_string());
    }
    if info.skills {
        preview_lines.push("스킬 원본이 바뀐다".to_string());
    }
    if with_gui {
        preview_lines.push(
            "실행 파일(`clew-ui` 포함) 갱신은 fast-forward 뒤 `cargo xtask install`로 수행한다"
                .to_string(),
        );
    }
    let preview_body = preview_lines.join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let targets = vec![info.root.clone(), ctx.home.join(".clew")];
    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::UpdateFastForward,
        assume_yes,
        "clew update",
        &preview_body,
        targets,
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    if let Err(msg) = apply_update_at(&info, &approval) {
        let _ = writeln!(stderr, "update 실패: {msg}");
        return 1;
    }

    let _ = writeln!(
        stdout,
        "개발 트리를 갱신했다. 새 실행 파일을 설치하려면 `cargo xtask install`을 다시 실행한다."
    );
    if info.fragments {
        let _ = writeln!(
            stdout,
            "관리 구간 조각이 바뀌었으므로 재설치 뒤 `clew sync`를 실행한다."
        );
    }
    if info.skills {
        let _ = writeln!(stdout, "`clew init`을 다시 실행해 스킬을 갱신한다");
    }
    let _ = writeln!(
        stdout,
        "되돌리기: git -C \"{}\" reset --keep {} 뒤 `cargo xtask install`",
        info.root.display(),
        info.old_head
    );
    0
}
