use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_contracts::LayersSpec;
use serde::Deserialize;

use crate::layers::NO_IO_CRATES;

/// 크레이트의 진입 타겟(`lib` · `bin`) 소스 정보.
#[derive(Debug, Clone)]
pub struct TargetSource {
    pub rel_path: String,
    pub is_lib: bool,
    pub content: String,
}

/// `cargo` 출력과 소스 본문을 모아 순수 판정 함수에 넘기는 입력.
#[derive(Debug, Clone)]
pub struct LayersInput {
    pub workspace_metadata_json: String,
    pub tree_outputs: BTreeMap<String, String>,
    pub entry_sources: BTreeMap<String, Vec<TargetSource>>,
    pub clippy_configs: BTreeMap<String, Option<String>>,
    pub dot_clippy_crates: BTreeSet<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CargoMetadata {
    pub packages: Vec<MetadataPackage>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MetadataPackage {
    pub name: String,
    pub manifest_path: String,
    #[serde(default)]
    pub targets: Vec<MetadataTarget>,
    pub dependencies: Vec<MetadataDep>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MetadataTarget {
    pub kind: Vec<String>,
    pub src_path: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MetadataDep {
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
}

/// 금지 외부 의존(`deny_external`) 전 타겟 검사 여부에 따른 `cargo tree` 인자를 조립한다.
pub fn cargo_tree_args(manifest_path: &str, check_all_targets: bool) -> Vec<String> {
    let mut args = vec!["tree".to_string()];
    if check_all_targets {
        args.push("--target".to_string());
        args.push("all".to_string());
    }
    args.extend([
        "--all-features".to_string(),
        "-e".to_string(),
        "normal,build".to_string(),
        "--prefix".to_string(),
        "none".to_string(),
        "--locked".to_string(),
        "--manifest-path".to_string(),
        manifest_path.to_string(),
    ]);
    args
}

fn run_cargo(root: &Path, args: &[String]) -> Result<String, String> {
    let output = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo 실행 실패 ({args:?}): {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "cargo 명령 실패 ({}): {}",
            args.join(" "),
            stderr.trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|e| format!("cargo 출력 UTF-8 해석 실패 ({args:?}): {e}"))
}

fn display_rel_path(root: &Path, target_path: &Path) -> String {
    let shown = target_path.strip_prefix(root).unwrap_or(target_path);
    shown.to_string_lossy().replace('\\', "/")
}

pub fn collect_input(root: &Path, spec: &LayersSpec) -> Result<LayersInput, String> {
    let root_manifest = root.join("Cargo.toml");
    let root_manifest_str = root_manifest.to_string_lossy().into_owned();
    let meta_args = vec![
        "metadata".to_string(),
        "--format-version".to_string(),
        "1".to_string(),
        "--no-deps".to_string(),
        "--locked".to_string(),
        "--manifest-path".to_string(),
        root_manifest_str,
    ];
    let workspace_metadata_json = run_cargo(root, &meta_args)?;

    let meta: CargoMetadata = serde_json::from_str(&workspace_metadata_json)
        .map_err(|e| format!("cargo metadata JSON 해석 실패: {e}"))?;
    let workspace_names: BTreeSet<&str> = meta.packages.iter().map(|p| p.name.as_str()).collect();

    let mut entry_sources = BTreeMap::new();
    let mut clippy_configs = BTreeMap::new();
    let mut dot_clippy_crates = BTreeSet::new();

    for pkg in &meta.packages {
        let pkg_dir = Path::new(&pkg.manifest_path)
            .parent()
            .ok_or_else(|| format!("manifest_path 부모 폴더 없음: {}", pkg.manifest_path))?;

        let mut entries = Vec::new();
        let mut seen = BTreeSet::new();
        for target in &pkg.targets {
            let is_lib = target.kind.iter().any(|k| k == "lib");
            let is_bin = target.kind.iter().any(|k| k == "bin");
            if !is_lib && !is_bin {
                continue;
            }
            let src_path = Path::new(&target.src_path);
            let rel_path = display_rel_path(root, src_path);
            if !seen.insert((rel_path.clone(), is_lib)) {
                continue;
            }
            let content = fs::read_to_string(src_path)
                .map_err(|e| format!("{} 읽기 실패: {e}", src_path.display()))?;
            entries.push(TargetSource {
                rel_path,
                is_lib,
                content,
            });
        }
        entry_sources.insert(pkg.name.clone(), entries);

        if NO_IO_CRATES.contains(&pkg.name.as_str()) {
            if fs::symlink_metadata(pkg_dir.join(".clippy.toml")).is_ok() {
                dot_clippy_crates.insert(pkg.name.clone());
            }
            let clippy_path = pkg_dir.join("clippy.toml");
            let content = if clippy_path.is_file() {
                Some(
                    fs::read_to_string(&clippy_path)
                        .map_err(|e| format!("{} 읽기 실패: {e}", clippy_path.display()))?,
                )
            } else {
                None
            };
            clippy_configs.insert(pkg.name.clone(), content);
        }
    }

    let mut tree_outputs = BTreeMap::new();
    for (bin_name, bin_rule) in &spec.binaries {
        let manifest = root.join(&bin_rule.path).join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let manifest_str = manifest.to_string_lossy().into_owned();
        let is_ws = workspace_names.contains(bin_name.as_str());
        let check_all_targets = is_ws && !bin_rule.deny_external.is_empty();
        let args = cargo_tree_args(&manifest_str, check_all_targets);
        let tree_out = run_cargo(root, &args)?;
        tree_outputs.insert(bin_name.clone(), tree_out);
    }

    for tool_name in spec.tools.keys() {
        let manifest = root.join(tool_name).join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let manifest_str = manifest.to_string_lossy().into_owned();
        let is_ws = workspace_names.contains(tool_name.as_str());
        let args = cargo_tree_args(&manifest_str, is_ws);
        let tree_out = run_cargo(root, &args)?;
        tree_outputs.insert(tool_name.clone(), tree_out);
    }

    Ok(LayersInput {
        workspace_metadata_json,
        tree_outputs,
        entry_sources,
        clippy_configs,
        dot_clippy_crates,
    })
}

// 여러 worktree가 CARGO_TARGET_DIR을 공유할 때도 호출 위치의 워크스페이스를 검사하도록 실행 시점 cwd에서 찾는다.
pub fn workspace_root() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("현재 작업 폴더를 읽지 못함: {e}"))?;
    for dir in cwd.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() {
            let text = fs::read_to_string(&manifest)
                .map_err(|e| format!("{} 읽기 실패: {e}", manifest.display()))?;
            if text.lines().any(|line| line.trim() == "[workspace]") {
                return Ok(dir.to_path_buf());
            }
        }
    }
    Err(format!(
        "상위 폴더에서 [workspace] Cargo.toml을 찾을 수 없음: {}",
        cwd.display()
    ))
}
