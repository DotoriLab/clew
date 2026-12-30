use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::resolve_fence_dir;
use crate::shell::fence::{
    is_reparse_or_symlink, normalize_lexical_components, normalize_windows_path,
    path_starts_with_ci,
};
use crate::shell::utc_ymdhms_from_secs;

pub(crate) const MAX_WRITE_FENCE_BYTES: u64 = 256 * 1024;

#[derive(Serialize)]
struct WriteFenceRecord<'a> {
    ts: &'a str,
    cmd: &'a str,
    target: &'a str,
}

pub(crate) fn write_fence_path() -> PathBuf {
    let env = std::env::var("LOCALAPPDATA").ok();
    write_fence_path_from(env.as_deref(), &std::env::temp_dir())
}

pub(crate) fn write_fence_path_from(local_appdata: Option<&str>, temp_dir: &Path) -> PathBuf {
    let base = local_appdata
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| temp_dir.to_path_buf(), PathBuf::from);
    base.join("fastsh").join("write_fence.jsonl")
}

pub(super) fn detect_home_and_usernames() -> (Option<PathBuf>, Vec<String>) {
    let home = ["USERPROFILE", "HOME"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|s| !s.trim().is_empty()))
        .map(|s| resolve_fence_dir(&normalize_windows_path(s.trim())));
    let leaf = home
        .as_ref()
        .and_then(|h| h.file_name()?.to_str())
        .map(str::to_string);
    let mut users: Vec<String> = Vec::new();
    for val in ["USERNAME", "USER"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .chain(leaf)
    {
        let t = val.trim();
        if !t.is_empty() && !users.iter().any(|u| u.to_lowercase() == t.to_lowercase()) {
            users.push(t.to_string());
        }
    }
    (home, users)
}

pub(crate) fn format_target_for_log(
    target: &Path,
    home: Option<&Path>,
    users: &[String],
) -> String {
    let norm = normalize_lexical_components(target);
    if let Some(norm_h) = home.map(normalize_lexical_components) {
        if !norm_h.as_os_str().is_empty() && path_starts_with_ci(&norm, &norm_h) {
            let n = norm_h.components().count();
            let segs = take_scrubbed_normals(norm.components().skip(n), users);
            return if segs.is_empty() {
                "~".into()
            } else {
                format!("~/{}", segs.join("/"))
            };
        }
    }

    let mut prefix = String::new();
    for comp in norm.components() {
        match comp {
            Component::Prefix(p) => {
                prefix = match p.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                        format!("{}:/", (d as char).to_ascii_uppercase())
                    }
                    Prefix::UNC(srv, sh) | Prefix::VerbatimUNC(srv, sh) => format!(
                        "//{}/{}/",
                        scrub_usernames(&srv.to_string_lossy(), users),
                        scrub_usernames(&sh.to_string_lossy(), users)
                    ),
                    _ => {
                        let raw_p = p.as_os_str().to_string_lossy();
                        let s = raw_p.strip_prefix(r"\\?\").unwrap_or(&raw_p);
                        format!("{}/", scrub_usernames(s, users))
                    }
                };
            }
            Component::RootDir if prefix.is_empty() => prefix.push('/'),
            _ => {}
        }
    }
    let tail = take_scrubbed_normals(norm.components(), users).join("/");
    format!("{prefix}{tail}")
}

fn take_scrubbed_normals<'a>(
    it: impl Iterator<Item = Component<'a>>,
    users: &[String],
) -> Vec<String> {
    it.filter_map(|c| match c {
        Component::Normal(s) => Some(scrub_usernames(&s.to_string_lossy(), users)),
        _ => None,
    })
    .take(3)
    .collect()
}

fn scrub_usernames(segment: &str, usernames: &[String]) -> String {
    usernames
        .iter()
        .filter(|u| !u.is_empty())
        .fold(segment.to_string(), |acc, u| replace_ci_utf8(&acc, u, "~"))
}

fn replace_ci_utf8(haystack: &str, needle: &str, repl: &str) -> String {
    let n_low: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if n_low.is_empty() || haystack.is_empty() {
        return haystack.to_string();
    }
    let (mut out, mut pos) = (String::with_capacity(haystack.len()), 0usize);
    while pos < haystack.len() {
        if let Some(end_rel) = match_prefix_ci_utf8(&haystack[pos..], &n_low) {
            out.push_str(repl);
            pos += end_rel;
        } else {
            let ch = haystack[pos..].chars().next().unwrap();
            out.push(ch);
            pos += ch.len_utf8();
        }
    }
    out
}

fn match_prefix_ci_utf8(slice: &str, needle_lower: &[char]) -> Option<usize> {
    let mut n_idx = 0usize;
    for (byte_idx, ch) in slice.char_indices() {
        for lc in ch.to_lowercase() {
            if needle_lower.get(n_idx) != Some(&lc) {
                return None;
            }
            n_idx += 1;
        }
        if n_idx == needle_lower.len() {
            return Some(byte_idx + ch.len_utf8());
        }
    }
    None
}

pub(crate) fn append_fence_record(path: &Path, cmd: &str, target: &str) {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (y, mo, d, h, mi, s) = utc_ymdhms_from_secs(dur.as_secs() as i64);
    let ts = format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z");
    let rec = WriteFenceRecord {
        ts: &ts,
        cmd,
        target,
    };
    let Ok(mut line) = serde_json::to_vec(&rec) else {
        return;
    };
    line.push(b'\n');

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if fs::symlink_metadata(parent).is_ok_and(|m| is_reparse_or_symlink(&m))
            || fs::create_dir_all(parent).is_err()
        {
            return;
        }
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if is_reparse_or_symlink(&meta) {
            return;
        }
        if meta.len().saturating_add(line.len() as u64) > MAX_WRITE_FENCE_BYTES {
            let mut rot_os = path.as_os_str().to_os_string();
            rot_os.push(".1");
            let rotated = PathBuf::from(rot_os);
            if !fs::symlink_metadata(&rotated).is_ok_and(|m| is_reparse_or_symlink(&m)) {
                let _ = fs::rename(path, &rotated);
            }
        }
    }
    // 여러 프로세스가 함께 써도 줄이 섞이지 않게 한 번의 추가 쓰기로 내보낸다.
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(&line);
    }
}
