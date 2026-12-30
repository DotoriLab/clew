//! `clew init --allow-write <DIR>` 경로 검증 및 MCP `clew-sh` 서버 등록 도우미 (`V5-06` · `V5-12`).

use std::fs;
use std::path::{Component, Path, PathBuf};

use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::settings_edit::{plan_json_mcp_allow_write, plan_toml_mcp_allow_write};
use clew_platform::is_reparse_or_symlink;

use crate::install_plan::{mcp_target_files_at, CLEW_SH_SERVER};

fn has_trailing_dot_or_space_segment(raw: &str) -> Option<&str> {
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." {
            continue;
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Some(seg);
        }
    }
    None
}

fn clean_verbatim_prefix(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        let unc = format!(r"\\{rest}");
        if unc.encode_utf16().count() <= 240 {
            return PathBuf::from(unc);
        }
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        if rest.encode_utf16().count() <= 240 {
            return PathBuf::from(rest);
        }
    }
    path
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `--allow-write` 후보 경로를 검증해 정규화된 절대 디렉터리 경로로 돌려준다.
/// 빈 경로, 드라이브 상대 경로(`D:foo`), 후행 점/공백 세그먼트, 일반 파일, 모든 단계의 심볼릭 링크·정션을 거부한다.
pub fn validate_allow_write_dir_at(raw: &str, base_cwd: &Path) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--allow-write 경로는 비어 있을 수 없다".to_string());
    }
    if let Some(bad) = has_trailing_dot_or_space_segment(trimmed) {
        return Err(format!(
            "--allow-write 경로 세그먼트 끝에 점이나 공백을 쓸 수 없다 ({bad}): {trimmed}"
        ));
    }
    let norm = if cfg!(windows) {
        PathBuf::from(trimmed.replace('/', "\\"))
    } else {
        PathBuf::from(trimmed)
    };
    let has_prefix = matches!(norm.components().next(), Some(Component::Prefix(_)));
    if has_prefix && !norm.has_root() {
        return Err(format!(
            "--allow-write 경로는 드라이브 상대 경로일 수 없다: {trimmed}"
        ));
    }

    let (mut cur, comps_src) = if norm.is_absolute() || has_prefix {
        (PathBuf::new(), norm)
    } else {
        if !base_cwd.is_dir() || is_link(base_cwd) {
            return Err(format!(
                "--allow-write 기준 작업 디렉터리가 유효한 실제 폴더가 아니다: {}",
                base_cwd.display()
            ));
        }
        let clean_base = fs::canonicalize(base_cwd)
            .map(clean_verbatim_prefix)
            .map_err(|e| format!("{}: {e}", base_cwd.display()))?;
        (clean_base, norm)
    };

    for comp in comps_src.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => cur.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() {
                    return Err(format!(
                        "--allow-write 경로가 루트 밖으로 벗어난다: {trimmed}"
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if is_reparse_or_symlink(&cur) || is_link(&cur) {
                            return Err(format!(
                                "--allow-write 경로에 심볼릭 링크 · 정션을 포함할 수 없다: {} ({})",
                                trimmed,
                                cur.display()
                            ));
                        }
                        if !meta.is_dir() {
                            return Err(format!(
                                "--allow-write 경로는 파일이 아니라 폴더여야 한다: {} ({})",
                                trimmed,
                                cur.display()
                            ));
                        }
                        cur = fs::canonicalize(&cur)
                            .map(clean_verbatim_prefix)
                            .map_err(|e| format!("{}: {e}", cur.display()))?;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        return Err(format!(
                            "--allow-write 경로를 확인할 수 없다 ({trimmed}): {e}"
                        ));
                    }
                }
            }
        }
    }

    Ok(normalize_lexical(&cur))
}

pub fn validate_allow_write_dirs_at(
    raw_dirs: &[String],
    base_cwd: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::with_capacity(raw_dirs.len());
    for raw in raw_dirs {
        let dir = validate_allow_write_dir_at(raw, base_cwd)?;
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    Ok(out)
}

/// 등록된 에이전트 MCP 설정(`mcp_config.json`, `settings.json`, `.claude.json`, `.codex/config.toml`)의
/// `clew-sh` 서버 `args`에 검증된 `--allow-write` 경로들을 바이트 보존으로 병합한다.
pub fn apply_mcp_allow_write_at(
    home: &Path,
    dirs: &[PathBuf],
    warnings: &mut Vec<String>,
) -> Vec<PathBuf> {
    if dirs.is_empty() {
        return Vec::new();
    }
    let dir_strings: Vec<String> = dirs
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut changed = Vec::new();
    let (json_targets, toml_path) = mcp_target_files_at(home);

    for path in &json_targets {
        if is_link(path) || !path.is_file() {
            continue;
        }
        match plan_json_mcp_allow_write(path, CLEW_SH_SERVER, &dir_strings) {
            Ok(Some(planned)) => {
                if let Err(err) = write_atomic_bytes(path, &planned, false) {
                    warnings.push(format!(
                        "{}: MCP --allow-write 반영에 실패했다 ({err})",
                        path.display()
                    ));
                } else {
                    changed.push(path.clone());
                }
            }
            Ok(None) => {}
            Err(err) => warnings.push(format!(
                "{}: MCP --allow-write 반영을 건너뛰었다 ({err})",
                path.display()
            )),
        }
    }

    if !is_link(&toml_path) && toml_path.is_file() {
        match plan_toml_mcp_allow_write(&toml_path, CLEW_SH_SERVER, &dir_strings) {
            Ok(Some(planned)) => {
                if let Err(err) = write_atomic_bytes(&toml_path, &planned, false) {
                    warnings.push(format!(
                        "{}: MCP --allow-write 반영에 실패했다 ({err})",
                        toml_path.display()
                    ));
                } else {
                    changed.push(toml_path);
                }
            }
            Ok(None) => {}
            Err(err) => warnings.push(format!(
                "{}: MCP --allow-write 반영을 건너뛰었다 ({err})",
                toml_path.display()
            )),
        }
    }

    changed
}
