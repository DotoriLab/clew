//! 주간 카운터(`stats.json`) 읽기 및 `clew report` 행 포맷 (`clew/core/stats.py` · `clew/commands/report.py` 대응).

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use clew_kernel::atomic::strip_bom;
use clew_kernel::clock::{now_utc, unix_days_from_ymd, ymd_from_unix_days, UtcDateTime};
use clew_kernel::paths::stats_file;
use serde_json::Value;

pub const WEEKS_KEPT: usize = 12;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WeekCounts {
    pub approve: u64,
    pub reject: u64,
    pub edit: u64,
}

/// Unix epoch 일수(`1970-01-01 == 0`)를 ISO 8601 주차(`%G-W%V`)로 변환한다 (`stats.py:week_of`).
pub fn iso_week_of_unix_days(unix_days: i64) -> String {
    // 1970-01-01은 목요일(월=0 기준 3)이다.
    let weekday_mon0 = (unix_days + 3).rem_euclid(7);
    let thursday_days = unix_days + (3 - weekday_mon0);
    let (iso_year, _, _) = ymd_from_unix_days(thursday_days);
    let jan1_days = unix_days_from_ymd(iso_year, 1, 1);
    let iso_week = ((thursday_days - jan1_days) / 7) + 1;
    format!("{iso_year:04}-W{iso_week:02}")
}

pub fn iso_week_of(now: &UtcDateTime) -> String {
    iso_week_of_unix_days(now.unix_secs.div_euclid(86_400))
}

/// 현재 주부터 과거로 `weeks`개의 ISO 주차 문자열을 돌려준다 (`stats.py:_recent`).
pub fn recent_iso_weeks(weeks: usize, now: &UtcDateTime) -> Vec<String> {
    let base_days = now.unix_secs.div_euclid(86_400);
    (0..weeks)
        .map(|back| iso_week_of_unix_days(base_days - (back as i64) * 7))
        .collect()
}

fn parse_non_negative_int(val: Option<&Value>) -> u64 {
    // JSON `true`/`false`는 `as_i64`가 `None`이므로 Python `type(x) is int and x >= 0`과 동일하다.
    match val.and_then(Value::as_i64) {
        Some(n) if n >= 0 => n as u64,
        _ => 0,
    }
}

fn parse_week_counts(val: Option<&Value>) -> WeekCounts {
    let Some(obj) = val.and_then(Value::as_object) else {
        return WeekCounts::default();
    };
    WeekCounts {
        approve: parse_non_negative_int(obj.get("approve")),
        reject: parse_non_negative_int(obj.get("reject")),
        edit: parse_non_negative_int(obj.get("edit")),
    }
}

/// `stats.json`을 읽는다. 파일 없음 · UTF-8 디코딩 오류 · 깨진 JSON · `v != 1`은 모두 빈 값(0)으로 처리하고,
/// 권한 거부 · 디렉터리 충돌 등 실제 `OSError`만 `Err`로 돌려준다 (`stats.py:_load` · `read`).
pub fn read_stats_at(
    path: &Path,
    weeks: usize,
    now: &UtcDateTime,
) -> io::Result<Vec<(String, WeekCounts)>> {
    let recent = recent_iso_weeks(weeks, now);
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(recent
                .into_iter()
                .map(|w| (w, WeekCounts::default()))
                .collect());
        }
        Err(err) => return Err(err),
    };
    let parsed_weeks = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(strip_bom(text)).ok())
        .and_then(|val| {
            let obj = val.as_object()?;
            let v_ok = obj.get("v").and_then(Value::as_i64) == Some(1);
            v_ok.then(|| obj.get("weeks").and_then(Value::as_object).cloned())
                .flatten()
        });

    Ok(recent
        .into_iter()
        .map(|week| {
            let counts = parsed_weeks
                .as_ref()
                .map(|m| parse_week_counts(m.get(&week)))
                .unwrap_or_default();
            (week, counts)
        })
        .collect())
}

pub fn read_stats(weeks: usize) -> io::Result<Vec<(String, WeekCounts)>> {
    let now = now_utc();
    read_stats_at(&stats_file(), weeks, &now)
}

pub fn zero_stats(weeks: usize, now: &UtcDateTime) -> Vec<(String, WeekCounts)> {
    recent_iso_weeks(weeks, now)
        .into_iter()
        .map(|w| (w, WeekCounts::default()))
        .collect()
}

pub fn format_report_line(week: &str, counts: &WeekCounts) -> String {
    let corrections = counts.reject + counts.edit;
    format!(
        "clew 주간 보고 {week}: 교정 {corrections}건 (거절 {} · 수정 {}) · 승인 {}건",
        counts.reject, counts.edit, counts.approve
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_kernel::clock::parse_iso8601_utc;

    #[test]
    fn computes_iso_weeks_at_year_boundaries_and_tolerates_corrupt_stats_files() {
        let dec4 = parse_iso8601_utc("2026-12-04T00:00:00Z").unwrap();
        assert_eq!(iso_week_of(&dec4), "2026-W49");

        let jan1_2027 = parse_iso8601_utc("2027-01-01T00:00:00Z").unwrap();
        assert_eq!(iso_week_of(&jan1_2027), "2026-W53");

        let dec29_2025 = parse_iso8601_utc("2025-12-29T00:00:00Z").unwrap();
        assert_eq!(iso_week_of(&dec29_2025), "2026-W01");

        let dir = std::env::temp_dir().join(format!("clew-obs-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stats.json");

        // 부적절한 타입(bool, 음수, 문자열)은 0으로 읽는다.
        fs::write(
            &path,
            r#"{"v":1,"weeks":{"2026-W49":{"approve":true,"reject":-1,"edit":"3"},"2026-W48":{"approve":2,"reject":1,"edit":4}}}"#,
        )
        .unwrap();
        let rows = read_stats_at(&path, 2, &dec4).unwrap();
        assert_eq!(rows[0], ("2026-W49".into(), WeekCounts::default()));
        assert_eq!(
            rows[1],
            (
                "2026-W48".into(),
                WeekCounts {
                    approve: 2,
                    reject: 1,
                    edit: 4,
                }
            )
        );

        // 비-UTF8 바이트열도 예외 없이 0 카운터로 복구한다.
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(
            read_stats_at(&path, 1, &dec4).unwrap(),
            vec![("2026-W49".into(), WeekCounts::default())]
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
