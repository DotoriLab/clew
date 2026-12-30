//! V7-04 통합 시험:
//! 1) 같은 격리 임시 HOME에서 `clew-ui --scan-json` 실행 출력과 `clew status --json`(`status_snapshot_at`)의 모든 공통 항목이 100% 일치하는지 검증한다.
//! 2) `scanner/`가 `clew/` Python 정본(`modes.json`) 직접 참조 없이 도메인 크레이트를 쓰고, `toggler/`가 외부 `clew.exe` 프로세스를 스폰하지 않는지 검증한다.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clew_consent::{request_approval_with_options_at, ConsentAction, ConsentRequest};
use clew_contracts::{
    parse_utc_timestamp_secs, validate_status_snapshot_json, AgentId, ConsentValue,
};
use clew_install::{
    install_with_warnings_at, pause_collection_at, record_consent_at, FakeUserPathBackend,
    InstallOptions,
};
use clew_observe::status_snapshot_at;
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::{json, Value};

const FIXED_NOW: &str = "2026-12-29T05:00:00Z";
const SCANNER_MOD_SRC: &str = include_str!("../src/scanner/mod.rs");
const TOGGLER_MOD_SRC: &str = include_str!("../src/toggler/mod.rs");

fn make_os_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-ui-v704-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn scanner_and_toggler_delegate_to_domain_crates_without_python_json_or_cli_spawn() {
    assert!(
        !SCANNER_MOD_SRC.contains("clew/core/modes.json"),
        "scanner/mod.rs에 삭제 예정인 clew/core/modes.json 경로 참조가 남으면 안 됨"
    );
    assert!(
        !TOGGLER_MOD_SRC.contains("Command::new"),
        "toggler/mod.rs는 외부 clew.exe 프로세스 스폰 대신 도메인 크레이트를 직접 호출해야 함"
    );
}

#[test]
fn scan_json_matches_clew_status_json_across_all_shared_fields() {
    let sb = make_os_temp_sandbox("parity");
    let home = sb.join("home");
    let local_base = sb.join("local");
    #[cfg(target_os = "macos")]
    let local_clew = home
        .join("Library")
        .join("Application Support")
        .join("clew");
    #[cfg(not(target_os = "macos"))]
    let local_clew = local_base.join("clew");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local_clew).unwrap();

    // 3대 에이전트 기본 폴더 및 스킬·공용 풀(SKILL.md 없는 빈 폴더 포함) 구성
    write_file(
        &home,
        ".claude/skills/alpha/SKILL.md",
        "---\ndescription: \"알파 스킬 설명\"\n---\n본문\n",
    );
    write_file(
        &home,
        ".agents/skills/beta/SKILL.md",
        "---\ndescription: |\n  베타 여러 줄\n  스킬 설명\n---\n",
    );
    write_file(
        &home,
        ".gemini/config/skills/gamma/SKILL.md",
        "---\ndescription: '감마 스킬'\n---\n",
    );
    write_file(
        &home,
        ".clew/skills/spec/SKILL.md",
        "---\ndescription: \"스펙 스킬\"\n---\n",
    );
    write_file(
        &home,
        ".clew/skills/anvil/SKILL.md",
        "---\ndescription: \"앤빌 스킬\"\n---\n",
    );
    // SKILL.md가 없는 빈 폴더는 clew status --json의 pool_skill_count에서 제외된다.
    fs::create_dir_all(home.join(".clew/skills/empty_not_a_skill")).unwrap();

    // 최초 설치(임시 HOME + FakeUserPathBackend + 무창)로 profile 저장소와 관리 구간 생성
    let req = ConsentRequest::for_action(&ConsentAction::InitFirstInstall, "init", "test init")
        .with_assume_yes(true)
        .with_targets(vec![home.join(".clew")]);
    let approval =
        request_approval_with_options_at(&home, &req, true, true, Some(FIXED_NOW)).unwrap();

    let fake_bin_dir = sb.join("bins");
    fs::create_dir_all(&fake_bin_dir).unwrap();
    let self_exe = std::env::current_exe().unwrap();
    for stem in ["clew", "clew-hook", "clew-sh", "clew-ui"] {
        let name = if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        };
        fs::copy(&self_exe, fake_bin_dir.join(name)).unwrap();
    }

    let opts = InstallOptions {
        agents: vec![AgentId::Claude, AgentId::Codex, AgentId::Antigravity],
        orca: false,
        orca_vault: None,
        with_extras: Vec::new(),
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&approval),
        first_install: true,
        bin_src_dir: Some(fake_bin_dir),
        env_bin_src_dir: None,
        dev_repo_root: None,
        cmd_prefix_override: None,
        orca_profiles_override: Some(Vec::new()),
        local_data_dir: local_clew.clone(),
        test_now: Some(FIXED_NOW.to_string()),
    };
    let mut warnings = Vec::new();
    let mut fake_path = FakeUserPathBackend::default();
    install_with_warnings_at(&home, &opts, &mut fake_path, &mut warnings).unwrap();

    // 활성 모드 + 동의/일시정지 + 신호 + 대기열(활성 1 · 보류 1 · 만료 1)
    write_file(
        &home,
        ".clew/mode.json",
        "{\"v\": 1, \"active\": [\"core\", \"ui\"]}\n",
    );
    record_consent_at(&local_clew, ConsentValue::Yes, Some(FIXED_NOW)).unwrap();
    pause_collection_at(&local_clew).unwrap();

    write_file(
        &local_clew,
        "signals/signals.claude.jsonl",
        "{\"v\":1,\"ts\":\"2026-12-28T10:00:00Z\",\"agent\":\"claude\",\"kind\":\"turn_start\",\"proj\":\"p1\"}\n\
         {\"v\":1,\"ts\":\"2026-12-29T04:30:00Z\",\"agent\":\"claude\",\"kind\":\"turn_end\",\"proj\":\"p1\"}\n",
    );

    let active_id = "20261228T120000Z-a1b2c3";
    let snoozed_id = "20261228T130000Z-d4e5f6";
    let expired_id = "20261101T000000Z-001122";
    for (pid, created, snooze) in [
        (active_id, "2026-12-28T12:00:00Z", Value::Null),
        (
            snoozed_id,
            "2026-12-28T13:00:00Z",
            json!("2026-12-31T00:00:00Z"),
        ),
        (expired_id, "2026-11-01T00:00:00Z", Value::Null),
    ] {
        let entry = json!({
            "v": 1,
            "id": pid,
            "created": created,
            "agent": "claude",
            "kind": "append",
            "summary": format!("제안 {pid}"),
            "preview": "+ 규칙 줄",
            "snoozed_until": snooze,
            "payload": {"target": format!("rules/{pid}.md"), "op": "append", "text": "규칙"}
        });
        write_file(
            &home,
            &format!(".clew/pending/{pid}.json"),
            &entry.to_string(),
        );
    }

    // 1) 정본 `clew status --json` 스냅샷 계산 및 스키마 검증 (+ 실제 `clew` CLI 바이너리가 있으면 자식 프로세스 출력도 대조)
    let now_secs = parse_utc_timestamp_secs(FIXED_NOW).unwrap();
    let status_snap = status_snapshot_at(&home, &local_clew, now_secs).unwrap();
    let status_raw = serde_json::to_string_pretty(&status_snap).unwrap();
    validate_status_snapshot_json(&status_raw).expect("status snapshot 스키마 통과");
    let mut status_val: Value = serde_json::from_str(&status_raw).unwrap();

    let ui_exe = env!("CARGO_BIN_EXE_clew-ui");
    let clew_bin_name = if cfg!(windows) { "clew.exe" } else { "clew" };
    let sibling_clew = Path::new(ui_exe)
        .parent()
        .map(|dir| dir.join(clew_bin_name))
        .filter(|p| p.is_file());
    if let Some(clew_exe) = sibling_clew {
        let cli_out = Command::new(&clew_exe)
            .args(["status", "--json"])
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("LOCALAPPDATA", &local_base)
            .env("XDG_DATA_HOME", &local_base)
            .env("CLEW_TEST_NOW", FIXED_NOW)
            .env("CLEW_NO_WINDOW", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("clew status --json 실행");
        assert!(
            cli_out.status.success(),
            "clew status --json 실패: {}",
            String::from_utf8_lossy(&cli_out.stderr)
        );
        let cli_raw = String::from_utf8(cli_out.stdout).expect("clew status UTF-8");
        validate_status_snapshot_json(&cli_raw).expect("실제 clew CLI status --json 스키마 통과");
        let cli_val: Value = serde_json::from_str(&cli_raw).expect("clew CLI JSON 파싱");
        assert_eq!(
            cli_val, status_val,
            "실제 `clew status --json` 출력과 `clew_observe::status_snapshot_at` 일치"
        );
        status_val = cli_val;
    }

    // 2) 실제 `clew-ui --scan-json` 자식 프로세스 실행 (창 없음, 격리 HOME)
    let out = Command::new(ui_exe)
        .arg("--scan-json")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("LOCALAPPDATA", &local_base)
        .env("XDG_DATA_HOME", &local_base)
        .env("CLEW_TEST_NOW", FIXED_NOW)
        .env("CLEW_NO_WINDOW", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("clew-ui --scan-json 실행");
    assert!(
        out.status.success(),
        "clew-ui --scan-json 실패: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ui_val: Value = serde_json::from_slice(&out.stdout).expect("clew-ui JSON 파싱");

    // 3) 모든 공통 스냅샷 필드 1:1 일치 검증
    assert_eq!(ui_val["pending_count"], json!(1));
    for key in [
        "v",
        "pending_count",
        "rule_count",
        "last_signal",
        "collection",
        "signals",
        "active_modes",
        "available_modes",
        "pool_skill_count",
    ] {
        assert_eq!(
            ui_val[key], status_val[key],
            "`clew-ui --scan-json`과 `clew status --json`의 `{key}` 불일치"
        );
    }

    let ui_costs = ui_val["token_costs"].as_array().expect("ui token_costs");
    let st_costs = status_val["token_costs"]
        .as_array()
        .expect("status token_costs");
    assert_eq!(ui_costs.len(), st_costs.len());
    for (u, s) in ui_costs.iter().zip(st_costs.iter()) {
        assert_eq!(
            u["agent"].as_str().unwrap().to_ascii_lowercase(),
            s["agent"].as_str().unwrap()
        );
        for metric in [
            "region_bytes",
            "region_tokens",
            "file_bytes",
            "file_tokens",
            "skill_tokens",
            "agent_tokens",
            "total_tokens",
            "synced",
        ] {
            assert_eq!(
                u[metric], s[metric],
                "에이전트 {}의 `{metric}` 비용 불일치 (ui={u}, status={s})",
                s["agent"]
            );
        }
    }

    let _ = fs::remove_dir_all(&sb);
}
