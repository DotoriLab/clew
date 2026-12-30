use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::conformance::conformance_v6::expand_v6_setup_placeholders;
use crate::conformance_norm::strip_verbatim_prefix;
use crate::conformance_sandbox::{run_git_cmd, Sandbox};

pub fn discover_cases(cases_root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    if !cases_root.is_dir() {
        return Ok(Vec::new());
    }
    let mut groups: Vec<_> = fs::read_dir(cases_root)
        .map_err(|e| format!("사례 루트 읽기 실패 ({}): {e}", cases_root.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("사례 군 항목 읽기 실패: {e}"))?;
    groups.sort_by_key(|e| e.file_name());

    let mut out = Vec::new();
    for group in groups {
        let group_path = group.path();
        if !group_path.is_dir() {
            continue;
        }
        let group_name = group.file_name().to_string_lossy().into_owned();
        let mut cases: Vec<_> = fs::read_dir(&group_path)
            .map_err(|e| format!("사례 군 읽기 실패 ({}): {e}", group_path.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("사례 항목 읽기 실패: {e}"))?;
        cases.sort_by_key(|e| e.file_name());

        for case in cases {
            let case_path = case.path();
            if !case_path.is_dir() {
                continue;
            }
            let case_name = case.file_name().to_string_lossy().into_owned();
            let id = format!("{group_name}/{case_name}");
            out.push((id, case_path));
        }
    }
    Ok(out)
}

/// 샌드박스 `home`(OS별 `local_clew` 포함) 아래의 모든 파일 스냅샷(`가상 상대 경로 -> 원본 바이트`)을 찍는다.
/// `git_init`으로 만든 작업 저장소의 `.git/` 내부(stat 캐시 갱신 등)는 스냅샷에서 제외한다.
pub fn snapshot_sandbox_tree(sandbox: &Sandbox) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut tree = BTreeMap::new();
    collect_files(&sandbox.home, sandbox, &mut tree)?;
    // macOS / Linux 등에서 `local_clew`나 `orca_profiles`가 `home` 바깥에 잡히는 경우까지 방어적으로 포함한다.
    if !sandbox.local_clew.starts_with(&sandbox.home) && sandbox.local_clew.is_dir() {
        collect_files(&sandbox.local_clew, sandbox, &mut tree)?;
    }
    if !sandbox.orca_profiles.starts_with(&sandbox.home) && sandbox.orca_profiles.is_dir() {
        collect_files(&sandbox.orca_profiles, sandbox, &mut tree)?;
    }
    Ok(tree)
}

fn collect_files(
    dir: &Path,
    sandbox: &Sandbox,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("샌드박스 트리 읽기 실패 ({}): {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("샌드박스 항목 읽기 실패: {e}"))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        if name.as_os_str() == ".git" {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("샌드박스 메타데이터 조회 실패 ({}): {e}", path.display()))?;
        if meta.is_dir() {
            collect_files(&path, sandbox, out)?;
        } else {
            let vpath = to_virtual_rel(&path, sandbox)?;
            let bytes = if meta.file_type().is_symlink() {
                let target = fs::read_link(&path)
                    .map_err(|e| format!("링크 읽기 실패 ({}): {e}", path.display()))?;
                format!("symlink->{}", target.to_string_lossy()).into_bytes()
            } else {
                fs::read(&path)
                    .map_err(|e| format!("샌드박스 파일 읽기 실패 ({}): {e}", path.display()))?
            };
            out.insert(vpath, bytes);
        }
    }
    Ok(())
}

pub(crate) fn to_virtual_rel(path: &Path, sandbox: &Sandbox) -> Result<String, String> {
    if let Ok(sub) = path.strip_prefix(&sandbox.local_clew) {
        let rel = sub.to_string_lossy().replace('\\', "/");
        return Ok(format!("_local_clew/{rel}"));
    }
    if let Ok(sub) = path.strip_prefix(&sandbox.orca_profiles) {
        let rel = sub.to_string_lossy().replace('\\', "/");
        return Ok(format!("_orca_profiles/{rel}"));
    }
    let sub = path
        .strip_prefix(&sandbox.home)
        .map_err(|e| format!("홈 상대 경로 변환 실패 ({}): {e}", path.display()))?;
    Ok(sub.to_string_lossy().replace('\\', "/"))
}

pub fn resolve_virtual_vpath(sandbox: &Sandbox, raw_rel: &str) -> Result<String, String> {
    let resolved = sandbox.resolve_virtual_rel(Path::new(raw_rel))?;
    to_virtual_rel(&resolved, sandbox)
}

pub fn resolve_virtual_vpath_set(
    sandbox: &Sandbox,
    items: &[String],
) -> Result<BTreeSet<String>, String> {
    let mut set = BTreeSet::new();
    for item in items {
        set.insert(resolve_virtual_vpath(sandbox, item)?);
    }
    Ok(set)
}

/// `expect/files/` 아래에 선언된 모든 가상 상대 경로 집합(`.__BAK__` · `.clew-fixture` · `__EXE_*__` 확장 후)을 수집한다.
pub fn collect_expected_virtual_paths(
    expect_files_dir: &Path,
    sandbox: &Sandbox,
) -> Result<BTreeSet<String>, String> {
    let mut set = BTreeSet::new();
    if !expect_files_dir.is_dir() {
        return Ok(set);
    }
    walk_expect_paths(expect_files_dir, expect_files_dir, sandbox, &mut set)?;
    Ok(set)
}

fn walk_expect_paths(
    root: &Path,
    cur: &Path,
    sandbox: &Sandbox,
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(cur)
        .map_err(|e| format!("expect/files 탐색 실패 ({}): {e}", cur.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("expect/files 항목 탐색 실패: {e}"))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            walk_expect_paths(root, &path, sandbox, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("expect 상대 경로 변환 실패: {e}"))?;
            let actual = sandbox.resolve_virtual_rel(rel)?;
            out.insert(to_virtual_rel(&actual, sandbox)?);
        }
    }
    Ok(())
}

fn is_ignored(vpath: &str, ignore_patterns: &[String]) -> bool {
    ignore_patterns.iter().any(|pat| {
        if let Some(prefix) = pat.strip_suffix("/**") {
            vpath == prefix || vpath.starts_with(&format!("{prefix}/"))
        } else if let Some((pre, suf)) = pat.split_once('*') {
            vpath.starts_with(pre) && vpath.ends_with(suf) && vpath.len() >= pre.len() + suf.len()
        } else {
            vpath == pat
        }
    })
}

/// 실행 전·후 샌드박스 스냅샷을 대조해 `expect/files`에 명시되지 않은 생성·변경·삭제를 검출한다.
pub fn verify_strict_tree_diff(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
    expected_files: &BTreeSet<String>,
    expected_deleted: &BTreeSet<String>,
    ignore_files: &[String],
    diffs: &mut Vec<String>,
) {
    for (vpath, after_bytes) in after {
        if expected_files.contains(vpath) || is_ignored(vpath, ignore_files) {
            continue;
        }
        match before.get(vpath) {
            None => diffs.push(format!("기대에 없는 파일 생성: {vpath}")),
            Some(before_bytes) if before_bytes != after_bytes => {
                diffs.push(format!("기대에 없는 파일 변경: {vpath}"));
            }
            Some(_) => {}
        }
    }

    for vpath in before.keys() {
        if !after.contains_key(vpath)
            && !expected_deleted.contains(vpath)
            && !is_ignored(vpath, ignore_files)
        {
            diffs.push(format!("기대에 없는 파일 삭제: {vpath}"));
        }
    }
}

pub fn create_dir_link(target: &Path, link: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).map_err(|e| {
            format!(
                "심볼릭 링크 생성 실패 ({} -> {}): {e}",
                link.display(),
                target.display()
            )
        })
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return Ok(());
        }
        let out = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map_err(|e| format!("mklink /J 실행 실패: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "정션 생성 실패 ({} -> {}): {}",
                link.display(),
                target.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(())
    }
}

pub fn decode_hex_bytes(hex_raw: &str) -> Result<Vec<u8>, String> {
    let clean: String = hex_raw.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("hex 문자열 길이는 짝수여야 합니다".to_string());
    }
    let mut bytes = Vec::with_capacity(clean.len() / 2);
    for idx in (0..clean.len()).step_by(2) {
        let b = u8::from_str_radix(&clean[idx..idx + 2], 16)
            .map_err(|_| format!("유효하지 않은 hex 바이트: {}", &clean[idx..idx + 2]))?;
        bytes.push(b);
    }
    Ok(bytes)
}

pub fn copy_or_expand_setup_file(
    sandbox: &Sandbox,
    src: &Path,
    dst: &Path,
    repo_root: Option<&Path>,
    py_exe: Option<&Path>,
) -> Result<(), String> {
    let bytes =
        fs::read(src).map_err(|e| format!("setup 파일 읽기 실패 ({}): {e}", src.display()))?;
    if let Ok(text) = std::str::from_utf8(&bytes) {
        if text.contains("<HOME>")
            || text.contains("<REPO_ROOT>")
            || text.contains("<PYTHON>")
            || text.contains("{{NATIVE_HOME_JSON:")
            || text.contains("{{FILE_URI:")
            || text.contains("{{PROOF_KEY:")
        {
            let mut out = text.replace("<HOME>", &sandbox.home_forward());
            if let Some(root) = repo_root {
                let fwd = strip_verbatim_prefix(&root.to_string_lossy()).replace('\\', "/");
                out = out.replace("<REPO_ROOT>", &fwd);
            }
            if let Some(py) = py_exe {
                let fwd = strip_verbatim_prefix(&py.to_string_lossy()).replace('\\', "/");
                out = out.replace("<PYTHON>", &fwd);
            }
            out = expand_v6_setup_placeholders(&out, sandbox)?;
            return fs::write(dst, out.as_bytes()).map_err(|e| {
                format!(
                    "setup 템플릿 쓰기 실패 ({} -> {}): {e}",
                    src.display(),
                    dst.display()
                )
            });
        }
    }
    fs::write(dst, &bytes).map_err(|e| {
        format!(
            "setup 파일 쓰기 실패 ({} -> {}): {e}",
            src.display(),
            dst.display()
        )
    })
}

pub fn apply_hex_files(
    sandbox: &Sandbox,
    hex_files: &BTreeMap<String, String>,
) -> Result<(), String> {
    for (rel_str, hex_raw) in hex_files {
        let dst = sandbox.resolve_virtual_rel(Path::new(rel_str))?;
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "write_files_hex 부모 폴더 생성 실패 ({}): {e}",
                    parent.display()
                )
            })?;
        }
        let bytes = decode_hex_bytes(hex_raw)?;
        fs::write(&dst, bytes)
            .map_err(|e| format!("write_files_hex 쓰기 실패 ({}): {e}", dst.display()))?;
    }
    Ok(())
}

pub fn apply_post_commit_ops(
    repo: &Path,
    second_commit_files: &BTreeMap<String, String>,
    stage_after_commit: &BTreeMap<String, String>,
    write_after_commit: &BTreeMap<String, String>,
    write_after_commit_hex: &BTreeMap<String, String>,
) -> Result<(), String> {
    if !second_commit_files.is_empty() {
        write_rel_map(repo, second_commit_files)?;
        let mut add_args = vec!["add", "--"];
        let refs: Vec<&str> = second_commit_files.keys().map(String::as_str).collect();
        add_args.extend(refs);
        run_git_cmd(repo, &add_args)?;
        run_git_cmd(repo, &["commit", "-m", "second"])?;
    }
    if !stage_after_commit.is_empty() {
        write_rel_map(repo, stage_after_commit)?;
        let mut add_args = vec!["add", "--"];
        let refs: Vec<&str> = stage_after_commit.keys().map(String::as_str).collect();
        add_args.extend(refs);
        run_git_cmd(repo, &add_args)?;
    }
    write_rel_map(repo, write_after_commit)?;
    for (rel, hex_raw) in write_after_commit_hex {
        let dst = repo.join(rel);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| format!("git 작업 트리 폴더 생성 실패: {e}"))?;
        }
        let bytes = decode_hex_bytes(hex_raw)?;
        fs::write(&dst, bytes).map_err(|e| format!("git 작업 트리 hex 쓰기 실패: {e}"))?;
    }
    Ok(())
}

fn write_rel_map(base: &Path, files: &BTreeMap<String, String>) -> Result<(), String> {
    for (rel, content) in files {
        let dst = base.join(rel);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| format!("git 작업 트리 폴더 생성 실패: {e}"))?;
        }
        fs::write(&dst, content.as_bytes())
            .map_err(|e| format!("git 작업 트리 파일 쓰기 실패 ({}): {e}", dst.display()))?;
    }
    Ok(())
}
