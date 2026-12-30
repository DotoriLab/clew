use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{WriteFence, WriteFenceMode};
use crate::shell::fence::canonicalize_clean;
use crate::shell::{
    run_batch_with_opts_cancel_loopback_fence, run_command_with_root_cancel_loopback_fence,
    BatchJob,
};

pub(super) fn make_temp_world(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let default_tmp = std::env::temp_dir();
    let raw_tmp = {
        let lower = default_tmp.to_string_lossy().to_lowercase();
        if lower.contains(r"\appdata\roaming\") || lower.contains("/appdata/roaming/") {
            std::env::var("USERPROFILE")
                .ok()
                .map(|p| PathBuf::from(p).join("AppData/Local/Temp"))
                .filter(|p| p.is_dir())
                .unwrap_or(default_tmp)
        } else {
            default_tmp
        }
    };
    let temp_root = canonicalize_clean(&raw_tmp).unwrap_or(raw_tmp);
    let dir = temp_root.join(format!(
        "fastsh_v512_wf_{tag}_{}_{nanos}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn create_junction(link: &Path, target: &Path) {
    let out = std::process::Command::new("cmd")
        .args([
            "/c",
            "mklink",
            "/J",
            &link.to_string_lossy(),
            &target.to_string_lossy(),
        ])
        .output()
        .expect("spawn cmd mklink /J");
    assert!(out.status.success(), "mklink /J failed: {out:?}");
}

#[test]
fn allow_write_normalizes_paths_and_rejects_links_junctions_files_and_bad_syntax() {
    let base = make_temp_world("allow_validate");
    let cwd = base.join("cwd_dir");
    let real_allow = base.join("allowed_real");
    let outside = base.join("outside_real");
    let plain_file = base.join("not_a_dir.txt");
    fs::create_dir_all(cwd.join("rel_dir")).unwrap();
    fs::create_dir_all(&real_allow).unwrap();
    fs::create_dir_all(outside.join("nested")).unwrap();
    fs::write(&plain_file, b"file").unwrap();

    let junc_leaf = base.join("junc_leaf");
    create_junction(&junc_leaf, &outside);

    // 1. 존재하는 절대/상대 디렉터리와 아직 생성되지 않은 하위 디렉터리는 정규 절대 경로로 수용한다.
    let rel_with_dots = "./rel_dir/../rel_dir/future_sub";
    let wf = WriteFence::from_cli_with_base(
        WriteFenceMode::Enforce,
        &[
            real_allow.to_string_lossy().replace('\\', "/"),
            rel_with_dots.to_string(),
        ],
        &cwd,
    )
    .expect("valid allow-write directories");
    let expected_real = canonicalize_clean(&real_allow).unwrap();
    let expected_rel = canonicalize_clean(&cwd.join("rel_dir"))
        .unwrap()
        .join("future_sub");
    assert_eq!(wf.allow_write(), &[expected_real, expected_rel]);

    // 2. 빈 경로 · 드라이브 상대 경로 · Win32 후행 점/공백 세그먼트 · 일반 파일은 거부한다.
    for bad in [
        "".to_string(),
        "   ".to_string(),
        "D:drive_relative".to_string(),
        format!("{}/bad.", real_allow.to_string_lossy().replace('\\', "/")),
        plain_file.to_string_lossy().into_owned(),
        plain_file
            .join("child_under_file")
            .to_string_lossy()
            .into_owned(),
    ] {
        assert!(
            WriteFence::from_cli_with_base(
                WriteFenceMode::Enforce,
                std::slice::from_ref(&bad),
                &cwd
            )
            .is_err(),
            "expected rejection for --allow-write {bad:?}"
        );
    }

    // 3. 말단·중간 조상·상대 상위(`../`)가 정션인 경로는 모두 거부한다.
    for raw in [
        junc_leaf.to_string_lossy().into_owned(),
        junc_leaf.join("nested").to_string_lossy().into_owned(),
        junc_leaf.join("new_sub").to_string_lossy().into_owned(),
        "../junc_leaf".to_string(),
        "../junc_leaf/nested".to_string(),
    ] {
        let err = WriteFence::from_cli_with_base(
            WriteFenceMode::Enforce,
            std::slice::from_ref(&raw),
            &cwd,
        )
        .err()
        .unwrap_or_else(|| panic!("expected link/junction rejection for {raw}"));
        assert!(
            err.to_string().contains("symlink or junction"),
            "unexpected error for {raw}: {err}"
        );
    }

    let _ = fs::remove_dir(&junc_leaf);
    let _ = fs::remove_dir_all(&base);
}

#[tokio::test]
async fn enforce_blocks_mutations_redirects_and_subshells_before_io_and_ignores_allow_once_token() {
    let base = make_temp_world("enforce_core");
    let repo = base.join("repo");
    let allowed = base.join("allowed_zone");
    let outside = base.join("outside_zone");
    let fake_temp = base.join("isolated_temp");
    let fake_home = base.join("fake_home");
    let log_path = base.join("appdata/fastsh/write_fence.jsonl");

    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&fake_temp).unwrap();
    fs::create_dir_all(fake_home.join(".clew")).unwrap();

    fs::write(repo.join("src_in.txt"), b"inside-seed\n").unwrap();
    let pre_existing = outside.join("keep_intact.txt");
    fs::write(&pre_existing, b"ORIGINAL_BYTES_UNCHANGED").unwrap();

    let junc_out = repo.join("junc_out");
    create_junction(&junc_out, &outside);

    let wf = WriteFence::for_test(
        WriteFenceMode::Enforce,
        vec![allowed.clone()],
        fake_temp.clone(),
        Some(fake_home.clone()),
        vec!["TestFenceAcct".to_string()],
        log_path.clone(),
    );

    let repo_str = repo.to_string_lossy().into_owned();
    let allow_s = allowed.to_string_lossy().replace('\\', "/");
    let temp_s = fake_temp.to_string_lossy().replace('\\', "/");

    // PLAN_v2.md 4.8절 · C3 D-08: 일치하는 명령 해시의 1회 허용 표식이 있어도 clew-sh는 읽지도 소비하지도 않는다.
    let blocked_touch_cmd = "touch ../outside_zone/with_token.txt";
    let token_path = fake_home.join(".clew/allow_once.json");
    let hash_run = run_command_with_root_cancel_loopback_fence(
        &format!("printf '%s' '{blocked_touch_cmd}' | sha256sum"),
        Some(&repo_str),
        None,
        None,
        None,
        false,
        &wf,
    )
    .await
    .unwrap();
    let cmd_hash = hash_run.stdout.split_whitespace().next().unwrap();
    assert_eq!(cmd_hash.len(), 64);
    let token_json =
        format!("{{\"command_hash\":\"{cmd_hash}\",\"expires_at\":\"2099-12-31T23:59:59Z\"}}\n");
    fs::write(&token_path, &token_json).unwrap();

    // 1. 워크스페이스 안, --allow-write 경로, OS TEMP, NUL · /dev/null 쓰기는 Enforce에서도 모두 성공하고 로그 0건이다.
    let ok_cmd = format!(
        "touch in_created.txt '{allow_s}/allow_ok.txt' '{temp_s}/tmp_ok.txt' \
         && echo ALLOWED_BODY > '{allow_s}/redir_ok.txt' \
         && (echo SUB_ALLOWED) > '{allow_s}/sub_ok.txt' \
         && echo x > NUL && echo y > /dev/null"
    );
    let r_ok = run_command_with_root_cancel_loopback_fence(
        &ok_cmd,
        Some(&repo_str),
        None,
        None,
        None,
        false,
        &wf,
    )
    .await
    .unwrap();
    assert_eq!(r_ok.exit_code, 0, "stderr={}", r_ok.stderr);
    assert!(repo.join("in_created.txt").is_file());
    assert!(allowed.join("allow_ok.txt").is_file());
    assert_eq!(
        fs::read_to_string(allowed.join("redir_ok.txt"))
            .unwrap()
            .trim(),
        "ALLOWED_BODY"
    );
    assert_eq!(
        fs::read_to_string(allowed.join("sub_ok.txt"))
            .unwrap()
            .trim(),
        "SUB_ALLOWED"
    );
    assert!(fake_temp.join("tmp_ok.txt").is_file());
    assert!(!log_path.exists());

    // 2. 1회 허용 표식이 존재하는 명령도 차단되며 표식 파일은 그대로 남는다(읽지 않음).
    let r_tok = run_command_with_root_cancel_loopback_fence(
        blocked_touch_cmd,
        Some(&repo_str),
        None,
        None,
        None,
        false,
        &wf,
    )
    .await
    .unwrap();
    assert_ne!(r_tok.exit_code, 0);
    assert!(r_tok.stderr.contains("[blocked by write-fence"));
    assert!(!outside.join("with_token.txt").exists());
    assert_eq!(fs::read_to_string(&token_path).unwrap(), token_json);

    // 3. 내장 쓰기/삭제/복사/이동/백업 탈출, 단순 리다이렉션, 서브셸 리다이렉션, 정션 경유 쓰기가 모두 I/O 전에 차단된다.
    let blocked_cases: &[(&str, &str)] = &[
        ("mkdir ../outside_zone/new_dir", "new_dir"),
        ("rm ../outside_zone/keep_intact.txt", "keep_intact.txt"),
        ("cp src_in.txt ../outside_zone/cp_out.txt", "cp_out.txt"),
        ("mv src_in.txt ../outside_zone/mv_out.txt", "mv_out.txt"),
        (
            "mv ../outside_zone/keep_intact.txt ./stolen_in.txt",
            "stolen_in.txt",
        ),
        ("printf hi | tee ../outside_zone/tee_out.txt", "tee_out.txt"),
        (
            "sed -i 's/ORIGINAL/TAMPERED/' ../outside_zone/keep_intact.txt",
            "keep_intact.txt",
        ),
        (
            "sed -i'/../../outside_zone/sed_bak_esc.txt' 's/inside/x/' src_in.txt",
            "sed_bak_esc.txt",
        ),
        (
            "uniq src_in.txt ../outside_zone/uniq_out.txt",
            "uniq_out.txt",
        ),
        (
            "iconv -f UTF-8 -t UTF-8 -o ../outside_zone/iconv_out.txt src_in.txt",
            "iconv_out.txt",
        ),
        (
            "fetch -o ../outside_zone/fetch_out.txt https://example.invalid",
            "fetch_out.txt",
        ),
        (
            "echo OVERWRITE > ../outside_zone/keep_intact.txt",
            "keep_intact.txt",
        ),
        (
            "echo APPEND >> ../outside_zone/keep_intact.txt",
            "keep_intact.txt",
        ),
        (
            "(echo SUB1) > ../outside_zone/sub_redir1.txt",
            "sub_redir1.txt",
        ),
        (
            "(echo SUB2A; echo SUB2B) >> ../outside_zone/sub_redir2.txt",
            "sub_redir2.txt",
        ),
        (
            "(ls definitely_missing_entry) 2> ../outside_zone/sub_err.txt",
            "sub_err.txt",
        ),
        (
            "echo PIPE | (cat) > ../outside_zone/sub_pipe.txt",
            "sub_pipe.txt",
        ),
        (
            "echo VIA_JUNC > junc_out/via_junction.txt",
            "via_junction.txt",
        ),
        ("rm junc_out/keep_intact.txt", "keep_intact.txt"),
    ];

    for (cmd, leaf) in blocked_cases {
        let res = run_command_with_root_cancel_loopback_fence(
            cmd,
            Some(&repo_str),
            None,
            None,
            None,
            false,
            &wf,
        )
        .await
        .unwrap();
        assert_ne!(res.exit_code, 0, "expected block for `{cmd}`");
        assert!(
            res.stderr.contains("[blocked by write-fence"),
            "missing fence message for `{cmd}`: stderr={}",
            res.stderr
        );
        if *leaf != "keep_intact.txt" && *leaf != "stolen_in.txt" {
            assert!(
                !outside.join(leaf).exists(),
                "outside target `{leaf}` must not be created by `{cmd}`"
            );
        }
    }

    // 기존 외부 파일과 내부 원본 파일이 1바이트도 변경·삭제되지 않았음을 검증한다.
    assert_eq!(
        fs::read(&pre_existing).unwrap(),
        b"ORIGINAL_BYTES_UNCHANGED"
    );
    assert_eq!(fs::read(repo.join("src_in.txt")).unwrap(), b"inside-seed\n");
    assert!(!repo.join("stolen_in.txt").exists());

    // 4. 한 실행 안에서 같은 대상을 두 번 연속 시도해도 중복 로그 억제와 무관하게 두 번 모두 차단되어야 한다.
    let before_dup_lines = fs::read_to_string(&log_path).unwrap().lines().count();
    let r_dup = run_command_with_root_cancel_loopback_fence(
        "touch ../outside_zone/dup_try.txt; touch ../outside_zone/dup_try.txt",
        Some(&repo_str),
        None,
        None,
        None,
        false,
        &wf,
    )
    .await
    .unwrap();
    assert_ne!(r_dup.exit_code, 0);
    assert!(!outside.join("dup_try.txt").exists());
    assert_eq!(
        r_dup.stderr.matches("[blocked by write-fence").count(),
        2,
        "both duplicate attempts in one run must be blocked: {}",
        r_dup.stderr
    );
    let raw_log = fs::read_to_string(&log_path).unwrap();
    assert_eq!(
        raw_log.lines().count(),
        before_dup_lines + 1,
        "duplicate attempts in one run must emit 1 log record"
    );
    for line in raw_log.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 3);
        assert!(v["ts"].as_str().unwrap().ends_with('Z'));
        assert!(!v["cmd"].as_str().unwrap().is_empty());
        assert!(!v["target"].as_str().unwrap().is_empty());
    }

    // 5. 배치(run_batch) 경로에서도 Enforce 차단이 동일하게 적용된다.
    let batch_out = run_batch_with_opts_cancel_loopback_fence(
        vec![
            BatchJob {
                id: None,
                cmd: "echo BATCH_ESC > ../outside_zone/batch_esc.txt".into(),
                cwd: Some(repo_str.clone()),
                timeout_ms: None,
                after: Vec::new(),
                after_any: Vec::new(),
            },
            BatchJob {
                id: None,
                cmd: format!("echo BATCH_OK > '{allow_s}/batch_ok.txt'"),
                cwd: Some(repo_str.clone()),
                timeout_ms: None,
                after: Vec::new(),
                after_any: Vec::new(),
            },
        ],
        Some(2),
        None,
        false,
        None,
        false,
        &wf,
    )
    .await;
    assert_ne!(batch_out.results[0].as_ref().unwrap().exit_code, 0);
    assert!(batch_out.results[0]
        .as_ref()
        .unwrap()
        .stderr
        .contains("[blocked by write-fence"));
    assert!(!outside.join("batch_esc.txt").exists());
    assert_eq!(batch_out.results[1].as_ref().unwrap().exit_code, 0);
    assert!(allowed.join("batch_ok.txt").is_file());

    let _ = fs::remove_dir(&junc_out);
    let _ = fs::remove_dir_all(&base);
}
