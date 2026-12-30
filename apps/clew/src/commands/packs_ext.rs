//! 매니페스트 밖 외부 스킬 스테이징 · 등급 2 동의 및 `clew packs upgrade` 핸들러 (V6-03 · SEC-16 · V6-08).

use std::io::Write;
use std::path::PathBuf;

use clew_consent::ConsentAction;
use clew_contracts::Approval;
use clew_kernel::atomic::display_path;
use clew_kernel::pack_store::{MAX_BYTES, MAX_FILES};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_packs::{
    check_updates_at, install_unlisted_staged_bundle_at, pack_state_at,
    stage_pack_bundle_with_options, stage_summary, targets_for_pack_at, PackError,
    PackManifestItem, PackUpdateStatus, StagedPackBundle, GIT_TIMEOUT,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::packs_cmd::{
    write_profile_err_for_packs, PacksSandboxConfig, TOP_PROG, TOP_USAGE,
};
use crate::commands::{is_help_token, write_argparse_error};

pub(crate) fn stage_and_confirm_external<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    pack: &PackManifestItem,
    target_lines: &[String],
    allow_file: bool,
    warnings: &mut Vec<String>,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<Option<(StagedPackBundle, Approval)>, PackError> {
    let env_tmp = std::env::temp_dir();
    let custom_temp =
        is_temp_home_for(&ctx.home, &[&ctx.home, env_tmp.as_path()]).then_some(env_tmp.as_path());
    let mut bundle = stage_pack_bundle_with_options(
        None,
        pack,
        allow_file,
        MAX_FILES,
        MAX_BYTES,
        GIT_TIMEOUT,
        custom_temp,
    )?;

    let check = (|| -> Result<Option<Approval>, PackError> {
        let targets: Vec<PathBuf> = vec![ctx.home.join(".clew")];
        if bundle.items.len() == 1 && bundle.items[0].0.name == pack.name {
            let summary = stage_summary(&bundle.items[0].1)?;
            for line in &summary {
                let _ = writeln!(stdout, "{line}");
            }
            let mut body_lines = vec![
                "매니페스트 밖 외부 저장소 — 출처 · SHA · 본문을 직접 확인한다".to_string(),
                format!("name: {}", pack.name),
                format!("source: {}", pack.source),
                format!("commit: {}", pack.commit.as_deref().unwrap_or("")),
            ];
            if let Some(p) = &pack.path {
                body_lines.push(format!("path: {p}"));
            }
            body_lines.extend(summary);
            body_lines.extend(target_lines.iter().cloned());
            let body = body_lines.join("\n");
            Ok(confirm_with_consent(
                ctx,
                &ConsentAction::UnlistedPackInstall,
                false,
                "clew 외부 스킬 설치",
                &body,
                targets,
                stdout,
                stderr,
            ))
        } else {
            let skill_names = bundle
                .items
                .iter()
                .map(|(sub, _)| sub.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let mut bundle_lines = vec![format!(
                "외부 플러그인 멀티스킬 묶음 ({}개): {skill_names}",
                bundle.items.len()
            )];
            let mut bundle_targets = Vec::new();
            for (sub_pack, sub_stage) in &bundle.items {
                bundle_lines.push(format!(
                    "\n[{}] ({})",
                    sub_pack.name,
                    sub_pack.path.as_deref().unwrap_or("")
                ));
                bundle_lines.extend(stage_summary(sub_stage)?);
                for folder in targets_for_pack_at(&ctx.home, sub_pack) {
                    bundle_targets.push(format!(
                        "  {} ({})",
                        display_path(&folder),
                        pack_state_at(sub_pack, &folder).as_korean()
                    ));
                }
            }
            for line in &bundle_lines {
                let _ = writeln!(stdout, "{line}");
            }
            let mut body_lines = vec![
                "매니페스트 밖 외부 플러그인 묶음 — 출처 · SHA · 하위 스킬 본문을 직접 확인한다"
                    .to_string(),
                format!("bundle: {}", pack.name),
                format!("source: {}", pack.source),
                format!("commit: {}", pack.commit.as_deref().unwrap_or("")),
            ];
            body_lines.extend(bundle_lines);
            body_lines.extend(bundle_targets);
            let body = body_lines.join("\n");
            Ok(confirm_with_consent(
                ctx,
                &ConsentAction::UnlistedPackInstall,
                false,
                "clew 외부 플러그인 스킬 묶음 설치",
                &body,
                targets,
                stdout,
                stderr,
            ))
        }
    })();

    match check {
        Ok(Some(app)) => Ok(Some((bundle, app))),
        Ok(None) => {
            bundle.cleanup(warnings);
            let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
            Ok(None)
        }
        Err(err) => {
            bundle.cleanup(warnings);
            Err(err)
        }
    }
}

pub(crate) fn run_packs_upgrade<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    cfg: &PacksSandboxConfig,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew packs upgrade [-h] [--all] [name]";
    let mut name_opt: Option<String> = None;
    let mut upgrade_all = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in sub_args {
        let s = arg.as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  name\n\noptions:\n  -h, --help  show this help message and exit\n  --all       업데이트가 있는 외부 팩을 모두 확인 · 갱신한다\n"
                );
                return 0;
            }
            if s == "--all" {
                upgrade_all = true;
                continue;
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                continue;
            }
        }
        if name_opt.is_none() {
            name_opt = Some(s.to_string());
        } else {
            unrecognized.push(s);
        }
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    if name_opt.is_none() && !upgrade_all {
        let _ = writeln!(stderr, "업그레이드할 팩 이름 또는 --all을 지정한다.");
        return 1;
    }
    let filter = name_opt.as_ref().map(std::slice::from_ref);
    let rows = check_updates_at(
        &ctx.home,
        filter,
        cfg.allow_file_for_installed_updates,
        GIT_TIMEOUT,
    );
    if rows.is_empty() {
        match &name_opt {
            Some(n) => {
                let _ = writeln!(stderr, "설치된 외부 팩이 없다: {n}");
            }
            None => {
                let _ = writeln!(stderr, "설치된 외부 팩이 없다");
            }
        }
        return 1;
    }
    let profile = match read_profile_repo_at(&ctx.home) {
        Ok(p) => p,
        Err(err) => return write_profile_err_for_packs(err, stderr),
    };

    for row in rows {
        if row.status == PackUpdateStatus::CheckFailed {
            let _ = writeln!(stderr, "{}: 원격 확인 실패 ({})", row.name, row.error);
            return 1;
        }
        let cur7: String = row.current.chars().take(7).collect();
        if row.status == PackUpdateStatus::UpToDate {
            let _ = writeln!(stdout, "{}: 이미 최신이다 ({cur7})", row.name);
            continue;
        }
        let lat7: String = row.latest.chars().take(7).collect();
        let pack = PackManifestItem {
            name: row.name.clone(),
            kind: "skill".to_string(),
            description: format!("외부 팩 업그레이드 ({cur7} -> {lat7})"),
            source: row.source.clone(),
            commit: Some(row.latest.clone()),
            path: row.path.clone(),
            license: row.license.clone(),
            agents: profile.agents.clone(),
            bundle: None,
            bundle_path: None,
        };
        let target_lines: Vec<String> = targets_for_pack_at(&ctx.home, &pack)
            .iter()
            .map(|folder| {
                format!(
                    "  {} ({})",
                    display_path(folder),
                    pack_state_at(&pack, folder).as_korean()
                )
            })
            .collect();
        let mut warnings = Vec::new();
        let step_res = match stage_and_confirm_external(
            ctx,
            &pack,
            &target_lines,
            cfg.allow_file_for_installed_updates,
            &mut warnings,
            stdout,
            stderr,
        ) {
            Ok(Some((mut bundle, approval))) => install_unlisted_staged_bundle_at(
                &ctx.home,
                &mut bundle,
                &approval,
                &mut warnings,
                ctx.test_now.as_deref(),
            )
            .map(Some),
            Ok(None) => Ok(None),
            Err(err) => Err(err),
        };
        match step_res {
            Ok(Some(res)) => {
                for folder in &res.installed {
                    let _ = writeln!(stdout, "업그레이드: {}", folder.display());
                }
                for w in &warnings {
                    let _ = writeln!(stdout, "경고: {w}");
                }
            }
            Ok(None) => {
                for w in &warnings {
                    let _ = writeln!(stdout, "경고: {w}");
                }
                return 1;
            }
            Err(err) => {
                for w in &warnings {
                    let _ = writeln!(stdout, "경고: {w}");
                }
                let _ = writeln!(stderr, "packs 실패: {err}");
                return 1;
            }
        }
    }
    0
}
