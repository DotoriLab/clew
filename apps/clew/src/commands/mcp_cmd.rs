//! `clew mcp print|apply|remove <카탈로그>` 네이티브 핸들러 (V6-04 · 2B-7 감사 기록 · V6-08).

use std::io::Write;
use std::path::{Path, PathBuf};

use clew_consent::ConsentAction;
use clew_contracts::{AgentId, Approval};
use clew_mcp::{
    apply_catalog_approved, build_apply_commands, build_remove_commands, format_command,
    load_catalog, remove_catalog_approved, render_catalog_by_name, ApplyResult, McpError,
    APPLY_AGENTS, APPLY_TIMEOUT,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::{confirm_with_consent, ensure_tier2_approval_audited_at};
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew mcp [-h] {print,apply,remove} ...";
const TOP_PROG: &str = "clew mcp";

fn resolve_catalog_path(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// 2B-7: 등급 2 `Approval`을 검증하고 `approvals.jsonl`에 감사 기록이 반드시 존재하도록 강제한 뒤 공식 CLI 적용·제거를 실행한다.
pub(crate) fn execute_mcp_official_with_audit(
    home: &Path,
    is_apply: bool,
    commands: &[Vec<String>],
    approval: &Approval,
    audit_summary: &str,
) -> Result<Vec<ApplyResult>, String> {
    ensure_tier2_approval_audited_at(home, approval, audit_summary)?;
    if is_apply {
        apply_catalog_approved(commands, approval, APPLY_TIMEOUT).map_err(|e| e.to_string())
    } else {
        remove_catalog_approved(commands, approval, APPLY_TIMEOUT).map_err(|e| e.to_string())
    }
}

fn parse_mcp_subcommand<'a, WOut: Write, WErr: Write>(
    sub_args: &'a [String],
    sub_usage: &str,
    sub_prog: &str,
    allow_all_agents: bool,
    allow_dry_run: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(&'a str, Option<AgentId>, bool), i32> {
    let mut catalog: Option<&'a str> = None;
    let mut agent_opt: Option<AgentId> = None;
    let mut dry_run = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < sub_args.len() {
        let s = sub_args[idx].as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = writeln!(stdout, "usage: {sub_usage}");
                return Err(0);
            }
            if allow_dry_run && s == "--dry-run" {
                dry_run = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(sub_args, idx, "--agent") {
                Ok(Some((val, consumed))) => {
                    let valid = AgentId::parse(val)
                        .filter(|a| allow_all_agents || APPLY_AGENTS.contains(a));
                    let Some(parsed) = valid else {
                        let choices = if allow_all_agents {
                            "claude, codex, antigravity"
                        } else {
                            "claude, codex"
                        };
                        return Err(write_argparse_error(
                            stderr,
                            sub_usage,
                            sub_prog,
                            &format!(
                                "argument --agent: invalid choice: '{val}' (choose from {choices})"
                            ),
                        ));
                    };
                    agent_opt = Some(parsed);
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return Err(write_argparse_error(
                        stderr,
                        sub_usage,
                        sub_prog,
                        "argument --agent: expected one argument",
                    ));
                }
                Ok(None) => {}
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                idx += 1;
                continue;
            }
        }
        if catalog.is_none() {
            catalog = Some(s);
        } else {
            unrecognized.push(s);
        }
        idx += 1;
    }

    let Some(cat) = catalog else {
        return Err(write_argparse_error(
            stderr,
            sub_usage,
            sub_prog,
            "the following arguments are required: catalog",
        ));
    };
    if !unrecognized.is_empty() {
        return Err(write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        ));
    }
    Ok((cat, agent_opt, dry_run))
}

fn run_mcp_print<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew mcp print [-h] [--agent {claude,codex,antigravity}] catalog";
    const SUB_PROG: &str = "clew mcp print";

    let (raw_cat, agent_opt, _) =
        match parse_mcp_subcommand(sub_args, SUB_USAGE, SUB_PROG, true, false, stdout, stderr) {
            Ok(t) => t,
            Err(code) => return code,
        };

    let cat_path = resolve_catalog_path(&ctx.cwd, raw_cat);
    let servers = match load_catalog(&cat_path, true) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "mcp print 실패: {err}");
            return 1;
        }
    };
    match render_catalog_by_name(&servers, agent_opt.map(AgentId::as_str)) {
        Ok(rendered) => {
            let _ = writeln!(stdout, "{rendered}");
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "mcp print 실패: {err}");
            1
        }
    }
}

fn run_mcp_apply_or_remove<WOut: Write, WErr: Write>(
    is_apply: bool,
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let (action_label, sub_usage, sub_prog, title) = if is_apply {
        (
            "apply",
            "clew mcp apply [-h] [--agent {claude,codex}] [--dry-run] catalog",
            "clew mcp apply",
            "clew MCP 공식 CLI 적용",
        )
    } else {
        (
            "remove",
            "clew mcp remove [-h] [--agent {claude,codex}] [--dry-run] catalog",
            "clew mcp remove",
            "clew MCP 공식 CLI 제거",
        )
    };

    let (raw_cat, agent_opt, dry_run) =
        match parse_mcp_subcommand(sub_args, sub_usage, sub_prog, false, true, stdout, stderr) {
            Ok(t) => t,
            Err(code) => return code,
        };

    let cat_path = resolve_catalog_path(&ctx.cwd, raw_cat);
    let servers = match load_catalog(&cat_path, is_apply) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "mcp {action_label} 실패: {err}");
            return 1;
        }
    };

    let mut warnings = Vec::new();
    let commands_res: Result<Vec<Vec<String>>, McpError> = if is_apply {
        build_apply_commands(&servers, agent_opt, &mut warnings)
    } else {
        build_remove_commands(&servers, agent_opt, &mut warnings)
    };
    let commands = match commands_res {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(stderr, "mcp {action_label} 실패: {err}");
            return 1;
        }
    };

    let _ = writeln!(stdout, "실행할 공식 CLI 명령:");
    for argv in &commands {
        let _ = writeln!(stdout, "  - {}", format_command(argv));
    }
    for w in &warnings {
        let _ = writeln!(stdout, "경고: {w}");
    }
    if commands.is_empty() {
        let _ = writeln!(stdout, "실행할 명령이 없다.");
        return 0;
    }
    if dry_run {
        return 0;
    }

    let mut body_lines = vec![
        format!("카탈로그: {raw_cat}"),
        String::new(),
        "실행할 명령:".to_string(),
    ];
    for argv in &commands {
        body_lines.push(format!("- {}", format_command(argv)));
    }
    if !warnings.is_empty() {
        body_lines.push(String::new());
        for w in &warnings {
            body_lines.push(format!("경고: {w}"));
        }
    }
    let body = body_lines.join("\n");

    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::ExternalMcpRegister,
        false,
        title,
        &body,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 실행한 명령이 없다.");
        return 1;
    };

    let results =
        match execute_mcp_official_with_audit(&ctx.home, is_apply, &commands, &approval, &body) {
            Ok(r) => r,
            Err(err) => {
                let _ = writeln!(stderr, "mcp {action_label} 실패: {err}");
                return 1;
            }
        };

    let mut failed = 0usize;
    for res in results {
        let cmd_text = format_command(&res.argv);
        if res.returncode == 0 {
            let _ = writeln!(stdout, "성공: {cmd_text}");
        } else {
            failed += 1;
            let trimmed = res.stderr.trim();
            let detail = if trimmed.is_empty() {
                String::new()
            } else {
                format!(" ({trimmed})")
            };
            let _ = writeln!(stderr, "실패({}): {cmd_text}{detail}", res.returncode);
        }
    }
    if failed == 0 {
        0
    } else {
        1
    }
}

pub fn run_mcp<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let Some(first) = args.first().map(String::as_str) else {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        );
    };
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{print,apply,remove}}\n    print               .mcp.json 카탈로그를 검사해 에이전트별 설정 조각을 출력한다 (파일 쓰기 없음)\n    apply               .mcp.json 카탈로그를 검사해 공식 CLI(claude/codex)로 적용한다 (사람 승인 필요)\n    remove              카탈로그의 서버 이름을 공식 CLI(claude/codex)로 제거한다 (apply의 원복, 사람 승인 필요)\n\noptions:\n  -h, --help            show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "print" => run_mcp_print(&args[1..], ctx, stdout, stderr),
        "apply" => run_mcp_apply_or_remove(true, &args[1..], ctx, stdout, stderr),
        "remove" => run_mcp_apply_or_remove(false, &args[1..], ctx, stdout, stderr),
        other if other.starts_with('-') => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        ),
        other => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!(
                "argument action: invalid choice: '{other}' (choose from print, apply, remove)"
            ),
        ),
    }
}
