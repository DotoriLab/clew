use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::conformance::build_effective_path;
use crate::conformance::conformance_v6::expand_argv_tokens;
use crate::conformance_norm::{normalize_output, NormContext};
use crate::conformance_sandbox::{GitInitEntry, Sandbox};
use crate::conformance_tree::{
    apply_hex_files, collect_expected_virtual_paths, decode_hex_bytes, resolve_virtual_vpath,
    resolve_virtual_vpath_set, snapshot_sandbox_tree, verify_strict_tree_diff,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaseKind {
    Hook,
    Cli,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CmdSpec {
    pub argv: Vec<String>,
    #[serde(default)]
    pub stdin: Option<String>,
    #[serde(default)]
    pub stdin_hex: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub now: Option<String>,
    pub kind: CaseKind,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub truncate_files: BTreeMap<String, u64>,
    #[serde(default)]
    pub write_files_hex: BTreeMap<String, String>,
    #[serde(default)]
    pub file_mtimes: BTreeMap<String, String>,
    #[serde(default)]
    pub dir_links: BTreeMap<String, String>,
    #[serde(default)]
    pub prepend_path: Vec<String>,
    #[serde(default)]
    pub hide_path_bins: Vec<String>,
    #[serde(default)]
    pub git_init: Vec<GitInitEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaSpec {
    pub intended_change: Option<String>,
    pub decision: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub note: Option<String>,
    #[serde(default)]
    pub ignore_files: Vec<String>,
    #[serde(default)]
    pub obsolete_expect_files: Vec<String>,
    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ImplRunner {
    pub exe: PathBuf,
    pub only_kind: Option<CaseKind>,
    pub repo_root: PathBuf,
    pub py_exe: Option<PathBuf>,
}

impl ImplRunner {
    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    pub fn py_exe(&self) -> Option<&Path> {
        self.py_exe.as_deref()
    }
}

#[derive(Debug)]
pub enum CaseOutcome {
    Passed,
    Skipped,
    Failed(Vec<String>),
}

pub fn load_and_run_case(
    case_id: &str,
    case_dir: &Path,
    runner: &ImplRunner,
) -> Result<CaseOutcome, String> {
    let cmd_path = case_dir.join("cmd.json");
    let meta_path = case_dir.join("meta.json");
    let expect_dir = case_dir.join("expect");

    let cmd_raw =
        fs::read_to_string(&cmd_path).map_err(|e| format!("{case_id}: cmd.json 읽기 실패: {e}"))?;
    let cmd_spec: CmdSpec = serde_json::from_str(&cmd_raw)
        .map_err(|e| format!("{case_id}: cmd.json JSON 오류: {e}"))?;

    let meta_raw = fs::read_to_string(&meta_path)
        .map_err(|e| format!("{case_id}: meta.json 읽기 실패: {e}"))?;
    let meta_spec: MetaSpec = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("{case_id}: meta.json JSON 오류: {e}"))?;
    if meta_spec.intended_change.is_some() && meta_spec.decision.is_none() {
        return Err(format!(
            "{case_id}: meta.json의 intended_change가 있으면 decision 참조가 필수입니다"
        ));
    }
    if !meta_spec.obsolete_expect_files.is_empty() && meta_spec.intended_change.is_none() {
        return Err(format!(
            "{case_id}: meta.json의 obsolete_expect_files는 intended_change가 있을 때만 사용할 수 있습니다"
        ));
    }
    if !matches_current_platform(&meta_spec.platforms) {
        return Ok(CaseOutcome::Skipped);
    }

    if let Some(expected_kind) = runner.only_kind {
        if cmd_spec.kind != expected_kind {
            return Ok(CaseOutcome::Skipped);
        }
    }

    let exit_raw = fs::read_to_string(expect_dir.join("exit_code"))
        .map_err(|e| format!("{case_id}: expect/exit_code 읽기 실패: {e}"))?;
    let expected_exit: i32 = exit_raw
        .trim()
        .parse()
        .map_err(|e| format!("{case_id}: expect/exit_code 정수 해석 실패: {e}"))?;
    let expected_stdout = fs::read_to_string(expect_dir.join("stdout.txt"))
        .map_err(|e| format!("{case_id}: expect/stdout.txt 읽기 실패: {e}"))?;
    let expected_stderr = fs::read_to_string(expect_dir.join("stderr.txt"))
        .map_err(|e| format!("{case_id}: expect/stderr.txt 읽기 실패: {e}"))?;

    let absent_path = expect_dir.join("absent.json");
    let absent_files: Vec<String> = if absent_path.is_file() {
        let raw = fs::read_to_string(&absent_path)
            .map_err(|e| format!("{case_id}: expect/absent.json 읽기 실패: {e}"))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("{case_id}: expect/absent.json 해석 실패: {e}"))?
    } else {
        Vec::new()
    };

    let deleted_path = expect_dir.join("deleted.json");
    let sandbox = Sandbox::create()?;
    let deleted_files: BTreeSet<String> = if deleted_path.is_file() {
        let raw = fs::read_to_string(&deleted_path)
            .map_err(|e| format!("{case_id}: expect/deleted.json 읽기 실패: {e}"))?;
        let list: Vec<String> = serde_json::from_str(&raw)
            .map_err(|e| format!("{case_id}: expect/deleted.json 해석 실패: {e}"))?;
        resolve_virtual_vpath_set(&sandbox, &list)?
    } else {
        BTreeSet::new()
    };
    let obsolete_vpaths = resolve_virtual_vpath_set(&sandbox, &meta_spec.obsolete_expect_files)?;
    sandbox.apply_setup_with_vars(
        &case_dir.join("setup"),
        Some(runner.repo_root()),
        runner.py_exe(),
    )?;
    apply_hex_files(&sandbox, &cmd_spec.write_files_hex)?;
    sandbox.apply_truncates(&cmd_spec.truncate_files)?;
    sandbox.apply_git_inits(&cmd_spec.git_init)?;
    sandbox.apply_dir_links(&cmd_spec.dir_links)?;
    sandbox.apply_file_mtimes(&cmd_spec.file_mtimes)?;
    let effective_path =
        build_effective_path(&sandbox, &cmd_spec.prepend_path, &cmd_spec.hide_path_bins)?;

    let home_fwd = sandbox.home_forward();
    let stdin_bytes = build_stdin_bytes(&cmd_spec, &home_fwd)?;
    let work_dir = match &cmd_spec.cwd {
        Some(rel) => {
            let p = sandbox.resolve_virtual_rel(Path::new(rel))?;
            fs::create_dir_all(&p)
                .map_err(|e| format!("{case_id}: cwd 폴더 생성 실패 ({}): {e}", p.display()))?;
            p
        }
        None => sandbox.home.clone(),
    };
    let before_tree = snapshot_sandbox_tree(&sandbox)?;

    let expanded_argv = expand_argv_tokens(&cmd_spec.argv, &home_fwd)?;

    let (program, full_args) = build_invocation(runner, &expanded_argv);

    let mut command = Command::new(&program);
    command
        .args(&full_args)
        .current_dir(&work_dir)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("CLEW_SAFETY_MODE")
        .env_remove("CLEW_TEST_NOW")
        .env_remove("CLEW_TEST_UPDATE_REPO")
        .env_remove("CLEW_TEST_TTY_STDIN")
        .env_remove("CLEW_BIN_SRC_DIR")
        .env_remove("CLEW_LANG")
        .env(
            "CLEW_TEST_USER_PATH_FILE",
            sandbox.home.join(".clew").join("_sandbox_user_path.txt"),
        )
        .env("HOME", &sandbox.home)
        .env("USERPROFILE", &sandbox.home)
        .env("XDG_CONFIG_HOME", &sandbox.xdg_config)
        .env("XDG_DATA_HOME", &sandbox.local_data_root)
        .env("LOCALAPPDATA", &sandbox.local_data_root)
        .env("APPDATA", &sandbox.roaming)
        .env("TMP", &sandbox.tmp)
        .env("TEMP", &sandbox.tmp)
        .env("TMPDIR", &sandbox.tmp)
        .env("CLEW_NO_WINDOW", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    command
        .env_remove("PYTHONPATH")
        .env_remove("CLEW_COV_DATA_DIR")
        .env_remove("CLEW_COV_REPO_ROOT")
        .env("CLEW_DEV_REPO_ROOT", runner.repo_root());
    if let Some(now_val) = &cmd_spec.now {
        command.env("CLEW_TEST_NOW", now_val);
    }
    if let Some(path_val) = effective_path {
        command.env("PATH", path_val);
    }
    for (k, v) in &cmd_spec.env {
        command.env(k, v.replace("<HOME>", &home_fwd));
    }

    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }

    let mut child = command
        .spawn()
        .map_err(|e| format!("{case_id}: 프로세스 기동 실패 ({}): {e}", program.display()))?;
    if let Some(bytes) = stdin_bytes {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(&bytes);
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("{case_id}: 프로세스 대기 실패: {e}"))?;

    let actual_exit = output.status.code().unwrap_or(-1);
    let mut named_roots: Vec<(&Path, &str)> = vec![
        (sandbox.orca_profiles.as_path(), "<ORCA_PROFILES>"),
        (runner.repo_root(), "<REPO_ROOT>"),
    ];
    if let Some(py) = runner.py_exe() {
        named_roots.push((py, "<PYTHON>"));
    }
    let norm_ctx = NormContext::with_named_roots(
        &sandbox.home,
        &[&sandbox.base],
        &named_roots,
        cmd_spec.now.as_deref(),
    );

    let mut diffs = Vec::new();
    if actual_exit != expected_exit {
        diffs.push(format!(
            "종료 코드 불일치: 기대 {expected_exit}, 실제 {actual_exit}"
        ));
    }

    let actual_stdout = normalize_output(&String::from_utf8_lossy(&output.stdout), &norm_ctx);
    let expect_stdout_norm = normalize_output(&expected_stdout, &norm_ctx);
    if actual_stdout != expect_stdout_norm {
        diffs.push(format!(
            "stdout 불일치:\n  기대: {expect_stdout_norm:?}\n  실제: {actual_stdout:?}"
        ));
    }

    let actual_stderr = normalize_output(&String::from_utf8_lossy(&output.stderr), &norm_ctx);
    let expect_stderr_norm = normalize_output(&expected_stderr, &norm_ctx);
    if actual_stderr != expect_stderr_norm {
        diffs.push(format!(
            "stderr 불일치:\n  기대: {expect_stderr_norm:?}\n  실제: {actual_stderr:?}"
        ));
    }

    let expect_files_dir = expect_dir.join("files");
    let mut expected_vpaths = collect_expected_virtual_paths(&expect_files_dir, &sandbox)?;
    for ob in &obsolete_vpaths {
        expected_vpaths.remove(ob);
    }
    if expect_files_dir.is_dir() {
        verify_expected_files(
            &expect_files_dir,
            &expect_files_dir,
            &sandbox,
            &obsolete_vpaths,
            &norm_ctx,
            &mut diffs,
        )?;
    }

    let after_tree = snapshot_sandbox_tree(&sandbox)?;
    verify_strict_tree_diff(
        &before_tree,
        &after_tree,
        &expected_vpaths,
        &deleted_files,
        &meta_spec.ignore_files,
        &mut diffs,
    );

    for absent_rel in &absent_files {
        let target = sandbox.resolve_virtual_rel(Path::new(absent_rel))?;
        if target.exists() {
            diffs.push(format!("존재하면 안 되는 파일이 생성됨: {absent_rel}"));
        }
    }

    if diffs.is_empty() {
        Ok(CaseOutcome::Passed)
    } else {
        Ok(CaseOutcome::Failed(diffs))
    }
}

fn matches_current_platform(platforms: &[String]) -> bool {
    platforms.is_empty()
        || platforms.iter().any(|p| match p.as_str() {
            "windows" => cfg!(windows),
            "unix" => cfg!(unix),
            "macos" => cfg!(target_os = "macos"),
            "linux" => cfg!(target_os = "linux"),
            _ => false,
        })
}

fn build_stdin_bytes(cmd: &CmdSpec, home_fwd: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some(hex_raw) = &cmd.stdin_hex {
        return decode_hex_bytes(hex_raw).map(Some);
    }
    if let Some(text) = &cmd.stdin {
        return Ok(Some(text.replace("<HOME>", home_fwd).into_bytes()));
    }
    Ok(None)
}

pub(crate) fn build_invocation(runner: &ImplRunner, argv: &[String]) -> (PathBuf, Vec<String>) {
    (runner.exe.clone(), argv.to_vec())
}

fn verify_expected_files(
    root: &Path,
    cur: &Path,
    sandbox: &Sandbox,
    obsolete_vpaths: &BTreeSet<String>,
    norm_ctx: &NormContext,
    diffs: &mut Vec<String>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(cur)
        .map_err(|e| format!("expect/files 읽기 실패 ({}): {e}", cur.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("expect/files 항목 읽기 실패: {e}"))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            verify_expected_files(root, &path, sandbox, obsolete_vpaths, norm_ctx, diffs)?;
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("상대 경로 추출 실패: {e}"))?;
        let rel_display = rel.to_string_lossy().replace('\\', "/");
        if obsolete_vpaths.contains(&resolve_virtual_vpath(sandbox, &rel_display)?) {
            continue;
        }
        let actual_path = sandbox.resolve_virtual_rel(rel)?;
        if !actual_path.is_file() {
            diffs.push(format!("기대 파일 누락: {rel_display}"));
            continue;
        }
        let expected_bytes =
            fs::read(&path).map_err(|e| format!("기대 파일 읽기 실패 ({rel_display}): {e}"))?;
        let actual_bytes = fs::read(&actual_path)
            .map_err(|e| format!("실제 파일 읽기 실패 ({rel_display}): {e}"))?;
        match (
            std::str::from_utf8(&expected_bytes),
            std::str::from_utf8(&actual_bytes),
        ) {
            (Ok(expected_raw), Ok(actual_raw)) => {
                let exp_norm = normalize_output(expected_raw, norm_ctx);
                let act_norm = normalize_output(actual_raw, norm_ctx);
                if act_norm != exp_norm {
                    diffs.push(format!(
                        "파일 내용 불일치 ({rel_display}):\n  기대: {exp_norm:?}\n  실제: {act_norm:?}"
                    ));
                }
            }
            _ if actual_bytes != expected_bytes => {
                diffs.push(format!("이진 파일 바이트 불일치 ({rel_display})"));
            }
            _ => {}
        }
    }
    Ok(())
}
