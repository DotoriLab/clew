//! `clew project list|show|add|remove|path` 네이티브 핸들러 (V6-06 · 2C-3 감사 기록 · V6-08).

use std::io::Write;
use std::path::{Path, PathBuf};

use clew_agents::{
    add_rule_at, format_list_output, list_rule_statuses_at, prepare_add_rule_at,
    prepare_remove_rule_at, project_rules_dir_at, read_rule_at, remove_rule_at, AddRulePreview,
    RemoveRulePreview,
};
use clew_consent::{ApprovalTier, AssumeYesPolicy};
use clew_contracts::Approval;

use crate::cli::CliContext;
use crate::commands::consent_flow::{confirm_with_tier_action, ensure_tier2_approval_audited_at};
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew project [-h] {list,show,add,remove,path} ...";
const TOP_PROG: &str = "clew project";

fn resolve_target_cwd(base_cwd: &Path, raw_opt: Option<&str>) -> PathBuf {
    match raw_opt {
        None => base_cwd.to_path_buf(),
        Some(raw) => {
            let p = Path::new(raw);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                base_cwd.join(p)
            }
        }
    }
}

/// 2C-3: 등급 2 `Approval`을 검증하고 `approvals.jsonl`에 감사 기록을 반드시 남긴 뒤 프로젝트 규칙을 저장한다.
pub(crate) fn apply_project_add_with_audit(
    home: &Path,
    local_root: &Path,
    target_cwd: &Path,
    prep: &AddRulePreview,
    approval: &Approval,
) -> Result<PathBuf, String> {
    ensure_tier2_approval_audited_at(home, approval, &prep.preview_text)?;
    add_rule_at(
        local_root,
        target_cwd,
        &prep.slug,
        &prep.normalized_body,
        approval,
    )
    .map_err(|e| e.to_string())
}

/// 2C-3: 등급 2 `Approval`을 검증하고 `approvals.jsonl`에 감사 기록을 반드시 남긴 뒤 프로젝트 규칙을 삭제한다.
pub(crate) fn apply_project_remove_with_audit(
    home: &Path,
    local_root: &Path,
    target_cwd: &Path,
    prep: &RemoveRulePreview,
    approval: &Approval,
) -> Result<PathBuf, String> {
    ensure_tier2_approval_audited_at(home, approval, &prep.preview_text)?;
    remove_rule_at(local_root, target_cwd, &prep.slug, approval).map_err(|e| e.to_string())
}

fn parse_project_args<'a, WOut: Write, WErr: Write>(
    sub_args: &'a [String],
    sub_usage: &str,
    sub_prog: &str,
    required_pos: &[&str],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<(Vec<&'a str>, Option<String>), i32> {
    let mut positionals: Vec<&'a str> = Vec::new();
    let mut cwd_opt: Option<String> = None;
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
            match match_opt_with_value(sub_args, idx, "--cwd") {
                Ok(Some((val, consumed))) => {
                    cwd_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return Err(write_argparse_error(
                        stderr,
                        sub_usage,
                        sub_prog,
                        "argument --cwd: expected one argument",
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
        if positionals.len() < required_pos.len() {
            positionals.push(s);
        } else {
            unrecognized.push(s);
        }
        idx += 1;
    }

    if positionals.len() < required_pos.len() {
        let missing = required_pos[positionals.len()..].join(", ");
        return Err(write_argparse_error(
            stderr,
            sub_usage,
            sub_prog,
            &format!("the following arguments are required: {missing}"),
        ));
    }
    if !unrecognized.is_empty() {
        return Err(write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        ));
    }
    Ok((positionals, cwd_opt))
}

pub fn run_project<WOut: Write, WErr: Write>(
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
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{list,show,add,remove,path}}\n    list                현재 프로젝트의 모듈형 규칙 목록을 출력한다\n    show                지정한 프로젝트 규칙 본문을 출력한다\n    add                 프로젝트 규칙을 미리보기 · 사람 승인 후 저장한다\n    remove              프로젝트 규칙을 사람 승인 후 삭제한다\n    path                현재 프로젝트의 격리 규칙 폴더 경로를 출력한다\n\noptions:\n  -h, --help            show this help message and exit\n"
        );
        return 0;
    }

    let sub_args = &args[1..];
    match first {
        "list" => {
            let (_, cwd_opt) = match parse_project_args(
                sub_args,
                "clew project list [-h] [--cwd 폴더]",
                "clew project list",
                &[],
                stdout,
                stderr,
            ) {
                Ok(t) => t,
                Err(code) => return code,
            };
            let target_cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
            match list_rule_statuses_at(&ctx.local_root, &target_cwd) {
                Ok(statuses) => {
                    let _ = write!(stdout, "{}", format_list_output(&statuses));
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "project list 실패: {err}");
                    1
                }
            }
        }
        "show" => {
            let (pos, cwd_opt) = match parse_project_args(
                sub_args,
                "clew project show [-h] [--cwd 폴더] name",
                "clew project show",
                &["name"],
                stdout,
                stderr,
            ) {
                Ok(t) => t,
                Err(code) => return code,
            };
            let target_cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
            match read_rule_at(&ctx.local_root, &target_cwd, pos[0]) {
                Ok(content) => {
                    if content.ends_with('\n') {
                        let _ = write!(stdout, "{content}");
                    } else {
                        let _ = writeln!(stdout, "{content}");
                    }
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "project show 실패: {err}");
                    1
                }
            }
        }
        "path" => {
            let (_, cwd_opt) = match parse_project_args(
                sub_args,
                "clew project path [-h] [--cwd 폴더]",
                "clew project path",
                &[],
                stdout,
                stderr,
            ) {
                Ok(t) => t,
                Err(code) => return code,
            };
            let target_cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
            match project_rules_dir_at(&ctx.local_root, &target_cwd) {
                Ok(dir) => {
                    let _ = writeln!(stdout, "{}", dir.display());
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "project path 실패: {err}");
                    1
                }
            }
        }
        "add" => {
            let (pos, cwd_opt) = match parse_project_args(
                sub_args,
                "clew project add [-h] [--cwd 폴더] name text",
                "clew project add",
                &["name", "text"],
                stdout,
                stderr,
            ) {
                Ok(t) => t,
                Err(code) => return code,
            };
            let target_cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
            let prep =
                match prepare_add_rule_at(&ctx.local_root, &target_cwd, pos[0], pos[1]) {
                    Ok(p) => p,
                    Err(err) => {
                        let _ = writeln!(stderr, "project add 실패: {err}");
                        return 1;
                    }
                };
            let _ = writeln!(stdout, "아래 프로젝트 규칙을 저장한다.");
            let _ = writeln!(stdout, "{}", prep.preview_text);
            let Some(approval) = confirm_with_tier_action(
                ctx,
                ApprovalTier::Tier2,
                "project_approve",
                AssumeYesPolicy::Forbidden,
                false,
                "clew 프로젝트 규칙 추가",
                &prep.preview_text,
                vec![ctx.home.join(".clew"), prep.target.clone()],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            match apply_project_add_with_audit(
                &ctx.home,
                &ctx.local_root,
                &target_cwd,
                &prep,
                &approval,
            ) {
                Ok(saved) => {
                    let _ = writeln!(stdout, "저장했다: {}", saved.display());
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "project add 실패: {err}");
                    1
                }
            }
        }
        "remove" => {
            let (pos, cwd_opt) = match parse_project_args(
                sub_args,
                "clew project remove [-h] [--cwd 폴더] name",
                "clew project remove",
                &["name"],
                stdout,
                stderr,
            ) {
                Ok(t) => t,
                Err(code) => return code,
            };
            let target_cwd = resolve_target_cwd(&ctx.cwd, cwd_opt.as_deref());
            let prep = match prepare_remove_rule_at(&ctx.local_root, &target_cwd, pos[0]) {
                Ok(p) => p,
                Err(err) => {
                    let _ = writeln!(stderr, "project remove 실패: {err}");
                    return 1;
                }
            };
            let _ = writeln!(stdout, "아래 프로젝트 규칙을 삭제한다.");
            let _ = writeln!(stdout, "{}", prep.preview_text);
            let Some(approval) = confirm_with_tier_action(
                ctx,
                ApprovalTier::Tier2,
                "project_approve",
                AssumeYesPolicy::Forbidden,
                false,
                "clew 프로젝트 규칙 삭제",
                &prep.preview_text,
                vec![ctx.home.join(".clew"), prep.target.clone()],
                stdout,
                stderr,
            ) else {
                let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
                return 1;
            };
            match apply_project_remove_with_audit(
                &ctx.home,
                &ctx.local_root,
                &target_cwd,
                &prep,
                &approval,
            ) {
                Ok(removed) => {
                    let _ = writeln!(stdout, "삭제했다: {}", removed.display());
                    0
                }
                Err(err) => {
                    let _ = writeln!(stderr, "project remove 실패: {err}");
                    1
                }
            }
        }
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
                "argument action: invalid choice: '{other}' (choose from list, show, add, remove, path)"
            ),
        ),
    }
}
