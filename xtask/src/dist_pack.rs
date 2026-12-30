//! `xtask dist` 보조 모듈: D8 자산 이름 규칙, 빌드 프로필 바이너리 탐색, `packs/` 복사, OS `tar` 압축.

use std::collections::BTreeMap;
#[cfg(windows)]
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_contracts::sha256_hex;
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_platform::{resolve_in_path, run_process, ProcessSpec};

use crate::dist::{DIST_MANIFEST_NAME, DIST_SHA256SUMS_NAME};
use crate::install::{bin_filename, candidate_build_dirs, INSTALL_BIN_ORDER};

const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(60);

/// 결정 D8: GUI 단독 릴리스 자산 이름 (`clew.exe`는 CLI 전용).
pub fn dist_gui_asset_name(os: &str, arch: &str) -> String {
    match (os, arch) {
        ("windows", "x86_64") => "clew-ui.exe".to_string(),
        ("windows", other) => format!("clew-ui-windows-{other}.exe"),
        ("macos", "aarch64") => "clew-ui-macos-arm64".to_string(),
        ("macos", "x86_64") => "clew-ui-macos-x64".to_string(),
        ("linux", "x86_64") => "clew-ui-linux-x64".to_string(),
        ("linux", "aarch64") => "clew-ui-linux-arm64".to_string(),
        _ => format!("clew-ui-{os}-{arch}"),
    }
}

/// OS별 슬롯 묶음 아카이브 파일 이름 (`Windows` -> `.zip`, `POSIX` -> `.tar.gz`).
pub fn dist_bundle_archive_name(os: &str, arch: &str) -> String {
    if os == "windows" {
        format!("clew-{os}-{arch}.zip")
    } else {
        format!("clew-{os}-{arch}.tar.gz")
    }
}

/// 단일 프로필 빌드 폴더에서 배포용 바이너리들을 찾는다 (Windows는 4개 필수, POSIX는 `clew-sh` 선택 · 나머지 3개 필수).
pub(crate) fn resolve_dist_binaries(
    repo_root: &Path,
    explicit_bin_dir: Option<&Path>,
) -> Result<Vec<(String, PathBuf)>, String> {
    let dirs = candidate_build_dirs(repo_root, explicit_bin_dir);
    for dir in &dirs {
        if fs::symlink_metadata(dir).is_ok() && is_link(dir) {
            return Err(format!("빌드 폴더가 링크 · 정션이다: {}", dir.display()));
        }
        if !dir.is_dir() {
            continue;
        }
        let mut present = Vec::new();
        let mut missing_required = Vec::new();
        for stem in INSTALL_BIN_ORDER {
            let required = cfg!(windows) || stem != "clew-sh";
            let fname = bin_filename(stem);
            let cand = dir.join(&fname);
            if fs::symlink_metadata(&cand).is_ok() {
                if is_link(&cand) {
                    return Err(format!("원본 실행 파일이 링크다: {}", cand.display()));
                }
                if cand.is_file() {
                    present.push((stem.to_string(), cand));
                } else if required {
                    missing_required.push(fname);
                }
            } else if required {
                missing_required.push(fname);
            }
        }
        if missing_required.is_empty() && !present.is_empty() {
            return Ok(present);
        }
        if !present.is_empty() {
            return Err(format!(
                "프로필 빌드 폴더 `{}`에 필수 실행 파일 중 일부가 누락되어 프로필 혼합을 거부한다 (누락: {})",
                dir.display(),
                missing_required.join(", ")
            ));
        }
    }
    let searched: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    Err(format!(
        "배포 실행 파일을 갖춘 단일 프로필 폴더를 찾을 수 없다 (탐색: {})",
        searched.join(", ")
    ))
}

pub(crate) fn copy_packs_tree(
    src_packs: &Path,
    cur: &Path,
    out_dir: &Path,
    files: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if is_link(cur) {
        return Err(format!("packs 폴더 안에 링크가 있다: {}", cur.display()));
    }
    let rd = fs::read_dir(cur).map_err(|e| format!("{}: {e}", cur.display()))?;
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if is_link(&path) {
            return Err(format!("packs 안에 링크 파일이 있다: {}", path.display()));
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Err(format!("유효하지 않은 UTF-8 파일명: {}", path.display()));
        };
        if matches!(
            name,
            ".git" | "__pycache__" | "node_modules" | ".clew-pack.json"
        ) {
            continue;
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.is_dir() {
            copy_packs_tree(src_packs, &path, out_dir, files)?;
        } else if meta.is_file() {
            let rel_from_packs = path.strip_prefix(src_packs).map_err(|e| e.to_string())?;
            let mut segs = vec!["packs"];
            for comp in rel_from_packs.components() {
                let s = comp
                    .as_os_str()
                    .to_str()
                    .ok_or_else(|| format!("UTF-8 경로 오류: {}", path.display()))?;
                segs.push(s);
            }
            let posix_rel = segs.join("/");
            let mut dst = out_dir.to_path_buf();
            for s in &segs {
                dst.push(s);
            }
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            let raw = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let sha = sha256_hex(&raw);
            write_atomic_bytes(&dst, &raw, false).map_err(|e| format!("{}: {e}", dst.display()))?;
            files.insert(posix_rel, sha);
        }
    }
    Ok(())
}

fn resolve_tar_exe() -> Result<PathBuf, String> {
    #[cfg(windows)]
    if let Some(sys_root) = env::var_os("SystemRoot") {
        let sys_tar = PathBuf::from(sys_root).join("System32").join("tar.exe");
        if !is_link(&sys_tar) && sys_tar.is_file() {
            return Ok(sys_tar);
        }
    }
    #[cfg(unix)]
    for fixed in ["/usr/bin/tar", "/bin/tar"] {
        let p = Path::new(fixed);
        if !is_link(p) && p.is_file() {
            return Ok(p.to_path_buf());
        }
    }
    resolve_in_path("tar").ok_or_else(|| "시스템 tar 실행 파일을 찾을 수 없다".to_string())
}

pub(crate) fn build_archive_from_stage(out_dir: &Path, archive_path: &Path) -> Result<(), String> {
    if fs::symlink_metadata(archive_path).is_ok() {
        if is_link(archive_path) {
            return Err(format!(
                "아카이브 경로가 링크다: {}",
                archive_path.display()
            ));
        }
        let _ = fs::remove_file(archive_path);
    }
    let tar_exe = resolve_tar_exe()?;
    let mut spec = ProcessSpec::new(tar_exe);
    spec.set_envs
        .push((OsString::from("COPYFILE_DISABLE"), OsString::from("1")));
    let is_zip = archive_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if is_zip {
        spec.args.push(OsString::from("-a"));
        spec.args.push(OsString::from("-cf"));
    } else {
        spec.args.push(OsString::from("-czf"));
    }
    spec.args.push(archive_path.as_os_str().to_os_string());
    spec.args.push(OsString::from("-C"));
    spec.args.push(out_dir.as_os_str().to_os_string());
    for item in ["bin", "packs", DIST_MANIFEST_NAME, DIST_SHA256SUMS_NAME] {
        spec.args.push(OsString::from(item));
    }
    spec.timeout = ARCHIVE_TIMEOUT;
    let out = run_process(&spec).map_err(|e| format!("tar 아카이브 생성 실행 실패: {e}"))?;
    if !out.success() {
        return Err(format!(
            "tar 아카이브 생성 실패: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}
