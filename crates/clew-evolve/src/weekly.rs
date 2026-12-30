//! 주간 읽기 전용 위생 점검 요약 포매터 및 스케줄 등록 안내 (`clew/core/weekly_audit.py` 대응, V4-09).
//! `layers.json` 경계(`clew-evolve -> [signals, queue, rules]`)를 준수하기 위해 볼트 스캔 결과는 인자로 받는다.

use std::path::Path;

use clew_queue::count_queue_at;
use clew_rules::turn_costs_at;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeeklyVaultSection {
    Scanned {
        total_notes: usize,
        stale_notes: Vec<String>,
        orphan_notes: Vec<String>,
    },
    Unconfigured,
}

/// 읽기 전용 주간 위생 리포트(토큰 · 대기열 · 볼트)를 한국어 요약 문자열로 만든다 (`weekly_audit.py:format_weekly_digest`).
pub fn format_weekly_digest_with(
    home: &Path,
    stale_days: u32,
    vault: &WeeklyVaultSection,
) -> String {
    format_weekly_digest_with_audit(home, stale_days, vault, &[])
}

/// V4-13 보안·운영 감사 요약 항목(비어 있으면 기존 출력과 100% 동일)을 포함한 주간 리포트를 만든다.
pub fn format_weekly_digest_with_audit(
    home: &Path,
    stale_days: u32,
    vault: &WeeklyVaultSection,
    audit_warnings: &[String],
) -> String {
    let mut lines = vec!["=== clew 주간 위생 점검 (읽기 전용 · 자동 수정 없음) ===".to_string()];

    match turn_costs_at(home) {
        Ok(rows) => {
            let sum: usize = rows.iter().map(|r| r.file_tokens).sum();
            let denom = rows.len().max(1);
            let avg = ((sum as f64) / (denom as f64)).round_ties_even() as usize;
            lines.push(format!(
                "- 전역 규칙 평균: 약 {avg} tok/턴 (에이전트 {}개)",
                rows.len()
            ));
        }
        Err(err) => {
            lines.push(format!("- 토큰 집계 건너뜀: {err}"));
        }
    }

    let q_count = count_queue_at(&home.join(".clew").join("pending"));
    lines.push(format!(
        "- 진화 대기열: {q_count}건 (`clew pending` 또는 clew-ui 대시보드에서 확인)"
    ));

    match vault {
        WeeklyVaultSection::Scanned {
            total_notes,
            stale_notes,
            orphan_notes,
        } => {
            lines.push(format!(
                "- 볼트 위생: 전체 {total_notes}개 · {stale_days}일+ 노후 {}개 · 고아(인링크 0) {}개",
                stale_notes.len(),
                orphan_notes.len()
            ));
            if !stale_notes.is_empty() {
                let top_stale = stale_notes
                    .iter()
                    .take(5)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.push(format!("  노후 상위 5개: {top_stale}"));
            }
            if !orphan_notes.is_empty() {
                let top_orphans = orphan_notes
                    .iter()
                    .take(5)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.push(format!("  고아 상위 5개: {top_orphans}"));
            }
        }
        WeeklyVaultSection::Unconfigured => {
            lines.push("- 볼트 위생: `orca.vault` 미설정으로 건너뜀".to_string());
        }
    }

    if !audit_warnings.is_empty() {
        lines.push(format!(
            "- 보안·운영 감사: 경고 {}건 (`clew doctor`에서 조치 확인)",
            audit_warnings.len()
        ));
        for warn in audit_warnings {
            lines.push(format!("  · {warn}"));
        }
    }

    lines.join("\n")
}

pub const fn schedule_hint_for_os(is_windows: bool) -> &'static str {
    if is_windows {
        concat!(
            "Windows 작업 스케줄러 등록 예시 (매주 일요일 22:00):\n",
            "  schtasks /Create /SC WEEKLY /D SUN /ST 22:00 /TN \"clew-weekly-audit\" ",
            "/TR \"%USERPROFILE%\\.clew\\bin\\clew.exe weekly --deep\""
        )
    } else {
        concat!(
            "crontab 등록 예시 (매주 일요일 22:00):\n",
            "  0 22 * * 0 ~/.clew/bin/clew weekly --deep >> ~/.clew/weekly.log 2>&1"
        )
    }
}

/// OS별 주간 작업 스케줄러 / 크론 등록 예시 문구를 돌려준다 (`weekly_audit.py:schedule_hint`).
pub const fn schedule_hint() -> &'static str {
    schedule_hint_for_os(cfg!(windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn formats_weekly_digest_and_schedule_hints() {
        let home = std::env::temp_dir().join(format!("clew-evolve-wk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".clew").join("profile")).unwrap();
        fs::write(
            home.join(".clew").join("profile").join("profile.json"),
            r#"{"agents":["claude","codex"]}"#,
        )
        .unwrap();
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        // claude=12자(3 tok), codex=8자(2 tok) -> 평균 2.5 -> banker's rounding = 2
        fs::write(
            home.join(".claude").join("CLAUDE.md"),
            "<!-- BEGIN CLEW -->\n<!-- END CLEW -->\n",
        )
        .unwrap();
        fs::write(
            home.join(".codex").join("AGENTS.md"),
            "<!-- BEGIN CLEW -->\n<!-- END CLEW -->\n",
        )
        .unwrap();

        let digest = format_weekly_digest_with(
            &home,
            60,
            &WeeklyVaultSection::Scanned {
                total_notes: 3,
                stale_notes: vec!["a.md".into()],
                orphan_notes: vec!["b.md".into()],
            },
        );
        assert!(digest.contains("=== clew 주간 위생 점검"));
        assert!(digest.contains("- 진화 대기열: 0건"));
        assert!(digest.contains("노후 상위 5개: a.md"));
        assert!(digest.contains("고아 상위 5개: b.md"));

        assert_eq!(
            schedule_hint_for_os(true),
            "Windows 작업 스케줄러 등록 예시 (매주 일요일 22:00):\n  schtasks /Create /SC WEEKLY /D SUN /ST 22:00 /TN \"clew-weekly-audit\" /TR \"%USERPROFILE%\\.clew\\bin\\clew.exe weekly --deep\""
        );
        assert_eq!(
            schedule_hint_for_os(false),
            "crontab 등록 예시 (매주 일요일 22:00):\n  0 22 * * 0 ~/.clew/bin/clew weekly --deep >> ~/.clew/weekly.log 2>&1"
        );

        let _ = fs::remove_dir_all(&home);
    }
}
