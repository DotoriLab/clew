use super::test_support::*;
use super::*;

#[test]
fn sec_r8_false_positives() {
    let (_c, dir) = make_review_dir("r8");
    let (_cl, local_dir) = make_review_dir("r8_local");
    std::fs::write(local_dir.join(".env.local"), "FAKE=1\n").unwrap();

    let allowed = [
        "F=.env; F=a.txt; cat $F",
        "find . -name .env -prune -o -type f -print | xargs grep foo",
        "powershell -c 'echo \"add .env\" | sls env'",
        "rg --files -g '*.local'",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok()
                && check_secret_command(cmd).is_ok()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r8 통과 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "rg --files -g '*.local'"]),
            &local_dir
        )
        .is_ok(),
        "sec_r8 .env.local 폴더의 rg --files 통과 실패"
    );

    let blocked = [
        "F=.env; cat $F",
        "F=.env; F=a.txt cat $F",
        "echo .env | xargs cat",
        "find . -name .env | xargs cat",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err()
                && check_secret_command(cmd).is_err()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r8 차단 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "rg x --hidden -g '*.local'"]),
            &local_dir
        )
        .is_err()
            && check_argv(
                Path::new("rg"),
                &os_args(&["x", "--hidden", "-g", "*.local"]),
                &local_dir
            )
            .is_err(),
        "sec_r8 .env.local 폴더의 rg x --hidden -g '*.local' 차단 실패"
    );
}

#[test]
fn sec_r9_slow_inputs() {
    use std::time::{Duration, Instant};

    let (_c, dir) = make_review_dir("r9");

    let over_brackets = format!("cat {}", "[".repeat(65_536));
    let fit_brackets = format!("cat {}", "[".repeat(65_520));
    let t0 = Instant::now();
    // 명세 3.7 · 4.3절: 65,536B 초과는 `too-large`로 거부하고, 한도 안의 긴 `[` 토큰은 선형 시간 안에 통과한다.
    assert!(
        check_command(&over_brackets).is_err()
            && check_command(&fit_brackets).is_ok()
            && check_argv(Path::new("bash"), &os_args(&["-c", &fit_brackets]), &dir).is_ok(),
        "sec_r9 긴 '[' 토큰 판정 실패"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "sec_r9 긴 '[' 토큰 1초 초과: {:?}",
        t0.elapsed()
    );
    let long_literal_sec = format!("cat {}/.env", "a".repeat(4200));
    assert!(
        check_command(&long_literal_sec).is_err(),
        "sec_r9 4,096바이트 초과 비밀 이름 글자 그대로 판정 실패"
    );

    let many_dir = dir.join("many5k");
    std::fs::create_dir_all(&many_dir).unwrap();
    for idx in 0..5_000 {
        std::fs::write(many_dir.join(format!("f{idx:04}.txt")), "").unwrap();
    }
    let stars_300 = format!("cat{}", " *".repeat(300));
    let t1 = Instant::now();
    // 명세 3.6절: 동일 `WalkRequest`는 중복 제거되어 1번만 훑으므로 비밀이 없는 5,000개 파일 폴더는 통과한다.
    assert!(
        check_argv(Path::new("bash"), &os_args(&["-c", &stars_300]), &many_dir).is_ok(),
        "sec_r9 파일 5,000개 비밀 없는 폴더의 cat * (300개) 중복 제거 통과 실패"
    );
    assert!(
        t1.elapsed() < Duration::from_secs(5),
        "sec_r9 파일 5,000개 폴더의 cat * (300개) 5초 초과: {:?}",
        t1.elapsed()
    );

    let make_64k = |prefix: &str, unit: &str| -> String {
        let mut s = String::from(prefix);
        while s.len() + unit.len() <= 65_520 {
            s.push_str(unit);
        }
        s
    };
    for (label, big) in [
        ("cat [", make_64k("", "cat [ ")),
        ("cat a*", make_64k("", "cat a* ")),
        ("F=a;", make_64k("", "F=a; ")),
        ("gci a |", make_64k("", "gci a | ")),
    ] {
        let tc = Instant::now();
        assert!(
            check_command(&big).is_ok(),
            "sec_r9 64KB check_command 통과 실패 ({label})"
        );
        assert!(
            tc.elapsed() < Duration::from_secs(3),
            "sec_r9 64KB check_command 3초 초과 ({label}): {:?}",
            tc.elapsed()
        );
        let ta = Instant::now();
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", &big]), &dir).is_ok(),
            "sec_r9 64KB check_argv 통과 실패 ({label})"
        );
        assert!(
            ta.elapsed() < Duration::from_secs(3),
            "sec_r9 64KB check_argv 3초 초과 ({label}): {:?}",
            ta.elapsed()
        );
    }
}

#[test]
fn sec_s1_paren_cwd() {
    let (_ca, dir_a) = make_review_dir("s1_a");
    let (_cb, dir_b) = make_folder_b("s1_b");

    for cmd in [
        "(cd src); grep -r x .",
        "(cd src && ls); grep -r x .",
        "(cd src; (ls)); grep -r x .",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_a).is_err(),
            "sec_s1 폴더 A 차단 실패: {cmd}"
        );
    }
    for cmd in [
        "cd sub; $n=(gci).Count; gci | gc",
        "cd sub; if (Test-Path a) { ls }; gci | gc",
    ] {
        assert!(
            check_argv(Path::new("powershell"), &os_args(&["-c", cmd]), &dir_b).is_err(),
            "sec_s1 폴더 B(ps) 차단 실패: {cmd}"
        );
    }
    for cmd in [
        "cd sub; (ls); grep -r x .",
        "(cd ok); grep -r x sub",
        "cd sub && python - <<'E'\nprint(1)\nE\ngrep -r x .",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_b).is_err(),
            "sec_s1 폴더 B 차단 실패: {cmd}"
        );
    }

    for cmd in ["cd src; (ls); grep -r x .", "(cd src; (ls); grep -r x .)"] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_a).is_ok(),
            "sec_s1 폴더 A 통과 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("powershell"),
            &os_args(&["-c", "cd src; $n=(gci).Count; gci | gc"]),
            &dir_a
        )
        .is_ok(),
        "sec_s1 폴더 A(ps) 통과 실패"
    );
    for cmd in [
        "cd ok && python - <<'E'\nprint(1)\nE\ngrep -r x .",
        "(cd ok); grep -r x ok",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_b).is_ok(),
            "sec_s1 폴더 B 통과 실패: {cmd}"
        );
    }
    for cmd in [
        "cd ok; $n=(gci).Count; gci -r | gc",
        "cd (Join-Path . ok); gci | gc",
    ] {
        assert!(
            check_argv(Path::new("powershell"), &os_args(&["-c", cmd]), &dir_b).is_ok(),
            "sec_s1 폴더 B(ps) 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_s2_pushd_popd_stack() {
    let (_ca, dir_a) = make_review_dir("s2_a");
    let (_cb, dir_b) = make_folder_b("s2_b");

    for cmd in [
        "cd ok && pushd ../sub && popd && grep -r x ../sub",
        "cd sub && pushd ../ok && popd && grep -r x .",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_b).is_err(),
            "sec_s2 폴더 B 차단 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "pushd src; popd; grep -r x ."]),
            &dir_a
        )
        .is_err(),
        "sec_s2 폴더 A 차단 실패"
    );
    for cmd in [
        "cd ok && pushd . && popd && grep -r x .",
        "cd ok && pushd ../sub && popd && grep -r x .",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_b).is_ok(),
            "sec_s2 폴더 B 통과 실패: {cmd}"
        );
    }
    let aws = dir_a.join(".aws");
    std::fs::create_dir_all(&aws).unwrap();
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "pushd ~; popd; cat credentials"]),
            &aws
        )
        .is_err(),
        "sec_s2 .aws pushd ~; popd; cat credentials 차단 실패"
    );
}

#[test]
fn sec_s3_var_clear_guard() {
    let (_ca, dir_a) = make_review_dir("s3_a");

    for cmd in [
        "F=.env; [ -n \"$X\" ] && F=a.txt; cat $F",
        "F=.env; true || F=a.txt; cat $F",
        "F=.env; (F=a.txt); cat $F",
        "F=.env; echo x | F=a.txt; cat $F",
        "F=.env\nif [ x ]; then\n  F=a.txt\nfi\ncat $F",
        "F=.env\ncase $1 in\n a)\n F=a.txt\n ;;\nesac\ncat $F",
        "F=.env\nwhile true; do\nF=a.txt\ndone\ncat $F",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_a).is_err(),
            "sec_s3 bash 차단 실패: {cmd}"
        );
    }
    let ps_bad = "$f=\".env\"\nif ($x) {\n $f=\"a.txt\"\n}\ngc $f";
    assert!(
        check_argv(Path::new("powershell"), &os_args(&["-c", ps_bad]), &dir_a).is_err(),
        "sec_s3 powershell 차단 실패: {ps_bad}"
    );

    for cmd in [
        "F=.env; F=a.txt; cat $F",
        "F=.env\nF=a.txt\ncat $F",
        "export F=.env; export F=a.txt; cat $F",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir_a).is_ok(),
            "sec_s3 bash 통과 실패: {cmd}"
        );
    }
    let ps_ok = "$f=\".env\"; $f=\"a.txt\"; gc $f";
    assert!(
        check_argv(Path::new("powershell"), &os_args(&["-c", ps_ok]), &dir_a).is_ok(),
        "sec_s3 powershell 통과 실패: {ps_ok}"
    );
}

#[test]
fn sec_t1_aws_dotdot() {
    let (_ca, dir_a) = make_review_dir("t1_a");
    let aws = dir_a.join(".aws");
    std::fs::create_dir_all(aws.join("sub")).unwrap();

    for cmd in [
        "cd sub; cd ..; cat credentials",
        "cd sub/..; cat credentials",
        "cd sub; cat ../credentials",
        "cat sub/../credentials",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &aws).is_err(),
            "sec_t1 .aws 차단 실패: {cmd}"
        );
    }

    for cmd in [
        "cat ../credentials",
        "cd ..; cat credentials",
        "cd sub; cat credentials",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &aws).is_ok(),
            "sec_t1 .aws 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_t2_walk_budget_limits() {
    use crate::guard_walk::{
        find_secret, set_thread_walk_budget, Walk, WalkScope, MAX_TOTAL_WALK_ENTRIES,
        MAX_WALK_ENTRIES,
    };

    assert_eq!(MAX_WALK_ENTRIES, 50_000);
    const {
        assert!(MAX_TOTAL_WALK_ENTRIES > MAX_WALK_ENTRIES * 3);
    }
    assert_eq!(MAX_TOTAL_WALK_ENTRIES, 200_000);

    let dir = std::env::temp_dir().join(format!("clew_sec_t2_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(f), "x\n").unwrap();
    }

    let _scope = WalkScope::enter();
    assert_eq!(set_thread_walk_budget(5), MAX_TOTAL_WALK_ENTRIES);
    assert!(matches!(find_secret(&dir, false, |_| true), Walk::Clean));
    assert!(matches!(find_secret(&dir, false, |_| true), Walk::TooBig));
}

#[test]
fn sec_t3_parens_keep_cwd() {
    let (_cb, dir_b) = make_folder_b("t3_b");

    for cmd in ["(cd sub); gci | gc", "cd ok; (cd ../sub); gci | gc"] {
        let res = check_argv(Path::new("powershell"), &os_args(&["-c", cmd]), &dir_b);
        assert!(
            res.as_ref()
                .is_err_and(|e| e.contains("[clew-guard:secret-dir]")),
            "sec_t3 powershell 차단 실패: {cmd} -> {res:?}"
        );
    }
    assert!(
        check_argv(
            Path::new("powershell"),
            &os_args(&["-c", "(cd ok); gci -r | gc"]),
            &dir_b
        )
        .is_ok(),
        "sec_t3 powershell 통과 실패: (cd ok); gci -r | gc"
    );

    for cmd in ["(cd sub) & findstr x *", "(cd sub & dir) & findstr x *"] {
        let res = check_argv(Path::new("cmd"), &os_args(&["/c", cmd]), &dir_b);
        assert!(
            res.as_ref()
                .is_err_and(|e| e.contains("[clew-guard:secret-dir]")),
            "sec_t3 cmd 차단 실패: {cmd} -> {res:?}"
        );
    }
    for cmd in ["(cd ok) & findstr /s x *", "(cd ok) & findstr x *"] {
        assert!(
            check_argv(Path::new("cmd"), &os_args(&["/c", cmd]), &dir_b).is_ok(),
            "sec_t3 cmd 통과 실패: {cmd}"
        );
    }

    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "(cd ok); grep -r x sub"]),
            &dir_b
        )
        .is_err(),
        "sec_t3 bash 차단 유지 실패"
    );
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "(cd ok); grep -r x ok"]),
            &dir_b
        )
        .is_ok(),
        "sec_t3 bash 통과 유지 실패"
    );
    let nested = "powershell -c \"bash -c '(cd ok); grep -r x sub'\"";
    assert!(
        check_argv(Path::new("sh"), &os_args(&["-c", nested]), &dir_b)
            .is_err_and(|e| e.contains("[clew-guard:secret-dir]")),
        "sec_t3 중첩 powershell -> bash 차단 실패: {nested}"
    );
    assert!(
        check_argv(
            Path::new("powershell"),
            &os_args(&["-c", "bash -c '(cd ok); grep -r x sub'"]),
            &dir_b
        )
        .is_err_and(|e| e.contains("[clew-guard:secret-dir]")),
        "sec_t3 check_argv powershell -> bash 차단 실패"
    );
}
