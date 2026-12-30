//! `cargo xtask install [--dev] [--home <dir>] [--bin-dir <dir>]` (`V5-13` · `V5-08`, `PLAN.md` 4.7절).
//!
//! - 로컬 빌드 사본 4개(`clew-hook`, `clew-sh`, `clew`, `clew-ui`)를 `PLAN.md` 4.7절 순서(`clew-hook` 우선,
//!   `.new` 스테이징 → Windows `.old` 퇴거 교체)로 `<home>/.clew/bin/`에 복사한다.
//! - `runtime.json`에 `bin_hashes`와 `install_mode: "local"`(또는 `--dev` 시 `"dev"`)만 읽고-고치고-쓰기로 갱신하며,
//!   에이전트 훅·관리 구간·사용자 PATH 등록은 절대 변경하지 않는다.
//! - `--dev`는 보호를 낮추는 개발 직결 설치이므로 파일을 쓰기 전에 반드시 `clew-consent`의 등급 2 `Approval`을 먼저 획득한다.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clew_consent::{request_approval_at, Approval, ApprovalTier, ConsentAction, ConsentRequest};
use clew_contracts::{sha256_hex, InstallMode};
use clew_kernel::acquire_lock;
use clew_kernel::atomic::is_link;
use clew_kernel::paths::home_dir;
use clew_kernel::runtime::{read_runtime_at, save_runtime_at_unlocked};

use crate::layers_input::workspace_root;

/// `PLAN.md` 4.7절 교체 순서: `clew-hook`을 맨 먼저 교체한다.
pub const INSTALL_BIN_ORDER: [&str; 4] = ["clew-hook", "clew-sh", "clew", "clew-ui"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallCliArgs {
    pub dev: bool,
    pub home: Option<PathBuf>,
    pub bin_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XtaskInstallOutcome {
    pub bin_dir: PathBuf,
    pub written: Vec<PathBuf>,
    pub bin_hashes: BTreeMap<String, String>,
    pub install_mode: InstallMode,
}

pub trait DevInstallAuthorizer {
    fn authorize_dev_install(&mut self, home: &Path, repo_root: &Path) -> Result<Approval, String>;
}

pub struct SystemDevAuthorizer;

impl DevInstallAuthorizer for SystemDevAuthorizer {
    fn authorize_dev_install(&mut self, home: &Path, repo_root: &Path) -> Result<Approval, String> {
        let summary = format!(
            "개발 트리({}) 빌드를 {} 아래 .clew/bin에 개발 직결 모드(install_mode=dev)로 설치합니다. doctor가 상시 경고합니다.",
            repo_root.display(),
            home.display()
        );
        let req = ConsentRequest::for_action(
            &ConsentAction::InstallDevMode,
            "cargo xtask install --dev",
            summary,
        );
        request_approval_at(home, &req).map_err(|e| e.to_string())
    }
}

pub fn exe_name(stem: &str) -> &'static str {
    match (stem, cfg!(windows)) {
        ("clew-hook", true) => "clew-hook.exe",
        ("clew-hook", false) => "clew-hook",
        ("clew-sh", true) => "clew-sh.exe",
        ("clew-sh", false) => "clew-sh",
        ("clew", true) => "clew.exe",
        ("clew", false) => "clew",
        ("clew-ui", true) => "clew-ui.exe",
        ("clew-ui", false) => "clew-ui",
        _ => "",
    }
}

pub fn bin_filename(stem: &str) -> String {
    let known = exe_name(stem);
    if !known.is_empty() {
        return known.to_string();
    }
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

pub fn parse_install_args(args: &[String]) -> Result<InstallCliArgs, String> {
    const USAGE: &str =
        "사용법: cargo xtask install [--dev] [--home <폴더>] [--bin-dir <빌드폴더>]";
    let mut dev = false;
    let mut home: Option<PathBuf> = None;
    let mut bin_dir: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        let cur = args[i].as_str();
        if matches!(cur, "-h" | "--help") {
            return Err(USAGE.to_string());
        } else if cur == "--dev" {
            dev = true;
            i += 1;
        } else if cur == "--home" {
            let Some(val) = args.get(i + 1).filter(|s| !s.trim().is_empty()) else {
                return Err(format!("--home 값이 누락되었다\n{USAGE}"));
            };
            home = Some(PathBuf::from(val));
            i += 2;
        } else if let Some(val) = cur.strip_prefix("--home=") {
            if val.trim().is_empty() {
                return Err(format!("--home 값이 비어 있다\n{USAGE}"));
            }
            home = Some(PathBuf::from(val));
            i += 1;
        } else if cur == "--bin-dir" {
            let Some(val) = args.get(i + 1).filter(|s| !s.trim().is_empty()) else {
                return Err(format!("--bin-dir 값이 누락되었다\n{USAGE}"));
            };
            bin_dir = Some(PathBuf::from(val));
            i += 2;
        } else if let Some(val) = cur.strip_prefix("--bin-dir=") {
            if val.trim().is_empty() {
                return Err(format!("--bin-dir 값이 비어 있다\n{USAGE}"));
            }
            bin_dir = Some(PathBuf::from(val));
            i += 1;
        } else {
            return Err(format!("알 수 없는 인자 `{cur}`\n{USAGE}"));
        }
    }
    Ok(InstallCliArgs { dev, home, bin_dir })
}

pub fn candidate_build_dirs(repo_root: &Path, explicit_bin_dir: Option<&Path>) -> Vec<PathBuf> {
    if let Some(explicit) = explicit_bin_dir {
        return vec![explicit.to_path_buf()];
    }
    let mut dirs = Vec::new();
    if let Some(tdir) = env::var_os("CARGO_TARGET_DIR").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(tdir);
        dirs.push(base.join("release"));
        dirs.push(base.join("debug"));
    }
    dirs.push(repo_root.join("target").join("release"));
    dirs.push(repo_root.join("target").join("debug"));
    dirs
}

pub fn resolve_four_binaries_in_dirs(dirs: &[PathBuf]) -> Result<Vec<(String, PathBuf)>, String> {
    let mut unique_dirs: Vec<PathBuf> = Vec::with_capacity(dirs.len());
    for dir in dirs {
        let duplicate = unique_dirs.iter().any(|existing| {
            if cfg!(windows) {
                existing
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&dir.to_string_lossy())
            } else {
                existing == dir
            }
        });
        if !duplicate {
            unique_dirs.push(dir.clone());
        }
    }

    for dir in &unique_dirs {
        if fs::symlink_metadata(dir).is_ok() && is_link(dir) {
            return Err(format!("빌드 폴더가 링크 · 정션이다: {}", dir.display()));
        }
        if !dir.is_dir() {
            continue;
        }
        let mut present = Vec::with_capacity(INSTALL_BIN_ORDER.len());
        let mut missing = Vec::new();
        for stem in INSTALL_BIN_ORDER {
            let fname = bin_filename(stem);
            let cand = dir.join(&fname);
            if fs::symlink_metadata(&cand).is_ok() {
                if is_link(&cand) {
                    return Err(format!("원본 실행 파일이 링크다: {}", cand.display()));
                }
                if cand.is_file() {
                    present.push((stem.to_string(), cand));
                } else {
                    missing.push(fname);
                }
            } else {
                missing.push(fname);
            }
        }
        if present.len() == INSTALL_BIN_ORDER.len() {
            return Ok(present);
        }
        if !present.is_empty() {
            let present_names: Vec<String> = present.iter().map(|(s, _)| bin_filename(s)).collect();
            return Err(format!(
                "프로필 빌드 폴더 `{}`에 4개 실행 파일 중 일부만 있어 프로필 혼합을 거부한다 (존재: {}, 누락: {}). 같은 프로필(release 또는 debug)로 4개 바이너리를 모두 빌드한다.",
                dir.display(),
                present_names.join(", "),
                missing.join(", ")
            ));
        }
    }

    let searched: Vec<String> = unique_dirs
        .iter()
        .map(|d| d.display().to_string())
        .collect();
    let expected_names: Vec<String> = INSTALL_BIN_ORDER.iter().map(|s| bin_filename(s)).collect();
    Err(format!(
        "로컬 빌드 실행 파일 4개({})를 갖춘 단일 프로필 폴더를 찾을 수 없다 (탐색 폴더: {}). 먼저 같은 프로필로 4개 바이너리를 빌드하거나 `--bin-dir`을 지정한다.",
        expected_names.join(", "),
        searched.join(", ")
    ))
}

pub fn resolve_four_binaries(
    repo_root: &Path,
    explicit_bin_dir: Option<&Path>,
) -> Result<Vec<(String, PathBuf)>, String> {
    let dirs = candidate_build_dirs(repo_root, explicit_bin_dir);
    resolve_four_binaries_in_dirs(&dirs)
}

fn cleanup_stale_old_files(dest: &Path) {
    let Some(parent) = dest.parent() else {
        return;
    };
    if !parent.is_dir() || is_link(parent) {
        return;
    }
    let prefix = format!(
        "{}.",
        dest.file_name().unwrap_or_default().to_string_lossy()
    );
    let Ok(rd) = fs::read_dir(parent) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name.ends_with(".old") && !is_link(&p) {
            let _ = fs::remove_file(&p);
        }
    }
}

#[cfg(windows)]
fn next_old_eviction_path(dest: &Path) -> Result<PathBuf, String> {
    let base_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ver = env!("CARGO_PKG_VERSION");
    let pid = std::process::id();
    for attempt in 0..16u32 {
        let suffix = if attempt == 0 {
            format!("{ver}-{pid}.old")
        } else {
            format!("{ver}-{pid}-{attempt}.old")
        };
        let cand = dest.with_file_name(format!("{base_name}.{suffix}"));
        if fs::symlink_metadata(&cand).is_ok()
            && (is_link(&cand) || fs::remove_file(&cand).is_err())
        {
            continue;
        }
        return Ok(cand);
    }
    Err(format!(
        "실행 중인 파일을 퇴거할 .old 경로를 확보하지 못했다: {}",
        dest.display()
    ))
}

fn swap_staged_into_place(new_path: &Path, dest: &Path) -> Result<(), String> {
    cleanup_stale_old_files(dest);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(new_path, fs::Permissions::from_mode(0o755));
        return fs::rename(new_path, dest).map_err(|e| format!("{}: {e}", dest.display()));
    }

    #[cfg(not(unix))]
    {
        if !dest.exists() {
            return fs::rename(new_path, dest).map_err(|e| format!("{}: {e}", dest.display()));
        }
        let old_path = next_old_eviction_path(dest)?;
        fs::rename(dest, &old_path).map_err(|e| format!("{}: {e}", dest.display()))?;
        if let Err(err) = fs::rename(new_path, dest) {
            if !dest.exists() && old_path.exists() {
                let _ = fs::rename(&old_path, dest);
            }
            return Err(format!("{}: {err}", dest.display()));
        }
        // 실행 중이 아니면 즉시 지우고, 실행 중이라 잠겨 있으면 다음 설치 때 정리한다 (4.7절 걸음 6).
        let _ = fs::remove_file(&old_path);
        Ok(())
    }
}

pub fn execute_install_at(
    home: &Path,
    repo_root: &Path,
    explicit_bin_dir: Option<&Path>,
    dev_mode: bool,
    authorizer: &mut dyn DevInstallAuthorizer,
) -> Result<XtaskInstallOutcome, String> {
    if is_link(home) {
        return Err(format!("대상 HOME이 링크 · 정션이다: {}", home.display()));
    }
    let clew_dir = home.join(".clew");
    if fs::symlink_metadata(&clew_dir).is_ok() && is_link(&clew_dir) {
        return Err(format!(
            ".clew 폴더가 링크 · 정션이다: {}",
            clew_dir.display()
        ));
    }
    let target_bin_dir = clew_dir.join("bin");
    if fs::symlink_metadata(&target_bin_dir).is_ok() && is_link(&target_bin_dir) {
        return Err(format!(
            ".clew/bin 폴더가 링크 · 정션이다: {}",
            target_bin_dir.display()
        ));
    }
    let rt_path = clew_dir.join("runtime.json");
    if fs::symlink_metadata(&rt_path).is_ok() && is_link(&rt_path) {
        return Err(format!(
            "runtime.json이 링크 · 정션이다: {}",
            rt_path.display()
        ));
    }

    let sources = resolve_four_binaries(repo_root, explicit_bin_dir)?;
    let mut payloads: Vec<(String, PathBuf, Vec<u8>, String)> = Vec::with_capacity(sources.len());
    for (stem, src) in sources {
        let dest = target_bin_dir.join(bin_filename(&stem));
        if fs::symlink_metadata(&dest).is_ok() && is_link(&dest) {
            return Err(format!("설치 대상 실행 파일이 링크다: {}", dest.display()));
        }
        let bytes = fs::read(&src).map_err(|e| format!("{} 읽기 실패: {e}", src.display()))?;
        let sha = sha256_hex(&bytes);
        payloads.push((stem, dest, bytes, sha));
    }

    // `--dev`는 파일을 하나라도 놓기 전에 반드시 등급 2 Approval을 먼저 검증한다 (`PLAN.md` 4.7절 C4 F-07).
    let install_mode = if dev_mode {
        let approval = authorizer.authorize_dev_install(home, repo_root)?;
        approval
            .require_tier(ApprovalTier::Tier2)
            .map_err(|e| e.to_string())?;
        if approval.action() != ConsentAction::InstallDevMode.action_id() {
            return Err(format!(
                "--dev 설치 승인 action 불일치: 기대=install_dev, 실제={}",
                approval.action()
            ));
        }
        InstallMode::Dev
    } else {
        InstallMode::Local
    };

    fs::create_dir_all(&clew_dir).map_err(|e| format!("{}: {e}", clew_dir.display()))?;
    let _lock = acquire_lock(Some(&clew_dir.join("clew.lock"))).map_err(|e| e.to_string())?;
    fs::create_dir_all(&target_bin_dir)
        .map_err(|e| format!("{}: {e}", target_bin_dir.display()))?;

    // 4.7절 걸음 3: 모든 새 실행 파일을 `<이름>.new`로 먼저 놓는다.
    let mut staged: Vec<(String, PathBuf, PathBuf, String)> = Vec::new();
    for (stem, dest, bytes, sha) in &payloads {
        if dest.is_file() && fs::read(dest).ok().as_deref() == Some(bytes.as_slice()) {
            cleanup_stale_old_files(dest);
            continue;
        }
        let fname = dest
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let new_path = dest.with_file_name(format!("{fname}.new"));
        if fs::symlink_metadata(&new_path).is_ok() && is_link(&new_path) {
            for (_, np, _, _) in &staged {
                let _ = fs::remove_file(np);
            }
            return Err(format!(
                "스테이징 경로가 링크 · 정션이다: {}",
                new_path.display()
            ));
        }
        if let Err(err) = fs::write(&new_path, bytes) {
            for (_, np, _, _) in &staged {
                let _ = fs::remove_file(np);
            }
            return Err(format!("{} 쓰기 실패: {err}", new_path.display()));
        }
        staged.push((stem.clone(), new_path, dest.clone(), sha.clone()));
    }

    // 4.7절 걸음 4 · 6: `clew-hook`을 맨 먼저 교체하고 `.old`를 정리한다.
    let mut written = Vec::with_capacity(staged.len());
    for (_, new_path, dest, _) in &staged {
        if let Err(err) = swap_staged_into_place(new_path, dest) {
            for (_, np, _, _) in &staged {
                let _ = fs::remove_file(np);
            }
            return Err(err);
        }
        written.push(dest.clone());
    }

    let mut new_hashes = BTreeMap::new();
    for (stem, _, _, sha) in payloads {
        new_hashes.insert(stem, sha);
    }

    // runtime.json 읽고-고치고-쓰기 (모르는 필드 및 기존 에이전트 등록·PATH 설정 보존)
    let mut rt = read_runtime_at(&rt_path);
    let mut merged_hashes = rt.bin_hashes.unwrap_or_default();
    for (k, v) in &new_hashes {
        merged_hashes.insert(k.clone(), v.clone());
    }
    rt.bin_hashes = Some(merged_hashes);
    rt.install_mode = Some(install_mode);
    if dev_mode || rt.dev_repo_root.is_none() {
        let valid_checkout = repo_root.is_absolute()
            && !is_link(repo_root)
            && repo_root.join("Cargo.toml").is_file()
            && repo_root.join("crates").join("clew-contracts").is_dir();
        if valid_checkout {
            rt.dev_repo_root = Some(repo_root.to_string_lossy().into_owned());
        }
    }
    save_runtime_at_unlocked(&rt_path, &rt).map_err(|e| e.to_string())?;

    Ok(XtaskInstallOutcome {
        bin_dir: target_bin_dir,
        written,
        bin_hashes: new_hashes,
        install_mode,
    })
}

pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse_install_args(args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let root = match workspace_root() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    let target_home = parsed.home.unwrap_or_else(home_dir);
    let mut auth = SystemDevAuthorizer;
    match execute_install_at(
        &target_home,
        &root,
        parsed.bin_dir.as_deref(),
        parsed.dev,
        &mut auth,
    ) {
        Ok(out) => {
            println!(
                "xtask install: 완료 (install_mode={}, bin={}, 갱신 {}개)",
                out.install_mode.as_str(),
                out.bin_dir.display(),
                out.written.len()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("xtask install 실패: {err}");
            ExitCode::from(1)
        }
    }
}
