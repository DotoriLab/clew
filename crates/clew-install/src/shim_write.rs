//! 구 Python shim(`clew.cmd`/`clew`, `run.py`) 소유권 판별 · 삭제 · 복원 (V5-05 · V7-02).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use clew_kernel::atomic::{is_link, write_atomic_bytes};
use regex::Regex;

use crate::query::{is_clew_run_py, is_clew_shim, run_file_at, shim_file_at};

const SHIM_MARK: &str = "rem clew-shim";
const NO_CWD_EXE_LINE: &str = "set \"NoDefaultCurrentDirectoryInExePath=1\"";
const POSIX_SHIM_MARK: &str = "# clew-shim";
const RUN_MARK: &str = "# clew-run";
const SHIM_TAIL: &str =
    "-P -X utf8 \"%~dp0run.py\" %* && ((goto) 2>nul & cmd /c exit 0) || ((goto) 2>nul & cmd /c exit 1)";
const POSIX_SHIM_TAIL: &str = "-P -X utf8 -m clew \"$@\"";
const POSIX_SHEBANGS: &[&str] = &["#!/bin/sh", "#!/usr/bin/env sh", "#!/usr/bin/env python3"];

fn shim_cmd_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = format!(r#"^(py -3|"[^"\r\n]+") {}$"#, regex::escape(SHIM_TAIL));
        Regex::new(&pattern).expect("shim cmd regex")
    })
}

/// 메모리 바이트가 현재 또는 이전 판의 clew가 만든 Windows(`clew.cmd`) · POSIX(`clew`) shim인지 판별한다 (`shim.py:is_clew_shim_bytes`).
pub fn is_clew_shim_bytes(raw: &[u8]) -> bool {
    if let Some(without_crlf) = raw.strip_suffix(b"\r\n") {
        if !without_crlf.is_ascii() {
            return false;
        }
        let Ok(text) = std::str::from_utf8(without_crlf) else {
            return false;
        };
        let lines: Vec<&str> = text.split("\r\n").collect();
        return match lines.as_slice() {
            ["@echo off", SHIM_MARK, "setlocal", NO_CWD_EXE_LINE, cmd] => {
                shim_cmd_regex().is_match(cmd)
            }
            ["@echo off", SHIM_MARK, "setlocal", cmd] | ["@echo off", "setlocal", cmd] => {
                shim_cmd_regex().is_match(cmd)
            }
            _ => false,
        };
    }
    if let Some(without_lf) = raw.strip_suffix(b"\n") {
        if without_lf.contains(&b'\r') {
            return false;
        }
        let Ok(text) = std::str::from_utf8(without_lf) else {
            return false;
        };
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() == 3 && POSIX_SHEBANGS.contains(&lines[0]) && lines[1] == POSIX_SHIM_MARK {
            return lines[2].ends_with(POSIX_SHIM_TAIL) && lines[2].contains("exec ");
        }
    }
    false
}

/// 메모리 문자열이 현재 또는 이전 판의 clew가 만든 `run.py`인지 판별한다 (`shim.py:is_clew_run_py_text`).
pub fn is_clew_run_py_text(text: &str) -> bool {
    let normalized = text.replace("\r\n", "\n");
    let prefix_new = format!("{RUN_MARK}\nimport runpy\nimport sys\n\nsys.path.insert(0, ");
    let prefix_old = "import runpy\nimport sys\n\nsys.path.insert(0, ";
    let suffix = ")\nrunpy.run_module(\"clew\", run_name=\"__main__\", alter_sys=True)\n";
    for prefix in [prefix_new.as_str(), prefix_old] {
        if let Some(inner) = normalized
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
        {
            let trimmed = inner.trim();
            let valid_quoted = (trimmed.starts_with('\'')
                && trimmed.ends_with('\'')
                && trimmed.len() >= 2
                && !trimmed.contains('\n'))
                || (trimmed.starts_with('"')
                    && trimmed.ends_with('"')
                    && trimmed.len() >= 2
                    && !trimmed.contains('\n'));
            if valid_quoted {
                return true;
            }
        }
    }
    false
}

pub fn restore_shim_files(removed: &[(PathBuf, Vec<u8>)]) -> io::Result<()> {
    for (path, data) in removed {
        write_atomic_bytes(path, data, false)?;
        #[cfg(unix)]
        if path.file_name().and_then(|n| n.to_str()) != Some("run.py") {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

pub fn remove_shim_at(
    home: &Path,
    warnings: &mut Vec<String>,
) -> io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let sfile = shim_file_at(home);
    let rfile = run_file_at(home);
    let Some(bin_folder) = sfile.parent() else {
        return Ok(Vec::new());
    };
    if is_link(bin_folder) {
        warnings.push(format!(
            "{}: 링크 · 정션 폴더라 shim을 지우지 않았다",
            bin_folder.display()
        ));
        return Ok(Vec::new());
    }
    let mut removed = Vec::new();
    type OwnershipCheck = fn(&Path) -> bool;
    let checks: [(&Path, OwnershipCheck); 2] = [(&rfile, is_clew_run_py), (&sfile, is_clew_shim)];
    for (path, check_fn) in checks {
        if fs::symlink_metadata(path).is_err() {
            continue;
        }
        if !check_fn(path) {
            warnings.push(format!(
                "{}: clew가 생성한 내용과 다르거나 링크라 남겼다",
                path.display()
            ));
            continue;
        }
        let data = match fs::read(path) {
            Ok(d) => d,
            Err(err) => {
                let _ = restore_shim_files(&removed);
                return Err(err);
            }
        };
        if let Err(err) = fs::remove_file(path) {
            let _ = restore_shim_files(&removed);
            return Err(err);
        }
        removed.push((path.to_path_buf(), data));
    }
    if bin_folder.is_dir()
        && !is_link(bin_folder)
        && fs::read_dir(bin_folder).is_ok_and(|mut it| it.next().is_none())
    {
        let _ = fs::remove_dir(bin_folder);
    }
    Ok(removed)
}
