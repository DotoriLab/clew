//! `clew vault search <질의> [--limit N] [--no-sync]` · `clew vault reindex` 네이티브 핸들러 (V6-05 · V6-09 · V6-08).

use std::io::Write;

use clew_vault::{format_search_output, reindex_at, search_cli_at, DEFAULT_SEARCH_LIMIT};

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew vault [-h] {search,reindex} ...";
const TOP_PROG: &str = "clew vault";

fn run_vault_search<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew vault search [-h] [--limit LIMIT] [--no-sync] query [query ...]";
    const SUB_PROG: &str = "clew vault search";

    let mut limit: usize = DEFAULT_SEARCH_LIMIT;
    let mut _no_sync = false;
    let mut queries: Vec<&str> = Vec::new();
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
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  query          검색 질의\n\noptions:\n  -h, --help     show this help message and exit\n  --limit LIMIT  최대 출력 결과 수 (기본 10)\n  --no-sync      볼트 스캔 없이 기존 인덱스만 검색한다 (인덱스가 없으면 처음 1번은 만든다)\n"
                );
                return 0;
            }
            if s == "--no-sync" {
                _no_sync = true;
                idx += 1;
                continue;
            }
            match match_opt_with_value(sub_args, idx, "--limit") {
                Ok(Some((raw, consumed))) => {
                    let parsed = raw.trim().parse::<i64>().ok().filter(|&v| v >= 1);
                    let Some(val) = parsed else {
                        return write_argparse_error(
                            stderr,
                            SUB_USAGE,
                            SUB_PROG,
                            "argument --limit: 1 이상의 정수여야 한다.",
                        );
                    };
                    limit = val as usize;
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
                        "argument --limit: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            if s.starts_with('-') && s != "-" {
                unrecognized.push(s);
                idx += 1;
                continue;
            }
        }
        queries.push(s);
        idx += 1;
    }

    if queries.is_empty() {
        return write_argparse_error(
            stderr,
            SUB_USAGE,
            SUB_PROG,
            "the following arguments are required: query",
        );
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let joined = queries.join(" ");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        let _ = writeln!(stderr, "검색 질의가 비어 있다.");
        return 1;
    }

    match search_cli_at(&ctx.home, trimmed, limit) {
        Ok(hits) => {
            let _ = write!(stdout, "{}", format_search_output(trimmed, &hits));
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "{}", err.format_cli_error("search"));
            1
        }
    }
}

fn run_vault_reindex<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew vault reindex [-h]";
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in sub_args {
        let s = arg.as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && is_help_token(s) {
            let _ = write!(
                stdout,
                "usage: {SUB_USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n"
            );
            return 0;
        }
        unrecognized.push(s);
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    match reindex_at(&ctx.home, &ctx.local_root) {
        Ok(report) => {
            let _ = writeln!(stdout, "{report}");
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "{}", err.format_cli_error("reindex"));
            1
        }
    }
}

pub fn run_vault<WOut: Write, WErr: Write>(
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
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{search,reindex}}\n    search           볼트(wiki · project · archive) 문서를 검색한다\n    reindex          구형 볼트 파생 인덱스 캐시를 정리하고 직접 훑기 상태를 안내한다\n\noptions:\n  -h, --help         show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "search" => run_vault_search(&args[1..], ctx, stdout, stderr),
        "reindex" => run_vault_reindex(&args[1..], ctx, stdout, stderr),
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
            &format!("argument action: invalid choice: '{other}' (choose from search, reindex)"),
        ),
    }
}
