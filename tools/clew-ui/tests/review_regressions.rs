//! V7 Wave 1 독립 리뷰(Opus 5.6) 트랙 1B 회귀 시험:
//! - [중대 4] `Preview` 뒤 제안 파일 변조(TOCTOU) 시 `ChangedDuringConfirm`으로 거부 및 원본 보존
//! - [중대 5] `UpgradePacks`가 `Preview` 단계에서 스테이징해 이름·출처·커밋 SHA·본문 요약을 노출하고 번들을 고정
//! - [중대 6] & [경미 7] `ReviewResult` 확인 창 닫힘 보장, 토글 전용 가역 문구(`reversible`), `toggler` 읽기 전용 PATH 스냅샷

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clew_consent::{
    record_new_profile_commits_at, request_approval_with_options_at, ConsentAction, ConsentRequest,
};
use clew_contracts::{sha256_hex, AgentId};
use clew_install::{install_with_warnings_at, FakeUserPathBackend, InstallOptions};
use clew_platform::{os_temp_candidates, real_account_home};
use clew_ui::ui::{asset, App};
use serde_json::{json, Value};

const FIXED_NOW: &str = "2026-12-29T07:00:00Z";

fn make_os_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-ui-v7rev-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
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

fn setup_home(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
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
        local_data_dir: local_clew,
        test_now: Some(FIXED_NOW.to_string()),
    };
    let mut warnings = Vec::new();
    let mut fake_path = FakeUserPathBackend::new(String::new(), 0);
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

    write_file(
        &home,
        ".claude/skills/user-skill/SKILL.md",
        "---\ndescription: \"사용자 스킬\"\n---\n",
    );
    (sb, home, local_base)
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git 실행");
    assert!(
        out.status.success(),
        "git {:?} 실패: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn major4_reject_and_snooze_abort_with_changed_during_confirm_when_proposal_mutated() {
    let (sb, home, local_base) = setup_home("toctou");
    let pid = "20261228T150000Z-abcdef";
    let prop_rel = format!(".clew/pending/{pid}.json");
    let original = json!({
        "v": 1,
        "id": pid,
        "created": "2026-12-28T15:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": "원래 사소한 제안",
        "preview": "+ 사소한 규칙",
        "payload": {"target": format!("rules/{pid}.md"), "op": "append", "text": "agents: claude\n\n사소한 규칙\n"}
    })
    .to_string();
    write_file(&home, &prop_rel, &original);

    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    send(&mut app, json!({"type": "Scan"}));

    // 1) 거절(RejectProposal) 미리보기 직후 제안 파일이 변조되면 Apply가 거부하고 변조된 파일을 지우지 않아야 한다.
    let p_rej = send(
        &mut app,
        json!({"type": "Preview", "action": {"kind": "RejectProposal", "id": pid}}),
    );
    assert_eq!(p_rej["type"], "Preview");
    let rej_id = p_rej["id"].as_str().unwrap().to_string();
    let rej_tok = p_rej["token"].as_str().unwrap().to_string();

    let tampered = json!({
        "v": 1,
        "id": pid,
        "created": "2026-12-28T15:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": "확인 중 바뀐 중요 제안",
        "preview": "+ 중요 규칙",
        "payload": {"target": format!("rules/{pid}.md"), "op": "append", "text": "agents: claude\n\n중요 규칙\n"}
    })
    .to_string();
    write_file(&home, &prop_rel, &tampered);

    assert_eq!(
        send(
            &mut app,
            json!({"type": "Apply", "id": rej_id, "token": rej_tok})
        )["type"],
        "Applying"
    );
    let done_rej = wait_done(&mut app);
    assert_eq!(
        done_rej["notice"][0], false,
        "Preview 뒤 파일이 변조된 제안 거절은 거부되어야 함: {done_rej}"
    );
    let err_msg = done_rej["notice"][1].as_str().unwrap_or("");
    assert!(
        err_msg.contains("ChangedDuringConfirm") || err_msg.contains("바뀌었다"),
        "TOCTOU 거부 사유가 드러나야 함: {err_msg}"
    );
    assert_eq!(
        fs::read_to_string(home.join(&prop_rel)).unwrap(),
        tampered,
        "거절이 중단되어 제안 파일이 삭제되지 않고 보존되어야 함"
    );

    // 2) 보류(SnoozeProposal) 역시 Preview 뒤 제안 파일이 변조되면 Apply가 거부하고 원본을 덮어쓰지 않아야 한다.
    let p_snz = send(
        &mut app,
        json!({"type": "Preview", "action": {"kind": "SnoozeProposal", "id": pid, "days": 7}}),
    );
    assert_eq!(p_snz["type"], "Preview");
    let snz_id = p_snz["id"].as_str().unwrap().to_string();
    let snz_tok = p_snz["token"].as_str().unwrap().to_string();

    let tampered2 = tampered.replace("중요 제안", "두 번째 변조 제안");
    write_file(&home, &prop_rel, &tampered2);

    assert_eq!(
        send(
            &mut app,
            json!({"type": "Apply", "id": snz_id, "token": snz_tok})
        )["type"],
        "Applying"
    );
    let done_snz = wait_done(&mut app);
    assert_eq!(done_snz["notice"][0], false);
    assert_eq!(fs::read_to_string(home.join(&prop_rel)).unwrap(), tampered2);

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn major5_upgrade_packs_stages_at_preview_and_displays_name_source_sha_and_summary() {
    let (sb, home, local_base) = setup_home("pack-stage");
    let upstream = sb.join("upstream-ext-pack");
    fs::create_dir_all(&upstream).unwrap();
    run_git(&upstream, &["init"]);
    run_git(&upstream, &["config", "user.name", "test"]);
    run_git(&upstream, &["config", "user.email", "noreply@example.com"]);

    let v1_md = "---\ndescription: \"외부 팩 v1\"\n---\n초기 본문 v1\n";
    write_file(&upstream, "SKILL.md", v1_md);
    run_git(&upstream, &["add", "SKILL.md"]);
    run_git(&upstream, &["commit", "-m", "v1"]);
    let sha1 = run_git(&upstream, &["rev-parse", "HEAD"]);

    let posix_up = upstream.to_string_lossy().replace('\\', "/");
    let source_url = if posix_up.starts_with('/') {
        format!("file://{posix_up}")
    } else {
        format!("file:///{posix_up}")
    };

    for root in [".claude/skills", ".agents/skills", ".gemini/config/skills"] {
        let rel_md = format!("{root}/ext-pack/SKILL.md");
        write_file(&home, &rel_md, v1_md);
        let mark = json!({
            "v": 1,
            "name": "ext-pack",
            "source": source_url,
            "commit": sha1,
            "license": "MIT",
            "files": { "SKILL.md": sha256_hex(v1_md.as_bytes()) }
        });
        write_file(
            &home,
            &format!("{root}/ext-pack/.clew-pack.json"),
            &mark.to_string(),
        );
    }

    // 업스트림에 v2 커밋 생성
    let v2_md = "---\ndescription: \"외부 팩 v2\"\n---\n검토된 업그레이드 본문 v2\n";
    write_file(&upstream, "SKILL.md", v2_md);
    run_git(&upstream, &["add", "SKILL.md"]);
    run_git(&upstream, &["commit", "-m", "v2"]);
    let sha2 = run_git(&upstream, &["rev-parse", "HEAD"]);
    assert_ne!(sha1, sha2);

    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    send(&mut app, json!({"type": "Scan"}));

    let prev = send(
        &mut app,
        json!({"type": "Preview", "action": {"kind": "UpgradePacks"}}),
    );
    assert_eq!(
        prev["type"], "Preview",
        "UpgradePacks 미리보기 실패: {prev}"
    );
    assert_eq!(prev["tier"], 2);
    assert_eq!(prev["reversible"], false);

    let preview_body = prev["preview"].as_str().unwrap();
    assert!(
        preview_body.contains("ext-pack"),
        "미리보기에 팩 이름이 있어야 함: {preview_body}"
    );
    assert!(
        preview_body.contains(&source_url),
        "미리보기에 출처 주소가 있어야 함: {preview_body}"
    );
    assert!(
        preview_body.contains(&sha2),
        "미리보기에 스테이징된 목표 40자 커밋 SHA가 있어야 함: {preview_body}"
    );
    assert!(
        preview_body.contains("SKILL.md"),
        "미리보기에 스테이징된 파일/본문 요약이 있어야 함: {preview_body}"
    );

    // 미리보기 직후 업스트림에 미검토 v3 커밋이 추가되어도 이미 스테이징된 번들은 sha2에 고정되며,
    // 무인 등급 2 거절 시 설치된 팩은 sha1 그대로 보존된다.
    write_file(
        &upstream,
        "SKILL.md",
        "---\ndescription: \"v3\"\n---\n미검토 v3\n",
    );
    run_git(&upstream, &["add", "SKILL.md"]);
    run_git(&upstream, &["commit", "-m", "v3"]);
    let sha3 = run_git(&upstream, &["rev-parse", "HEAD"]);
    assert_ne!(sha2, sha3);

    let uid = prev["id"].as_str().unwrap().to_string();
    let utok = prev["token"].as_str().unwrap().to_string();
    assert_eq!(
        send(&mut app, json!({"type": "Apply", "id": uid, "token": utok}))["type"],
        "Applying"
    );
    let done = wait_done(&mut app);
    assert_eq!(done["notice"][0], false);
    let installed_mark =
        fs::read_to_string(home.join(".claude/skills/ext-pack/.clew-pack.json")).unwrap();
    assert!(installed_mark.contains(&sha1) && !installed_mark.contains(&sha3));

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn major6_and_minor7_ui_assets_close_review_dialog_and_gate_reversible_note() {
    let (sb, home, local_base) = setup_home("ui-flags");
    let pid = "20261228T160000Z-123456";
    write_file(
        &home,
        &format!(".clew/pending/{pid}.json"),
        &json!({
            "v": 1,
            "id": pid,
            "created": "2026-12-28T16:00:00Z",
            "agent": "claude",
            "kind": "append",
            "summary": "제안",
            "preview": "+ 규칙",
            "payload": {"target": format!("rules/{pid}.md"), "op": "append", "text": "agents: claude\n\n규칙\n"}
        })
        .to_string(),
    );

    let mut app =
        App::new_headless_for_test(home.clone(), Some(local_base), Some(FIXED_NOW.to_string()));
    let scan = send(&mut app, json!({"type": "Scan"}));
    let skill_id = scan["report"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "user-skill")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let toggle_prev = send(&mut app, json!({"type": "PreviewToggle", "id": skill_id}));
    assert_eq!(
        toggle_prev["reversible"], true,
        "토글 미리보기만 reversible == true여야 함"
    );

    for non_toggle in [
        json!({"type": "Preview", "action": {"kind": "RejectProposal", "id": pid}}),
        json!({"type": "Preview", "action": {"kind": "SnoozeProposal", "id": pid, "days": 7}}),
        json!({"type": "Preview", "action": {"kind": "ApproveProposal", "id": pid}}),
        json!({"type": "Preview", "action": {"kind": "ApplyMode", "mode": "core"}}),
    ] {
        let p = send(&mut app, non_toggle.clone());
        assert_eq!(p["type"], "Preview");
        assert_eq!(
            p["reversible"], false,
            "비토글 변이는 reversible == false여야 함: {non_toggle}"
        );
    }

    let app_js = std::str::from_utf8(asset("/app.js").unwrap().1).unwrap();
    let review_idx = app_js
        .find("ReviewResult(message)")
        .expect("ReviewResult 핸들러");
    let review_slice = &app_js[review_idx..review_idx + 220];
    assert!(
        review_slice.contains("$(\"confirm\").close()"),
        "ReviewResult 첫머리에서 확인 창을 닫아야 함: {review_slice}"
    );

    let index_html = std::str::from_utf8(asset("/index.html").unwrap().1).unwrap();
    let panel_js = std::str::from_utf8(asset("/panel.js").unwrap().1).unwrap();
    assert!(index_html.contains("id=\"confirm-note\""));
    assert!(panel_js.contains("confirm-note") && panel_js.contains("message.reversible"));

    let _ = fs::remove_dir_all(&sb);
}
