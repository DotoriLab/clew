//! `clew init` CLI 인자(`argparse` 호환) 파서 분리 모듈.

use std::io::Write;

use clew_contracts::AgentId;

use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

pub const USAGE_INIT: &str = "clew init [-h] [--yes] [--orca] [--orca-vault 경로]\n                 [--main-agent {claude,codex,antigravity}] [--role 역할=값]\n                 [--with 이름,…] [--without 이름,…] [--allow-write 경로]";
pub const PROG_INIT: &str = "clew init";

#[derive(Debug, Default)]
pub struct ParsedInitArgs {
    pub assume_yes: bool,
    pub orca_flag: bool,
    pub orca_vault: Option<String>,
    pub main_agent: Option<AgentId>,
    pub role_raws: Vec<String>,
    pub with_extras: Vec<String>,
    pub without_extras: Vec<String>,
    pub raw_allow_writes: Vec<String>,
}

fn split_extra_names(text: &str) -> Vec<String> {
    text.replace(',', " ")
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn parse_init_args<WOut: Write, WErr: Write>(
    args: &[String],
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> Result<ParsedInitArgs, i32> {
    let mut parsed = ParsedInitArgs::default();
    let mut unrecognized: Vec<String> = Vec::new();
    let mut idx = 0usize;

    while idx < args.len() {
        let cur = args[idx].as_str();
        if is_help_token(cur) {
            let _ = write!(
                stdout,
                "usage: {USAGE_INIT}\n\noptions:\n  -h, --help            show this help message and exit\n  --yes                 묻지 않고 진행한다\n  --orca                profile.json에 orca 키를 켠다\n  --orca-vault 경로      Orca 볼트 폴더. `--orca`를 포함한다\n  --main-agent {{claude,codex,antigravity}}\n                        멀티 에이전트 메인 에이전트\n  --role 역할=값         orca.roles의 특정 역할을 덮어쓴다\n  --with 이름,…          선택 기능을 켠다\n  --without 이름,…       선택 기능을 끈다 (등급 2)\n  --allow-write 경로     clew-sh 쓰기 울타리 허용 경로를 추가한다 (등급 2)\n"
            );
            return Err(0);
        }
        if cur == "--yes" {
            parsed.assume_yes = true;
            idx += 1;
            continue;
        }
        if cur == "--orca" {
            parsed.orca_flag = true;
            idx += 1;
            continue;
        }
        match match_opt_with_value(args, idx, "--orca-vault") {
            Ok(Some((val, next))) => {
                parsed.orca_vault = Some(val.to_string());
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --orca-vault: expected one argument",
                ));
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--main-agent") {
            Ok(Some((val, next))) => {
                let Some(agent) = AgentId::parse(val) else {
                    return Err(write_argparse_error(
                        stderr,
                        USAGE_INIT,
                        PROG_INIT,
                        &format!(
                            "argument --main-agent: invalid choice: '{val}' (choose from 'claude', 'codex', 'antigravity')"
                        ),
                    ));
                };
                parsed.main_agent = Some(agent);
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --main-agent: expected one argument",
                ));
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--role") {
            Ok(Some((val, next))) => {
                parsed.role_raws.push(val.to_string());
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --role: expected one argument",
                ));
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--with") {
            Ok(Some((val, next))) => {
                parsed.with_extras.extend(split_extra_names(val));
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --with: expected one argument",
                ));
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--without") {
            Ok(Some((val, next))) => {
                parsed.without_extras.extend(split_extra_names(val));
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --without: expected one argument",
                ));
            }
            Ok(None) => {}
        }
        match match_opt_with_value(args, idx, "--allow-write") {
            Ok(Some((val, next))) => {
                parsed.raw_allow_writes.push(val.to_string());
                idx += if next { 2 } else { 1 };
                continue;
            }
            Err(()) => {
                return Err(write_argparse_error(
                    stderr,
                    USAGE_INIT,
                    PROG_INIT,
                    "argument --allow-write: expected one argument",
                ));
            }
            Ok(None) => {}
        }

        unrecognized.push(cur.to_string());
        idx += 1;
    }

    if !unrecognized.is_empty() {
        return Err(write_argparse_error(
            stderr,
            USAGE_INIT,
            PROG_INIT,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        ));
    }
    Ok(parsed)
}
