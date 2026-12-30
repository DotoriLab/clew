//! V6-04 3대 에이전트 MCP 설정 다중 대상 2단계 일괄 원자 쓰기(쓰기 직전 원본 불변 CAS 확인 + 실패 시 롤백):
//! - `register_external_mcp_at`: JSON 최상위 키·순서 및 `toml_edit` 문서 트리(인라인 표·점 표기 포함) 병합 + BOM/CRLF 보존
//! - `unregister_mcp_servers_at` · `rewrite_clew_sh_registrations_at`: 스팬 단위 바이트 보존(`toml_edit` 인라인/점 표기 지원)

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use clew_contracts::{AgentId, Approval};
use clew_kernel::atomic::{
    check_writable, is_link, restore_encoding, strip_bom, write_atomic_bytes,
};
use clew_kernel::settings_edit::{
    plan_json_mcp_command, plan_remove_json_mcp_server, plan_toml_mcp_command,
};
use serde_json::{json, Map, Value};

use crate::apply::{
    check_cli_server_name, check_placeholders, require_external_mcp_approval,
    require_mcp_remove_approval,
};
use crate::catalog::{unwrap_servers_map, validate_server_spec, McpError, CLEW_SH_SERVER_NAME};
use crate::config_read::{
    antigravity_mcp_config_file_at, antigravity_settings_file_at, claude_mcp_config_file_at,
    clew_sh_bin_path_at, codex_mcp_config_file_at, ensure_config_path_not_linked,
    mcp_config_file_at,
};
use crate::config_toml::{plan_remove_codex_toml_servers, plan_upsert_codex_toml};
use crate::secret_check::{find_secrets, inspect_plaintext_header_warnings};

static PLAN_PROBE_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) struct PlannedConfigWrite {
    pub path: PathBuf,
    pub original: Option<Vec<u8>>,
    pub planned: Vec<u8>,
}

pub(crate) fn read_optional_bytes(path: &Path) -> Result<Option<Vec<u8>>, McpError> {
    if is_link(path) {
        return Err(McpError::LinkedPath(path.to_path_buf()));
    }
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(McpError::ConfigWrite {
            path: path.to_path_buf(),
            detail: e.to_string(),
        }),
    }
}

fn verify_unchanged_and_writable(plan: &PlannedConfigWrite) -> Result<(), McpError> {
    check_writable(&plan.path).map_err(|e| McpError::ConfigWrite {
        path: plan.path.clone(),
        detail: e.to_string(),
    })?;
    let current = read_optional_bytes(&plan.path)?;
    if current != plan.original {
        return Err(McpError::ConfigWrite {
            path: plan.path.clone(),
            detail: "읽은 뒤에 설정 파일이 바뀌어 쓰기를 중단했다".to_string(),
        });
    }
    Ok(())
}

fn rollback_committed(committed: &[&PlannedConfigWrite]) {
    for prev in committed.iter().rev() {
        match &prev.original {
            Some(orig) => {
                let _ = write_atomic_bytes(&prev.path, orig, false);
            }
            None => {
                let _ = fs::remove_file(&prev.path);
            }
        }
    }
}

/// 모든 대상 파일의 쓰기 가능·원본 불변(CAS) 여부를 먼저 확인한 뒤 일괄 원자 교체하며, 중간 실패 시 이전 상태로 되돌린다.
pub(crate) fn commit_planned_writes(
    plans: &[PlannedConfigWrite],
) -> Result<Vec<PathBuf>, McpError> {
    for plan in plans {
        verify_unchanged_and_writable(plan)?;
    }
    let mut committed: Vec<&PlannedConfigWrite> = Vec::with_capacity(plans.len());
    for plan in plans {
        if let Err(err) = verify_unchanged_and_writable(plan) {
            rollback_committed(&committed);
            return Err(err);
        }
        if let Err(e) = write_atomic_bytes(&plan.path, &plan.planned, false) {
            rollback_committed(&committed);
            return Err(McpError::ConfigWrite {
                path: plan.path.clone(),
                detail: e.to_string(),
            });
        }
        committed.push(plan);
    }
    Ok(plans.iter().map(|p| p.path.clone()).collect())
}

pub fn rewrite_antigravity_clew_sh_at(
    home: &Path,
    path_override: Option<&Path>,
    command_override: Option<&str>,
) -> Result<bool, McpError> {
    let default_path = antigravity_mcp_config_file_at(home);
    let target_file = path_override.unwrap_or(&default_path);
    if is_link(target_file) || !target_file.is_file() {
        return Ok(false);
    }
    let original = read_optional_bytes(target_file)?;
    let default_cmd = clew_sh_bin_path_at(home);
    let new_cmd = command_override
        .map(str::to_owned)
        .unwrap_or_else(|| default_cmd.to_string_lossy().into_owned());
    let Some(planned) =
        plan_json_mcp_command(target_file, CLEW_SH_SERVER_NAME, &new_cmd).map_err(|e| {
            McpError::ConfigWrite {
                path: target_file.to_path_buf(),
                detail: e.to_string(),
            }
        })?
    else {
        return Ok(false);
    };
    let plan = PlannedConfigWrite {
        path: target_file.to_path_buf(),
        original,
        planned,
    };
    commit_planned_writes(&[plan]).map(|w| !w.is_empty())
}

/// 3대 에이전트 설정에 이미 등록된 `clew-sh` MCP 서버 실행 경로를 스팬 단위 바이트 보존 일괄 원자 쓰기로 전환한다.
pub fn rewrite_clew_sh_registrations_at(
    home: &Path,
    command_override: Option<&str>,
) -> Result<Vec<PathBuf>, McpError> {
    let default_cmd = clew_sh_bin_path_at(home);
    let new_cmd = command_override
        .map(str::to_owned)
        .unwrap_or_else(|| default_cmd.to_string_lossy().into_owned());
    let mut plans = Vec::new();

    for json_path in [
        antigravity_mcp_config_file_at(home),
        antigravity_settings_file_at(home),
        claude_mcp_config_file_at(home),
    ] {
        if is_link(&json_path) || !json_path.is_file() {
            continue;
        }
        let original = read_optional_bytes(&json_path)?;
        if let Some(planned) = plan_json_mcp_command(&json_path, CLEW_SH_SERVER_NAME, &new_cmd)
            .map_err(|e| McpError::ConfigWrite {
                path: json_path.clone(),
                detail: e.to_string(),
            })?
        {
            plans.push(PlannedConfigWrite {
                path: json_path,
                original,
                planned,
            });
        }
    }

    let toml_path = codex_mcp_config_file_at(home);
    if !is_link(&toml_path) && toml_path.is_file() {
        let original = read_optional_bytes(&toml_path)?;
        if let Some(planned) = plan_toml_mcp_command(&toml_path, CLEW_SH_SERVER_NAME, &new_cmd)
            .map_err(|e| McpError::ConfigWrite {
                path: toml_path.clone(),
                detail: e.to_string(),
            })?
        {
            plans.push(PlannedConfigWrite {
                path: toml_path,
                original,
                planned,
            });
        }
    }
    commit_planned_writes(&plans)
}

fn plan_upsert_json_mcp(
    path: &Path,
    servers: &Map<String, Value>,
) -> Result<PlannedConfigWrite, McpError> {
    check_writable(path).map_err(|e| McpError::ConfigWrite {
        path: path.to_path_buf(),
        detail: e.to_string(),
    })?;
    let original = read_optional_bytes(path)?;
    let (like, mut root) = match &original {
        Some(bytes) => {
            let raw = std::str::from_utf8(bytes).map_err(|e| McpError::ConfigWrite {
                path: path.to_path_buf(),
                detail: e.to_string(),
            })?;
            let val: Value =
                serde_json::from_str(strip_bom(raw)).map_err(|e| McpError::ConfigWrite {
                    path: path.to_path_buf(),
                    detail: e.to_string(),
                })?;
            let Some(obj) = val.as_object().cloned() else {
                return Err(McpError::ConfigWrite {
                    path: path.to_path_buf(),
                    detail: "최상위 JSON이 객체가 아니다".to_string(),
                });
            };
            (raw.to_string(), obj)
        }
        None => (String::new(), Map::new()),
    };

    let entry = root
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(mcp_obj) = entry.as_object_mut() else {
        return Err(McpError::ConfigWrite {
            path: path.to_path_buf(),
            detail: "'mcpServers' 필드가 객체가 아니다".to_string(),
        });
    };
    for (k, v) in servers {
        mcp_obj.insert(k.clone(), v.clone());
    }
    let rendered = format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
    );
    let encoded = if like.is_empty() {
        rendered
    } else {
        restore_encoding(rendered, &like)
    };
    Ok(PlannedConfigWrite {
        path: path.to_path_buf(),
        original,
        planned: encoded.into_bytes(),
    })
}

/// **등급 2 사람 확인 `Approval`** 검증 후 모든 대상 에이전트의 새 설정을 먼저 계산·검증하고 일괄 원자 쓰기로 등록한다 ([중대 2B-3]).
pub fn register_external_mcp_at(
    home: &Path,
    catalog: &Map<String, Value>,
    agents: &[AgentId],
    approval: &Approval,
    warnings: &mut Vec<String>,
) -> Result<Vec<PathBuf>, McpError> {
    require_external_mcp_approval(approval)?;
    let servers = unwrap_servers_map(catalog);
    if servers.is_empty() {
        return Err(McpError::Schema(
            "'mcpServers'는 서버가 1개 이상 들어 있는 JSON 객체여야 한다.".to_string(),
        ));
    }
    let mut validated = Map::new();
    for (name, spec_val) in servers {
        check_cli_server_name(name)?;
        let checked = validate_server_spec(name, spec_val)?;
        check_placeholders(name, &checked)?;
        validated.insert(name.clone(), Value::Object(checked));
    }
    let wrapped = json!({ "mcpServers": validated });
    let pretty = serde_json::to_string_pretty(&wrapped).unwrap_or_default();
    let secret_hits = find_secrets(&pretty, Some(&wrapped));
    if !secret_hits.is_empty() {
        return Err(McpError::SecretDetected(secret_hits));
    }

    let mut targets = Vec::new();
    for &agent in agents {
        let cfg = mcp_config_file_at(home, agent);
        ensure_config_path_not_linked(home, &cfg)?;
        if !targets.iter().any(|(_, p)| p == &cfg) {
            targets.push((agent, cfg));
        }
    }

    let mut plans = Vec::with_capacity(targets.len());
    for (agent, cfg) in &targets {
        let plan = match agent {
            AgentId::Claude | AgentId::Antigravity => plan_upsert_json_mcp(cfg, &validated)?,
            AgentId::Codex => plan_upsert_codex_toml(cfg, &validated)?,
        };
        plans.push(plan);
    }

    warnings.extend(inspect_plaintext_header_warnings(&validated));
    commit_planned_writes(&plans)
}

fn plan_remove_servers_from_file(
    agent: AgentId,
    cfg: &Path,
    server_names: &[String],
) -> Result<Option<PlannedConfigWrite>, McpError> {
    check_writable(cfg).map_err(|e| McpError::ConfigWrite {
        path: cfg.to_path_buf(),
        detail: e.to_string(),
    })?;
    let Some(original) = read_optional_bytes(cfg)? else {
        return Ok(None);
    };
    let _ = std::str::from_utf8(&original).map_err(|e| McpError::ConfigWrite {
        path: cfg.to_path_buf(),
        detail: e.to_string(),
    })?;

    match agent {
        AgentId::Claude | AgentId::Antigravity => {
            let seq = PLAN_PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
            let probe = std::env::temp_dir()
                .join(format!("clew-mcp-plan-{}-{seq}.json", std::process::id()));
            fs::write(&probe, &original).map_err(|e| McpError::ConfigWrite {
                path: cfg.to_path_buf(),
                detail: e.to_string(),
            })?;
            let mut current_bytes = original.clone();
            let mut changed = false;
            let res = (|| -> Result<(), McpError> {
                for name in server_names {
                    if let Some(next) = plan_remove_json_mcp_server(&probe, name).map_err(|e| {
                        McpError::ConfigWrite {
                            path: cfg.to_path_buf(),
                            detail: e.to_string(),
                        }
                    })? {
                        current_bytes = next;
                        changed = true;
                        fs::write(&probe, &current_bytes).map_err(|e| McpError::ConfigWrite {
                            path: cfg.to_path_buf(),
                            detail: e.to_string(),
                        })?;
                    }
                }
                Ok(())
            })();
            let _ = fs::remove_file(&probe);
            res?;
            if !changed {
                Ok(None)
            } else {
                Ok(Some(PlannedConfigWrite {
                    path: cfg.to_path_buf(),
                    original: Some(original),
                    planned: current_bytes,
                }))
            }
        }
        AgentId::Codex => plan_remove_codex_toml_servers(cfg, original, server_names),
    }
}

/// 사람 확인 `Approval` 검증 후 모든 대상 에이전트의 제거 결과를 먼저 계산·검증하고 일괄 원자 쓰기로 제거한다.
pub fn unregister_mcp_servers_at(
    home: &Path,
    server_names: &[String],
    agents: &[AgentId],
    approval: &Approval,
) -> Result<Vec<PathBuf>, McpError> {
    require_mcp_remove_approval(approval)?;
    for name in server_names {
        check_cli_server_name(name)?;
    }
    let mut targets = Vec::new();
    for &agent in agents {
        let cfg = mcp_config_file_at(home, agent);
        ensure_config_path_not_linked(home, &cfg)?;
        if cfg.is_file() && !targets.iter().any(|(_, p)| p == &cfg) {
            targets.push((agent, cfg));
        }
    }
    let mut plans = Vec::new();
    for (agent, cfg) in targets {
        if let Some(plan) = plan_remove_servers_from_file(agent, &cfg, server_names)? {
            plans.push(plan);
        }
    }
    commit_planned_writes(&plans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cas_detects_concurrent_edit_and_rollback_restores_previous_bytes() {
        let dir = std::env::temp_dir().join(format!("clew-mcp-cas-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("a.json");
        let f2 = dir.join("b.json");
        fs::write(&f1, b"{\"v\":1}\n").unwrap();
        fs::write(&f2, b"{\"v\":1}\n").unwrap();

        let p1 = PlannedConfigWrite {
            path: f1.clone(),
            original: Some(b"{\"v\":1}\n".to_vec()),
            planned: b"{\"v\":2}\n".to_vec(),
        };
        let p2 = PlannedConfigWrite {
            path: f2.clone(),
            original: Some(b"{\"v\":1}\n".to_vec()),
            planned: b"{\"v\":2}\n".to_vec(),
        };
        fs::write(&f2, b"{\"v\":99}\n").unwrap();
        let err = commit_planned_writes(&[p1, p2]).unwrap_err();
        assert!(err.to_string().contains("바뀌어"));
        assert_eq!(fs::read(&f1).unwrap(), b"{\"v\":1}\n");

        let f3 = dir.join("created.json");
        fs::write(&f1, b"{\"v\":2}\n").unwrap();
        fs::write(&f3, b"{\"new\":true}\n").unwrap();
        let r1 = PlannedConfigWrite {
            path: f1.clone(),
            original: Some(b"{\"v\":1}\n".to_vec()),
            planned: b"{\"v\":2}\n".to_vec(),
        };
        let r3 = PlannedConfigWrite {
            path: f3.clone(),
            original: None,
            planned: b"{\"new\":true}\n".to_vec(),
        };
        rollback_committed(&[&r1, &r3]);
        assert_eq!(fs::read(&f1).unwrap(), b"{\"v\":1}\n");
        assert!(!f3.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
