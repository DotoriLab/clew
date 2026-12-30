//! `clew rules audit`: 승인 규칙의 3대 에이전트 반영(`explain`) · 전후 신호 효과(`impact`) · 중복 후보 점검
//! (`clew/commands/rules.py` 대응, V4-04).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use clew_agents::global_instruction_file_at;
use clew_contracts::{parse_utc_timestamp_secs, AgentId};
use clew_kernel::atomic::strip_bom;
use clew_kernel::paths::{home_dir, local_dir};
use clew_kernel::region::region_body;
use clew_kernel::rule_file::parse_rule;
use serde_json::Value;

const COUNTED_SIGNAL_KINDS: &[&str] = &["turn_start", "turn_end", "error"];
const UTF8_BOM: &[u8; 3] = b"\xef\xbb\xbf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleAuditRow {
    pub name: String,
    pub synced_agents: Vec<AgentId>,
    pub impact: String,
    pub duplicates: Vec<String>,
}

fn read_agent_regions_at(home: &Path) -> BTreeMap<AgentId, String> {
    let mut regions = BTreeMap::new();
    for agent in AgentId::ALL {
        let path = global_instruction_file_at(home, agent);
        let text = if path.is_file() {
            fs::read(&path)
                .ok()
                .and_then(|bytes| region_body(&bytes).ok().flatten().map(<[u8]>::to_vec))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        regions.insert(agent, text);
    }
    regions
}

fn is_json_truthy(val: Option<&Value>) -> bool {
    match val {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn read_agent_signal_events_at(local_root: &Path, agent: AgentId) -> Vec<(i64, bool)> {
    let path = local_root
        .join("signals")
        .join(format!("signals.{}.jsonl", agent.as_str()));
    let Ok(file) = File::open(&path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut events = Vec::new();
    for line_res in reader.split(b'\n') {
        let Ok(line_bytes) = line_res else {
            continue;
        };
        let Ok(raw_line) = std::str::from_utf8(&line_bytes) else {
            continue;
        };
        let trimmed = strip_bom(raw_line).trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(ts_secs) = obj
            .get("ts")
            .and_then(Value::as_str)
            .and_then(parse_utc_timestamp_secs)
        else {
            continue;
        };
        let valid = obj.get("v").and_then(Value::as_i64) == Some(1)
            && obj.get("agent").is_some_and(Value::is_string)
            && obj
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| COUNTED_SIGNAL_KINDS.contains(&k))
            && obj.get("proj").is_some_and(Value::is_string);
        if !valid {
            continue;
        }
        let is_err = is_json_truthy(obj.get("error"))
            || obj.get("kind").and_then(Value::as_str) == Some("error");
        events.push((ts_secs, is_err));
    }
    events
}

fn impact_summary_from_signals(
    all_signals: &[(i64, bool)],
    created_at: (i64, u32),
    days: u32,
) -> String {
    let window_secs = i64::from(days) * 86_400;
    let before_start = (created_at.0 - window_secs, created_at.1);
    let after_end = (created_at.0 + window_secs, created_at.1);

    let mut b_turns = 0usize;
    let mut b_err = 0usize;
    let mut a_turns = 0usize;
    let mut a_err = 0usize;

    for &(ts_secs, is_err) in all_signals {
        let ts = (ts_secs, 0u32);
        if ts >= before_start && ts < created_at {
            b_turns += 1;
            if is_err {
                b_err += 1;
            }
        } else if ts >= created_at && ts <= after_end {
            a_turns += 1;
            if is_err {
                a_err += 1;
            }
        }
    }

    if b_turns < 10 || a_turns < 10 {
        return format!("표본 부족 (전 {b_turns}턴 · 후 {a_turns}턴)");
    }
    let b_rate = (b_err as f64 / b_turns as f64) * 100.0;
    let a_rate = (a_err as f64 / a_turns as f64) * 100.0;
    let verdict = if a_rate < b_rate {
        "개선"
    } else if a_rate == b_rate {
        "유지"
    } else {
        "증가"
    };
    format!("{verdict} (오류율 {b_rate:.1}% → {a_rate:.1}%, 전 {b_turns}턴 · 후 {a_turns}턴)")
}

fn file_mtime_utc(path: &Path) -> (i64, u32) {
    let Ok(meta) = fs::metadata(path) else {
        return (0, 0);
    };
    let Ok(modified) = meta.modified() else {
        return (0, 0);
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(dur) => (dur.as_secs() as i64, dur.subsec_nanos()),
        Err(err) => {
            let dur = err.duration();
            if dur.subsec_nanos() == 0 {
                (-(dur.as_secs() as i64), 0)
            } else {
                (
                    -(dur.as_secs() as i64) - 1,
                    1_000_000_000 - dur.subsec_nanos(),
                )
            }
        }
    }
}

/// `~/.clew/profile/rules/*.md` 파일들을 대상으로 반영 · 신호 효과 · 중복 후보를 점검한다 (`commands/rules.py:audit_rules`).
pub fn audit_rules_at(home: &Path, local_root: &Path, days: u32) -> Vec<RuleAuditRow> {
    let rules_root = home.join(".clew").join("profile").join("rules");
    if !rules_root.is_dir() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&rules_root) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".md"))
                && p.is_file()
        })
        .collect();
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    if paths.is_empty() {
        return Vec::new();
    }

    let regions = read_agent_regions_at(home);
    let mut all_signals = Vec::new();
    for agent in AgentId::ALL {
        all_signals.extend(read_agent_signal_events_at(local_root, agent));
    }

    let mut seen_lines: BTreeMap<String, String> = BTreeMap::new();
    let mut rows = Vec::with_capacity(paths.len());

    for path in paths {
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let raw_bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let body_slice = raw_bytes.strip_prefix(UTF8_BOM).unwrap_or(&raw_bytes);
        let raw_lossy = String::from_utf8_lossy(body_slice);
        let raw = strip_bom(&raw_lossy);

        let (target_agents, body_text) = match parse_rule(raw) {
            Ok((agents, body)) => (agents, body),
            Err(_) => (AgentId::ALL.to_vec(), raw.trim().to_string()),
        };

        let first_line = body_text
            .lines()
            .map(str::trim)
            .find(|ln| !ln.is_empty())
            .unwrap_or("");

        let synced_agents: Vec<AgentId> = target_agents
            .into_iter()
            .filter(|a| {
                !first_line.is_empty() && regions.get(a).is_some_and(|reg| reg.contains(first_line))
            })
            .collect();

        let mut dup_set = BTreeSet::new();
        for ln in body_text.lines() {
            let key = ln.trim();
            if key.chars().count() < 8 || key.starts_with('#') {
                continue;
            }
            if let Some(prev_owner) = seen_lines.get(key) {
                if prev_owner != &file_name {
                    dup_set.insert(format!("{prev_owner}와 중복"));
                }
            } else {
                seen_lines.insert(key.to_string(), file_name.clone());
            }
        }

        let mtime = file_mtime_utc(&path);
        rows.push(RuleAuditRow {
            name: file_name,
            synced_agents,
            impact: impact_summary_from_signals(&all_signals, mtime, days),
            duplicates: dup_set.into_iter().collect(),
        });
    }
    rows
}

pub fn audit_rules(days: u32) -> Vec<RuleAuditRow> {
    audit_rules_at(&home_dir(), &local_dir(), days)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audits_rule_explain_duplicates_and_signal_impact() {
        let dir = std::env::temp_dir().join(format!("clew-obs-raudit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let local = dir.join("local");
        let rules_dir = home.join(".clew").join("profile").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();
        fs::create_dir_all(home.join(".claude")).unwrap();

        fs::write(
            rules_dir.join("a.md"),
            "- 수정 전에 관련 테스트를 먼저 읽는다\n",
        )
        .unwrap();
        fs::write(
            rules_dir.join("b.md"),
            "- 수정 전에 관련 테스트를 먼저 읽는다\n",
        )
        .unwrap();
        fs::write(
            home.join(".claude").join("CLAUDE.md"),
            "<!-- BEGIN CLEW -->\n- 수정 전에 관련 테스트를 먼저 읽는다\n<!-- END CLEW -->\n",
        )
        .unwrap();

        let rows = audit_rules_at(&home, &local, 7);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].synced_agents, vec![AgentId::Claude]);
        assert!(rows[0].impact.starts_with("표본 부족"));
        assert!(rows[0].duplicates.is_empty());
        assert_eq!(rows[1].duplicates, vec!["a.md와 중복".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }
}
