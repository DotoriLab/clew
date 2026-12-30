//! V8-08 · V8-05 T3 슬롯 업그레이드 / 설치 스크립트 시험 공용 격리 샌드박스 및 묶음 생성 도우미.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use clew_agents::exe_name;
use clew_contracts::{
    sha256_hex, slot_bin_rel_path, SlotManifest, SLOT_MANIFEST_NAME, SLOT_SHA256SUMS_NAME,
};
use clew_install::{resolve_system_tar_exe, TEST_SLOT_CRASH_ENV};
#[cfg(windows)]
use clew_platform::resolve_python_in_path_with_cwd;
use clew_platform::{
    os_temp_candidates, read_system_user_path, real_account_home, resolve_in_path, run_process,
    ProcessSpec,
};

pub const FIXED_NOW: &str = "2026-12-29T12:00:00Z";

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

pub fn read_hkcu_digest() -> String {
    if !cfg!(windows) {
        return String::new();
    }
    let (val, kind) = read_system_user_path().unwrap_or_else(|_| (String::new(), 0));
    sha256_hex(format!("{kind}:{val}").as_bytes())
}

pub fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|r| os_temp_candidates(&r).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(env::temp_dir);
    let dir = base.join(format!("clew-v8-t3-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn locate_or_build_sibling_bin(clew_exe: &Path, pkg: &str, bin_stem: &str) -> PathBuf {
    let fname = exe_name(bin_stem);
    if let Some(sib) = clew_exe
        .parent()
        .map(|d| d.join(&fname))
        .filter(|p| p.is_file())
    {
        return sib;
    }
    let root = workspace_root();
    let st = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "-p",
            pkg,
            "--bin",
            bin_stem,
        ])
        .current_dir(&root)
        .status()
        .expect("보조 바이너리 빌드");
    assert!(st.success(), "{bin_stem} 빌드 실패");
    clew_exe.parent().expect("target dir").join(fname)
}

pub fn build_pythonless_path(sandbox_base: &Path) -> OsString {
    let git_shim_dir = sandbox_base.join("git_only_bin");
    fs::create_dir_all(&git_shim_dir).unwrap();
    let git_exe = resolve_in_path("git").expect("호스트 git");
    #[cfg(unix)]
    {
        let _ = fs::remove_file(git_shim_dir.join("git"));
        std::os::unix::fs::symlink(&git_exe, git_shim_dir.join("git")).unwrap();
    }
    #[cfg(windows)]
    {
        let body = format!("@echo off\r\n\"{}\" %*\r\n", git_exe.display());
        fs::write(git_shim_dir.join("git.cmd"), body.as_bytes()).unwrap();
    }

    let mut dirs = vec![git_shim_dir];
    #[cfg(windows)]
    if let Some(sys_root) = env::var_os("SystemRoot") {
        let sys32 = PathBuf::from(sys_root).join("System32");
        if resolve_python_in_path_with_cwd(Some(sys32.as_os_str()), None, None).is_none() {
            dirs.push(sys32);
        }
    }
    #[cfg(unix)]
    for d in ["/usr/bin", "/bin"] {
        dirs.push(PathBuf::from(d));
    }
    std::env::join_paths(dirs).unwrap()
}

/// lightweight blocking helper binary (`System32\sort.exe` on Windows, `/bin/cat` on POSIX) — 49KB real OS binary that blocks on stdin until EOF with zero window.
pub fn locate_tiny_blocking_exe() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(sys_root) = env::var_os("SystemRoot") {
            let p = PathBuf::from(sys_root).join("System32").join("sort.exe");
            if p.is_file() {
                return p;
            }
        }
        resolve_in_path("sort").expect("sort.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/bin/cat")
    }
}

/// 슬롯 묶음(폴더 및 선택적 `.zip`/`.tar.gz` + `.sha256`)을 생성한다.
/// `clew_exe_opt` / `hook_exe_opt` / `sh_exe_opt`가 `Some`이면 실제 실행 파일 바이트를 사용하고, `None`이면 버전별 고유 바이트를 기록한다.
pub fn build_real_slot_bundle(
    sb: &Path,
    version: &str,
    clew_exe_opt: Option<&Path>,
    hook_exe_opt: Option<&Path>,
    sh_exe_opt: Option<&Path>,
    make_archive: bool,
) -> (PathBuf, PathBuf, PathBuf) {
    let bdir = sb.join(format!("slot_src_{version}"));
    fs::create_dir_all(bdir.join("bin")).unwrap();
    fs::create_dir_all(bdir.join("packs").join("spec")).unwrap();

    let os = env::consts::OS.to_string();
    let arch = env::consts::ARCH.to_string();
    let overlay = format!("\0CLEW_SLOT_OVERLAY_VER={version}\0").into_bytes();

    let mut files = BTreeMap::new();
    let mut bin_hashes = BTreeMap::new();

    let mut write_bin = |stem: &str, base_bytes: &[u8], append_overlay: bool| {
        let mut raw = base_bytes.to_vec();
        if append_overlay {
            raw.extend_from_slice(&overlay);
        }
        let sha = sha256_hex(&raw);
        let rel = slot_bin_rel_path(&os, stem);
        let dst = bdir.join("bin").join(exe_name(stem));
        fs::write(&dst, &raw).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o755));
        }
        files.insert(rel, sha.clone());
        bin_hashes.insert(stem.to_string(), sha);
    };

    match hook_exe_opt {
        Some(p) => write_bin("clew-hook", &fs::read(p).unwrap(), false),
        None => write_bin(
            "clew-hook",
            format!("slot-clew-hook-bin-{version}").as_bytes(),
            false,
        ),
    }
    match sh_exe_opt {
        Some(p) => {
            #[cfg(windows)]
            write_bin("clew-sh", &fs::read(p).unwrap(), true);
            #[cfg(unix)]
            {
                let _ = p;
                let script = format!("#!/bin/sh\n# clew-sh-stub-{version}\nexec /bin/cat\n");
                write_bin("clew-sh", script.as_bytes(), false);
            }
        }
        None if cfg!(windows) => write_bin(
            "clew-sh",
            format!("slot-clew-sh-bin-{version}").as_bytes(),
            false,
        ),
        None => {}
    }
    match clew_exe_opt {
        Some(p) => write_bin("clew", &fs::read(p).unwrap(), false),
        None => write_bin(
            "clew",
            format!("slot-clew-cli-bin-{version}").as_bytes(),
            false,
        ),
    }
    write_bin(
        "clew-ui",
        format!("stub-clew-ui-binary-{version}").as_bytes(),
        false,
    );

    let pack_man = br#"{"v":1,"packs":[{"name":"spec","kind":"skill","description":"slot bundled spec","source":"local","license":"MIT","agents":["claude"]}]}"#;
    let pack_skill =
        format!("---\nname: spec\ndescription: slot {version}\n---\n# Spec {version}\n");
    fs::write(bdir.join("packs").join("manifest.json"), pack_man).unwrap();
    fs::write(
        bdir.join("packs").join("spec").join("SKILL.md"),
        pack_skill.as_bytes(),
    )
    .unwrap();
    files.insert("packs/manifest.json".to_string(), sha256_hex(pack_man));
    files.insert(
        "packs/spec/SKILL.md".to_string(),
        sha256_hex(pack_skill.as_bytes()),
    );

    let manifest = SlotManifest {
        v: 1,
        version: version.to_string(),
        os,
        arch,
        files: files.clone(),
        bin_hashes,
    };
    let mut man_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    man_bytes.push(b'\n');
    let man_sha = sha256_hex(&man_bytes);
    fs::write(bdir.join(SLOT_MANIFEST_NAME), &man_bytes).unwrap();

    let mut sums = files;
    sums.insert(SLOT_MANIFEST_NAME.to_string(), man_sha);
    let mut sum_lines = String::new();
    for (k, v) in &sums {
        sum_lines.push_str(&format!("{v}  {k}\n"));
    }
    fs::write(bdir.join(SLOT_SHA256SUMS_NAME), sum_lines.as_bytes()).unwrap();

    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let archive_path = sb.join(format!("clew-bundle-{version}.{ext}"));
    let sidecar_path = PathBuf::from(format!("{}.sha256", archive_path.display()));
    if !make_archive {
        return (bdir, archive_path, sidecar_path);
    }
    let tar_exe = resolve_system_tar_exe().expect("시스템 tar");
    let mut spec = ProcessSpec::new(tar_exe);
    spec.set_envs
        .push((OsString::from("COPYFILE_DISABLE"), OsString::from("1")));
    if cfg!(windows) {
        spec.args.push(OsString::from("-a"));
        spec.args.push(OsString::from("-cf"));
    } else {
        spec.args.push(OsString::from("-czf"));
    }
    spec.args.push(archive_path.as_os_str().to_os_string());
    spec.args.push(OsString::from("-C"));
    spec.args.push(bdir.as_os_str().to_os_string());
    for item in ["bin", "packs", SLOT_MANIFEST_NAME, SLOT_SHA256SUMS_NAME] {
        spec.args.push(OsString::from(item));
    }
    let out = run_process(&spec).expect("아카이브 생성");
    assert!(out.success());

    let arch_sha = sha256_hex(&fs::read(&archive_path).unwrap());
    let sidecar_path = PathBuf::from(format!("{}.sha256", archive_path.display()));
    let fname = archive_path.file_name().unwrap().to_string_lossy();
    fs::write(&sidecar_path, format!("{arch_sha}  {fname}\n")).unwrap();

    (bdir, archive_path, sidecar_path)
}

pub struct IsolatedEnv {
    pub home: PathBuf,
    pub local_parent: PathBuf,
    pub work: PathBuf,
    pub path_env: OsString,
    pub user_path_file: PathBuf,
}

impl IsolatedEnv {
    pub fn new(sb: &Path) -> Self {
        let home = sb.join("home");
        let local_parent = sb.join("local");
        let work = sb.join("work");
        for d in [
            &home.join(".claude"),
            &home.join(".codex"),
            &home.join(".gemini").join("config"),
            &home.join(".clew"),
            &local_parent,
            &work,
        ] {
            fs::create_dir_all(d).unwrap();
        }
        let user_path_file = home.join(".clew").join("_sandbox_user_path.txt");
        fs::write(&user_path_file, "C:\\tools;\n").unwrap();
        let path_env = build_pythonless_path(sb);
        Self {
            home,
            local_parent,
            work,
            path_env,
            user_path_file,
        }
    }

    pub fn run(&self, program: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(&self.work)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("APPDATA", self.home.join("AppData").join("Roaming"))
            .env("LOCALAPPDATA", &self.local_parent)
            .env("XDG_DATA_HOME", &self.local_parent)
            .env("PATH", &self.path_env)
            .env("CLEW_TEST_USER_PATH_FILE", &self.user_path_file)
            .env("CLEW_TEST_NOW", FIXED_NOW)
            .env("CLEW_NO_WINDOW", "1")
            .env_remove("CLEW_BIN_SRC_DIR")
            .env_remove("CLEW_DEV_REPO_ROOT")
            .env_remove(TEST_SLOT_CRASH_ENV)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("PYTHONPATH")
            .env_remove("PIPX_HOME")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for &(k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.output().expect("격리 프로세스 실행")
    }

    pub fn spawn_background_holding_stdin(&self, exe_path: &Path, args: &[&str]) -> Child {
        let mut cmd = Command::new(exe_path);
        cmd.args(args)
            .current_dir(&self.work)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("LOCALAPPDATA", &self.local_parent)
            .env("CLEW_NO_WINDOW", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("배경 프로세스 기동");
        thread::sleep(Duration::from_millis(80));
        assert!(
            child.try_wait().unwrap().is_none(),
            "배경 프로세스가 즉시 종료되면 안 됨: {}",
            exe_path.display()
        );
        child
    }
}
