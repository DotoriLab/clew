use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::conformance_norm::strip_verbatim_prefix;

#[path = "conformance_git.rs"]
pub mod conformance_git;
pub use conformance_git::{run_git_cmd, GitInitEntry};

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(1);

const PROJECT_ID_PREFIX: &str = "__PROJECT_ID_";
const EXE_PREFIX: &str = "__EXE_";
const PLACEHOLDER_SUFFIX: &str = "__";

pub struct Sandbox {
    pub base: PathBuf,
    pub home: PathBuf,
    pub tmp: PathBuf,
    pub local_data_root: PathBuf,
    pub local_clew: PathBuf,
    pub orca_profiles: PathBuf,
    pub roaming: PathBuf,
    pub xdg_config: PathBuf,
}

impl Sandbox {
    pub fn create() -> Result<Self, String> {
        let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let temp_root = resolve_os_temp_root();
        let base = temp_root.join(format!("clew-conf-{}-{seq}-{nanos}", std::process::id()));
        let home = base.join("home");
        let tmp = base.join("tmp");
        let roaming = home.join("AppData").join("Roaming");
        let xdg_config = home.join(".config");
        let (local_data_root, local_clew, orca_profiles) = if cfg!(windows) {
            let root = home.join("AppData").join("Local");
            let clew = root.join("clew");
            let profiles = roaming.join("orca").join("claude-profiles");
            (root, clew, profiles)
        } else if cfg!(target_os = "macos") {
            let root = home.join("Library").join("Application Support");
            let clew = root.join("clew");
            let profiles = root.join("orca").join("claude-profiles");
            (root, clew, profiles)
        } else {
            let root = home.join(".local").join("share");
            let clew = root.join("clew");
            let profiles = xdg_config.join("orca").join("claude-profiles");
            (root, clew, profiles)
        };

        for dir in [&home, &tmp, &roaming, &xdg_config, &local_data_root] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("임시 샌드박스 폴더 생성 실패 ({}): {e}", dir.display()))?;
        }

        Ok(Self {
            base,
            home,
            tmp,
            local_data_root,
            local_clew,
            orca_profiles,
            roaming,
            xdg_config,
        })
    }

    pub fn home_forward(&self) -> String {
        strip_verbatim_prefix(&self.home.to_string_lossy()).replace('\\', "/")
    }

    /// `setup/` 또는 `expect/files/` 안의 가상 상대 경로를 실제 샌드박스 경로로 변환한다.
    /// `_local_clew/...`는 OS별 `local_dir()`(`%LOCALAPPDATA%/clew` 등) 아래로 매핑된다.
    pub fn resolve_virtual_rel(&self, rel: &Path) -> Result<PathBuf, String> {
        let mut components = rel.components();
        let Some(first) = components.next() else {
            return Ok(self.home.clone());
        };
        let first_str = first.as_os_str().to_string_lossy();
        let mut cur = if first_str == "_local_clew" {
            self.local_clew.clone()
        } else if first_str == "_orca_profiles" {
            self.orca_profiles.clone()
        } else {
            self.home.join(expand_segment(&first_str, &self.home)?)
        };
        for comp in components {
            let seg = comp.as_os_str().to_string_lossy();
            cur.push(expand_segment(&seg, &self.home)?);
        }
        Ok(cur)
    }

    pub fn apply_setup_with_vars(
        &self,
        setup_dir: &Path,
        repo_root: Option<&Path>,
        py_exe: Option<&Path>,
    ) -> Result<(), String> {
        if !setup_dir.is_dir() {
            return Ok(());
        }
        // `__PROJECT_ID_<rel>__` 계산 전에 일반 폴더(예: `work/`)가 먼저 존재하도록 2단계로 복사한다.
        let mut deferred = Vec::new();
        copy_tree_pass(
            setup_dir,
            setup_dir,
            self,
            false,
            &mut deferred,
            repo_root,
            py_exe,
        )?;
        for (src, rel) in deferred {
            let dst = self.resolve_virtual_rel(&rel)?;
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("setup 부모 폴더 생성 실패 ({}): {e}", parent.display())
                })?;
            }
            crate::conformance_tree::copy_or_expand_setup_file(
                self, &src, &dst, repo_root, py_exe,
            )?;
        }
        Ok(())
    }

    pub fn apply_truncates(&self, truncates: &BTreeMap<String, u64>) -> Result<(), String> {
        for (rel_str, size) in truncates {
            let dst = self.resolve_virtual_rel(Path::new(rel_str))?;
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("truncate 부모 폴더 생성 실패 ({}): {e}", parent.display())
                })?;
            }
            let file = fs::File::create(&dst)
                .map_err(|e| format!("truncate 대상 파일 생성 실패 ({}): {e}", dst.display()))?;
            file.set_len(*size)
                .map_err(|e| format!("truncate 크기 지정 실패 ({}): {e}", dst.display()))?;
        }
        Ok(())
    }

    pub fn apply_git_inits(&self, entries: &[GitInitEntry]) -> Result<(), String> {
        conformance_git::apply_git_inits_for_sandbox(self, entries)
    }

    pub fn apply_file_mtimes(&self, mtimes: &BTreeMap<String, String>) -> Result<(), String> {
        for (rel_str, iso) in mtimes {
            let dst = self.resolve_virtual_rel(Path::new(rel_str))?;
            let sys_time = parse_iso_utc(iso)?;
            let file = fs::OpenOptions::new()
                .write(true)
                .open(&dst)
                .map_err(|e| format!("mtime 대상 파일 열기 실패 ({}): {e}", dst.display()))?;
            file.set_modified(sys_time)
                .map_err(|e| format!("mtime 설정 실패 ({}): {e}", dst.display()))?;
        }
        Ok(())
    }

    pub fn apply_dir_links(&self, links: &BTreeMap<String, String>) -> Result<(), String> {
        for (link_rel, target_rel) in links {
            let link_path = self.resolve_virtual_rel(Path::new(link_rel))?;
            let target_path = self.resolve_virtual_rel(Path::new(target_rel))?;
            if let Some(parent) = link_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("dir_links 부모 폴더 생성 실패 ({}): {e}", parent.display())
                })?;
            }
            crate::conformance_tree::create_dir_link(&target_path, &link_path)?;
        }
        Ok(())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Orca 셸 등에서 `TEMP`가 `AppData\Roaming\...`으로 덮여 있어도
/// `clew/core/temp_home.py`가 허용하는 OS 기본 임시 루트(`AppData\Local\Temp`)를 우선 선택한다.
fn resolve_os_temp_root() -> PathBuf {
    let raw = resolve_os_temp_root_raw();
    match fs::canonicalize(&raw) {
        Ok(canon) => PathBuf::from(strip_verbatim_prefix(&canon.to_string_lossy())),
        Err(_) => raw,
    }
}

fn resolve_os_temp_root_raw() -> PathBuf {
    let default_tmp = std::env::temp_dir();
    if cfg!(windows) {
        let lower = default_tmp.to_string_lossy().to_lowercase();
        if lower.contains(r"\appdata\roaming\") || lower.contains("/appdata/roaming/") {
            if let Ok(profile) = std::env::var("USERPROFILE") {
                let candidate = PathBuf::from(profile)
                    .join("AppData")
                    .join("Local")
                    .join("Temp");
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    default_tmp
}

fn copy_tree_pass(
    root: &Path,
    cur: &Path,
    sandbox: &Sandbox,
    in_deferred_branch: bool,
    deferred: &mut Vec<(PathBuf, PathBuf)>,
    repo_root: Option<&Path>,
    py_exe: Option<&Path>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(cur)
        .map_err(|e| format!("setup 폴더 읽기 실패 ({}): {e}", cur.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("setup 항목 읽기 실패 ({}): {e}", cur.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("상대 경로 추출 실패: {e}"))?
            .to_path_buf();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_proj_placeholder =
            name.starts_with(PROJECT_ID_PREFIX) && name.ends_with(PLACEHOLDER_SUFFIX);
        let defer = in_deferred_branch || is_proj_placeholder;

        let ftype = entry
            .file_type()
            .map_err(|e| format!("파일 종류 조회 실패 ({}): {e}", path.display()))?;
        if ftype.is_dir() {
            if !defer {
                let dst_dir = sandbox.resolve_virtual_rel(&rel)?;
                fs::create_dir_all(&dst_dir).map_err(|e| {
                    format!("setup 대상 폴더 생성 실패 ({}): {e}", dst_dir.display())
                })?;
            }
            copy_tree_pass(root, &path, sandbox, defer, deferred, repo_root, py_exe)?;
        } else if ftype.is_file() {
            if defer {
                deferred.push((path, rel));
            } else {
                let dst = sandbox.resolve_virtual_rel(&rel)?;
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("setup 부모 폴더 생성 실패 ({}): {e}", parent.display())
                    })?;
                }
                crate::conformance_tree::copy_or_expand_setup_file(
                    sandbox, &path, &dst, repo_root, py_exe,
                )?;
            }
        }
    }
    Ok(())
}

fn expand_segment(seg: &str, home: &Path) -> Result<String, String> {
    if let Some(inner) = seg
        .strip_prefix(PROJECT_ID_PREFIX)
        .and_then(|s| s.strip_suffix(PLACEHOLDER_SUFFIX))
    {
        if inner.is_empty() {
            return Err("빈 __PROJECT_ID__ 세그먼트".to_string());
        }
        let target = home.join(inner);
        fs::create_dir_all(&target)
            .map_err(|e| format!("project_id 대상 폴더 생성 실패 ({}): {e}", target.display()))?;
        compute_project_id(&target)
    } else if let Some(stem) = seg
        .strip_prefix(EXE_PREFIX)
        .and_then(|s| s.strip_suffix(PLACEHOLDER_SUFFIX))
    {
        if stem.is_empty() {
            return Err("빈 __EXE__ 세그먼트".to_string());
        }
        Ok(if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        })
    } else if let Some(stem) = seg.strip_suffix(".__BAK__") {
        if stem.is_empty() {
            return Err("빈 .__BAK__ 세그먼트".to_string());
        }
        Ok(format!("{stem}.bak"))
    } else if let Some(real) = seg.strip_suffix(".clew-fixture") {
        if real.is_empty() {
            return Err("빈 .clew-fixture 세그먼트".to_string());
        }
        Ok(real.to_string())
    } else {
        Ok(seg.to_string())
    }
}

/// `clew/core/project_rules.py`의 `project_id(cwd)`와 동일한 12자 SHA-256 접두어 계산.
pub fn compute_project_id(dir: &Path) -> Result<String, String> {
    let canon = fs::canonicalize(dir)
        .map_err(|e| format!("project_id 경로 정규화 실패 ({}): {e}", dir.display()))?;
    let stripped = strip_verbatim_prefix(&canon.to_string_lossy());
    let normalized = if cfg!(windows) {
        stripped.replace('/', "\\").to_lowercase()
    } else {
        stripped
    };
    let digest = sha256_hex(normalized.as_bytes());
    Ok(digest[..12].to_string())
}

/// `YYYY-MM-DDTHH:MM:SSZ` UTC 문자열을 `SystemTime`으로 변환한다 (`file_mtimes` 고정용).
pub fn parse_iso_utc(iso: &str) -> Result<SystemTime, String> {
    let b = iso.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || (b[19] != b'Z' && b[19] != b'z')
    {
        return Err(format!(
            "지원하지 않는 UTC 시각 형식 (YYYY-MM-DDTHH:MM:SSZ 필요): {iso}"
        ));
    }
    let parse_u = |s: &str| {
        s.parse::<u64>()
            .map_err(|_| format!("시각 숫자 오류: {iso}"))
    };
    let (year, month, day) = (
        parse_u(&iso[0..4])? as i64,
        parse_u(&iso[5..7])?,
        parse_u(&iso[8..10])?,
    );
    let (hour, min, sec) = (
        parse_u(&iso[11..13])?,
        parse_u(&iso[14..16])?,
        parse_u(&iso[17..19])?,
    );
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || min > 59
        || sec > 59
    {
        return Err(format!("유효 범위를 벗어난 UTC 시각: {iso}"));
    }
    let y = year - i64::from(month <= 2);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400) as u64);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    if days < 0 {
        return Err(format!("1970년 이전 시각은 지원하지 않습니다: {iso}"));
    }
    let total_secs = (days as u64) * 86_400 + hour * 3_600 + min * 60 + sec;
    Ok(UNIX_EPOCH + Duration::from_secs(total_secs))
}

/// 외부 의존 추가 없이 FIPS 180-4 SHA-256 해시를 계산한다.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}
