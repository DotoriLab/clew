//! 도메인 계열 3개 명령 핸들러: `rules`, `skill`, `title` (`clew/commands/{rules,skill,title}.py` 바이트 일치).

use std::fs;
use std::io::Write;

use clew_kernel::atomic::strip_bom;
use clew_observe::{audit_rules_at, build_title_with};
use clew_packs::{extract_sections, format_toc, resolve_skill_file};
use clew_rules::pool_skill_names_sorted_at;

use crate::cli::CliContext;
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";

pub fn run_rules<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const TOP_USAGE: &str = "clew rules [-h] {audit} ...";
    const TOP_PROG: &str = "clew rules";
    const SUB_USAGE: &str = "clew rules audit [-h] [--days DAYS]";
    const SUB_PROG: &str = "clew rules audit";

    if args.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        );
    }

    let first = args[0].as_str();
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{audit}}\n    audit     승인 규칙의 에이전트 반영(explain) · 신호 효과(impact) · 중복 점검\n\noptions:\n  -h, --help  show this help message and exit\n"
        );
        return 0;
    }
    if first != "audit" {
        if first.starts_with('-') {
            return write_argparse_error(
                stderr,
                TOP_USAGE,
                TOP_PROG,
                "the following arguments are required: action",
            );
        }
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("argument action: invalid choice: '{first}' (choose from audit)"),
        );
    }

    let sub_args = &args[1..];
    let mut days: i64 = 7;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut i = 0usize;

    while i < sub_args.len() {
        let arg = sub_args[i].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {SUB_USAGE}\n\noptions:\n  -h, --help   show this help message and exit\n  --days DAYS  승인 전후 비교 기간(일, 기본 7)\n"
            );
            return 0;
        }
        if !after_dd {
            match match_opt_with_value(sub_args, i, "--days") {
                Ok(Some((raw_val, consumed_next))) => {
                    let Ok(parsed) = raw_val.trim().parse::<i64>() else {
                        return write_argparse_error(
                            stderr,
                            SUB_USAGE,
                            SUB_PROG,
                            &format!("argument --days: invalid int value: '{raw_val}'"),
                        );
                    };
                    days = parsed;
                    i += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
                        "argument --days: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(arg);
        i += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    if !(1..=90).contains(&days) {
        let _ = writeln!(stderr, "--days는 1~90 사이여야 한다");
        return 2;
    }

    let rows = audit_rules_at(&ctx.home, &ctx.local_root, days as u32);
    if rows.is_empty() {
        let _ = writeln!(
            stdout,
            "승인된 규칙 파일이 없다 (`~/.clew/profile/rules/`)."
        );
        return 0;
    }

    for row in &rows {
        let agents_str = if row.synced_agents.is_empty() {
            "미반영 (`clew sync` 필요)".to_string()
        } else {
            row.synced_agents
                .iter()
                .map(|a| a.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(stdout, "- {}", row.name);
        let _ = writeln!(stdout, "    반영(explain): {agents_str}");
        let _ = writeln!(stdout, "    효과(impact):  {}", row.impact);
        if !row.duplicates.is_empty() {
            let _ = writeln!(stdout, "    중복 후보:     {}", row.duplicates.join(", "));
        }
    }
    0
}

pub fn run_skill<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew skill [-h] [--list] [--toc] [--section 키워드] [name]";
    const PROG: &str = "clew skill";

    let mut name: Option<String> = None;
    let mut list_flag = false;
    let mut _toc_flag = false;
    let mut section_query: Option<String> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\npositional arguments:\n  name           공용 풀 스킬 이름\n\noptions:\n  -h, --help     show this help message and exit\n  --list         공용 풀 스킬 목록을 보인다\n  --toc          스킬 SKILL.md의 헤딩 목차와 절별 토큰을 보인다\n  --section 키워드  제목이 일치하는 섹션만 추출해 출력한다\n"
            );
            return 0;
        }
        if !after_dd && arg == "--list" {
            list_flag = true;
            i += 1;
            continue;
        }
        if !after_dd && arg == "--toc" {
            _toc_flag = true;
            i += 1;
            continue;
        }
        if !after_dd {
            match match_opt_with_value(args, i, "--section") {
                Ok(Some((val, consumed_next))) => {
                    section_query = Some(val.to_string());
                    i += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --section: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        if !after_dd && arg.starts_with('-') {
            unrecognized.push(arg);
        } else if name.is_none() {
            name = Some(arg.to_string());
        } else {
            unrecognized.push(arg);
        }
        i += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let pool_dir = ctx.home.join(".clew").join("skills");
    if list_flag {
        let skills = pool_skill_names_sorted_at(&pool_dir);
        if skills.is_empty() {
            let _ = writeln!(stdout, "공용 풀 스킬 없음");
        } else {
            let _ = writeln!(
                stdout,
                "공용 풀 스킬 {}개: {}",
                skills.len(),
                skills.join(", ")
            );
        }
        return 0;
    }

    let Some(skill_name) = name else {
        return write_argparse_error(stderr, USAGE, PROG, "스킬 이름 또는 --list가 필요하다.");
    };

    let skill_path = match resolve_skill_file(&skill_name, Some(&pool_dir)) {
        Ok(p) => p,
        Err(err) => {
            let _ = writeln!(stderr, "skill 조회 실패: {err}");
            return 1;
        }
    };
    let text = match fs::read(&skill_path).and_then(|raw| {
        let body = raw.strip_prefix(UTF8_BOM).unwrap_or(&raw);
        String::from_utf8(body.to_vec())
            .map(|s| strip_bom(&s).replace("\r\n", "\n").replace('\r', "\n"))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }) {
        Ok(t) => t,
        Err(err) => {
            let _ = writeln!(stderr, "skill 조회 실패: {err}");
            return 1;
        }
    };

    if let Some(query) = section_query {
        let found = extract_sections(&text, &query);
        if found.is_empty() {
            let _ = writeln!(
                stderr,
                "일치하는 섹션 없음: {query}\n{}",
                format_toc(&skill_name, &text)
            );
            return 1;
        }
        let joined = found
            .into_iter()
            .map(|sec| sec.body)
            .collect::<Vec<_>>()
            .join("\n\n");
        let _ = writeln!(stdout, "{joined}");
        return 0;
    }

    let _ = writeln!(stdout, "{}", format_toc(&skill_name, &text));
    0
}

pub fn run_title<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew title [-h] [--project 태그] [--date YY-MM-DD] role [role ...]";
    const PROG: &str = "clew title";

    let mut roles: Vec<&str> = Vec::new();
    let mut project: Option<String> = None;
    let mut date_str: Option<String> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\npositional arguments:\n  role             2~4단어 세션 역할 (예: 토큰 최적화 및 대시보드 점검)\n\noptions:\n  -h, --help       show this help message and exit\n  --project 태그     프로젝트 태그 직접 지정 (미지정 시 git 루트 자동 감지)\n  --date YY-MM-DD  날짜 지정 (기본 오늘)\n"
            );
            return 0;
        }
        if !after_dd {
            match match_opt_with_value(args, i, "--project") {
                Ok(Some((val, consumed_next))) => {
                    project = Some(val.to_string());
                    i += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --project: expected one argument",
                    );
                }
                Ok(None) => {}
            }
            match match_opt_with_value(args, i, "--date") {
                Ok(Some((val, consumed_next))) => {
                    date_str = Some(val.to_string());
                    i += if consumed_next { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        USAGE,
                        PROG,
                        "argument --date: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        if !after_dd && arg.starts_with('-') {
            unrecognized.push(arg);
        } else {
            roles.push(arg);
        }
        i += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }
    if roles.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            "the following arguments are required: role",
        );
    }

    let effective_date = match date_str.as_deref().filter(|s| !s.is_empty()) {
        Some(d) => d.to_string(),
        None => ctx.today_yy_mm_dd(),
    };
    let joined_role = roles.join(" ");
    match build_title_with(
        &joined_role,
        project.as_deref(),
        Some(&effective_date),
        Some(&ctx.cwd),
    ) {
        Ok(title) => {
            let _ = writeln!(stdout, "{title}");
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "title 생성 실패: {err}");
            1
        }
    }
}
