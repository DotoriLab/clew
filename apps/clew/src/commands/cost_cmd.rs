//! `clew cost` 네이티브 핸들러: 링크 스킬 · `SessionStart` 훅 출력 집계(V4-11 · 중대 2-4) 및
//! `--actual` 첫 `usage` 기준 통제 가능·불가 분리 출력(V4-12 · 경미 2-5 · 2-6).

use std::io::Write;

use clew_contracts::AgentId;
use clew_kernel::i18n::t_for;
use clew_observe::{
    actual_costs_at, format_size_warning_en, project_rules_cost_at, session_start_costs_at,
    size_warnings, skill_description_cost_at, turn_costs_at, ActualUsageStatus, AgentActualCostRow,
    AgentDescriptionCost, SessionStartEntry, TurnCostError,
};

use crate::cli::CliContext;
use crate::commands::{is_help_token, write_argparse_error};

fn write_turn_cost_error<W: Write>(stderr: &mut W, err: TurnCostError, en: bool) -> i32 {
    match err {
        TurnCostError::MissingProfileFile(path) => {
            if en {
                let _ = writeln!(
                    stderr,
                    "cost failed: file not found ({}). Run `clew init` first.",
                    path.display()
                );
            } else {
                let _ = writeln!(
                    stderr,
                    "cost 실패: 파일이 없다 ({}). `clew init`을 먼저 실행한다.",
                    path.display()
                );
            }
        }
        TurnCostError::Other(msg) => {
            if en {
                let _ = writeln!(stderr, "cost failed: {msg}");
            } else {
                let _ = writeln!(stderr, "cost 실패: {msg}");
            }
        }
    }
    1
}

fn print_session_start_costs<W: Write>(
    stdout: &mut W,
    entries: &[SessionStartEntry],
    detail: bool,
    en: bool,
) {
    if entries.is_empty() {
        return;
    }
    let total_bytes: usize = entries.iter().map(|e| e.bytes).sum();
    let total_tokens: usize = entries.iter().map(|e| e.tokens).sum();
    let count = entries.len();
    let compact_count = entries.iter().filter(|e| e.compact_only).count();
    let compact_tokens: usize = entries
        .iter()
        .filter(|e| e.compact_only)
        .map(|e| e.tokens)
        .sum();
    let startup_tokens: usize = entries
        .iter()
        .filter(|e| e.fires_on_startup)
        .map(|e| e.tokens)
        .sum();

    if compact_count > 0 {
        if en {
            let _ = writeln!(
                stdout,
                "SessionStart hook outputs: {count} hooks · {total_bytes} bytes ≈ {total_tokens} tokens (startup {startup_tokens} tokens · compact-only {compact_count} hooks {compact_tokens} tokens)"
            );
        } else {
            let _ = writeln!(
                stdout,
                "SessionStart 훅 출력: 훅 {count}개 · {total_bytes}바이트 ≈ {total_tokens}토큰 (첫 턴 {startup_tokens}토큰 · compact 전용 {compact_count}개 {compact_tokens}토큰)"
            );
        }
    } else if en {
        let _ = writeln!(
            stdout,
            "SessionStart hook outputs: {count} hooks · {total_bytes} bytes ≈ {total_tokens} tokens"
        );
    } else {
        let _ = writeln!(
            stdout,
            "SessionStart 훅 출력: 훅 {count}개 · {total_bytes}바이트 ≈ {total_tokens}토큰"
        );
    }
    if detail {
        for entry in entries {
            let tag = match (en, entry.compact_only) {
                (true, true) => "SessionStart · compact-only",
                (false, true) => "SessionStart · compact 전용",
                (_, false) => "SessionStart",
            };
            if en {
                let _ = writeln!(
                    stdout,
                    "  [{tag}] {} ({}): {} bytes ≈ {} tokens",
                    entry.agent.as_str(),
                    entry.label,
                    entry.bytes,
                    entry.tokens
                );
            } else {
                let _ = writeln!(
                    stdout,
                    "  [{tag}] {} ({}): {}바이트 ≈ {}토큰",
                    entry.agent.as_str(),
                    entry.label,
                    entry.bytes,
                    entry.tokens
                );
            }
        }
    }
}

fn print_description_costs<W: Write>(
    stdout: &mut W,
    desc_costs: &[AgentDescriptionCost],
    detail: bool,
    en: bool,
) {
    let total_skills: usize = desc_costs.iter().map(|i| i.skill_count).sum();
    let total_agents: usize = desc_costs.iter().map(|i| i.agent_count).sum();
    let total_bytes: usize = desc_costs
        .iter()
        .map(|i| i.skill_bytes + i.agent_bytes)
        .sum();
    let total_tokens: usize = desc_costs
        .iter()
        .map(|i| i.skill_tokens + i.agent_tokens)
        .sum();

    if total_skills + total_agents == 0 {
        if detail {
            if en {
                let _ = writeln!(
                    stdout,
                    "Skill/agent descriptions: none (0 skills · 0 agents)"
                );
            } else {
                let _ = writeln!(
                    stdout,
                    "스킬·에이전트 description: 없음 (스킬 0개 · 에이전트 0개)"
                );
            }
        }
        return;
    }

    if en {
        let _ = writeln!(
            stdout,
            "Skill/agent descriptions: {total_skills} skills · {total_agents} agents · {total_bytes} bytes ≈ {total_tokens} tokens"
        );
    } else {
        let _ = writeln!(
            stdout,
            "스킬·에이전트 description: 스킬 {total_skills}개 · 에이전트 {total_agents}개 · {total_bytes}바이트 ≈ {total_tokens}토큰"
        );
    }

    for item in desc_costs {
        if !detail && item.skill_count + item.agent_count == 0 {
            continue;
        }
        let agent_name = item.agent.as_str();
        if en {
            let _ = writeln!(
                stdout,
                "  {agent_name}: {} skills ({} bytes ≈ {} tokens) · {} agents ({} bytes ≈ {} tokens)",
                item.skill_count,
                item.skill_bytes,
                item.skill_tokens,
                item.agent_count,
                item.agent_bytes,
                item.agent_tokens
            );
        } else {
            let _ = writeln!(
                stdout,
                "  {agent_name}: 스킬 {}개({}바이트 ≈ {}토큰) · 에이전트 {}개({}바이트 ≈ {}토큰)",
                item.skill_count,
                item.skill_bytes,
                item.skill_tokens,
                item.agent_count,
                item.agent_bytes,
                item.agent_tokens
            );
        }
        if detail {
            for entry in &item.skills {
                if en {
                    let _ = writeln!(
                        stdout,
                        "    [skill] {}: {} bytes ≈ {} tokens",
                        entry.name, entry.bytes, entry.tokens
                    );
                } else {
                    let _ = writeln!(
                        stdout,
                        "    [skill] {}: {}바이트 ≈ {}토큰",
                        entry.name, entry.bytes, entry.tokens
                    );
                }
            }
            for entry in &item.agents {
                if en {
                    let _ = writeln!(
                        stdout,
                        "    [agent] {}: {} bytes ≈ {} tokens",
                        entry.name, entry.bytes, entry.tokens
                    );
                } else {
                    let _ = writeln!(
                        stdout,
                        "    [agent] {}: {}바이트 ≈ {}토큰",
                        entry.name, entry.bytes, entry.tokens
                    );
                }
            }
        }
    }
}

fn print_actual_rows<W: Write>(stdout: &mut W, rows: &[AgentActualCostRow], en: bool) {
    for row in rows {
        let name = row.agent.as_str();
        match (&row.usage_status, row.uncontrollable_tokens) {
            (ActualUsageStatus::Found(s), Some(unctrl)) => {
                let (m, u, d, ss) = (
                    row.managed_tokens,
                    row.unmanaged_tokens,
                    row.description_tokens,
                    row.session_start_tokens,
                );
                if en {
                    let excess = if row.estimated_exceeded_actual {
                        format!(
                            "estimated {} exceeded actual {}, capped · ",
                            row.estimated_controllable_tokens, s.input_tokens
                        )
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        stdout,
                        "{name} actual first-turn input (first usage): {} tokens (input {} · cache write {} · cache read {})\n  Controllable: {} tokens ({excess}managed {m} · unmanaged global {u} · skills/agents {d} · SessionStart {ss})\n  Uncontrollable: {unctrl} tokens (harness system prompt · built-in tool schemas, etc.)",
                        s.input_tokens, s.uncached_input_tokens, s.cache_creation_tokens, s.cache_read_tokens, row.controllable_tokens
                    );
                } else {
                    let excess = if row.estimated_exceeded_actual {
                        format!(
                            "추정 {}토큰이 실제 입력 {}토큰을 초과해 상한 적용 · ",
                            row.estimated_controllable_tokens, s.input_tokens
                        )
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        stdout,
                        "{name} 실제 첫 턴 입력 (첫 usage): {}토큰 (입력 {} · 캐시 생성 {} · 캐시 읽기 {})\n  통제 가능: {}토큰 ({excess}관리 구간 {m} · 비관리 전역 {u} · 스킬·에이전트 {d} · SessionStart {ss})\n  통제 불가: {unctrl}토큰 (하네스 시스템 프롬프트 · 내장 도구 스키마 등)",
                        s.input_tokens, s.uncached_input_tokens, s.cache_creation_tokens, s.cache_read_tokens, row.controllable_tokens
                    );
                }
            }
            (ActualUsageStatus::NoUsageInWindow { .. }, _) => {
                let msg = if en {
                    format!("{name} actual first-turn input (first usage): no usage in first 2,000 lines of session log (estimated controllable {} tokens)", row.controllable_tokens)
                } else {
                    format!("{name} 실제 첫 턴 입력 (첫 usage): 세션 기록 앞 2,000줄 내 usage 없음 (추정 통제 가능 {}토큰)", row.controllable_tokens)
                };
                let _ = writeln!(stdout, "{msg}");
            }
            _ => {
                let msg = if en {
                    format!("{name} actual first-turn input (first usage): no session log (estimated controllable {} tokens)", row.controllable_tokens)
                } else {
                    format!(
                        "{name} 실제 첫 턴 입력 (첫 usage): 세션 기록 없음 (추정 통제 가능 {}토큰)",
                        row.controllable_tokens
                    )
                };
                let _ = writeln!(stdout, "{msg}");
            }
        }
    }
}

pub fn run_cost<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const USAGE: &str = "clew cost [-h] [--detail] [--actual]";
    const PROG: &str = "clew cost";

    let lang = ctx.lang();
    let en = lang.is_en();
    let mut detail = false;
    let mut actual = false;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in args {
        if !after_dd && arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && is_help_token(arg) {
            let detail_help = t_for(
                lang,
                "스킬 · 에이전트별 description 및 SessionStart 출력 내역까지 보인다",
                "Show per-skill, per-agent description and SessionStart hook breakdown",
            );
            let actual_help = t_for(
                lang,
                "최근 세션 기록의 첫 usage 기준 실제 입력 토큰과 통제 가능·불가 몫을 보인다",
                "Show actual first-turn input tokens from recent session logs split into controllable vs uncontrollable",
            );
            let _ = write!(
                stdout,
                "usage: {USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --detail    {detail_help}\n  --actual    {actual_help}\n"
            );
            return 0;
        }
        if !after_dd && arg == "--detail" {
            detail = true;
        } else if !after_dd && arg == "--actual" {
            actual = true;
        } else {
            unrecognized.push(arg.as_str());
        }
    }
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            USAGE,
            PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    if actual {
        let rows = match actual_costs_at(&ctx.home, &ctx.local_root, &ctx.cwd) {
            Ok(r) => r,
            Err(err) => return write_turn_cost_error(stderr, err, en),
        };
        print_actual_rows(stdout, &rows, en);
        if detail {
            let agents: Vec<AgentId> = rows.iter().map(|r| r.agent).collect();
            let ss_entries = session_start_costs_at(&ctx.home, &ctx.local_root, &ctx.cwd, &agents);
            print_session_start_costs(stdout, &ss_entries, true, en);
            let desc_costs: Vec<AgentDescriptionCost> = agents
                .iter()
                .map(|&a| skill_description_cost_at(&ctx.home, a))
                .collect();
            print_description_costs(stdout, &desc_costs, true, en);
        }
        return 0;
    }

    let costs = match turn_costs_at(&ctx.home) {
        Ok(c) => c,
        Err(err) => return write_turn_cost_error(stderr, err, en),
    };

    for item in &costs {
        let agent = item.agent.as_str();
        if en {
            let mark = if item.synced { "" } else { " (not synced)" };
            let _ = writeln!(
                stdout,
                "{agent}: managed block {} bytes ≈ {} tokens · full file {} bytes ≈ {} tokens{mark}",
                item.region_bytes, item.region_tokens, item.file_bytes, item.file_tokens
            );
        } else {
            let mark = if item.synced { "" } else { " (sync 전)" };
            let _ = writeln!(
                stdout,
                "{agent}: 관리 구간 {}바이트 ≈ {}토큰 · 파일 전체 {}바이트 ≈ {}토큰{mark}",
                item.region_bytes, item.region_tokens, item.file_bytes, item.file_tokens
            );
        }
    }

    let total: usize = costs.iter().map(|i| i.region_tokens).sum();
    if en {
        let _ = writeln!(
            stdout,
            "Total (managed block): ~{total} tokens/turn (approx: 4 ASCII chars = 1 token, other 1 char = 1 token; Korean text may read ~20% lower than a real BPE tokenizer; measured against tiktoken cl100k_base)"
        );
    } else {
        let _ = writeln!(
            stdout,
            "합계 (관리 구간): 약 {total}토큰/턴 (근사: ASCII 4자 = 1토큰, 그 밖 1자 = 1토큰. 한국어는 실제 BPE 토크나이저보다 약 20% 낮게 나올 수 있다 · tiktoken cl100k_base 기준)"
        );
    }

    let rules_cost = project_rules_cost_at(&ctx.local_root, &ctx.cwd);
    if rules_cost.count > 0 {
        if en {
            let _ = writeln!(
                stdout,
                "Project rules (current folder, SessionStart): {} rules · {} bytes ≈ {} tokens",
                rules_cost.count, rules_cost.bytes, rules_cost.tokens
            );
        } else {
            let _ = writeln!(
                stdout,
                "프로젝트 규칙 (현재 폴더, SessionStart): {}개 · {}바이트 ≈ {}토큰",
                rules_cost.count, rules_cost.bytes, rules_cost.tokens
            );
        }
    }

    let agents: Vec<AgentId> = costs.iter().map(|i| i.agent).collect();
    let ss_entries = session_start_costs_at(&ctx.home, &ctx.local_root, &ctx.cwd, &agents);
    print_session_start_costs(stdout, &ss_entries, detail, en);

    let desc_costs: Vec<AgentDescriptionCost> = costs
        .iter()
        .map(|item| skill_description_cost_at(&ctx.home, item.agent))
        .collect();
    print_description_costs(stdout, &desc_costs, detail, en);

    for warn_line in size_warnings(&costs) {
        let formatted = if en {
            format_size_warning_en(&warn_line)
        } else {
            warn_line
        };
        let _ = writeln!(stdout, "{formatted}");
    }
    0
}
