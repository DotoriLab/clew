//! V7-05 통합 시험:
//! 1) 모든 상태 변경 IPC가 `Preview`(미리보기 + 64자 SHA-256 `token` + `tier`) → `Apply`(`id` + `token` 일치 필수) 2단계를 강제하는지 검증한다.
//! 2) `Preview` 없는 직접 `Apply`, 잘못된/빈/재사용 `token`, 구 1단계 변이 요청이 모두 닫힘(Error)으로 거부되는지 검증한다.
//! 3) 등급 2 변이(선택 기능/가드 해제, 훅 해제, `clew-sh` MCP 해제, 규칙 제안 승인, 압축본 승인)가 `clew-consent` 등급 2 승인을 거치며,
//!    OS 인증 승인 없이는(`CLEW_TEST_AUTO_APPROVE=1`이 켜진 임시 HOME에서도!) 반드시 거부되고 디스크가 불변인지 검증한다.
//!    (모든 시험은 OS 임시 폴더 아래 격리 HOME과 `CLEW_NO_WINDOW=1` 무창 모드로 실행해 실제 창을 절대 띄우지 않는다.)

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clew_consent::{
    approvals_file_at, record_new_profile_commits_at, request_approval_with_options_at,
    ConsentAction, ConsentRequest,
};
use clew_contracts::AgentId;
use clew_install::{install_with_warnings_at, FakeUserPathBackend, InstallOptions};
use clew_platform::{os_temp_candidates, real_account_home};
use clew_ui::ui::App;
use serde_json::{json, Value};

const FIXED_NOW: &str = "2026-12-29T06:00:00Z";

fn make_os_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-ui-v705-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    if !root.exists() {
        return out;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn send(app: &mut App, msg: Value) -> Value {
    serde_json::to_value(app.handle(&msg.to_string())).unwrap()
}

fn wait_done(app: &mut App) -> Value {
    loop {
        if let Some(resp) = app.poll() {
            return serde_json::to_value(resp).unwrap();
        }
        std::thread::yield_now();
    }
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn setup_initialized_home(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let sb = make_os_temp_sandbox(tag);
    let home = sb.join("home");
    let local_base = sb.join("local");
    let local_clew = local_base.join("clew");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local_clew).unwrap();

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
        with_extras: vec!["verify-gate".to_string()],
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&approval),
        first_install: true,
        bin_src_dir: Some(fake_bin_dir),
        env_bin_src_dir: None,
        dev_repo_root: None,
        cmd_prefix_override: None,
        orca_profiles_override: Some(Vec::new()),
        local_data_dir: local_clew,
        test_now: Some(FIXED_NOW.to_string()),
    };
    let mut warnings = Vec::new();
    let mut fake_path = FakeUserPathBackend::default();
    install_with_warnings_at(&home, &opts, &mut fake_path, &mut warnings).unwrap();
    record_new_profile_commits_at(
        &home,
        None,
        approval.tier(),
        approval.action(),
        Some(approval.method()),
        Some(FIXED_NOW),
    )
    .unwrap();

    // 사용자 스킬 · 사용자 훅 · clew-sh MCP · 공용 풀 · 대기 제안 2건 추가
    write_file(
        &home,
        ".claude/skills/user-skill/SKILL.md",
        "---\ndescription: \"사용자 스킬\"\n---\n본문\n",
    );
    write_file(
        &home,
        ".clew/skills/spec/SKILL.md",
        "---\ndescription: \"스펙\"\n---\n",
    );
    write_file(
        &home,
        ".claude.json",
        r#"{"mcpServers":{"clew-sh":{"command":"clew-sh.exe"},"ext-srv":{"command":"node"}}}"#,
    );
    // .claude/settings.json에 사용자 훅 1개 병합
    let claude_settings_path = home.join(".claude/settings.json");
    let mut settings_val: Value =
        serde_json::from_str(&fs::read_to_string(&claude_settings_path).unwrap()).unwrap();
    settings_val["hooks"]["Stop"]
        .as_array_mut()
        .unwrap()
        .push(json!({"hooks": [{"type": "command", "command": "node my-user-hook.js"}]}));
    fs::write(
        &claude_settings_path,
        serde_json::to_string_pretty(&settings_val).unwrap(),
    )
    .unwrap();

    for (pid, summary) in [
        ("20261228T100000Z-111111", "첫 번째 규칙 제안"),
        ("20261228T110000Z-222222", "두 번째 규칙 제안"),
    ] {
        let entry = json!({
            "v": 1,
            "id": pid,
            "created": "2026-12-28T10:00:00Z",
            "agent": "claude",
            "kind": "append",
            "summary": summary,
            "preview": "+ agents: claude\n+\n+ 항상 검증 후 보고한다.",
            "payload": {
                "target": format!("rules/{pid}.md"),
                "op": "append",
                "text": "agents: claude\n\n항상 검증 후 보고한다.\n"
            }
        });
        write_file(
            &home,
            &format!(".clew/pending/{pid}.json"),
            &entry.to_string(),
        );
    }

    (sb, home, local_base)
}

#[test]
fn direct_apply_and_legacy_one_step_mutations_fail_closed_without_preview_token() {
    let (sb, home, local_base) = setup_initialized_home("fail-closed");
    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    let scan = send(&mut app, json!({"type": "Scan"}));
    let items = scan["report"]["items"].as_array().unwrap();
    let skill_id = items
        .iter()
        .find(|i| i["category"] == "Skill" && i["name"] == "user-skill")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let before = snapshot_tree(&home);

    // 1) Preview 없는 직접 Apply / ApplyToggle 및 구 1단계 변이 요청은 전부 즉시 Error로 거부
    for bad in [
        json!({"type": "ApplyToggle", "id": skill_id}),
        json!({"type": "ApplyToggle", "id": skill_id, "token": ""}),
        json!({"type": "ApplyToggle", "id": skill_id, "token": "0".repeat(64)}),
        json!({"type": "Apply", "id": skill_id, "token": "0".repeat(64)}),
        json!({"type": "ApproveProposal", "id": "20261228T100000Z-111111"}),
        json!({"type": "RejectProposal", "id": "20261228T100000Z-111111"}),
        json!({"type": "SnoozeProposal", "id": "20261228T100000Z-111111", "days": 7}),
        json!({"type": "ApplyCompressedProposal", "id": "20261228T100000Z-111111", "text": "압축"}),
        json!({"type": "EvolveAuto"}),
        json!({"type": "ReviewProposal", "id": "20261228T100000Z-111111"}),
        json!({"type": "ApplyMode", "mode": "core"}),
        json!({"type": "UpgradePacks"}),
    ] {
        let resp = send(&mut app, bad.clone());
        assert_eq!(
            resp["type"], "Error",
            "미리보기·토큰 없는 직접 변이가 거부되어야 함: {bad}"
        );
    }
    assert_eq!(
        snapshot_tree(&home),
        before,
        "거부된 요청은 디스크를 바꾸면 안 됨"
    );

    // 2) 유효한 Preview 후에도 토큰이 빠지거나 다르면 거부되어야 함
    let prev = send(&mut app, json!({"type": "PreviewToggle", "id": skill_id}));
    assert_eq!(prev["type"], "Preview");
    let token = prev["token"].as_str().expect("SHA-256 미리보기 토큰");
    assert!(
        is_sha256_hex(token),
        "64자 소문자 16진 SHA-256 토큰이어야 함: {token}"
    );

    let wrong_tok = send(
        &mut app,
        json!({"type": "ApplyToggle", "id": skill_id, "token": "f".repeat(64)}),
    );
    assert_eq!(wrong_tok["type"], "Error");
    assert_eq!(snapshot_tree(&home), before);

    // 3) 올바른 토큰으로 1회 적용 성공 후 같은 토큰 재사용(리플레이)은 거부
    let prev2 = send(&mut app, json!({"type": "PreviewToggle", "id": skill_id}));
    let token2 = prev2["token"].as_str().unwrap().to_string();
    let applying = send(
        &mut app,
        json!({"type": "Apply", "id": skill_id, "token": token2}),
    );
    assert_eq!(applying["type"], "Applying");
    let done = wait_done(&mut app);
    assert_eq!(done["type"], "Report");
    assert_eq!(done["notice"][0], true);
    assert!(!home.join(".claude/skills/user-skill").exists());

    let replay = send(
        &mut app,
        json!({"type": "Apply", "id": skill_id, "token": token2}),
    );
    assert_eq!(replay["type"], "Error", "사용된 미리보기 토큰 재사용 거부");

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn preview_apply_two_step_executes_snooze_reject_and_mode_via_domain_crates() {
    let (sb, home, local_base) = setup_initialized_home("tier01");
    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    send(&mut app, json!({"type": "Scan"}));

    // 1) 제안 보류 (SnoozeProposal: Preview -> Apply)
    let p_snooze = send(
        &mut app,
        json!({
            "type": "Preview",
            "action": {"kind": "SnoozeProposal", "id": "20261228T100000Z-111111", "days": 7}
        }),
    );
    assert_eq!(p_snooze["type"], "Preview");
    let snooze_id = p_snooze["id"].as_str().unwrap().to_string();
    let snooze_tok = p_snooze["token"].as_str().unwrap().to_string();
    assert!(is_sha256_hex(&snooze_tok));
    assert_eq!(
        send(
            &mut app,
            json!({"type": "Apply", "id": snooze_id, "token": snooze_tok})
        )["type"],
        "Applying"
    );
    let r_snooze = wait_done(&mut app);
    assert_eq!(r_snooze["notice"][0], true, "snooze 결과: {r_snooze}");
    let snoozed_raw =
        fs::read_to_string(home.join(".clew/pending/20261228T100000Z-111111.json")).unwrap();
    assert!(snoozed_raw.contains("snoozed_until"));

    // 2) 제안 거절 (RejectProposal 등급 1: Preview -> Apply)
    let p_reject = send(
        &mut app,
        json!({
            "type": "Preview",
            "action": {"kind": "RejectProposal", "id": "20261228T110000Z-222222"}
        }),
    );
    assert_eq!(p_reject["type"], "Preview");
    assert_eq!(p_reject["tier"], 1);
    let rej_id = p_reject["id"].as_str().unwrap().to_string();
    let rej_tok = p_reject["token"].as_str().unwrap().to_string();
    assert_eq!(
        send(
            &mut app,
            json!({"type": "Apply", "id": rej_id, "token": rej_tok})
        )["type"],
        "Applying"
    );
    let r_reject = wait_done(&mut app);
    assert_eq!(r_reject["notice"][0], true, "reject 결과: {r_reject}");
    assert!(!home
        .join(".clew/pending/20261228T110000Z-222222.json")
        .exists());

    // 3) 모드 전환 (ApplyMode 등급 1: Preview -> Apply)
    let p_mode = send(
        &mut app,
        json!({
            "type": "Preview",
            "action": {"kind": "ApplyMode", "mode": "core"}
        }),
    );
    assert_eq!(p_mode["type"], "Preview");
    assert_eq!(p_mode["tier"], 1);
    let mode_id = p_mode["id"].as_str().unwrap().to_string();
    let mode_tok = p_mode["token"].as_str().unwrap().to_string();
    assert_eq!(
        send(
            &mut app,
            json!({"type": "Apply", "id": mode_id, "token": mode_tok})
        )["type"],
        "Applying"
    );
    let r_mode = wait_done(&mut app);
    assert_eq!(r_mode["notice"][0], true, "mode 결과: {r_mode}");
    assert_eq!(r_mode["report"]["active_modes"], json!(["core"]));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn tier2_mutations_require_clew_consent_and_reject_unapproved_apply() {
    let (sb, home, local_base) = setup_initialized_home("tier2-deny");
    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    let scan = send(&mut app, json!({"type": "Scan"}));
    let items = scan["report"]["items"].as_array().unwrap();

    let extra_id = items
        .iter()
        .find(|i| i["category"] == "ClewExtra" && i["name"] == "verify-gate")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let user_hook_id = items
        .iter()
        .find(|i| i["category"] == "Hook" && i["toggleable"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let clew_sh_mcp_id = items
        .iter()
        .find(|i| i["category"] == "McpServer" && i["name"] == "clew-sh")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let before = snapshot_tree(&home);
    let audit_before = fs::read_to_string(approvals_file_at(&home)).unwrap_or_default();

    // 등급 2 변이 5종: 유효한 Preview 토큰을 받아 Apply를 호출하더라도 OS 인증(등급 2 승인)이 없으면 모두 거부되어야 함!
    let tier2_previews = [
        json!({"type": "PreviewToggle", "id": extra_id}),
        json!({"type": "PreviewToggle", "id": user_hook_id}),
        json!({"type": "PreviewToggle", "id": clew_sh_mcp_id}),
        json!({
            "type": "Preview",
            "action": {"kind": "ApproveProposal", "id": "20261228T100000Z-111111"}
        }),
        json!({
            "type": "Preview",
            "action": {
                "kind": "ApplyCompressedProposal",
                "id": "20261228T100000Z-111111",
                "text": "agents: claude\n\n압축된 규칙 본문\n"
            }
        }),
    ];

    for req in tier2_previews {
        let prev = send(&mut app, req.clone());
        assert_eq!(
            prev["type"], "Preview",
            "미리보기 성공 필요: {req} -> {prev}"
        );
        assert_eq!(
            prev["tier"], 2,
            "보호 약화 및 규칙 승인은 모두 등급 2로 분류되어야 함: {req}"
        );
        let id = prev["id"].as_str().unwrap().to_string();
        let token = prev["token"].as_str().unwrap().to_string();
        assert!(is_sha256_hex(&token));

        let applying = send(&mut app, json!({"type": "Apply", "id": id, "token": token}));
        assert_eq!(applying["type"], "Applying");
        let done = wait_done(&mut app);
        assert_eq!(done["type"], "Report");
        assert_eq!(
            done["notice"][0], false,
            "등급 2 OS 인증 없이는 Apply가 거부되어야 함: {req} -> {done}"
        );
        let err_text = done["notice"][1].as_str().unwrap_or("");
        assert!(
            err_text.contains("등급 2") || err_text.contains("OS 인증"),
            "거부 사유에 등급 2 / OS 인증 안내가 포함되어야 함: {err_text}"
        );
    }

    assert_eq!(
        snapshot_tree(&home),
        before,
        "등급 2 승인 거부 시 프로필·훅·MCP·대기열 파일이 1바이트도 바뀌면 안 됨"
    );
    let audit_after = fs::read_to_string(approvals_file_at(&home)).unwrap_or_default();
    assert_eq!(
        audit_after, audit_before,
        "거부된 등급 2 요청이 감사 기록에 승인 레코드를 남기면 안 됨"
    );

    let _ = fs::remove_dir_all(&sb);
}
