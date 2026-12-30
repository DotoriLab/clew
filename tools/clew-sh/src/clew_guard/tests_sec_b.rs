use super::test_support::*;
use super::*;

#[test]
fn sec_followup_a_utf8_no_panic() {
    for cmd in ["dd 의a", "dd a의", "cat <<EOF\ndd 한글 설명\ndd a의\nEOF"] {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "followup A 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_followup_b_tr_non_file() {
    for cmd in ["tr -d '*M' < a.txt", "tr '[a-z]' '[A-Z]' < a.txt"] {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "followup B 통과 실패: {cmd}"
        );
    }
    assert!(
        check_command("tr a b < .e*").is_err() && check_secret_command("tr a b < .e*").is_err(),
        "followup B 차단 실패: tr a b < .e*"
    );
}

#[test]
fn sec_followup_c_norm_samples() {
    for cmd in [
        "grep -n '^#' docs/*5*",
        "head -3 src/*_*",
        "cat *.log",
        "cat *.m",
    ] {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "followup C 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_followup_d_include_short_circuit() {
    let dir = std::env::temp_dir().join(format!("clew_sec_d_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".env"), "FAKE=1\n").unwrap();

    let skip_cases: &[(&str, &[&str])] = &[
        ("grep.exe", &["-rn", "foo", ".", "--include=*.py"]),
        ("rg.exe", &["--hidden", "-g", "*.rs", "foo", "."]),
        ("bash", &["-c", "find . -name '*.py' -exec cat {} +"]),
        ("powershell", &["-c", "gci -Recurse -Filter *.py | sls foo"]),
        (
            "powershell",
            &["-c", "gci -Recurse -Include *.py | sls foo"],
        ),
        ("powershell", &["-c", "gci -r *.md | gc"]),
        ("cmd", &["/c", "findstr /s foo *.py"]),
    ];
    for &(prog, args) in skip_cases {
        let _ = crate::guard_walk::take_thread_walk_calls();
        assert!(
            check_argv(Path::new(prog), &os_args(args), &dir).is_ok(),
            "followup D 통과 실패: {prog} {args:?}"
        );
        assert_eq!(
            crate::guard_walk::take_thread_walk_calls(),
            0,
            "followup D 폴더 훑기가 호출됨: {prog} {args:?}"
        );
    }

    // 명세 3.6 · 4.2절 16행: 그 자체로 비밀 이름·비밀 글롭인 포함 필터는 폴더를 훑지 않고 즉시 차단한다.
    for inc_pat in [
        "--include=.env",
        "--include=.env.*",
        "--include=*.env",
        "--include=*npmrc*",
        "--include=*netrc*",
        "--include=id_*",
        "--include=*.pem",
        "--include=*.key",
        "--include=*.p12",
        "--include=*.pfx",
    ] {
        let _ = crate::guard_walk::take_thread_walk_calls();
        assert!(
            check_argv(
                Path::new("grep.exe"),
                &os_args(&["-rn", "foo", ".", inc_pat]),
                &dir,
            )
            .is_err(),
            "followup D 비밀 포함 필터 즉시 차단 실패: {inc_pat}"
        );
        assert_eq!(
            crate::guard_walk::take_thread_walk_calls(),
            0,
            "followup D 즉시 차단 필터인데 폴더 훑기가 호출됨: {inc_pat}"
        );
    }

    // 폴더 조건이 붙거나 비밀·일반이 섞이는 포함 필터(`glob_samples.walk`)는 `walks`로 확인한다.
    for inc_pat in [
        "--include=*.json",
        "--include=*git-cred*",
        "--include=credentials",
        "--include=config",
    ] {
        let _ = crate::guard_walk::take_thread_walk_calls();
        let _ = check_argv(
            Path::new("grep.exe"),
            &os_args(&["-rn", "foo", ".", inc_pat]),
            &dir,
        );
        assert!(
            crate::guard_walk::take_thread_walk_calls() > 0,
            "followup D 비밀 가능 글롭인데 훑기를 건너뜀: {inc_pat}"
        );
    }
}

#[test]
fn sec_followup_e_stray_backslash() {
    let dir = std::env::temp_dir().join(format!("clew_sec_e_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".env"), "FAKE=1\n").unwrap();

    let cmd = "grep -rn \"a\\\"\\] = \\|c\" zz/*.py";
    assert!(
        check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
        "followup E 문자열 판정 실패: {cmd}"
    );
    assert!(
        check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_ok(),
        "followup E cwd 판정 실패: {cmd}"
    );
}

#[test]
fn sec_followup_f_var_bak_only() {
    // 명세 4.2절 12행: `.bak`를 변수에 담아 읽는 경우도 직접 읽기와 일관되게 차단한다.
    let loop_cmd = "for x in a.json.bak; do diff \"$x\" a.json; done";
    assert!(
        check_command(loop_cmd).is_err() && check_secret_command(loop_cmd).is_err(),
        "followup F 차단 실패: {loop_cmd}"
    );
    for bad in ["F=.env.bak; cat $F", "F='*.bak'; cat $F"] {
        assert!(
            check_command(bad).is_err() && check_secret_command(bad).is_err(),
            "followup F 차단 실패: {bad}"
        );
    }
}

#[test]
fn sec_followup_g_find_xargs_pipe() {
    let dir = std::env::temp_dir().join(format!("clew_sec_g_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join(".env"), "FAKE=1\n").unwrap();
    std::fs::write(dir.join("src").join("a.rs"), "fn main() {}\n").unwrap();

    for bad in [
        "find . -type f | xargs cat",
        "find . -type f -print0 | xargs -0 grep FAKE",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", bad]), &dir).is_err(),
            "followup G 차단 실패: {bad}"
        );
    }
    for ok in [
        "find . -name '*.py' | xargs grep foo",
        "find src -type f | xargs wc -l",
        "find . -type f | wc -l",
        "find . -type f | grep -v .env | xargs cat",
    ] {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", ok]), &dir).is_ok(),
            "followup G 통과 실패: {ok}"
        );
    }
}

#[test]
fn sec_followup_h_git_archive() {
    for bad in [
        "git archive HEAD .env",
        "git archive --format=tar HEAD sub/server.key",
    ] {
        assert!(
            check_command(bad).is_err() && check_secret_command(bad).is_err(),
            "followup H 차단 실패: {bad}"
        );
    }
    for ok in [
        "git archive HEAD -o x.zip",
        "git archive HEAD src",
        "git archive --output=.env.zip --prefix=.env/ --format=zip HEAD src",
    ] {
        assert!(
            check_command(ok).is_ok() && check_secret_command(ok).is_ok(),
            "followup H 통과 실패: {ok}"
        );
    }
}

#[test]
fn sec_followup_j_trailing_glob_regression() {
    let names = [
        "server.key*",
        "server.pem?",
        ".netrc?",
        ".git-credentials*",
        "mcp_config.json*",
        "id_ecdsa*",
        "*.p12",
        "*.pfx",
        ".aws/credentials*",
        "~/.codex/auth.json*",
        ".env.local.*",
        "C:/u/.netrc?",
    ];
    for n in names {
        let cmds = [
            format!("cat {n}"),
            format!("rg x {n}"),
            format!("head {n}"),
            format!("cp {n} z"),
            format!("type {n}"),
            format!("gc {n}"),
            format!("diff {n} a"),
            format!("bash -c 'cat {n}'"),
            format!("cmd /c \"type {n}\""),
            format!("powershell -Command \"gc {n}\""),
            format!("git show HEAD:{n}"),
            format!("F='{n}'; cat $F"),
            format!("powershell -c \"gci {n} | gc\""),
            format!("tar -cf x.tar {n}"),
            format!("dd if={n}"),
            format!("xargs -a {n} echo"),
            format!("cat < {n}"),
        ];
        for cmd in &cmds {
            assert!(
                check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
                "followup J 차단 실패: {cmd}"
            );
        }
    }

    let dir = std::env::temp_dir().join(format!("clew_sec_j_{}", std::process::id()));
    let _cleanup = TempDirCleanup(dir.clone());
    let aws = dir.join(".aws");
    std::fs::create_dir_all(&aws).unwrap();
    assert!(
        check_argv(Path::new("cat"), &os_args(&["credentials*"]), &aws).is_err(),
        "followup J cwd(.aws) credentials* 차단 실패"
    );

    for ok in ["ls *.key", "rg x -g '!*.key'", "cat *.txt", "cat docs/*.md"] {
        assert!(
            check_command(ok).is_ok() && check_secret_command(ok).is_ok(),
            "followup J 통과 실패: {ok}"
        );
    }
}

#[test]
fn sec_r1_git_exec_subcommands() {
    let (_c, dir) = make_review_dir("r1");
    let blocked = [
        "git submodule foreach cat .env",
        "git bisect run cat .env",
        "git filter-branch --tree-filter \"cat .env\" HEAD",
        "git for-each-repo cat .env",
        "git difftool -y HEAD -- .env",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err()
                && check_secret_command(cmd).is_err()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r1 차단 실패: {cmd}"
        );
    }
    let allowed = [
        "git submodule status",
        "git submodule update --init",
        "git rebase HEAD~1",
        "git bisect start",
        "git reset HEAD .env",
        "git checkout HEAD -- .env",
        "git rev-list --objects HEAD -- .env",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok()
                && check_secret_command(cmd).is_ok()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r1 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_r3_ps_name_only_pipe() {
    let (_c, dir) = make_review_dir("r3");
    let blocked = [
        "gci | sls a",
        "gci -r | sls FAKE",
        "gci | select -First 1 | sls a",
        "gci | sort Name | sls a",
        "gci | % { $_ } | sls a",
        "gci -Name | gc",
        "gci -Name | % { gc $_ }",
        "gci | % { gc $_.Name } | sls a",
    ];
    for cmd in blocked {
        assert!(
            check_argv(Path::new("powershell"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r3 차단 실패: {cmd}"
        );
    }
    let allowed = [
        "gci | % { $_.Name } | sls a",
        "gci -File -Name | sls x",
        "dir | select Name | sls a",
        "gci -r | select -expand FullName | sls a",
        "gci | % Name | sls a",
        "gci | out-string | sls a",
    ];
    for cmd in allowed {
        assert!(
            check_argv(Path::new("powershell"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r3 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_r4_diff_exclude() {
    let (_c, dir) = make_review_dir("r4");
    std::fs::create_dir_all(dir.join("a")).unwrap();
    let allowed = [
        "diff -r -x .env a .",
        "diff -r -x.env a .",
        "diff -r --exclude .env a .",
        "diff -r --exclude=.env a .",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok()
                && check_secret_command(cmd).is_ok()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r4 통과 실패: {cmd}"
        );
    }
    let blocked = [
        "diff -r -x '*.txt' a .",
        "diff -x a.txt .env b",
        "diff .env a.txt",
    ];
    for cmd in blocked {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r4 차단 실패: {cmd}"
        );
    }
    for cmd in ["diff -x a.txt .env b", "diff .env a.txt"] {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_r4 문자열 차단 실패: {cmd}"
        );
    }
}

#[test]
fn sec_r5_git_stat_with_patch() {
    let (_c, dir) = make_review_dir("r5");
    let blocked = [
        "git diff --stat -U5 .env",
        "git diff --stat --unified=5 .env",
        "git diff --stat --patch-with-raw .env",
        "git diff --stat --binary .env",
        "git show -s -U3 HEAD -- .env",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err()
                && check_secret_command(cmd).is_err()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r5 차단 실패: {cmd}"
        );
    }
    let allowed = [
        "git diff --stat .env",
        "git diff --stat -W .env",
        "git diff --name-only .env",
        "git log --stat -- .env",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok()
                && check_secret_command(cmd).is_ok()
                && check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r5 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_r6_unresolvable_cd_keeps_name_cwd() {
    let (_c, dir) = make_review_dir("r6");
    let aws = dir.join(".aws");
    std::fs::create_dir_all(&aws).unwrap();
    // 명세 4.2절 13행: `cd ~`는 홈 폴더로 풀리므로 `~/credentials`는 `.aws/credentials`가 아니다.
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "cd ~; cat credentials"]),
            &aws,
        )
        .is_ok(),
        "sec_r6 cd ~ 홈 해석 통과 실패"
    );
    let blocked = [
        "cd $X; cat credentials",
        "cd -; cat credentials",
        "pushd ~; popd; cat credentials",
    ];
    for cmd in blocked {
        assert!(
            check_argv(Path::new("bash"), &os_args(&["-c", cmd]), &aws).is_err(),
            "sec_r6 .aws 이름 판정 차단 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "cd $X; grep -r FAKE ."]),
            &dir
        )
        .is_ok(),
        "sec_r6 풀 수 없는 cd 뒤 폴더 훑기 끔 확인 실패"
    );
}

#[test]
fn sec_r7_cwd_restore_popd_and_subshell() {
    let (_c, dir) = make_review_dir("r7");
    let blocked = [
        "bash -c \"pushd src; popd; grep -r FAKE .\"",
        "bash -c \"(cd src); grep -r FAKE .\"",
        "bash -c \"(cd src && ls); grep -r FAKE .\"",
    ];
    for cmd in blocked {
        assert!(
            check_argv(Path::new("sh"), &os_args(&["-c", cmd]), &dir).is_err(),
            "sec_r7 차단 실패: {cmd}"
        );
    }
    let allowed = [
        "bash -c \"cd src; grep -r FAKE .\"",
        "bash -c \"(cd src && grep -r FAKE .)\"",
    ];
    for cmd in allowed {
        assert!(
            check_argv(Path::new("sh"), &os_args(&["-c", cmd]), &dir).is_ok(),
            "sec_r7 통과 실패: {cmd}"
        );
    }
}
