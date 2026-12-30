//! `clew packs install` 하위 명령 핸들러 (V6-03 · SEC-16 · V6-08).

use std::io::Write;

use clew_consent::ConsentAction;
use clew_kernel::atomic::display_path;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_packs::{
    build_unlisted_github_pack_at, install_manifest_pack_at, install_unlisted_staged_bundle_at,
    pack_state_at, parse_github_spec, targets_for_pack_at, PackError, PackInstallResult,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::packs_cmd::{
    write_profile_err_for_packs, PacksSandboxConfig, TOP_PROG, TOP_USAGE,
};
use crate::commands::packs_ext::stage_and_confirm_external;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

#[allow(clippy::too_many_lines)]
pub(crate) fn run_packs_install<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    cfg: &PacksSandboxConfig,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew packs install [-h] [--path SUBPATH] [--commit SHA] [--yes] name";
    const SUB_PROG: &str = "clew packs install";

    let mut name_opt: Option<&str> = None;
    let mut subpath: Option<String> = None;
    let mut commit_sha: Option<String> = None;
    let mut assume_yes = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < sub_args.len() {
        let s = sub_args[idx].as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  name\n\noptions:\n  -h, --help      show this help message and exit\n  --path SUBPATH  외부 GitHub 저장소 안의 스킬 하위 폴더\n  --commit SHA    외부 GitHub 저장소의 고정 40자 커밋 SHA\n  --yes           묻지 않고 진행한다 (매니페스트 팩 전용)\n"
                );
                return 0;
            }
            if s == "--yes" {
                assume_yes = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(sub_args, idx, "--path") {
                Ok(Some((val, consumed))) => {
                    subpath = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
                        "argument --path: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(sub_args, idx, "--commit") {
                Ok(Some((val, consumed))) => {
                    commit_sha = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
                        "argument --commit: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                idx += 1;
                continue;
            }
        }
        if name_opt.is_none() {
            name_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
        idx += 1;
    }

    let Some(name) = name_opt else {
        return write_argparse_error(
            stderr,
            SUB_USAGE,
            SUB_PROG,
            "the following arguments are required: name",
        );
    };
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let manifest = match cfg.load_manifest() {
        Ok(m) => m,
        Err(err) => {
            let _ = writeln!(stderr, "packs 실패: {err}");
            return 1;
        }
    };

    let found = manifest.into_iter().find(|p| p.name == name);
    let (pack, external) = match found {
        Some(item) => {
            if subpath.is_some() {
                let _ = writeln!(
                    stderr,
                    "--path는 외부 GitHub 저장소(<owner/repo>)에서만 쓸 수 있다."
                );
                return 1;
            }
            if commit_sha.is_some() {
                let _ = writeln!(
                    stderr,
                    "--commit은 매니페스트 밖 외부 GitHub 저장소(<owner/repo>)에서만 쓸 수 있다."
                );
                return 1;
            }
            (item, false)
        }
        None => {
            if !name.contains('/') {
                let _ = writeln!(stderr, "없는 팩이다: {name}");
                return 1;
            }
            if assume_yes {
                let _ = writeln!(
                    stderr,
                    "매니페스트 밖 외부 저장소는 --yes를 쓸 수 없다. 사람이 직접 확인한다."
                );
                return 1;
            }
            let (owner, repo, _) = match parse_github_spec(name, subpath.as_deref()) {
                Ok(t) => t,
                Err(err) => {
                    let _ = writeln!(stderr, "packs 실패: {err}");
                    return 1;
                }
            };
            if let Err(err) = read_profile_repo_at(&ctx.home) {
                return write_profile_err_for_packs(err, stderr);
            }
            let url_override = cfg
                .github_base_url
                .as_ref()
                .map(|b| format!("{b}/{owner}/{repo}.git"));
            match build_unlisted_github_pack_at(
                &ctx.home,
                name,
                commit_sha.as_deref(),
                subpath.as_deref(),
                url_override.as_deref(),
                cfg.allow_file,
            ) {
                Ok(item) => (item, true),
                Err(err) => {
                    let _ = writeln!(stderr, "packs 실패: {err}");
                    return 1;
                }
            }
        }
    };

    if let Err(err) = read_profile_repo_at(&ctx.home) {
        return write_profile_err_for_packs(err, stderr);
    }

    let mut preview_lines = Vec::new();
    if external {
        preview_lines
            .push("경고: 매니페스트 밖 외부 저장소 — 출처와 SHA를 직접 확인한다".to_string());
    }
    preview_lines.push(format!("name: {}", pack.name));
    preview_lines.push(format!("description: {}", pack.description));
    preview_lines.push(format!("source: {}", pack.source));
    preview_lines.push(format!(
        "commit: {}",
        pack.commit.as_deref().unwrap_or("(저장소 커밋)")
    ));
    preview_lines.push(format!("license: {}", pack.license));
    if let Some(p) = &pack.path {
        preview_lines.push(format!("path: {p}"));
    }
    let targets = targets_for_pack_at(&ctx.home, &pack);
    let target_lines: Vec<String> = targets
        .iter()
        .map(|folder| {
            format!(
                "  {} ({})",
                display_path(folder),
                pack_state_at(&pack, folder).as_korean()
            )
        })
        .collect();
    preview_lines.extend(target_lines.clone());
    let preview_body = preview_lines.join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let mut warnings = Vec::new();
    let outcome: Result<Option<PackInstallResult>, PackError> = if external {
        match stage_and_confirm_external(
            ctx,
            &pack,
            &target_lines,
            cfg.allow_file,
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
        }
    } else {
        let mut consent_targets = targets;
        consent_targets.push(ctx.home.join(".clew"));
        let Some(approval) = confirm_with_consent(
            ctx,
            &ConsentAction::PackManifestInstall,
            assume_yes,
            "clew packs install",
            &preview_body,
            consent_targets,
            stdout,
            stderr,
        ) else {
            let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
            return 1;
        };
        install_manifest_pack_at(
            &ctx.home,
            cfg.effective_packs_root(),
            &pack,
            &approval,
            &mut warnings,
            cfg.allow_file,
            ctx.test_now.as_deref(),
        )
        .map(Some)
    };

    match outcome {
        Ok(Some(res)) => {
            for folder in &res.installed {
                let _ = writeln!(stdout, "설치: {}", folder.display());
            }
            for w in &warnings {
                let _ = writeln!(stdout, "경고: {w}");
            }
            if res.installed.is_empty() && res.up_to_date.is_empty() {
                1
            } else {
                0
            }
        }
        Ok(None) => {
            for w in &warnings {
                let _ = writeln!(stdout, "경고: {w}");
            }
            1
        }
        Err(err) => {
            for w in &warnings {
                let _ = writeln!(stdout, "경고: {w}");
            }
            let _ = writeln!(stderr, "packs 실패: {err}");
            1
        }
    }
}
