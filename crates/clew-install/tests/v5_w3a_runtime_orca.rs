//! V5-08 (`runtime.json` `install_mode` · `doctor` 경고/판정) 및
//! V5-10 (임시 HOME의 Orca 다중 프로필 3곳 `init` · `sync` 자동 동기화) 통합 시험.

use std::fs;
use std::path::{Path, PathBuf};

use clew_agents::{
    exe_name, global_instruction_file_at, hook_settings_file_at, orca_profiles_root_at,
};
use clew_contracts::{AgentId, Approval, ApprovalMethod, ApprovalTier};
use clew_install::{
    diagnose_at, install_at, runtime_problem_at, sync_approved_with_orca_at, uninstall_at,
    DoctorEnv, DoctorExternalProbe, DoctorLifecycleReport, FakeUserPathBackend, InstallOptions,
    OrcaSyncOptions, REG_EXPAND_SZ_KIND,
};
use clew_kernel::clock::from_unix_timestamp;
use clew_kernel::settings_edit::is_clew_command;
use clew_platform::{os_temp_candidates, real_account_home};
use serde_json::Value;

#[allow(clippy::disallowed_methods)]
fn test_mint(tier: ApprovalTier, action: &str, method: ApprovalMethod) -> Approval {
    Approval::__mint_from_consent(tier, action, method, "2026-12-28T00:00:00Z").unwrap()
}

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v5w3a-inst-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

struct DummyProbe;

impl DoctorExternalProbe for DummyProbe {
    fn signal_span(
        &self,
        _agent: AgentId,
    ) -> Result<(usize, Option<String>, Option<String>), String> {
        Ok((0, None, None))
    }

    fn active_pending_count(&self) -> Result<usize, String> {
        Ok(0)
    }

    fn lifecycle_candidates(&self) -> Result<DoctorLifecycleReport, String> {
        Ok(DoctorLifecycleReport {
            judged: true,
            evolve_days: 5,
            unused: Vec::new(),
            duplicates: Vec::new(),
        })
    }
}

#[test]
fn v5_08_install_mode_replaces_is_checkout_guess_and_emits_dev_warning() {
    let sb = make_temp_sandbox("v508");
    let home = sb.join("home");
    let local = sb.join("local");
    fs::create_dir_all(home.join(".clew")).unwrap();
    fs::create_dir_all(&local).unwrap();

    let repo = repo_root();

    // checkout_root가 존재하더라도 install_mode == "local"이면 is_checkout()은 거짓이어야 하고
    // python 키나 dev_repo_root 없이도 문제 0건 + 개발 직결 경고 0건이어야 한다.
    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({
            "install_mode": "local",
        })
        .to_string(),
    )
    .unwrap();
    let env_with_checkout = DoctorEnv {
        home: home.clone(),
        local_root: local.clone(),
        now_utc: from_unix_timestamp(1_766_880_000, 0),
        claude_config_dir: None,
        checkout_root: Some(repo.clone()),
    };
    assert!(!env_with_checkout.is_checkout());
    assert_eq!(runtime_problem_at(&env_with_checkout), None);
    let (_, warns_local) = diagnose_at(&env_with_checkout, &DummyProbe);
    assert!(
        !warns_local
            .iter()
            .any(|(r, _)| r.contains("install_mode=dev")),
        "install_mode=local에서는 개발 직결 경고가 나오면 안 됨: {warns_local:?}"
    );

    // 반대로 checkout_root가 None이더라도 install_mode == "dev"이면 is_checkout()이 참이어야 하고,
    // dev_repo_root가 없으면 runtime_problem, 있으면 항상 개발 직결 경고를 출력해야 한다.
    let env_no_checkout = DoctorEnv {
        checkout_root: None,
        ..env_with_checkout.clone()
    };
    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({
            "install_mode": "dev",
        })
        .to_string(),
    )
    .unwrap();
    assert!(env_no_checkout.is_checkout());
    assert_eq!(
        runtime_problem_at(&env_no_checkout).as_deref(),
        Some("runtime.json에 dev_repo_root 경로가 없다")
    );

    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({
            "install_mode": "dev",
            "dev_repo_root": repo.to_string_lossy(),
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(runtime_problem_at(&env_no_checkout), None);
    let (_, warns_dev) = diagnose_at(&env_no_checkout, &DummyProbe);
    assert!(
        warns_dev.iter().any(|(r, fix)| {
            r == "개발 직결 모드(install_mode=dev)로 설치되어 있다"
                && fix == "정식 로컬 사본으로 전환하려면 cargo xtask install을 실행한다"
        }),
        "install_mode=dev에서는 doctor가 cargo xtask install 안내와 함께 항상 경고해야 함: {warns_dev:?}"
    );

    // V8-08부터 "slot"은 정식 지원되며, 알 수 없는 값("invalid")만 runtime_problem_at에서 거부되어야 한다.
    // 키가 없는 옛 runtime.json(`{}`)은 기존 checkout_root 추측으로 하위 호환되어야 한다.
    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({
            "install_mode": "slot",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(runtime_problem_at(&env_no_checkout), None);

    fs::write(
        home.join(".clew").join("runtime.json"),
        serde_json::json!({
            "install_mode": "invalid",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        runtime_problem_at(&env_no_checkout).as_deref(),
        Some("runtime.json의 install_mode 형식이 틀렸다")
    );

    fs::write(home.join(".clew").join("runtime.json"), "{}").unwrap();
    assert!(!env_no_checkout.is_checkout());
    assert_eq!(runtime_problem_at(&env_no_checkout), None);
    assert!(env_with_checkout.is_checkout());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn v5_10_init_and_sync_auto_synchronize_three_orca_profiles_in_temp_home() {
    let sb = make_temp_sandbox("v510");
    let home = sb.join("home");
    let local = sb.join("local").join("clew");
    let bin_src = sb.join("bin_src");
    for d in [&home, &local, &bin_src] {
        fs::create_dir_all(d).unwrap();
    }
    for stem in ["clew-hook", "clew-sh", "clew"] {
        fs::write(
            bin_src.join(exe_name(stem)),
            format!("bin-{stem}").as_bytes(),
        )
        .unwrap();
    }

    let claude_cfg = hook_settings_file_at(&home, AgentId::Claude);
    fs::create_dir_all(claude_cfg.parent().unwrap()).unwrap();
    fs::write(
        &claude_cfg,
        "{\n  \"permissions\": {\"allow\": [\"Read\"]}\n}\n",
    )
    .unwrap();
    fs::write(
        global_instruction_file_at(&home, AgentId::Claude),
        "# 사용자 규칙\n",
    )
    .unwrap();

    // 임시 HOME 아래 Orca 프로필 3곳 + 손상 프로필 1곳(경고 후 건너뛰기 확인용) 시드
    let orca_root = orca_profiles_root_at(&home).expect("orca root");
    let p1 = orca_root.join("alpha").join("home").join("settings.json");
    let p2 = orca_root.join("beta").join("home").join("settings.json");
    let p3 = orca_root.join("gamma").join("home").join("settings.json");
    let p_bad = orca_root.join("corrupt").join("home").join("settings.json");
    for p in [&p1, &p2, &p3, &p_bad] {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
    }
    // alpha: 옛 clew-hook.py 훅 + 사용자 훅 혼합 (CRLF 보존 확인)
    fs::write(
        &p1,
        "{\r\n  \"env\": {\"A\": \"1\"},\r\n  \"hooks\": {\"UserPromptSubmit\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"python \\\"D:/old/clew-hook.py\\\" claude turn_start\", \"timeout\": 10}, {\"type\": \"command\", \"command\": \"alpha-user-hook\"}]}]}\r\n}\r\n",
    )
    .unwrap();
    // beta: clew 훅이 전혀 없고 사용자 훅만 있는 프로필 -> V5-10에서 자동으로 전체 Claude 훅이 들어가야 함!
    fs::write(
        &p2,
        "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\"type\": \"command\", \"command\": \"beta-user-hook\"}\n        ]\n      }\n    ]\n  }\n}\n",
    )
    .unwrap();
    // gamma: 빈 설정 객체 -> V5-10에서 자동으로 전체 Claude 훅이 들어가야 함!
    fs::write(&p3, "{}\n").unwrap();
    // corrupt: 깨진 JSON -> 경고만 남기고 alpha/beta/gamma와 ~/.claude는 정상 완료되어야 함
    fs::write(&p_bad, "{ broken json").unwrap();

    let repo = repo_root();
    let tier1 = test_mint(
        ApprovalTier::Tier1,
        "init_first_install",
        ApprovalMethod::AssumeYes,
    );
    let mut fake_path = FakeUserPathBackend::new(r"C:\tools;", REG_EXPAND_SZ_KIND);

    let opts = InstallOptions {
        agents: vec![AgentId::Claude],
        orca: true,
        orca_vault: None,
        with_extras: vec!["reply-guard".to_string()],
        without_extras: Vec::new(),
        allow_write_dirs: Vec::new(),
        approval: Some(&tier1),
        first_install: true,
        bin_src_dir: Some(bin_src),
        env_bin_src_dir: None,
        dev_repo_root: Some(repo.clone()),
        cmd_prefix_override: None,
        orca_profiles_override: None,
        local_data_dir: local.clone(),
        test_now: Some("2026-12-28T00:00:00Z".to_string()),
    };

    let outcome = install_at(&home, &opts, &mut fake_path).unwrap();
    assert!(!outcome.sync_deferred);
    assert!(
        outcome.warnings.iter().any(|w| w.contains("corrupt")),
        "손상 프로필 경고가 기록되어야 함: {:?}",
        outcome.warnings
    );

    // 1) init 직후 Orca 프로필 3곳 모두 기본 3종 이벤트(UserPromptSubmit, PreToolUse, Stop)에 네이티브 clew-hook이 동기화되어야 한다.
    for (label, path, user_hook) in [
        ("alpha", &p1, Some("alpha-user-hook")),
        ("beta", &p2, Some("beta-user-hook")),
        ("gamma", &p3, None),
    ] {
        let raw = fs::read_to_string(path).unwrap();
        assert!(
            !raw.contains("clew-hook.py"),
            "{label}: 옛 훅 문자열이 남으면 안 됨"
        );
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        let hooks_obj = parsed["hooks"].as_object().expect("hooks object");
        for ev in ["UserPromptSubmit", "PreToolUse", "Stop"] {
            let arr = hooks_obj.get(ev).and_then(Value::as_array).unwrap();
            let clew_cnt = arr
                .iter()
                .flat_map(|item| {
                    item.get("hooks")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .filter_map(|h| h.get("command").and_then(Value::as_str).map(str::to_owned))
                .filter(|c| is_clew_command(c))
                .count();
            assert_eq!(clew_cnt, 1, "{label} {ev}: clew 훅이 정확히 1개여야 함");
        }
        if let Some(uh) = user_hook {
            assert!(raw.contains(uh), "{label}: 사용자 고유 훅이 보존되어야 함");
        }
        assert!(
            !path.with_file_name(".settings.json.clew-bak").exists(),
            "{label}: Orca 프로필 폴더에는 .clew-bak을 남기지 않는다"
        );
    }
    assert!(fs::read(&p1).unwrap().windows(2).any(|w| w == b"\r\n"));

    // 2) 한 프로필(beta)에서 사용자가 clew 훅을 지우거나 새 프로필처럼 빈 `{}`가 되었을 때,
    //    `sync_approved_with_orca_at` 호출만으로 다시 3곳 모두 자동 동기화되어야 한다!
    fs::write(&p2, "{\"hooks\": {}}\n").unwrap();
    let sync_tier1 = test_mint(ApprovalTier::Tier1, "sync", ApprovalMethod::Dialog);
    let sync_opts = OrcaSyncOptions {
        dev_repo_root: Some(&repo),
        cmd_prefix_override: None,
        orca_profiles_override: None,
    };
    let (synced_paths, _) = sync_approved_with_orca_at(&home, &sync_opts, &sync_tier1).unwrap();
    assert!(
        synced_paths.contains(&p2),
        "드리프트된 beta 프로필만 다시 동기화되어야 함: {synced_paths:?}"
    );
    assert!(!synced_paths.contains(&p1));
    assert!(!synced_paths.contains(&p3));
    let p2_resynced: Value = serde_json::from_str(&fs::read_to_string(&p2).unwrap()).unwrap();
    for ev in ["UserPromptSubmit", "PreToolUse", "Stop"] {
        assert!(
            p2_resynced["hooks"].get(ev).is_some(),
            "beta {ev} 복구 누락"
        );
    }

    // 3) 손상 프로필을 제거하고 uninstall_at 실행 시 3곳 모두 clew 훅이 0개로 정리되어야 한다.
    fs::remove_file(&p_bad).unwrap();
    let tier2_un = test_mint(ApprovalTier::Tier2, "uninstall", ApprovalMethod::OsAuth);
    let un_out = uninstall_at(
        &home,
        &local,
        None,
        &tier2_un,
        &mut fake_path,
        Some("2026-12-28T00:00:00Z"),
    )
    .unwrap();
    assert!(
        un_out.errors.is_empty(),
        "uninstall 오류: {:?}",
        un_out.errors
    );
    for p in [&p1, &p2, &p3] {
        if p.exists() {
            let txt = fs::read_to_string(p).unwrap();
            assert!(
                !is_clew_command(&txt),
                "{}에 clew 훅이 남으면 안 됨: {txt}",
                p.display()
            );
        }
    }
    assert!(fs::read_to_string(&p1).unwrap().contains("alpha-user-hook"));

    let _ = fs::remove_dir_all(&sb);
}
