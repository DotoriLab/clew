use super::test_support::*;
use super::*;

#[test]
fn v1_05_warn_verdict_passes_silently() {
    let cwd = Path::new("D:/w/proj");
    for cmd in [
        "rm -rf D:/a/b/c/outside_target",
        "rm -rf \"$UNKNOWN_TARGET_DIR\"",
        "powershell -c \"Remove-Item -Recurse -Force D:/a/b/c/outside_target\"",
        "cmd /c \"rd /s /q D:\\a\\b\\c\\outside_target\"",
    ] {
        assert_eq!(check_command(cmd), Ok(()), "warn 통과 실패: {cmd}");
        assert_eq!(check_secret_command(cmd), Ok(()), "warn 통과 실패: {cmd}");
    }
    assert_eq!(
        check_argv(
            Path::new("rm"),
            &os_args(&["-rf", "D:/a/b/c/outside_target"]),
            cwd
        ),
        Ok(())
    );
    assert_eq!(
        check_cmd_raw("rd /s /q D:\\a\\b\\c\\outside_target", cwd),
        Ok(())
    );
}

#[test]
fn v1_05_ask_and_block_messages_differ_and_cap_at_three() {
    let ask_err = check_command("git reset --hard").unwrap_err();
    assert!(
        ask_err.starts_with("[clew-guard:git-reset-hard]")
            && ask_err.ends_with("사람이 확인해야 하는 명령입니다. 기본 셸 도구로 실행하세요."),
        "ask 거부 문구 불일치: {ask_err}"
    );

    let block_err = check_command("cat .env").unwrap_err();
    assert!(
        block_err.starts_with("[clew-guard:secret-read]")
            && !block_err.contains("사람이 확인해야 하는 명령입니다"),
        "block 거부 문구에 ask 안내가 붙음: {block_err}"
    );

    let mixed_err = check_command("git reset --hard && cat .env").unwrap_err();
    assert!(
        mixed_err.contains("[clew-guard:secret-read]")
            && !mixed_err.contains("사람이 확인해야 하는 명령입니다"),
        "block이 섞인 거부에 ask 안내가 붙음: {mixed_err}"
    );

    let four_err = check_command("cat .env; cat id_rsa; cat .npmrc; cat .netrc").unwrap_err();
    assert_eq!(
        four_err.matches("[clew-guard:").count(),
        3,
        "거부 사유는 최대 3개까지만 적어야 함: {four_err}"
    );
}

#[test]
fn v1_05_walks_run_only_in_argv_and_cmd_raw() {
    let (_c, dir) = make_review_dir("v105_walks");

    let _ = crate::guard_walk::take_thread_walk_calls();
    assert!(check_command("grep -r FAKE .").is_ok());
    assert!(check_secret_command("grep -r FAKE .").is_ok());
    assert!(check_secret_input("grep -r FAKE .").is_ok());
    assert_eq!(
        crate::guard_walk::take_thread_walk_calls(),
        0,
        "check_command / check_secret_command / check_secret_input은 폴더를 훑지 않아야 함"
    );

    let argv_err =
        check_argv(Path::new("grep.exe"), &os_args(&["-r", "FAKE", "."]), &dir).unwrap_err();
    assert!(
        crate::guard_walk::take_thread_walk_calls() > 0
            && argv_err.starts_with("[clew-guard:secret-dir]")
            && argv_err.contains("내장 rg나 grep -r를 쓰거나"),
        "check_argv 폴더 확인 문구 불일치: {argv_err}"
    );

    let cmd_err = check_cmd_raw("findstr /s FAKE *", &dir).unwrap_err();
    assert!(
        crate::guard_walk::take_thread_walk_calls() > 0
            && cmd_err.starts_with("[clew-guard:secret-dir]")
            && cmd_err.contains("내장 rg나 grep -r를 쓰거나"),
        "check_cmd_raw 폴더 확인 문구 불일치: {cmd_err}"
    );
}

#[tokio::test]
async fn v1_05_builtin_rm_rechecks_after_glob_and_var_expansion() {
    let base_raw = std::env::temp_dir().join(format!("clew_v105_rm_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_raw);
    std::fs::create_dir_all(&base_raw).unwrap();
    let base = std::fs::canonicalize(&base_raw)
        .map(|p| {
            let s = p.to_string_lossy();
            std::path::PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
        })
        .unwrap_or(base_raw);
    let _cleanup = TempDirCleanup(base.clone());

    let parent = base.join("sandbox_parent");
    let ws = parent.join("ws_target");
    let safe_child = parent.join("scratch_child");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&safe_child).unwrap();
    std::fs::write(ws.join("keep.txt"), "must-stay\n").unwrap();
    std::fs::write(safe_child.join("gone.txt"), "temp-ok\n").unwrap();

    let ws_cwd = ws.to_string_lossy().to_string();
    let parent_slash = parent.to_string_lossy().replace('\\', "/");

    // 1. 변수가 동적으로 풀린 뒤 작업 폴더 자신(workdir_self)을 가리키면 내장 rm이 거부한다.
    let var_cmd = format!("D=ws_target; rm -rf \"{parent_slash}/$D\"");
    assert!(
        check_command(&var_cmd).is_ok(),
        "cwd가 없는 check_command는 임시 폴더 하위 경로로 보아 통과해야 함: {var_cmd}"
    );
    let out_var = crate::shell::run_command(&var_cmd, Some(&ws_cwd), None)
        .await
        .unwrap();
    assert_ne!(out_var.exit_code, 0);
    assert!(
        out_var.stderr.contains("[clew-guard:rm-recursive-force]"),
        "변수 확장 뒤 내장 rm 차단 실패: stderr={}",
        out_var.stderr
    );
    assert!(ws.join("keep.txt").is_file());

    // 2. 글롭이 풀린 뒤 작업 폴더 자신(workdir_self)을 가리키면 내장 rm이 거부한다.
    let glob_cmd = format!("rm -rf {parent_slash}/ws_*");
    assert!(
        check_command(&glob_cmd).is_ok(),
        "cwd가 없는 check_command는 임시 폴더 하위 글롭으로 보아 통과해야 함: {glob_cmd}"
    );
    let out_glob = crate::shell::run_command(&glob_cmd, Some(&ws_cwd), None)
        .await
        .unwrap();
    assert_ne!(out_glob.exit_code, 0);
    assert!(
        out_glob.stderr.contains("[clew-guard:rm-recursive-force]"),
        "글롭 확장 뒤 내장 rm 차단 실패: stderr={}",
        out_glob.stderr
    );
    assert!(ws.join("keep.txt").is_file());

    // 3. 같은 임시 폴더 안이라도 작업 폴더 자신·상위가 아닌 가짜 형제 폴더는 정상 삭제된다.
    let ok_cmd = format!("rm -rf {parent_slash}/scratch_*");
    let out_ok = crate::shell::run_command(&ok_cmd, Some(&ws_cwd), None)
        .await
        .unwrap();
    assert_eq!(out_ok.exit_code, 0, "stderr={}", out_ok.stderr);
    assert!(!safe_child.exists());
    assert!(ws.join("keep.txt").is_file());
}

#[test]
fn v1_05_non_ascii_bak_filenames_do_not_panic_in_folder_walks() {
    let dir = std::env::temp_dir().join(format!("clew_v105_ko_bak_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("가나.bak"), "safe backup\n").unwrap();
    std::fs::write(dir.join("가.BAK"), "safe backup 2\n").unwrap();

    let _ = crate::guard_walk::take_thread_walk_calls();
    assert!(check_argv(Path::new("grep.exe"), &os_args(&["-r", "foo", "."]), &dir).is_ok());
    assert!(crate::guard_walk::take_thread_walk_calls() > 0);
    assert!(check_cmd_raw("type *", &dir).is_ok());
    assert!(crate::guard_walk::take_thread_walk_calls() > 0);

    std::fs::write(dir.join("가나.key.bak"), "KEY=1\n").unwrap();
    let argv_err =
        check_argv(Path::new("grep.exe"), &os_args(&["-r", "foo", "."]), &dir).unwrap_err();
    assert!(argv_err.contains("[clew-guard:secret-dir]"), "{argv_err}");
    let cmd_err = check_cmd_raw("type *", &dir).unwrap_err();
    assert!(cmd_err.contains("[clew-guard:secret-dir]"), "{cmd_err}");
}

#[test]
fn v1_05_foreground_sleep_after_arith_shift_or_herestring_is_blocked() {
    for blocked in [
        "echo $((1<<2))\nsleep 60",
        "echo $(( (1 << 2) + (3 << 1) ))\nsleep 60",
        "cat <<< EOF\nsleep 60",
    ] {
        let err = check_command(blocked).expect_err(blocked);
        assert!(err.contains("[clew-guard:token-gate]"), "{blocked}: {err}");
    }
    assert!(check_command("cat <<EOF\nsleep 60\nEOF").is_ok());
}

#[tokio::test]
async fn v1_05_check_argv_and_builtin_rm_treat_brackets_as_literal_segments() {
    let proj = Path::new("D:/w/proj");
    assert_eq!(
        check_argv(Path::new("rm"), &os_args(&["-rf", "D:/a/b/[id]"]), proj).is_ok(),
        check_argv(Path::new("rm"), &os_args(&["-rf", "D:/a/b/id"]), proj).is_ok(),
    );
    assert!(check_argv(Path::new("rm"), &os_args(&["-rf", "D:/a/b/[id]"]), proj).is_ok());
    assert!(check_argv(Path::new("rm"), &os_args(&["-rf", "D:/a/[id]"]), proj).is_err());

    let root = std::env::temp_dir().join(format!("clew_v105_rm_br_{}", std::process::id()));
    let _cleanup = TempDirCleanup(root.clone());
    let _ = std::fs::remove_dir_all(&root);
    let ws = root.join("ws");
    let route_dir = ws.join("app").join("[id]");
    std::fs::create_dir_all(&route_dir).unwrap();
    std::fs::write(route_dir.join("page.tsx"), "export default null;\n").unwrap();
    let ws_cwd = ws.to_string_lossy().replace('\\', "/");
    let out = crate::shell::run_command("rm -rf 'app/[id]'", Some(&ws_cwd), None)
        .await
        .unwrap();
    assert_eq!(out.exit_code, 0, "stderr={}", out.stderr);
    assert!(!route_dir.exists());
}

#[test]
#[ignore]
fn bench_v1_05_guard_perf() {
    use std::hint::black_box;
    use std::time::Instant;

    let _ = check_command("echo warmup");
    let make_64k = |unit: &str| -> String {
        let mut s = String::with_capacity(65_536);
        while s.len() + unit.len() <= 65_000 {
            s.push_str(unit);
        }
        s
    };
    let big_cases = [
        ("64kb_cmd_chain", make_64k("echo ok && ls src; ")),
        ("64kb_cat_glob", make_64k("cat a* ")),
        ("64kb_var_assign", make_64k("F=a.txt; ")),
        ("64kb_ps_pipe", make_64k("gci a | ")),
    ];
    for (name, input) in &big_cases {
        let _ = black_box(check_command(black_box(input)));
        let mut samples = Vec::with_capacity(21);
        for _ in 0..21 {
            let t0 = Instant::now();
            let _ = black_box(check_command(black_box(input)));
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "BIG|{name}|bytes={}|p50_ms={:.4}|max_ms={:.4}",
            input.len(),
            samples[10],
            samples[20]
        );
    }

    let normal_cmds = [
        "git status --short",
        "git diff --stat HEAD~1",
        "rg -n \"check_command\" tools/clew-sh/src",
        "fd -e rs . crates/clew-security/src",
        "cargo test --workspace --locked --offline",
        "py -3 -B -m unittest discover -s tests",
        "jq -r '.version' crates/clew-contracts/data/policy/safety.json",
        "sed -n '1,40p' Cargo.toml",
        "ls -la tools/clew-sh/src && wc -l tools/clew-sh/Cargo.toml",
        "F=README.md; head -n 20 \"$F\" | wc -l",
    ];
    let mut sum_med_us = 0.0;
    for (idx, cmd) in normal_cmds.iter().enumerate() {
        for _ in 0..20 {
            let _ = black_box(check_command(black_box(cmd)));
        }
        let mut samples = Vec::with_capacity(201);
        for _ in 0..201 {
            let t0 = Instant::now();
            for _ in 0..10 {
                let _ = black_box(check_command(black_box(cmd)));
            }
            samples.push(t0.elapsed().as_secs_f64() * 1_000_000.0 / 10.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = samples[100];
        sum_med_us += med;
        println!("NORM|{:02}|{cmd}|p50_us={med:.3}", idx + 1);
    }
    println!("NORM_TOTAL_10|p50_us={sum_med_us:.3}");
}
