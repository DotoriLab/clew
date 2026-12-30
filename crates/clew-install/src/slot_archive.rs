//! V8-08 로컬 슬롯 묶음(디렉터리 · `.zip` · `.tar.gz`) SHA-256 · `manifest.json` 검증 및 압축 해제 (걸음 1).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use clew_contracts::schemas::is_hex_any;
use clew_contracts::{
    parse_sha256_sidecar, parse_slot_manifest, sha256_hex, SlotManifest, SLOT_MANIFEST_NAME,
    SLOT_SHA256SUMS_NAME,
};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_kernel::pack_store::{remove_tree, sha256_file};
use clew_platform::{
    os_temp_candidates, real_account_home, resolve_in_path, run_process, ProcessSpec,
};

static EXTRACT_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
const TAR_EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub struct OpenedSlotBundle {
    pub root: PathBuf,
    pub manifest: SlotManifest,
    temp_dir: Option<PathBuf>,
}

impl Drop for OpenedSlotBundle {
    fn drop(&mut self) {
        if let Some(dir) = self.temp_dir.take() {
            let _ = remove_tree(&dir);
        }
    }
}

fn create_extract_temp_dir() -> Result<PathBuf, String> {
    let raw_base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(unix)]
    let base = fs::canonicalize(&raw_base).unwrap_or(raw_base);
    #[cfg(not(unix))]
    let base = raw_base;
    if is_link(&base) {
        return Err(format!(
            "OS 임시 폴더가 링크 · 정션이다: {}",
            base.display()
        ));
    }
    fs::create_dir_all(&base).map_err(|e| format!("임시 폴더 준비 실패: {e}"))?;
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = EXTRACT_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = base.join(format!("clew-slot-extract-{pid}-{seq}"));
        match fs::create_dir(&cand) {
            Ok(()) => return Ok(cand),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("임시 압축 해제 폴더 생성 실패: {e}")),
        }
    }
    Err("임시 압축 해제 폴더 이름을 확보하지 못했다".to_string())
}

pub fn resolve_system_tar_exe() -> Result<PathBuf, String> {
    #[cfg(windows)]
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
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

fn read_bounded_bytes(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    if is_link(path) {
        return Err(format!("링크 파일은 읽지 않는다: {}", path.display()));
    }
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = Vec::new();
    file.take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if buf.len() > max_bytes {
        return Err(format!(
            "파일 크기 한도({max_bytes}B) 초과: {}",
            path.display()
        ));
    }
    Ok(buf)
}

fn collect_regular_rel_paths(
    slot_root: &Path,
    cur: &Path,
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    if is_link(cur) {
        return Err(format!("슬롯 내부에 링크 · 정션이 있다: {}", cur.display()));
    }
    if !cur.exists() {
        return Ok(());
    }
    let rd = fs::read_dir(cur).map_err(|e| format!("{}: {e}", cur.display()))?;
    for entry in rd {
        let entry = entry.map_err(|e| format!("{}: {e}", cur.display()))?;
        let path = entry.path();
        if is_link(&path) {
            return Err(format!(
                "슬롯 내부에 링크 · 정션이 있다: {}",
                path.display()
            ));
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.is_dir() {
            collect_regular_rel_paths(slot_root, &path, out)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(slot_root).map_err(|e| e.to_string())?;
            let mut segs = Vec::new();
            for comp in rel.components() {
                let s = comp
                    .as_os_str()
                    .to_str()
                    .ok_or_else(|| format!("유효하지 않은 UTF-8 경로: {}", path.display()))?;
                segs.push(s);
            }
            out.insert(segs.join("/"));
        } else {
            return Err(format!(
                "슬롯 내부에 일반 파일이 아닌 항목이 있다: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn verify_sha256sums_if_present(
    slot_root: &Path,
    manifest_raw: &[u8],
    manifest: &SlotManifest,
) -> Result<(), String> {
    let sums_path = slot_root.join(SLOT_SHA256SUMS_NAME);
    if fs::symlink_metadata(&sums_path).is_err() {
        return Ok(());
    }
    if is_link(&sums_path) {
        return Err(format!("SHA256SUMS가 링크다: {}", sums_path.display()));
    }
    let raw = read_bounded_bytes(&sums_path, MAX_MANIFEST_BYTES)?;
    let text = std::str::from_utf8(&raw).map_err(|_| "SHA256SUMS UTF-8 인코딩 오류".to_string())?;
    let mut parsed = BTreeMap::new();
    for line in strip_bom(text)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        let mut parts = line.split_whitespace();
        let Some(sha) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            return Err(format!("SHA256SUMS 줄 형식 오류: {line}"));
        };
        if !is_hex_any(sha, 64) {
            return Err(format!("SHA256SUMS 해시 형식 오류: {line}"));
        }
        let clean_name = name_raw.strip_prefix('*').unwrap_or(name_raw);
        parsed.insert(clean_name.to_string(), sha.to_ascii_lowercase());
    }
    let manifest_sha = sha256_hex(manifest_raw);
    if parsed.get(SLOT_MANIFEST_NAME) != Some(&manifest_sha) {
        return Err("SHA256SUMS의 manifest.json 해시가 실제와 다르다".to_string());
    }
    for (rel, expected_sha) in &manifest.files {
        if parsed.get(rel) != Some(expected_sha) {
            return Err(format!("SHA256SUMS 해시 불일치 또는 누락: {rel}"));
        }
    }
    Ok(())
}

/// 슬롯 디렉터리(또는 풀린 묶음 폴더)의 `manifest.json` 계약, OS/아키텍처 일치, 전 파일 SHA-256을 검증한다.
pub fn verify_slot_tree_at(
    slot_root: &Path,
    check_sums_if_present: bool,
    enforce_host_target: bool,
) -> Result<SlotManifest, String> {
    if is_link(slot_root) || !slot_root.is_dir() {
        return Err(format!(
            "유효한 슬롯 폴더가 아니다: {}",
            slot_root.display()
        ));
    }
    let manifest_path = slot_root.join(SLOT_MANIFEST_NAME);
    let manifest_raw = read_bounded_bytes(&manifest_path, MAX_MANIFEST_BYTES)?;
    let manifest_str = std::str::from_utf8(&manifest_raw)
        .map_err(|_| "manifest.json UTF-8 인코딩 오류".to_string())?;
    let manifest = parse_slot_manifest(strip_bom(manifest_str)).map_err(|e| e.to_string())?;

    if enforce_host_target
        && (manifest.os != std::env::consts::OS || manifest.arch != std::env::consts::ARCH)
    {
        return Err(format!(
            "슬롯 묶음 대상 플랫폼({}-{})이 현재 실행 환경({}-{})과 다르다",
            manifest.os,
            manifest.arch,
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }

    if check_sums_if_present {
        verify_sha256sums_if_present(slot_root, &manifest_raw, &manifest)?;
    }

    let mut actual_files = BTreeSet::new();
    collect_regular_rel_paths(slot_root, &slot_root.join("bin"), &mut actual_files)?;
    collect_regular_rel_paths(slot_root, &slot_root.join("packs"), &mut actual_files)?;

    for found_rel in &actual_files {
        if !manifest.files.contains_key(found_rel) {
            return Err(format!(
                "manifest.json에 등록되지 않은 파일이 슬롯 안에 있다: {found_rel}"
            ));
        }
    }

    for (rel, expected_sha) in &manifest.files {
        let mut full = slot_root.to_path_buf();
        for seg in rel.split('/') {
            full.push(seg);
        }
        if is_link(&full) || !full.is_file() {
            return Err(format!("슬롯 파일이 없거나 링크다: {}", full.display()));
        }
        let actual_sha =
            sha256_file(&full).map_err(|e| format!("{} 읽기 실패: {e}", full.display()))?;
        if &actual_sha != expected_sha {
            return Err(format!(
                "슬롯 파일 SHA-256 불일치 ({rel}): 기대={expected_sha}, 실제={actual_sha}"
            ));
        }
    }
    Ok(manifest)
}

fn verify_archive_sha256(archive_path: &Path, explicit_sha256: Option<&str>) -> Result<(), String> {
    let actual = sha256_file(archive_path).map_err(|e| format!("묶음 해시 계산 실패: {e}"))?;
    if let Some(exp_raw) = explicit_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_hex_any(exp_raw, 64) {
            return Err(format!("--sha256 값이 64자 16진수가 아니다: {exp_raw}"));
        }
        let exp = exp_raw.to_ascii_lowercase();
        if actual != exp {
            return Err(format!(
                "묶음 SHA-256 불일치: 기대={exp}, 실제={actual} ({})",
                archive_path.display()
            ));
        }
    }
    let sidecar = PathBuf::from(format!("{}.sha256", archive_path.display()));
    if fs::symlink_metadata(&sidecar).is_ok() {
        if is_link(&sidecar) {
            return Err(format!("묶음 .sha256 파일이 링크다: {}", sidecar.display()));
        }
        let raw = read_bounded_bytes(&sidecar, 4096)?;
        let text = std::str::from_utf8(&raw).map_err(|_| ".sha256 파일 UTF-8 오류".to_string())?;
        let Some(sidecar_exp) = parse_sha256_sidecar(text) else {
            return Err(format!(
                "묶음 .sha256 파일 형식이 틀렸다: {}",
                sidecar.display()
            ));
        };
        if actual != sidecar_exp {
            return Err(format!(
                "묶음 .sha256 해시 불일치: 기대={sidecar_exp}, 실제={actual} ({})",
                archive_path.display()
            ));
        }
    }
    Ok(())
}

/// 걸음 1: 로컬 묶음(폴더 또는 `.zip` / `.tar.gz`)의 SHA-256 및 `manifest.json` 무결성을 검증한다.
pub fn verify_and_open_bundle(
    bundle_path: &Path,
    explicit_sha256: Option<&str>,
) -> Result<OpenedSlotBundle, String> {
    if fs::symlink_metadata(bundle_path).is_err() {
        return Err(format!("묶음 경로가 없다: {}", bundle_path.display()));
    }
    if is_link(bundle_path) {
        return Err(format!(
            "묶음 경로가 링크 · 정션이다: {}",
            bundle_path.display()
        ));
    }
    if bundle_path.is_dir() {
        if let Some(exp_raw) = explicit_sha256.map(str::trim).filter(|s| !s.is_empty()) {
            if !is_hex_any(exp_raw, 64) {
                return Err(format!("--sha256 값이 64자 16진수가 아니다: {exp_raw}"));
            }
            let man_sha = sha256_file(&bundle_path.join(SLOT_MANIFEST_NAME))
                .map_err(|e| format!("manifest.json 읽기 실패: {e}"))?;
            if man_sha != exp_raw.to_ascii_lowercase() {
                return Err(format!(
                    "폴더 묶음 manifest.json SHA-256 불일치: 기대={}, 실제={man_sha}",
                    exp_raw.to_ascii_lowercase()
                ));
            }
        }
        let manifest = verify_slot_tree_at(bundle_path, true, true)?;
        return Ok(OpenedSlotBundle {
            root: bundle_path.to_path_buf(),
            manifest,
            temp_dir: None,
        });
    }

    verify_archive_sha256(bundle_path, explicit_sha256)?;
    let extract_dir = create_extract_temp_dir()?;
    let tar_exe = match resolve_system_tar_exe() {
        Ok(t) => t,
        Err(e) => {
            let _ = remove_tree(&extract_dir);
            return Err(e);
        }
    };

    let mut spec = ProcessSpec::new(tar_exe);
    spec.args = vec![
        OsString::from("-xf"),
        bundle_path.as_os_str().to_os_string(),
        OsString::from("-C"),
        extract_dir.as_os_str().to_os_string(),
    ];
    spec.timeout = TAR_EXTRACT_TIMEOUT;
    let out = match run_process(&spec) {
        Ok(o) => o,
        Err(e) => {
            let _ = remove_tree(&extract_dir);
            return Err(format!("묶음 압축 해제 실행 실패: {e}"));
        }
    };
    if !out.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let _ = remove_tree(&extract_dir);
        return Err(format!("묶음 압축 해제 실패: {stderr}"));
    }

    let resolved_root = if extract_dir.join(SLOT_MANIFEST_NAME).is_file() {
        extract_dir.clone()
    } else {
        let entries: Vec<PathBuf> = fs::read_dir(&extract_dir)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        if entries.len() == 1 && !is_link(&entries[0]) && entries[0].is_dir() {
            entries[0].clone()
        } else {
            extract_dir.clone()
        }
    };

    match verify_slot_tree_at(&resolved_root, true, true) {
        Ok(manifest) => Ok(OpenedSlotBundle {
            root: resolved_root,
            manifest,
            temp_dir: Some(extract_dir),
        }),
        Err(err) => {
            let _ = remove_tree(&extract_dir);
            Err(err)
        }
    }
}
