//! `clew packs [install | remove | check | upgrade]` 진입점, 목록·제거·점검 및 샌드박스 설정 (V6-03 · V6-08).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clew_consent::ConsentAction;
use clew_install::resolve_packs_root_at;
use clew_kernel::atomic::{display_path, is_link};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_repo::ProfileRepoError;
use clew_kernel::py_err::format_python_os_error;
use clew_packs::{
    check_updates_at, format_pack_list_at, load_manifest_at, load_shipped_manifest,
    pack_summary_state_at, removable_folders_at, remove_pack_approved_at, PackError,
    PackManifestItem, PackUpdateStatus, GIT_TIMEOUT,
};
use serde_json::Value;

use crate::cli::CliContext;
use crate::commands::consent_flow::confirm_with_consent;
use crate::commands::packs_ext::run_packs_upgrade;
use crate::commands::packs_install::run_packs_install;
use crate::commands::{is_help_token, write_argparse_error};

pub(crate) const TOP_USAGE: &str = "clew packs [-h] {install,remove,check,upgrade} ...";
pub(crate) const TOP_PROG: &str = "clew packs";

pub(crate) struct PacksSandboxConfig {
    pub(crate) sandbox_packs_root: Option<PathBuf>,
    pub(crate) default_packs_root: Option<PathBuf>,
    pub(crate) allow_file: bool,
    pub(crate) allow_file_for_installed_updates: bool,
    pub(crate) github_base_url: Option<String>,
}

impl PacksSandboxConfig {
    pub(crate) fn resolve(ctx: &CliContext) -> Self {
        let default_packs_root = resolve_packs_root_at(&ctx.home);
        let mut sandbox_packs_root = None;
        let mut allow_file = false;
        let mut github_base_url = None;

        let cfg_file = ctx.home.join(".clew").join("_sandbox_packs.json");
        if cfg_file.is_file()
            && !is_link(&cfg_file)
            && is_temp_home_for(&ctx.home, &[&ctx.home, cfg_file.as_path()])
        {
            if let Ok(raw) = fs::read_to_string(&cfg_file) {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                    if let Some(pr) = map
                        .get("packs_root")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let pr_path = if cfg!(windows) {
                            PathBuf::from(pr.replace('/', "\\"))
                        } else {
                            PathBuf::from(pr)
                        };
                        if is_temp_home_for(&ctx.home, &[&ctx.home, pr_path.as_path()]) {
                            sandbox_packs_root = Some(pr_path);
                        }
                    }
                    if map.get("allow_file").and_then(Value::as_bool) == Some(true) {
                        allow_file = true;
                    }
                    if let Some(gh) = map
                        .get("github_base_url")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().trim_end_matches('/'))
                        .filter(|s| !s.is_empty())
                    {
                        let local_ok = if gh.to_ascii_lowercase().starts_with("file://") {
                            let cut = if cfg!(windows)
                                && gh.to_ascii_lowercase().starts_with("file:///")
                            {
                                8
                            } else {
                                7
                            };
                            let p = Path::new(&gh[cut..]);
                            is_temp_home_for(&ctx.home, &[&ctx.home, p])
                        } else {
                            true
                        };
                        if local_ok {
                            github_base_url = Some(gh.to_string());
                        }
                    }
                }
            }
        }
        let allow_file_for_installed_updates =
            allow_file || is_temp_home_for(&ctx.home, &[&ctx.home]);
        Self {
            sandbox_packs_root,
            default_packs_root,
            allow_file,
            allow_file_for_installed_updates,
            github_base_url,
        }
    }

    pub(crate) fn effective_packs_root(&self) -> Option<&Path> {
        self.sandbox_packs_root
            .as_deref()
            .or(self.default_packs_root.as_deref())
    }

    pub(crate) fn load_manifest(&self) -> Result<Vec<PackManifestItem>, PackError> {
        if let Some(sb_root) = &self.sandbox_packs_root {
            return load_manifest_at(&sb_root.join("manifest.json"), self.allow_file)
                .map_err(PackError::from);
        }
        if let Some(def_root) = &self.default_packs_root {
            let man_file = def_root.join("manifest.json");
            if man_file.exists() {
                return load_manifest_at(&man_file, false).map_err(PackError::from);
            }
        }
        load_shipped_manifest().map_err(PackError::from)
    }
}

pub(crate) fn write_profile_err_for_packs<WErr: Write>(
    err: ProfileRepoError,
    stderr: &mut WErr,
) -> i32 {
    match err {
        ProfileRepoError::MissingFile(p) => {
            let os_msg = format_python_os_error(&io::Error::from(io::ErrorKind::NotFound), &p);
            let _ = writeln!(
                stderr,
                "packs 실패: {os_msg} (profile이 없으면 `clew init`을 먼저 실행한다)"
            );
        }
        ProfileRepoError::Io { path, error } => {
            let os_msg = format_python_os_error(&error, &path);
            let _ = writeln!(stderr, "packs 실패: {os_msg}");
        }
        ProfileRepoError::Invalid(msg) => {
            let _ = writeln!(stderr, "packs 실패: {msg}");
        }
    }
    1
}

fn run_packs_list<WOut: Write, WErr: Write>(
    ctx: &CliContext,
    cfg: &PacksSandboxConfig,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let man_path = match &cfg.sandbox_packs_root {
        Some(sb) => Some(sb.join("manifest.json")),
        None => cfg
            .default_packs_root
            .as_ref()
            .map(|r| r.join("manifest.json"))
            .filter(|p| p.exists()),
    };
    if let Some(p) = man_path {
        match format_pack_list_at(&ctx.home, &p, cfg.allow_file) {
            Ok(lines) => {
                for l in lines {
                    let _ = writeln!(stdout, "{l}");
                }
                0
            }
            Err(err) => {
                let _ = writeln!(stderr, "packs 실패: {err}");
                1
            }
        }
    } else {
        let lines_res = (|| -> Result<Vec<String>, PackError> {
            let manifest = load_shipped_manifest()?;
            let mut out = Vec::new();
            for pack in &manifest {
                let ver: String = pack
                    .commit
                    .as_deref()
                    .map_or_else(|| "local".to_string(), |c| c.chars().take(7).collect());
                let agents = pack
                    .agents
                    .iter()
                    .map(|a| a.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                let sum = pack_summary_state_at(&ctx.home, pack);
                out.push(format!(
                    "{}  {}  {ver}  {agents}  {sum}",
                    pack.name, pack.license
                ));
            }
            Ok(out)
        })();
        match lines_res {
            Ok(lines) => {
                for l in lines {
                    let _ = writeln!(stdout, "{l}");
                }
                0
            }
            Err(err) => {
                let _ = writeln!(stderr, "packs 실패: {err}");
                1
            }
        }
    }
}

fn run_packs_remove<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew packs remove [-h] [--yes] name";
    const SUB_PROG: &str = "clew packs remove";

    let mut name_opt: Option<&str> = None;
    let mut assume_yes = false;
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
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  name\n\noptions:\n  -h, --help  show this help message and exit\n  --yes       묻지 않고 진행한다\n"
                );
                return 0;
            }
            if s == "--yes" {
                assume_yes = true;
                continue;
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                continue;
            }
        }
        if name_opt.is_none() {
            name_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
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

    let folders = removable_folders_at(&ctx.home, name);
    if folders.is_empty() {
        let _ = writeln!(stderr, "지울 것이 없다: {name}");
        return 1;
    }
    let preview_body = folders
        .iter()
        .map(|f| format!("지울 폴더: {}", display_path(f)))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = writeln!(stdout, "{preview_body}");

    let mut consent_targets = folders;
    consent_targets.push(ctx.home.join(".clew"));
    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::PackManifestRemove,
        assume_yes,
        "clew packs remove",
        &preview_body,
        consent_targets,
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let mut warnings = Vec::new();
    let res = remove_pack_approved_at(
        &ctx.home,
        name,
        &approval,
        &mut warnings,
        ctx.test_now.as_deref(),
    );
    match res {
        Ok(removed) => {
            for folder in &removed {
                let _ = writeln!(stdout, "지움: {}", folder.display());
            }
            for w in &warnings {
                let _ = writeln!(stdout, "경고: {w}");
            }
            if removed.is_empty() {
                1
            } else {
                0
            }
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

fn run_packs_check<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    cfg: &PacksSandboxConfig,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew packs check [-h] [name]";
    let mut name_opt: Option<String> = None;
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
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  name\n\noptions:\n  -h, --help  show this help message and exit\n"
                );
                return 0;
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
                let _ = writeln!(stdout, "설치된 외부 팩이 없다: {n}");
                return 1;
            }
            None => {
                let _ = writeln!(stdout, "설치된 외부 팩이 없다");
                return 0;
            }
        }
    }
    let mut failed = false;
    for row in rows {
        let cur = if row.current.is_empty() {
            "-".to_string()
        } else {
            row.current.chars().take(7).collect()
        };
        let lat = if row.latest.is_empty() {
            "-".to_string()
        } else {
            row.latest.chars().take(7).collect()
        };
        let extra = if row.error.is_empty() {
            String::new()
        } else {
            format!(" ({})", row.error)
        };
        let _ = writeln!(
            stdout,
            "{}  {cur}  ->  {lat}  {}{extra}",
            row.name,
            row.status.as_korean()
        );
        if row.status == PackUpdateStatus::CheckFailed {
            failed = true;
        }
    }
    if failed {
        1
    } else {
        0
    }
}

pub fn run_packs<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let cfg = PacksSandboxConfig::resolve(ctx);
    let Some(first) = args.first().map(String::as_str) else {
        return run_packs_list(ctx, &cfg, stdout, stderr);
    };
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{install,remove,check,upgrade}}\n    check         설치된 외부 팩의 업스트림 최신 커밋을 확인한다\n    upgrade       업데이트가 있는 외부 팩을 사람 승인 후 최신 커밋으로 갱신한다\n\noptions:\n  -h, --help      show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "install" => run_packs_install(&args[1..], ctx, &cfg, stdout, stderr),
        "remove" => run_packs_remove(&args[1..], ctx, stdout, stderr),
        "check" => run_packs_check(&args[1..], ctx, &cfg, stdout, stderr),
        "upgrade" => run_packs_upgrade(&args[1..], ctx, &cfg, stdout, stderr),
        other if other.starts_with('-') => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", args.join(" ")),
        ),
        other => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!(
                "argument action: invalid choice: '{other}' (choose from install, remove, check, upgrade)"
            ),
        ),
    }
}
