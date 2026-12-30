//! 승인 규칙 수명(`rule_use.json`) · 60일 미사용 · 0.90 중복 후보 조회 (`clew/core/lifecycle.py` 읽기 대응, V4-09).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use clew_contracts::AgentId;
use clew_kernel::atomic::strip_bom;
use clew_kernel::clock::{now_utc, unix_days_from_ymd, UtcDateTime};
use clew_kernel::paths::{profile_dir, rule_use_file};
use clew_kernel::rule_file::parse_rule;
use clew_rules::{committed_rules_at, RulesReadError};
use serde_json::Value;

pub const UNUSED_DAYS: i64 = 60;
pub const MIN_EVOLVE_DAYS: usize = 3;
pub const DUP_RATIO: f64 = 0.9;

#[derive(Debug, Clone, PartialEq)]
pub struct LifecycleCandidates {
    pub judged: bool,
    pub evolve_days: usize,
    pub unused: Vec<String>,
    pub duplicates: Vec<(String, String, f64)>,
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `YYYY-MM-DD` ISO 날짜 문자열을 Unix epoch 일수로 변환한다 (`date.fromisoformat`).
fn parse_iso_date_unix_days(raw: &str) -> Option<i64> {
    let b = raw.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year: i32 = raw[0..4].parse().ok()?;
    let month: u32 = raw[5..7].parse().ok()?;
    let day: u32 = raw[8..10].parse().ok()?;
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
    {
        return None;
    }
    Some(unix_days_from_ymd(year, month, day))
}

/// 규칙 ID 앞 16자(`YYYYMMDDTHHMMSSZ`)를 UTC epoch 초로 해석한다 (`lifecycle.py:_is_unused`).
fn parse_rule_id_created_secs(rule_id: &str) -> Option<i64> {
    let prefix = rule_id.get(0..16)?;
    let b = prefix.as_bytes();
    if b[8] != b'T' || b[15] != b'Z' {
        return None;
    }
    let year: i32 = prefix[0..4].parse().ok()?;
    let month: u32 = prefix[4..6].parse().ok()?;
    let day: u32 = prefix[6..8].parse().ok()?;
    let hour: i64 = prefix[9..11].parse().ok()?;
    let min: i64 = prefix[11..13].parse().ok()?;
    let sec: i64 = prefix[13..15].parse().ok()?;
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=59).contains(&sec)
    {
        return None;
    }
    let days = unix_days_from_ymd(year, month, day);
    Some(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

fn load_rule_use_at(
    rule_use_path: &Path,
    now: &UtcDateTime,
) -> io::Result<(Vec<String>, BTreeMap<String, i64>)> {
    let bytes = match fs::read(rule_use_path) {
        Ok(b) => b,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok((Vec::new(), BTreeMap::new()))
        }
        Err(err) => return Err(err),
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(strip_bom(text)) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    if obj.get("v").and_then(Value::as_i64) != Some(1) {
        return Ok((Vec::new(), BTreeMap::new()));
    }

    let now_days = now.unix_secs.div_euclid(86_400);
    let oldest = now_days - UNUSED_DAYS;

    let mut recent_set = BTreeSet::new();
    if let Some(days_arr) = obj.get("evolve_days").and_then(Value::as_array) {
        for item in days_arr {
            if let Some(s) = item.as_str() {
                if parse_iso_date_unix_days(s).is_some_and(|d| d >= oldest) {
                    recent_set.insert(s.to_string());
                }
            }
        }
    }

    let mut used_map = BTreeMap::new();
    if let Some(used_obj) = obj.get("used").and_then(Value::as_object) {
        for (rule, val) in used_obj {
            if let Some(day_str) = val.as_str() {
                if let Some(day_num) = parse_iso_date_unix_days(day_str) {
                    used_map.insert(rule.clone(), day_num);
                }
            }
        }
    }

    Ok((recent_set.into_iter().collect(), used_map))
}

fn is_rule_unused(rule_id: &str, last_used_days: Option<i64>, now: &UtcDateTime) -> bool {
    let Some(created_secs) = parse_rule_id_created_secs(rule_id) else {
        return false;
    };
    let age_secs_ok = now.unix_secs - created_secs > UNUSED_DAYS * 86_400;
    if !age_secs_ok {
        return false;
    }
    let now_days = now.unix_secs.div_euclid(86_400);
    match last_used_days {
        None => true,
        Some(used_day) => now_days - used_day > UNUSED_DAYS,
    }
}

fn normalize_rule_body(body: &str) -> String {
    let filtered: String = body
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '.' | ',' | '!' | '?' | ';' | ':'))
        .collect();
    filtered.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct CharSequenceMatcher<'a> {
    a: &'a [char],
    b: &'a [char],
    b2j: HashMap<char, Vec<usize>>,
}

impl<'a> CharSequenceMatcher<'a> {
    fn new(a: &'a [char], b: &'a [char]) -> Self {
        let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
        for (idx, &ch) in b.iter().enumerate() {
            b2j.entry(ch).or_default().push(idx);
        }
        // Python 3.12 SequenceMatcher autojunk=True: len(b) >= 200일 때 빈도 > n/100 + 1인 원소를 제외한다.
        let n = b.len();
        if n >= 200 {
            let max_freq = n / 100 + 1;
            b2j.retain(|_, indices| indices.len() <= max_freq);
        }
        Self { a, b, b2j }
    }

    fn real_quick_ratio(&self) -> f64 {
        let total = self.a.len() + self.b.len();
        if total == 0 {
            return 1.0;
        }
        (2.0 * (self.a.len().min(self.b.len()) as f64)) / (total as f64)
    }

    fn quick_ratio(&self) -> f64 {
        let total = self.a.len() + self.b.len();
        if total == 0 {
            return 1.0;
        }
        let mut avail: HashMap<char, isize> = HashMap::new();
        for &ch in self.b {
            *avail.entry(ch).or_insert(0) += 1;
        }
        let mut matches = 0usize;
        for &ch in self.a {
            let cnt = avail.entry(ch).or_insert(0);
            if *cnt > 0 {
                matches += 1;
            }
            *cnt -= 1;
        }
        (2.0 * (matches as f64)) / (total as f64)
    }

    fn find_longest_match(
        &self,
        alo: usize,
        ahi: usize,
        blo: usize,
        bhi: usize,
    ) -> (usize, usize, usize) {
        let (mut best_i, mut best_j, mut best_size) = (alo, blo, 0usize);
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut new_j2len: HashMap<usize, usize> = HashMap::new();
            if let Some(indices) = self.b2j.get(&self.a[i]) {
                for &j in indices {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = j2len.get(&j).copied().unwrap_or(0) + 1;
                    new_j2len.insert(j + 1, k);
                    if k > best_size {
                        best_i = i + 1 - k;
                        best_j = j + 1 - k;
                        best_size = k;
                    }
                }
            }
            j2len = new_j2len;
        }
        while best_i > alo && best_j > blo && self.a[best_i - 1] == self.b[best_j - 1] {
            best_i -= 1;
            best_j -= 1;
            best_size += 1;
        }
        while best_i + best_size < ahi
            && best_j + best_size < bhi
            && self.a[best_i + best_size] == self.b[best_j + best_size]
        {
            best_size += 1;
        }
        (best_i, best_j, best_size)
    }

    fn count_matches(&self, alo: usize, ahi: usize, blo: usize, bhi: usize) -> usize {
        let (i, j, k) = self.find_longest_match(alo, ahi, blo, bhi);
        if k == 0 {
            return 0;
        }
        let left = if alo < i && blo < j {
            self.count_matches(alo, i, blo, j)
        } else {
            0
        };
        let right = if i + k < ahi && j + k < bhi {
            self.count_matches(i + k, ahi, j + k, bhi)
        } else {
            0
        };
        left + k + right
    }

    fn ratio(&self) -> f64 {
        let total = self.a.len() + self.b.len();
        if total == 0 {
            return 1.0;
        }
        let matches = self.count_matches(0, self.a.len(), 0, self.b.len());
        (2.0 * (matches as f64)) / (total as f64)
    }
}

/// Python `difflib.SequenceMatcher(None, a, b).ratio()`와 동일한 문자 단위 유사도.
pub fn sequence_similarity_ratio(a: &str, b: &str) -> f64 {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    CharSequenceMatcher::new(&a_chars, &b_chars).ratio()
}

/// 정리 후보(60일 미사용 · 0.90 이상 중복)를 조회한다 (`lifecycle.py:candidates`).
pub fn candidates_at(
    profile_root: &Path,
    rule_use_path: &Path,
    now: &UtcDateTime,
) -> Result<LifecycleCandidates, RulesReadError> {
    let raw_rules = committed_rules_at(profile_root)?;
    let mut parsed_rules: Vec<(String, HashSet<AgentId>, Vec<char>)> = Vec::new();
    for (rel_name, text) in raw_rules {
        let Ok((agents, body)) = parse_rule(&text) else {
            continue;
        };
        let stem = Path::new(&rel_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or(rel_name);
        let norm_chars: Vec<char> = normalize_rule_body(&body).chars().collect();
        parsed_rules.push((stem, agents.into_iter().collect(), norm_chars));
    }

    let (days, used) =
        load_rule_use_at(rule_use_path, now).map_err(|e| RulesReadError::Value(e.to_string()))?;
    let judged = days.len() >= MIN_EVOLVE_DAYS;
    let unused: Vec<String> = parsed_rules
        .iter()
        .filter(|(rule_id, _, _)| {
            judged && is_rule_unused(rule_id, used.get(rule_id).copied(), now)
        })
        .map(|(rule_id, _, _)| rule_id.clone())
        .collect();

    let mut duplicates = Vec::new();
    for i in 0..parsed_rules.len() {
        for j in (i + 1)..parsed_rules.len() {
            let (first, agents_a, chars_a) = &parsed_rules[i];
            let (second, agents_b, chars_b) = &parsed_rules[j];
            if agents_a.is_disjoint(agents_b) {
                continue;
            }
            let matcher = CharSequenceMatcher::new(chars_a, chars_b);
            if matcher.real_quick_ratio() >= DUP_RATIO && matcher.quick_ratio() >= DUP_RATIO {
                let ratio = matcher.ratio();
                if ratio >= DUP_RATIO {
                    let rounded = (ratio * 100.0).round_ties_even() / 100.0;
                    duplicates.push((first.clone(), second.clone(), rounded));
                }
            }
        }
    }

    Ok(LifecycleCandidates {
        judged,
        evolve_days: days.len(),
        unused,
        duplicates,
    })
}

pub fn candidates() -> Result<LifecycleCandidates, RulesReadError> {
    let now = now_utc();
    candidates_at(&profile_dir(), &rule_use_file(), &now)
}

/// `(사용 기록이 있는 규칙 수, 최근 60일 evolve 일수)` (`lifecycle.py:use_summary`).
pub fn use_summary_at(rule_use_path: &Path, now: &UtcDateTime) -> io::Result<(usize, usize)> {
    let (days, used) = load_rule_use_at(rule_use_path, now)?;
    Ok((used.len(), days.len()))
}

pub fn use_summary() -> io::Result<(usize, usize)> {
    let now = now_utc();
    use_summary_at(&rule_use_file(), &now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::clock::parse_iso8601_utc;
    use clew_kernel::profile_repo::{git_at_raw, PROFILE_GIT_TIMEOUT};

    #[test]
    fn matches_python_unused_age_boundaries_and_sequence_matcher_ratio() {
        assert!((sequence_similarity_ratio("abcdefghij", "abcdefghix") - 0.9).abs() < 1e-9);
        assert!(sequence_similarity_ratio("abcdefghij", "abcdefghxy") < 0.9);

        let dir = std::env::temp_dir().join(format!("clew-evolve-lc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("profile");
        fs::create_dir_all(repo.join("rules")).unwrap();
        git_at_raw(&repo, &["init", "-q"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.name", "clew"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();
        git_at_raw(
            &repo,
            &["config", "--local", "user.email", "clew@localhost"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let exact_60 = "20261005T080000Z-aaaaaa";
        let older_60 = "20261005T075959Z-bbbbbb";
        fs::write(
            repo.join("rules").join(format!("{exact_60}.md")),
            "agents: all\n\nRun  TESTS, then commit.\n",
        )
        .unwrap();
        fs::write(
            repo.join("rules").join(format!("{older_60}.md")),
            "agents: all\n\nrun tests then\ncommit!\n",
        )
        .unwrap();
        git_at_raw(&repo, &["add", "-A"], None, PROFILE_GIT_TIMEOUT).unwrap();
        git_at_raw(
            &repo,
            &["commit", "-q", "-m", "rules"],
            None,
            PROFILE_GIT_TIMEOUT,
        )
        .unwrap();

        let ru = dir.join("rule_use.json");
        fs::write(
            &ru,
            r#"{"v":1,"evolve_days":["2026-12-03","2026-12-02","2026-10-05"],"used":{}}"#,
        )
        .unwrap();

        let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
        let cands = candidates_at(&repo, &ru, &now).unwrap();
        assert!(cands.judged);
        assert_eq!(cands.evolve_days, 3);
        assert_eq!(cands.unused, vec![older_60.to_string()]);
        assert_eq!(
            cands.duplicates,
            vec![(older_60.to_string(), exact_60.to_string(), 1.0)]
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
