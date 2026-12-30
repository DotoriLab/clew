//! `cargo xtask dist [--version <ver>] [--out <dir>] [--bin-dir <dir>]` (`V8-04`, `PLAN.md` 4.7절 · 결정 D8).
//!
//! 슬롯 설치 묶음(`bin/` + `packs/` + `manifest.json` + `SHA256SUMS`), OS별 압축 아카이브
//! (`clew-<os>-<arch>.zip` 또는 `.tar.gz` + `.sha256`), 결정 D8 GUI 단독 자산
//! (`clew-ui.exe` / `clew-ui-macos-arm64` / `clew-ui-linux-x64` + `.sha256`)을 생성하고 자체 검증한다.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clew_contracts::{
    is_valid_slot_version, parse_sha256_sidecar, parse_slot_manifest, sha256_hex,
    slot_bin_rel_path, SlotManifest, SLOT_MANIFEST_NAME, SLOT_SHA256SUMS_NAME,
};
use clew_kernel::atomic::{is_link, write_atomic_bytes};

use crate::layers_input::workspace_root;

#[path = "dist_pack.rs"]
mod dist_pack;
use dist_pack::{build_archive_from_stage, copy_packs_tree, resolve_dist_binaries};
pub use dist_pack::{dist_bundle_archive_name, dist_gui_asset_name};

pub const DIST_MANIFEST_NAME: &str = SLOT_MANIFEST_NAME;
pub const DIST_SHA256SUMS_NAME: &str = SLOT_SHA256SUMS_NAME;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistCliArgs {
    pub version: Option<String>,
    pub out_dir: Option<PathBuf>,
    pub bin_dir: Option<PathBuf>,
}

pub type DistManifest = SlotManifest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistOutcome {
    pub out_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub checksums_path: PathBuf,
    pub archive_path: PathBuf,
    pub archive_sha256_path: PathBuf,
    pub gui_asset_path: PathBuf,
    pub gui_asset_sha256_path: PathBuf,
    pub manifest: DistManifest,
}

pub fn parse_dist_args(args: &[String]) -> Result<DistCliArgs, String> {
    const USAGE: &str =
        "사용법: cargo xtask dist [--version <버전>] [--out <출력폴더>] [--bin-dir <빌드폴더>]";
    let mut version: Option<String> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut bin_dir: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        let cur = args[i].as_str();
        if matches!(cur, "-h" | "--help") {
            return Err(USAGE.to_string());
        } else if cur == "--version" {
            let Some(val) = args.get(i + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                return Err(format!("--version 값이 누락되었다\n{USAGE}"));
            };
            version = Some(val.to_string());
            i += 2;
        } else if let Some(val) = cur.strip_prefix("--version=") {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                return Err(format!("--version 값이 비어 있다\n{USAGE}"));
            }
            version = Some(trimmed.to_string());
            i += 1;
        } else if cur == "--out" {
            let Some(val) = args.get(i + 1).filter(|s| !s.trim().is_empty()) else {
                return Err(format!("--out 값이 누락되었다\n{USAGE}"));
            };
            out_dir = Some(PathBuf::from(val));
            i += 2;
        } else if let Some(val) = cur.strip_prefix("--out=") {
            if val.trim().is_empty() {
                return Err(format!("--out 값이 비어 있다\n{USAGE}"));
            }
            out_dir = Some(PathBuf::from(val));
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
    if let Some(v) = &version {
        if !is_valid_slot_version(v) {
            return Err(format!("유효하지 않은 슬롯 --version `{v}`"));
        }
    }
    Ok(DistCliArgs {
        version,
        out_dir,
        bin_dir,
    })
}

fn default_dist_out_dir(repo_root: &Path) -> PathBuf {
    if let Some(tdir) = env::var_os("CARGO_TARGET_DIR").filter(|v| !v.is_empty()) {
        PathBuf::from(tdir).join("dist")
    } else {
        repo_root.join("target").join("dist")
    }
}

#[allow(dead_code)]
pub fn execute_dist_at(
    repo_root: &Path,
    out_dir: &Path,
    explicit_bin_dir: Option<&Path>,
) -> Result<DistOutcome, String> {
    execute_dist_with_version_at(repo_root, out_dir, explicit_bin_dir, None)
}

pub fn execute_dist_with_version_at(
    repo_root: &Path,
    out_dir: &Path,
    explicit_bin_dir: Option<&Path>,
    version_override: Option<&str>,
) -> Result<DistOutcome, String> {
    if fs::symlink_metadata(out_dir).is_ok() && is_link(out_dir) {
        return Err(format!(
            "배포 출력 폴더가 링크 · 정션이다: {}",
            out_dir.display()
        ));
    }
    let version = version_override
        .unwrap_or(env!("CARGO_PKG_VERSION"))
        .trim()
        .to_string();
    if !is_valid_slot_version(&version) {
        return Err(format!("유효하지 않은 슬롯 버전: {version}"));
    }

    let sources = resolve_dist_binaries(repo_root, explicit_bin_dir)?;
    let bin_out_dir = out_dir.join("bin");
    fs::create_dir_all(&bin_out_dir).map_err(|e| format!("{}: {e}", bin_out_dir.display()))?;

    let os = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();
    let mut files = BTreeMap::new();
    let mut bin_hashes = BTreeMap::new();
    let mut ui_raw: Option<Vec<u8>> = None;

    for (stem, src) in sources {
        let rel = slot_bin_rel_path(&os, &stem);
        let dst = out_dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if fs::symlink_metadata(&dst).is_ok() && is_link(&dst) {
            return Err(format!("출력 대상 파일이 링크다: {}", dst.display()));
        }
        let raw = fs::read(&src).map_err(|e| format!("{} 읽기 실패: {e}", src.display()))?;
        let sha = sha256_hex(&raw);
        write_atomic_bytes(&dst, &raw, false)
            .map_err(|e| format!("{} 쓰기 실패: {e}", dst.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o755));
        }
        if stem == "clew-ui" {
            ui_raw = Some(raw);
        }
        files.insert(rel, sha.clone());
        bin_hashes.insert(stem, sha);
    }

    let ui_bytes = ui_raw.ok_or_else(|| "배포 실행 파일에 clew-ui가 없다".to_string())?;
    let src_packs = repo_root.join("packs");
    if !src_packs.is_dir() || is_link(&src_packs) {
        return Err(format!("유효한 packs 폴더가 없다: {}", src_packs.display()));
    }
    copy_packs_tree(&src_packs, &src_packs, out_dir, &mut files)?;

    let manifest = DistManifest {
        v: 1,
        version,
        os: os.clone(),
        arch: arch.clone(),
        files: files.clone(),
        bin_hashes,
    };
    manifest.validate().map_err(|e| e.to_string())?;

    let mut manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| format!("manifest 직렬화 실패: {e}"))?;
    manifest_bytes.push(b'\n');
    let manifest_sha = sha256_hex(&manifest_bytes);

    let manifest_path = out_dir.join(DIST_MANIFEST_NAME);
    write_atomic_bytes(&manifest_path, &manifest_bytes, false)
        .map_err(|e| format!("{} 쓰기 실패: {e}", manifest_path.display()))?;

    let mut all_checksums = files;
    all_checksums.insert(DIST_MANIFEST_NAME.to_string(), manifest_sha);
    let mut sum_lines = String::new();
    for (fname, sha) in &all_checksums {
        sum_lines.push_str(&format!("{sha}  {fname}\n"));
    }
    let checksums_path = out_dir.join(DIST_SHA256SUMS_NAME);
    write_atomic_bytes(&checksums_path, sum_lines.as_bytes(), false)
        .map_err(|e| format!("{} 쓰기 실패: {e}", checksums_path.display()))?;

    let archive_name = dist_bundle_archive_name(&os, &arch);
    let archive_path = out_dir.join(&archive_name);
    build_archive_from_stage(out_dir, &archive_path)?;
    let archive_bytes = fs::read(&archive_path)
        .map_err(|e| format!("{} 읽기 실패: {e}", archive_path.display()))?;
    let archive_sha = sha256_hex(&archive_bytes);
    let archive_sha256_path = out_dir.join(format!("{archive_name}.sha256"));
    let archive_sidecar = format!("{archive_sha}  {archive_name}\n");
    write_atomic_bytes(&archive_sha256_path, archive_sidecar.as_bytes(), false)
        .map_err(|e| format!("{} 쓰기 실패: {e}", archive_sha256_path.display()))?;

    let gui_name = dist_gui_asset_name(&os, &arch);
    let gui_asset_path = out_dir.join(&gui_name);
    let gui_sha = sha256_hex(&ui_bytes);
    write_atomic_bytes(&gui_asset_path, &ui_bytes, false)
        .map_err(|e| format!("{} 쓰기 실패: {e}", gui_asset_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&gui_asset_path, fs::Permissions::from_mode(0o755));
    }
    let gui_asset_sha256_path = out_dir.join(format!("{gui_name}.sha256"));
    let gui_sidecar = format!("{gui_sha}  {gui_name}\n");
    write_atomic_bytes(&gui_asset_sha256_path, gui_sidecar.as_bytes(), false)
        .map_err(|e| format!("{} 쓰기 실패: {e}", gui_asset_sha256_path.display()))?;

    let _ = verify_dist_bundle_at(out_dir)?;

    Ok(DistOutcome {
        out_dir: out_dir.to_path_buf(),
        manifest_path,
        checksums_path,
        archive_path,
        archive_sha256_path,
        gui_asset_path,
        gui_asset_sha256_path,
        manifest,
    })
}

/// 생성된 배포 묶음 폴더의 `manifest.json` · `SHA256SUMS` · `bin/` · `packs/` · 아카이브 `.sha256` 일치를 검증한다.
pub fn verify_dist_bundle_at(dist_dir: &Path) -> Result<DistManifest, String> {
    if !dist_dir.is_dir() || is_link(dist_dir) {
        return Err(format!("유효한 배포 폴더가 아니다: {}", dist_dir.display()));
    }
    let manifest_path = dist_dir.join(DIST_MANIFEST_NAME);
    let sums_path = dist_dir.join(DIST_SHA256SUMS_NAME);
    if is_link(&manifest_path) || is_link(&sums_path) {
        return Err("배포 매니페스트 또는 해시 파일이 링크다".to_string());
    }
    let manifest_raw =
        fs::read(&manifest_path).map_err(|e| format!("manifest.json 읽기 실패: {e}"))?;
    let manifest_str =
        std::str::from_utf8(&manifest_raw).map_err(|_| "manifest.json UTF-8 오류".to_string())?;
    let manifest = parse_slot_manifest(manifest_str).map_err(|e| e.to_string())?;
    if !manifest.files.contains_key("packs/manifest.json") {
        return Err("배포 묶음에 packs/manifest.json이 누락되었다".to_string());
    }

    let sums_text =
        fs::read_to_string(&sums_path).map_err(|e| format!("SHA256SUMS 읽기 실패: {e}"))?;
    let mut parsed_sums = BTreeMap::new();
    for line in sums_text.lines().filter(|l| !l.trim().is_empty()) {
        let Some((sha, fname)) = line.split_once("  ") else {
            return Err(format!("SHA256SUMS 줄 형식 오류: {line}"));
        };
        parsed_sums.insert(fname.to_string(), sha.to_string());
    }

    let expected_manifest_sha = sha256_hex(&manifest_raw);
    if parsed_sums.get(DIST_MANIFEST_NAME) != Some(&expected_manifest_sha) {
        return Err("SHA256SUMS의 manifest.json 해시가 실제와 다르다".to_string());
    }

    for (rel, expected_sha) in &manifest.files {
        let mut target = dist_dir.to_path_buf();
        for seg in rel.split('/') {
            target.push(seg);
        }
        if is_link(&target) || !target.is_file() {
            return Err(format!("묶음 파일 누락 또는 링크: {}", target.display()));
        }
        let actual = sha256_hex(
            &fs::read(&target).map_err(|e| format!("{} 읽기 실패: {e}", target.display()))?,
        );
        if &actual != expected_sha || parsed_sums.get(rel) != Some(expected_sha) {
            return Err(format!("묶음 파일 해시 불일치: {rel}"));
        }
    }

    let archive_name = dist_bundle_archive_name(&manifest.os, &manifest.arch);
    let archive_path = dist_dir.join(&archive_name);
    let archive_sidecar = dist_dir.join(format!("{archive_name}.sha256"));
    if archive_path.is_file() || archive_sidecar.is_file() {
        let raw_arch = fs::read(&archive_path)
            .map_err(|e| format!("아카이브 읽기 실패 ({}): {e}", archive_path.display()))?;
        let side_txt = fs::read_to_string(&archive_sidecar)
            .map_err(|e| format!(".sha256 읽기 실패 ({}): {e}", archive_sidecar.display()))?;
        if parse_sha256_sidecar(&side_txt).as_deref() != Some(sha256_hex(&raw_arch).as_str()) {
            return Err(format!("아카이브 SHA-256 불일치: {archive_name}"));
        }
    }

    let gui_name = dist_gui_asset_name(&manifest.os, &manifest.arch);
    let gui_path = dist_dir.join(&gui_name);
    let gui_sidecar = dist_dir.join(format!("{gui_name}.sha256"));
    if gui_path.is_file() || gui_sidecar.is_file() {
        let raw_gui = fs::read(&gui_path)
            .map_err(|e| format!("GUI 자산 읽기 실패 ({}): {e}", gui_path.display()))?;
        let side_txt = fs::read_to_string(&gui_sidecar)
            .map_err(|e| format!("GUI .sha256 읽기 실패 ({}): {e}", gui_sidecar.display()))?;
        let actual_gui = sha256_hex(&raw_gui);
        if parse_sha256_sidecar(&side_txt).as_deref() != Some(actual_gui.as_str())
            || manifest.bin_hashes.get("clew-ui") != Some(&actual_gui)
        {
            return Err(format!("GUI 자산 SHA-256 불일치: {gui_name}"));
        }
    }

    Ok(manifest)
}

pub fn run(args: &[String]) -> ExitCode {
    let parsed = match parse_dist_args(args) {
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
    let out_dir = parsed
        .out_dir
        .unwrap_or_else(|| default_dist_out_dir(&root));
    match execute_dist_with_version_at(
        &root,
        &out_dir,
        parsed.bin_dir.as_deref(),
        parsed.version.as_deref(),
    ) {
        Ok(out) => {
            println!(
                "xtask dist: 완료 (버전={}, 묶음={}, GUI={})",
                out.manifest.version,
                out.archive_path.display(),
                out.gui_asset_path.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("xtask dist 실패: {err}");
            ExitCode::from(1)
        }
    }
}
