//! V6-02 · V0-13 · SEC-12 보안 경계 및 장애 복구 회귀 시험:
//! - `find_deep_cli_in_path` 상대·드라이브 상대·`cwd` 실행 파일 배제
//! - 수기 큐 파일 개인정보 차단 · 미커밋 `replace` 거부 · `.git/index.lock` 원복 · 중단 후 재실행 멱등 복구
//! - 깨진 마커 `CommittedNotSynced` 보존 · 기존 `.git/REVERT_HEAD` 충돌 보존.

use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{
    validate_approval_audit_json, AgentId, Approval, ApprovalAuditRecord, ApprovalMethod,
    ApprovalTier, AuditRecordKind,
};
use clew_evolve::{
    approve_with_audit_at, edit_approve_locked_with_audit_at, find_deep_cli_in_path,
    rollback_with_audit_at, run_deep_cli_spec, ApproveError, AuditCommitInfo, DeepCliError,
    DeepCliSpec, RollbackError,
};
use clew_kernel::clock::parse_iso8601_utc;
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_audit::approvals_file_at;
use clew_kernel::profile_repo::{init_profile_at, run_profile_git_at};
use clew_queue::{list_queue_at, prepare_edit_with_text_at, write_raw_entry_at};
use serde_json::json;

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn os_default_temp_base() -> PathBuf {
    #[cfg(windows)]
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let cand = PathBuf::from(up).join("AppData").join("Local").join("Temp");
        if cand.is_dir() {
            return cand;
        }
    }
    std::env::temp_dir()
}

fn append_audit_info(home: &Path, info: &AuditCommitInfo) {
    let path = approvals_file_at(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T00:00:00Z".to_string(),
        kind: AuditRecordKind::Commit,
        tier: info.tier,
        action: info.action.to_string(),
        method: Some(info.method),
        commit: Some(info.commit_sha.clone()),
        summary: Some(info.summary.clone()),
    };
    let line = serde_json::to_string(&rec).unwrap();
    validate_approval_audit_json(&line).unwrap();
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    existing.push_str(&line);
    existing.push('\n');
    fs::write(&path, existing).unwrap();
}

fn make_sandbox(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = os_default_temp_base().join(format!("clew-v602-sec-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let local = root.join("local");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::create_dir_all(&local).unwrap();
    assert!(is_temp_home_for(&home, &[home.as_path()]));
    init_profile_at(&home, &[AgentId::Claude]).unwrap();
    let prof = home.join(".clew").join("profile");
    let sha = run_profile_git_at(&prof, &["rev-parse", "HEAD"], None)
        .unwrap()
        .stdout_utf8_lossy()
        .trim()
        .to_string();
    let rec = ApprovalAuditRecord {
        v: 1,
        ts: "2026-12-28T00:00:00Z".to_string(),
        kind: AuditRecordKind::Baseline,
        tier: ApprovalTier::Tier2,
        action: "baseline".to_string(),
        method: Some(ApprovalMethod::OsAuth),
        commit: Some(sha),
        summary: Some("baseline".to_string()),
    };
    let path = approvals_file_at(&home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("{}\n", serde_json::to_string(&rec).unwrap())).unwrap();
    (root, home, local)
}

fn queue_append(home: &Path, id: &str, summary: &str, text: &str) {
    let pending = home.join(".clew").join("pending");
    let doc = json!({
        "v": 1,
        "id": id,
        "created": "2026-12-04T08:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": summary,
        "preview": "+ 새 규칙",
        "payload": {
            "target": format!("rules/{id}.md"),
            "op": "append",
            "text": text,
        }
    });
    write_raw_entry_at(&pending, doc.as_object().unwrap()).unwrap();
}

#[test]
fn v0_13_cli_resolution_and_approve_rollback_security_recoveries() {
    let (root, home, local) = make_sandbox("all");
    let now = parse_iso8601_utc("2026-12-04T08:00:00Z").unwrap();
    let prof = home.join(".clew").join("profile");
    let pending = home.join(".clew").join("pending");
    let claude_md = home.join(".claude").join("CLAUDE.md");
    let tier2_app = test_mint(ApprovalTier::Tier2, "approve", ApprovalMethod::OsAuth);
    let tier2_rb = test_mint(ApprovalTier::Tier2, "rollback", ApprovalMethod::OsAuth);

    // 1) V0-13 / SEC-12: 상대 PATH · 드라이브 상대 PATH · 현재 폴더(cwd) 실행 파일은 모두 배제되어야 한다.
    let fake_cwd = root.join("malicious_cwd");
    let safe_bin = root.join("safe_bin");
    fs::create_dir_all(&fake_cwd).unwrap();
    fs::create_dir_all(&safe_bin).unwrap();
    let exe_name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    fs::write(fake_cwd.join(exe_name), b"fake").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(fake_cwd.join(exe_name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let bad_path = std::env::join_paths([
        Path::new(""),
        Path::new("."),
        Path::new("rel_bin"),
        Path::new(r"\drive_rel"),
        fake_cwd.as_path(),
    ])
    .unwrap();
    assert_eq!(
        find_deep_cli_in_path(
            Some(&bad_path),
            Some(std::ffi::OsStr::new(".EXE")),
            Some(&fake_cwd),
        ),
        None
    );

    fs::write(safe_bin.join(exe_name), b"valid-stub").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(safe_bin.join(exe_name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let good_path = std::env::join_paths([fake_cwd.as_path(), safe_bin.as_path()]).unwrap();
    let spec = find_deep_cli_in_path(
        Some(&good_path),
        Some(std::ffi::OsStr::new(".EXE")),
        Some(&fake_cwd),
    )
    .unwrap();
    assert_eq!(spec.backend, "claude-haiku");
    assert_eq!(spec.program, safe_bin.join(exe_name));

    // 2) 수기 큐 파일 개인정보 차단 · 미커밋 replace 거부 · index.lock 시 수정본 보존 및 규칙 파일 롤백
    let id_priv = "20261204T090000Z-111111";
    let priv_body = concat!("열어 ", "D:", "\\work\\a.txt");
    queue_append(&home, id_priv, "개인정보 포함", priv_body);
    assert!(
        approve_with_audit_at(&home, None, id_priv, None, &tier2_app, |_| {
            panic!("검증 실패 시 감사 콜백이 호출되면 안 됨")
        })
        .unwrap_err()
        .to_string()
        .contains("개인정보:")
    );
    assert!(pending.join(format!("{id_priv}.json")).exists());
    fs::remove_file(pending.join(format!("{id_priv}.json"))).unwrap();

    let id_uncom = "20261204T090100Z-222222";
    fs::write(
        prof.join("rules").join(format!("{id_uncom}.md")),
        "agents: all\n\n미커밋\n",
    )
    .unwrap();
    let id_rep = "20261204T090200Z-333333";
    write_raw_entry_at(
        &pending,
        json!({
            "v": 1, "id": id_rep, "created": "2026-12-04T09:02:00Z", "agent": "claude",
            "kind": "replace", "summary": "교체", "preview": "diff",
            "payload": {"target": format!("rules/{id_uncom}.md"), "op": "replace", "text": "새 본문"}
        })
        .as_object()
        .unwrap(),
    )
    .unwrap();
    assert!(
        approve_with_audit_at(&home, None, id_rep, None, &tier2_app, |_| {
            panic!("검증 실패 시 감사 콜백이 호출되면 안 됨")
        })
        .unwrap_err()
        .to_string()
        .contains("replace 대상이 없다")
    );
    fs::remove_file(prof.join("rules").join(format!("{id_uncom}.md"))).unwrap();
    fs::remove_file(pending.join(format!("{id_rep}.json"))).unwrap();

    let id_lock = "20261204T090300Z-444444";
    queue_append(&home, id_lock, "잠금 시험", "원래 본문");
    let prep_ed = prepare_edit_with_text_at(&home, id_lock, "수정한 본문").unwrap();
    let idx_lock = prof.join(".git").join("index.lock");
    fs::write(&idx_lock, b"").unwrap();
    assert!(matches!(
        edit_approve_locked_with_audit_at(
            &home,
            &local,
            None,
            &prep_ed,
            &tier2_app,
            now.unix_secs,
            |_, _| Ok(()),
        ),
        Err(ApproveError::Git(_))
    ));
    assert!(!prof.join("rules").join(format!("{id_lock}.md")).exists());
    assert_eq!(
        list_queue_at(&pending, None)[0].payload.text.as_deref(),
        Some("수정한 본문")
    );
    fs::remove_file(&idx_lock).unwrap();

    // 3) 감사 기록 실패 후 재실행 시 재커밋 없이(already_committed=true) 감사 보충 후 큐 삭제·반영
    let fail_audit = approve_with_audit_at(&home, None, id_lock, None, &tier2_app, |_info| {
        Err("모의 감사 쓰기 실패".to_string())
    })
    .unwrap_err();
    assert!(matches!(
        fail_audit,
        ApproveError::CommittedNotSynced { .. }
    ));
    assert!(pending.join(format!("{id_lock}.json")).exists());
    let commits_before = run_profile_git_at(&prof, &["rev-list", "--count", "HEAD"], None)
        .unwrap()
        .stdout_utf8_lossy()
        .trim()
        .to_string();
    let recovered = approve_with_audit_at(&home, None, id_lock, None, &tier2_app, |info| {
        append_audit_info(&home, info);
        Ok(())
    })
    .unwrap();
    assert!(recovered.already_committed);
    assert!(!pending.join(format!("{id_lock}.json")).exists());
    let commits_after = run_profile_git_at(&prof, &["rev-list", "--count", "HEAD"], None)
        .unwrap()
        .stdout_utf8_lossy()
        .trim()
        .to_string();
    assert_eq!(commits_before, commits_after);

    // 4) 깨진 마커 시 CommittedNotSynced 반환 + 기존 REVERT_HEAD 충돌 보존
    let id_cns = "20261204T090400Z-555555";
    queue_append(
        &home,
        id_cns,
        "마커 손상 시험",
        "마커 손상 뒤 반영 실패 검증",
    );
    fs::write(&claude_md, b"<!-- BEGIN CLEW -->\n").unwrap();
    let cns = approve_with_audit_at(&home, None, id_cns, None, &tier2_app, |info| {
        append_audit_info(&home, info);
        Ok(())
    })
    .unwrap_err();
    assert!(matches!(cns, ApproveError::CommittedNotSynced { .. }));
    assert!(cns.to_string().contains("커밋됨 · 반영 실패"));

    let rev_head = prof.join(".git").join("REVERT_HEAD");
    fs::write(&rev_head, "0000000000000000000000000000000000000000\n").unwrap();
    assert!(matches!(
        rollback_with_audit_at(&home, None, None, &tier2_rb, |_| {
            panic!("기존 REVERT_HEAD 존재 시 감사 콜백이 호출되면 안 됨")
        }),
        Err(RollbackError::Git(_))
    ));
    assert!(
        rev_head.exists(),
        "기존 진행 중인 REVERT_HEAD는 abort하면 안 된다"
    );

    // 5) 2A-1 + 2A-5: run_deep_cli_spec 상대 경로 거부 · 환경 변수 정리 · 60ms 초과 파이프 출력 수집
    let rel_cli = DeepCliSpec {
        backend: "rel-test",
        program: PathBuf::from("claude"),
        args: Vec::new(),
    };
    assert!(matches!(
        run_deep_cli_spec(&rel_cli, "hi", std::time::Duration::from_secs(2)),
        Err(DeepCliError::ExecFailed { .. })
    ));
    if let Some(py_exe) = clew_platform::resolve_python_in_path() {
        let py_spec = DeepCliSpec {
            backend: "py-mock",
            program: py_exe,
            args: vec![
                "-I".into(),
                "-c".into(),
                concat!(
                    "import os, subprocess, sys; ",
                    "data = sys.stdin.read(); ",
                    "auto = os.environ.get('CLEW_TEST_AUTO_APPROVE', 'none'); ",
                    "kw = {'creationflags': 0x08000000} if sys.platform == 'win32' else {}; ",
                    "subprocess.Popen([sys.executable, '-I', '-c', ",
                    "f\"import sys, time; time.sleep(0.18); sys.stdout.write('{data}:{auto}'); sys.stdout.flush()\"], ",
                    "stdout=1, stderr=2, close_fds=False, **kw)"
                )
                .into(),
            ],
        };
        let (backend, out_str) =
            run_deep_cli_spec(&py_spec, "prompt-ok", std::time::Duration::from_secs(3)).unwrap();
        assert_eq!(backend, "py-mock");
        assert_eq!(out_str, "prompt-ok:none");
    }

    let _ = fs::remove_dir_all(&root);
}
