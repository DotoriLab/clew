//! 시계 주입 모듈 (`CLEW_TEST_NOW`는 임시 HOME일 때만 동작, 실환경 위조 방지).

use std::env;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::paths::{home_dir, is_temp_home_for};

pub const TEST_NOW_ENV: &str = "CLEW_TEST_NOW";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub unix_secs: i64,
    pub subsec_nanos: u32,
}

impl UtcDateTime {
    pub fn format_iso_utc(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    pub fn format_date_iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn format_compact_utc(&self) -> String {
        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    pub fn timestamp_f64(&self) -> f64 {
        (self.unix_secs as f64) + (f64::from(self.subsec_nanos) / 1_000_000_000.0)
    }

    pub fn to_system_time(&self) -> SystemTime {
        if self.unix_secs >= 0 {
            UNIX_EPOCH + Duration::new(self.unix_secs as u64, self.subsec_nanos)
        } else {
            let abs = self.unix_secs.unsigned_abs();
            UNIX_EPOCH
                .checked_sub(Duration::from_secs(abs))
                .unwrap_or(UNIX_EPOCH)
        }
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 if is_leap(year) => Some(29),
        2 => Some(28),
        _ => None,
    }
}

/// Howard Hinnant의 proleptic Gregorian `days_from_civil` (1970-01-01 = 0).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + i64::from(doe) - 719_468
}

/// Howard Hinnant의 proleptic Gregorian `civil_from_days` (0 = 1970-01-01).
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m, d)
}

pub fn from_unix_timestamp(unix_secs: i64, subsec_nanos: u32) -> UtcDateTime {
    let days = unix_secs.div_euclid(86_400);
    let sod = unix_secs.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let hour = sod / 3600;
    let minute = (sod % 3600) / 60;
    let second = sod % 60;
    UtcDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        unix_secs,
        subsec_nanos: subsec_nanos.min(999_999_999),
    }
}

/// ISO-8601 시각 문자열(`YYYY-MM-DDTHH:MM:SS`, `Z`, `±HH:MM`, 소수점 초 지원)을 UTC로 해석한다.
pub fn parse_iso8601_utc(raw: &str) -> Option<UtcDateTime> {
    let s = raw.trim();
    let b = s.as_bytes();
    if b.len() < 19
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: u32 = s[11..13].parse().ok()?;
    let minute: u32 = s[14..16].parse().ok()?;
    let second: u32 = s[17..19].parse().ok()?;
    let max_day = days_in_month(year, month)?;
    if day == 0 || day > max_day || hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    let mut rest = &s[19..];
    let mut nanos: u32 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits_len = after_dot.bytes().take_while(|c| c.is_ascii_digit()).count();
        if digits_len == 0 {
            return None;
        }
        let mut frac = after_dot[..digits_len.min(9)].to_string();
        while frac.len() < 9 {
            frac.push('0');
        }
        nanos = frac.parse().ok()?;
        rest = &after_dot[digits_len..];
    }

    let offset_secs: i64 = if rest.is_empty() || rest.eq_ignore_ascii_case("Z") {
        0
    } else if rest.len() == 6
        && matches!(rest.as_bytes()[0], b'+' | b'-')
        && rest.as_bytes()[3] == b':'
    {
        let sign = if rest.as_bytes()[0] == b'+' {
            1i64
        } else {
            -1i64
        };
        let oh: u32 = rest[1..3].parse().ok()?;
        let om: u32 = rest[4..6].parse().ok()?;
        if oh > 23 || om > 59 {
            return None;
        }
        sign * i64::from(oh * 3600 + om * 60)
    } else {
        return None;
    };

    let days = days_from_civil(year, month, day);
    let local_secs = days * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    let utc_secs = local_secs - offset_secs;
    Some(from_unix_timestamp(utc_secs, nanos))
}

fn wall_clock_utc() -> UtcDateTime {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => from_unix_timestamp(dur.as_secs() as i64, dur.subsec_nanos()),
        Err(_) => from_unix_timestamp(0, 0),
    }
}

/// 지정한 `candidate_home`과 `test_now` 값으로 현재 시각을 계산한다.
pub fn resolve_now_for(candidate_home: &Path, test_now: Option<&str>) -> UtcDateTime {
    if let Some(val) = test_now {
        if !val.trim().is_empty() && is_temp_home_for(candidate_home, &[candidate_home]) {
            if let Some(parsed) = parse_iso8601_utc(val) {
                return parsed;
            }
        }
    }
    wall_clock_utc()
}

/// `clock.py:today()` 대응: 임시 HOME에서 `test_now`가 유효하면 주입된 UTC 날짜를,
/// 그렇지 않으면 OS 현지 벽시계 날짜(`(year, month, day)`)를 돌려준다.
pub fn resolve_today_for(candidate_home: &Path, test_now: Option<&str>) -> (i32, u32, u32) {
    if let Some(val) = test_now {
        if !val.trim().is_empty() && is_temp_home_for(candidate_home, &[candidate_home]) {
            if let Some(parsed) = parse_iso8601_utc(val) {
                return (parsed.year, parsed.month, parsed.day);
            }
        }
    }
    let utc = wall_clock_utc();
    if let Some(local) = clew_platform::unix_to_local_datetime(utc.unix_secs) {
        (local.year, local.month, local.day)
    } else {
        (utc.year, utc.month, utc.day)
    }
}

pub fn today_local_or_injected() -> (i32, u32, u32) {
    let home = home_dir();
    let env_val = env::var(TEST_NOW_ENV).ok();
    resolve_today_for(&home, env_val.as_deref())
}

pub fn today_yy_mm_dd() -> String {
    let (year, month, day) = today_local_or_injected();
    format!("{:02}-{:02}-{:02}", year.rem_euclid(100), month, day)
}

/// Unix epoch 일수(`1970-01-01 == 0`)를 `(year, month, day)`로 변환한다.
pub fn ymd_from_unix_days(unix_days: i64) -> (i32, u32, u32) {
    civil_from_days(unix_days)
}

/// `(year, month, day)`를 Unix epoch 일수(`1970-01-01 == 0`)로 변환한다.
pub fn unix_days_from_ymd(year: i32, month: u32, day: u32) -> i64 {
    days_from_civil(year, month, day)
}

pub fn now_utc() -> UtcDateTime {
    let home = home_dir();
    let env_val = env::var(TEST_NOW_ENV).ok();
    resolve_now_for(&home, env_val.as_deref())
}

pub fn now_system_time() -> SystemTime {
    now_utc().to_system_time()
}

pub fn now_utc_iso() -> String {
    now_utc().format_iso_utc()
}

pub fn today_utc_iso() -> String {
    now_utc().format_date_iso()
}

pub fn now_compact_stamp() -> String {
    now_utc().format_compact_utc()
}

pub fn timestamp_secs() -> i64 {
    now_utc().unix_secs
}

pub fn timestamp_f64() -> f64 {
    now_utc().timestamp_f64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_platform::{os_temp_candidates, real_account_home};
    use std::fs;

    #[test]
    fn test_now_honored_only_in_temp_home_and_ignored_in_real_home() {
        let real = real_account_home().expect("실제 계정 홈");
        let fixed = "2026-01-15T08:30:45Z";

        // 실제 계정 홈에서는 CLEW_TEST_NOW가 주어져도 무시되어야 한다.
        let on_real = resolve_now_for(&real, Some(fixed));
        assert_ne!(on_real.format_iso_utc(), fixed);

        // OS 임시 폴더 아래의 임시 HOME에서는 고정 시각이 정확히 주입된다.
        let base_temp = os_temp_candidates(&real)
            .into_iter()
            .find(|p| p.is_dir())
            .expect("존재하는 OS 임시 루트");
        let temp_home = base_temp.join(format!("clew-clock-th-{}", std::process::id()));
        fs::create_dir_all(&temp_home).unwrap();

        let injected = resolve_now_for(&temp_home, Some(fixed));
        assert_eq!(injected.format_iso_utc(), "2026-01-15T08:30:45Z");
        assert_eq!(injected.format_date_iso(), "2026-01-15");
        assert_eq!(injected.format_compact_utc(), "20260115T083045Z");

        // 타임존 오프셋(+09:00) 해석 검증
        let kst = resolve_now_for(&temp_home, Some("2026-01-15T17:30:45+09:00"));
        assert_eq!(kst.format_iso_utc(), "2026-01-15T08:30:45Z");
        assert_eq!(kst.unix_secs, injected.unix_secs);

        let _ = fs::remove_dir_all(&temp_home);
    }
}
