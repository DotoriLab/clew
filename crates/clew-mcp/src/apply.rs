//! V6-04 공식 CLI(`claude mcp add-json` · `codex mcp add` / `remove`) 인자 조립 및
//! 등급 2 `Approval` 필수 적용 실행기 (`clew/core/mcp.py:build_apply_commands` · `apply_catalog` 대응).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clew_contracts::{AgentId, Approval};
use clew_kernel::settings_edit::py_json_dumps;
use clew_platform::{resolve_in_path, run_process, ProcessSpec};
use serde_json::{Map, Value};

pub use crate::apply_validate::{
    check_cli_server_name, check_placeholders, validate_apply_commands, validate_remove_commands,
};
use crate::catalog::{
    unwrap_servers_map, McpError, EXTERNAL_MCP_APPROVAL_TIER, MCP_REMOVE_APPROVAL_TIER,
};
use crate::render::{format_command_posix, format_command_windows};

pub const APPLY_AGENTS: &[AgentId] = &[AgentId::Claude, AgentId::Codex];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyResult {
    pub argv: Vec<String>,
    pub returncode: i32,
    pub stdout: String,
    pub stderr: String,
}

/// 외부 MCP 등록(`apply` · 설정 직접 등록)은 등급 2 사람 확인 `Approval`을 필수로 요구한다 (`PLAN_v2.md` 4.8절 · V6-04).
pub fn require_external_mcp_approval(approval: &Approval) -> Result<(), McpError> {
    if approval.tier() >= EXTERNAL_MCP_APPROVAL_TIER && approval.method().is_human_verified() {
        Ok(())
    } else {
        Err(McpError::InsufficientApproval {
            action: "등록",
            have: approval.tier().as_u8(),
            need: EXTERNAL_MCP_APPROVAL_TIER.as_u8(),
            method: approval.method().as_str(),
        })
    }
}

/// MCP 서버 제거(`remove` · 설정 제거)는 등급 1 이상의 사람 확인 `Approval`을 요구한다.
pub fn require_mcp_remove_approval(approval: &Approval) -> Result<(), McpError> {
    if approval.tier() >= MCP_REMOVE_APPROVAL_TIER && approval.method().is_human_verified() {
        Ok(())
    } else {
        Err(McpError::InsufficientApproval {
            action: "제거",
            have: approval.tier().as_u8(),
            need: MCP_REMOVE_APPROVAL_TIER.as_u8(),
            method: approval.method().as_str(),
        })
    }
}

fn resolve_target_apply_agents(agent: Option<AgentId>, warnings: &mut Vec<String>) -> Vec<AgentId> {
    match agent {
        None => APPLY_AGENTS.to_vec(),
        Some(a) if APPLY_AGENTS.contains(&a) => vec![a],
        Some(other) => {
            warnings.push(format!(
                "에이전트 '{}'는 공식 CLI 적용을 지원하지 않아 건너뛴다 (지원: claude, codex).",
                other.as_str()
            ));
            Vec::new()
        }
    }
}

pub fn build_remove_commands(
    catalog: &Map<String, Value>,
    agent: Option<AgentId>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Vec<String>>, McpError> {
    let servers = unwrap_servers_map(catalog);
    let mut commands = Vec::new();
    for target in resolve_target_apply_agents(agent, warnings) {
        for name in servers.keys() {
            check_cli_server_name(name)?;
            match target {
                AgentId::Claude => commands.push(vec![
                    "claude".into(),
                    "mcp".into(),
                    "remove".into(),
                    "--scope".into(),
                    "user".into(),
                    name.clone(),
                ]),
                AgentId::Codex => commands.push(vec![
                    "codex".into(),
                    "mcp".into(),
                    "remove".into(),
                    name.clone(),
                ]),
                AgentId::Antigravity => {}
            }
        }
    }
    Ok(commands)
}

pub fn build_apply_commands(
    catalog: &Map<String, Value>,
    agent: Option<AgentId>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Vec<String>>, McpError> {
    let servers = unwrap_servers_map(catalog);
    let mut commands = Vec::new();

    for target in resolve_target_apply_agents(agent, warnings) {
        for (name, spec_val) in servers {
            check_cli_server_name(name)?;
            let Some(spec) = spec_val.as_object() else {
                warnings.push(format!(
                    "서버 '{name}'({})의 정의가 객체가 아니어서 건너뛴다.",
                    target.as_str()
                ));
                continue;
            };
            check_placeholders(name, spec)?;
            let cmd_str = spec
                .get("command")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty());
            let url_str = spec
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty());

            match target {
                AgentId::Claude => {
                    if cmd_str.is_none() && url_str.is_none() {
                        warnings.push(format!(
                            "서버 '{name}'(claude)는 command/url이 없어 건너뛴다."
                        ));
                        continue;
                    }
                    commands.push(vec![
                        "claude".into(),
                        "mcp".into(),
                        "add-json".into(),
                        "--scope".into(),
                        "user".into(),
                        name.clone(),
                        py_json_dumps(spec_val),
                    ]);
                }
                AgentId::Codex => {
                    if let Some(cmd) = cmd_str {
                        let mut argv = vec![
                            "codex".into(),
                            "mcp".into(),
                            "add".into(),
                            name.clone(),
                            "--".into(),
                            cmd.to_string(),
                        ];
                        if let Some(args) = spec.get("args").and_then(Value::as_array) {
                            argv.extend(args.iter().filter_map(Value::as_str).map(str::to_owned));
                        }
                        commands.push(argv);
                        if spec
                            .get("env")
                            .and_then(Value::as_object)
                            .is_some_and(|m| !m.is_empty())
                        {
                            warnings.push(format!(
                                "codex '{name}': env는 공식 CLI 인자로 자동 전달하지 않는다 (config.toml의 env에 평문 비밀값이 저장될 수 있으므로 필요 시 env_vars 등으로 직접 설정한다)."
                            ));
                        }
                    } else if let Some(url) = url_str {
                        commands.push(vec![
                            "codex".into(),
                            "mcp".into(),
                            "add".into(),
                            name.clone(),
                            "--url".into(),
                            url.to_string(),
                        ]);
                        if spec
                            .get("headers")
                            .and_then(Value::as_object)
                            .is_some_and(|m| !m.is_empty())
                        {
                            warnings.push(format!(
                                "codex '{name}': headers는 공식 CLI 인자로 자동 전달하지 않는다 (필요 시 bearer_token_env_var · env_http_headers를 직접 설정한다)."
                            ));
                        }
                    } else {
                        warnings.push(format!(
                            "서버 '{name}'(codex)는 지원하지 않는 형태(command/url 없음)라 건너뛴다."
                        ));
                    }
                }
                AgentId::Antigravity => {}
            }
        }
    }
    Ok(commands)
}

fn execute_commands_with<R, F>(
    commands: &[Vec<String>],
    is_windows: bool,
    mut resolve_fn: R,
    mut run_fn: F,
) -> Vec<ApplyResult>
where
    R: FnMut(&str) -> Option<PathBuf>,
    F: FnMut(&Path, &[String]) -> Result<(i32, String, String), String>,
{
    let mut results = Vec::with_capacity(commands.len());
    for argv in commands {
        let Some(resolved) = resolve_fn(&argv[0]) else {
            results.push(ApplyResult {
                argv: argv.clone(),
                returncode: 1,
                stdout: String::new(),
                stderr: format!("실행 파일을 찾을 수 없다: {}", argv[0]),
            });
            continue;
        };
        let is_batch_shim = is_windows
            && resolved
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        if is_batch_shim {
            let manual = if is_windows {
                format_command_windows(argv)
            } else {
                format_command_posix(argv)
            };
            let fname = resolved
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            results.push(ApplyResult {
                argv: argv.clone(),
                returncode: 1,
                stdout: String::new(),
                stderr: format!(
                    "Windows 배치 shim({fname})은 cmd.exe 인자 인젝션 위험 때문에 직접 실행하지 않는다. 아래 명령을 직접 실행한다: {manual}"
                ),
            });
            continue;
        }
        match run_fn(&resolved, &argv[1..]) {
            Ok((code, stdout, stderr)) => results.push(ApplyResult {
                argv: argv.clone(),
                returncode: code,
                stdout,
                stderr,
            }),
            Err(err) => results.push(ApplyResult {
                argv: argv.clone(),
                returncode: 1,
                stdout: String::new(),
                stderr: err,
            }),
        }
    }
    results
}

fn run_platform_cli(
    exe: &Path,
    args: &[String],
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    let mut spec = ProcessSpec::new(exe.to_path_buf());
    spec.args = args.iter().map(OsString::from).collect();
    spec.timeout = timeout;
    let out = run_process(&spec).map_err(|e| e.to_string())?;
    Ok((
        out.exit_code.unwrap_or(1),
        out.stdout_utf8_lossy(),
        out.stderr_utf8_lossy(),
    ))
}

/// **등급 2 사람 확인 `Approval`** 및 공식 `mcp add`/`add-json` 인자 형태를 검증한 뒤 외부 MCP를 등록한다.
pub fn apply_catalog_approved(
    commands: &[Vec<String>],
    approval: &Approval,
    timeout: Duration,
) -> Result<Vec<ApplyResult>, McpError> {
    require_external_mcp_approval(approval)?;
    validate_apply_commands(commands)?;
    Ok(execute_commands_with(
        commands,
        cfg!(windows),
        resolve_in_path,
        |exe, args| run_platform_cli(exe, args, timeout),
    ))
}

pub fn apply_catalog_with_resolver<R, F>(
    commands: &[Vec<String>],
    approval: &Approval,
    is_windows: bool,
    resolve_fn: R,
    run_fn: F,
) -> Result<Vec<ApplyResult>, McpError>
where
    R: FnMut(&str) -> Option<PathBuf>,
    F: FnMut(&Path, &[String]) -> Result<(i32, String, String), String>,
{
    require_external_mcp_approval(approval)?;
    validate_apply_commands(commands)?;
    Ok(execute_commands_with(
        commands, is_windows, resolve_fn, run_fn,
    ))
}

/// 사람 확인 `Approval`(등급 1+) 및 공식 `mcp remove` 인자 형태만 검증·허용해 MCP 서버를 제거한다 ([중대 2B-1]).
pub fn remove_catalog_approved(
    commands: &[Vec<String>],
    approval: &Approval,
    timeout: Duration,
) -> Result<Vec<ApplyResult>, McpError> {
    require_mcp_remove_approval(approval)?;
    validate_remove_commands(commands)?;
    Ok(execute_commands_with(
        commands,
        cfg!(windows),
        resolve_in_path,
        |exe, args| run_platform_cli(exe, args, timeout),
    ))
}

pub fn remove_catalog_with_resolver<R, F>(
    commands: &[Vec<String>],
    approval: &Approval,
    is_windows: bool,
    resolve_fn: R,
    run_fn: F,
) -> Result<Vec<ApplyResult>, McpError>
where
    R: FnMut(&str) -> Option<PathBuf>,
    F: FnMut(&Path, &[String]) -> Result<(i32, String, String), String>,
{
    require_mcp_remove_approval(approval)?;
    validate_remove_commands(commands)?;
    Ok(execute_commands_with(
        commands, is_windows, resolve_fn, run_fn,
    ))
}
