//! OS별 바탕화면 `clew-ui` 바로가기 생성 · 정리 (Windows `.lnk`, Linux `.desktop`, macOS `.command`).
//! 원본 바이너리는 항상 `~/.clew/bin/clew-ui(.exe)`에 두고 바탕화면에는 바로가기만 배치해
//! 슬롯 업그레이드(`clew update`) 시 구버전 잔존 없이 최신 UI를 자동 실행한다.

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::bin_dir_at;
use clew_kernel::atomic::is_link;
#[cfg(unix)]
use clew_kernel::atomic::write_atomic_bytes;

#[cfg(windows)]
use clew_platform::{resolve_in_path, run_process, ProcessSpec};
#[cfg(windows)]
use std::ffi::OsString;
#[cfg(windows)]
use std::time::Duration;

/// `home` 아래 실제 바탕화면 폴더를 찾는다 (심볼릭 링크·정션은 거부, 없으면 `None`).
pub fn desktop_dir_at(home: &Path) -> Option<PathBuf> {
    if is_link(home) {
        return None;
    }
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        vec![home.join("Desktop"), home.join("OneDrive").join("Desktop")]
    } else if cfg!(target_os = "linux") {
        vec![home.join("Desktop"), home.join("바탕화면")]
    } else {
        vec![home.join("Desktop")]
    };
    candidates.into_iter().find(|p| !is_link(p) && p.is_dir())
}

fn ui_bin_path_at(home: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "clew-ui.exe"
    } else {
        "clew-ui"
    };
    bin_dir_at(home).join(name)
}

fn shortcut_filename() -> &'static str {
    if cfg!(windows) {
        "clew-ui.lnk"
    } else if cfg!(target_os = "linux") {
        "clew-ui.desktop"
    } else {
        "clew-ui.command"
    }
}

#[cfg(target_os = "linux")]
fn render_linux_desktop_entry(bin_path: &Path) -> String {
    let escaped = bin_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name=clew-ui\n\
Comment=clew (실타래) 하네스 제어판\n\
Exec=\"{escaped}\"\n\
Terminal=false\n\
Categories=Development;Utility;\n"
    )
}

#[cfg(target_os = "macos")]
fn render_macos_command_entry(bin_path: &Path) -> String {
    let escaped = bin_path.to_string_lossy().replace('\'', "'\\''");
    format!("#!/bin/sh\nexec '{escaped}' \"$@\"\n")
}

/// `~/.clew/bin/clew-ui(.exe)`를 가리키는 바탕화면 바로가기를 만든다.
/// 바탕화면 폴더나 `clew-ui` 바이너리가 없으면 `Ok(None)`으로 조용히 건너뛴다.
pub fn install_desktop_ui_shortcut_at(home: &Path) -> Result<Option<PathBuf>, String> {
    let ui_bin = ui_bin_path_at(home);
    if is_link(&ui_bin) || !ui_bin.is_file() {
        return Ok(None);
    }
    let Some(desktop) = desktop_dir_at(home) else {
        return Ok(None);
    };
    let dest = desktop.join(shortcut_filename());
    if fs::symlink_metadata(&dest).is_ok() && is_link(&dest) {
        return Err(format!(
            "바탕화면 바로가기 경로가 링크다: {}",
            dest.display()
        ));
    }

    #[cfg(windows)]
    {
        let ps = resolve_in_path("powershell.exe")
            .ok_or_else(|| "powershell.exe를 찾지 못했다".to_string())?;
        let mut spec = ProcessSpec::new(ps);
        spec.args = vec![
            OsString::from("-NoProfile"),
            OsString::from("-NonInteractive"),
            OsString::from("-Command"),
            OsString::from(
                "$ws = New-Object -ComObject WScript.Shell; \
                 $s = $ws.CreateShortcut($env:CLEW_LNK_PATH); \
                 $s.TargetPath = $env:CLEW_TARGET_PATH; \
                 $s.WorkingDirectory = $env:CLEW_WORK_DIR; \
                 $s.IconLocation = ($env:CLEW_TARGET_PATH + ',0'); \
                 $s.Description = 'clew-ui'; \
                 $s.Save()",
            ),
        ];
        spec.set_envs = vec![
            (
                OsString::from("CLEW_LNK_PATH"),
                dest.as_os_str().to_os_string(),
            ),
            (
                OsString::from("CLEW_TARGET_PATH"),
                ui_bin.as_os_str().to_os_string(),
            ),
            (
                OsString::from("CLEW_WORK_DIR"),
                bin_dir_at(home).as_os_str().to_os_string(),
            ),
        ];
        spec.timeout = Duration::from_secs(15);
        let out = run_process(&spec).map_err(|e| format!("바로가기 생성 실패: {e}"))?;
        if !out.success() {
            return Err(format!(
                "바로가기 생성 실패: {}",
                out.stderr_utf8_lossy().trim()
            ));
        }
        Ok(Some(dest))
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let content = render_linux_desktop_entry(&ui_bin);
        write_atomic_bytes(&dest, content.as_bytes(), false)
            .map_err(|e| format!("{}: {e}", dest.display()))?;
        let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
        let apps_dir = home.join(".local").join("share").join("applications");
        if !is_link(&apps_dir) && apps_dir.is_dir() {
            let app_entry = apps_dir.join("clew-ui.desktop");
            if !(fs::symlink_metadata(&app_entry).is_ok() && is_link(&app_entry)) {
                let _ = write_atomic_bytes(&app_entry, content.as_bytes(), false);
            }
        }
        Ok(Some(dest))
    }

    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let content = render_macos_command_entry(&ui_bin);
        write_atomic_bytes(&dest, content.as_bytes(), false)
            .map_err(|e| format!("{}: {e}", dest.display()))?;
        let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
        Ok(Some(dest))
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (&dest, &ui_bin);
        Ok(None)
    }
}

/// `clew uninstall` 시 clew가 만든 바탕화면 바로가기를 정리한다.
pub fn remove_desktop_ui_shortcut_at(home: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let mut candidates = Vec::new();
    if let Some(desktop) = desktop_dir_at(home) {
        candidates.push(desktop.join(shortcut_filename()));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push(
            home.join(".local")
                .join("share")
                .join("applications")
                .join("clew-ui.desktop"),
        );
    }
    for path in candidates {
        if fs::symlink_metadata(&path).is_ok()
            && !is_link(&path)
            && path.is_file()
            && fs::remove_file(&path).is_ok()
        {
            removed.push(path);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_platform::{os_temp_candidates, real_account_home};

    #[test]
    fn desktop_shortcut_skips_when_absent_and_round_trips_when_desktop_exists() {
        let base = real_account_home()
            .and_then(|r| os_temp_candidates(&r).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let home = base.join(format!("clew-desktop-sc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(bin_dir_at(&home)).unwrap();
        fs::write(ui_bin_path_at(&home), b"dummy").unwrap();

        assert_eq!(install_desktop_ui_shortcut_at(&home).unwrap(), None);

        fs::create_dir_all(home.join("Desktop")).unwrap();
        let created = install_desktop_ui_shortcut_at(&home)
            .unwrap()
            .expect("Desktop exists -> shortcut created");
        assert!(created.is_file());

        let removed = remove_desktop_ui_shortcut_at(&home);
        assert_eq!(removed, vec![created.clone()]);
        assert!(!created.exists());

        let _ = fs::remove_dir_all(&home);
    }
}
