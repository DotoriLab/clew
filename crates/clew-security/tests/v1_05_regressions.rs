#![forbid(unsafe_code)]
//! V1-05 `clew-sh` 가드 교체 과정에서 발견·수정한 `clew-security` 엔진 정합 회귀 시험.

use clew_security::{check_argv, check_command, Context, Shell, Verdict};

fn clewsh_no_cwd_ctx() -> Context<'static> {
    Context {
        shell: Shell::ClewSh,
        cwd: None,
        workspace: None,
        home: Some("D:/h"),
        temp: Some("D:/t"),
    }
}

fn clewsh_proj_ctx() -> Context<'static> {
    Context {
        shell: Shell::ClewSh,
        cwd: Some("D:/w/proj"),
        workspace: None,
        home: Some("D:/h"),
        temp: Some("D:/t"),
    }
}

fn posix_proj_ctx() -> Context<'static> {
    Context {
        shell: Shell::Posix,
        cwd: Some("/work/proj"),
        workspace: Some("/work/proj"),
        home: Some("/h"),
        temp: Some("/tmp"),
    }
}

#[test]
fn clewsh_windows_path_backslashes_match_preprocess_in_and_out_of_quotes() {
    let ctx = clewsh_proj_ctx();

    // 큰따옴표 안 드라이브·UNC 경로의 역슬래시가 뒤따르는 `$변수`·`$(...)`를 삼키지 않아야 한다.
    for blocked in [
        "F=.env; cat \"C:\\dir\\$F\"",
        "F=.env; cat \"C:\\\\dir\\\\$F\"",
        "echo \"C:\\dir\\$(cat .env)\"",
        "F=.env; cat \"\\\\server\\share\\$F\"",
        "echo \"\\\\server\\share\\$(cat .env)\"",
        "F=.env; cat C:\\dir\\$F",
        "echo C:\\dir\\$(cat .env)",
        "F=.env; cat \\\\server\\share\\$F",
    ] {
        let dec = check_command(blocked, &ctx);
        assert_eq!(dec.verdict, Verdict::Block, "blocked failed: {blocked}");
    }

    // 비경로 토큰의 `\\` 뒤 작은따옴표(`printf '%s' \\'hi'`)를 경로로 오인해 `unbalanced-quote`로 막지 않는다.
    for allowed in [
        "printf '%s' \\\\'hi'",
        "printf '%s\\n' 'a'\\''b'",
        "echo \"cost is \\$5\"",
        "cat \"C:\\dir\\README.md\"",
    ] {
        let dec = check_command(allowed, &ctx);
        assert_eq!(dec.verdict, Verdict::Allow, "allowed failed: {allowed}");
    }
}

#[test]
fn clewsh_var_names_are_case_insensitive_while_posix_stays_case_sensitive() {
    let clew_ctx = clewsh_proj_ctx();
    for blocked in [
        "f=.env; cat $F",
        "F=.env; cat $f",
        "f=.en; f+=v; cat $F",
        "for f in .env; do cat \"$F\"; done",
        "f=.env.bak; cat ${F%.bak}",
        "null=.env; cat $NULL",
    ] {
        let dec = check_command(blocked, &clew_ctx);
        assert_eq!(
            dec.verdict,
            Verdict::Block,
            "clewsh ci var failed: {blocked}"
        );
    }
    let ask_dec = check_command("c='git reset --hard'; $C", &clew_ctx);
    assert_eq!(ask_dec.verdict, Verdict::Ask);

    // 순수 `Shell::Posix`에서는 변수명 대소문자 구분을 그대로 유지한다.
    let posix_ctx = posix_proj_ctx();
    let p_dec = check_command("f=.env; cat ${F:-README.md}", &posix_ctx);
    assert_eq!(p_dec.verdict, Verdict::Allow);
}

#[test]
fn msys_drive_paths_normalize_even_when_cwd_is_none() {
    let ctx = clewsh_no_cwd_ctx();
    // `/d/a/b`는 `D:/a/b`(깊이 2 얕은 드라이브 경로)로 정규화되어 `Ask`가 되어야 한다.
    let shallow = check_command("rm -rf /d/a/b", &ctx);
    assert_eq!(shallow.verdict, Verdict::Ask);

    // 깊이 3 이상 작업 폴더 바깥 경로 `/d/a/b/c`는 `Outside`(`Warn`)다.
    let outside = check_command("rm -rf /d/a/b/c", &ctx);
    assert_eq!(outside.verdict, Verdict::Warn);
}

#[test]
fn powershell_slash_options_and_flock_lockfile_operand_work() {
    let ctx = clewsh_proj_ctx();

    let enc = check_command("powershell.exe /enc Y2F0", &ctx);
    assert_eq!(enc.verdict, Verdict::Ask);

    for blocked in [
        "powershell -NoProfile /co \"gc .env\"",
        "pwsh /Command \"Get-Content .env\"",
        "pwsh /co:\"gc .env\"",
        "powershell -Command \".'New-Item' -ItemType Junction -Path x -Target .aws\"",
        "cmd /c \"copy a.txt + b.bak\"",
        "cmd /c copy r.bak+src/b.c z.bak",
    ] {
        let dec = check_command(blocked, &ctx);
        assert_eq!(dec.verdict, Verdict::Block, "{blocked}");
    }

    // `flock`의 `skip_operands: 1` 잠금파일 `l`이 `-c` 페이로드 앞에 붙어 2차 링크 검사를 오탐하지 않는다.
    let flock_ok = check_command("flock l -c \"mkdir ln .aws\"", &ctx);
    assert_eq!(flock_ok.verdict, Verdict::Allow);
    let flock_bad = check_command("flock l -c \"ln -s .aws x\"", &ctx);
    assert_eq!(flock_bad.verdict, Verdict::Block);
}

#[test]
fn ps_copy_item_positional_dest_pipe_source_and_wrapper_rename_propagation() {
    let ctx = clewsh_proj_ctx();

    // `-Path`가 이미 원본을 바인딩했으면 단일 남은 위치 인자는 목적지(`write_dest`)다.
    for allowed in [
        "powershell -Command \"Copy-Item -Path a.txt a.txt.bak\"",
        "powershell -Command \"Copy-Item -LiteralPath a.txt .env\"",
    ] {
        let dec = check_command(allowed, &ctx);
        assert_eq!(dec.verdict, Verdict::Allow, "{allowed}");
    }

    // 명시적 원본 없이 `-Destination`만 준 `Copy-Item`은 파이프 입력을 원본으로 읽는다.
    for blocked in [
        "powershell -Command \"gci *.bak | Copy-Item -Destination out.txt\"",
        "powershell -Command \"Move-Item a.bak a.txt\"; cat a.txt",
        "powershell -Command \"Move-Item a.bak a.txt\" && cat a.txt",
        "powershell -Command \"Move-Item a.bak a.txt\nWrite-Output ok\"; cat a.txt",
        "powershell -Command \"Move-Item -Path a.bak a.txt\"; cat a.txt",
    ] {
        let dec = check_command(blocked, &ctx);
        assert_eq!(dec.verdict, Verdict::Block, "{blocked}");
    }

    // `gc <#x#> a.bak`는 `Shell::ClewSh`(POSIX 리다이렉션)와 달리 `Shell::PowerShell`에서는 블록 주석으로 해석되어 차단된다.
    let ps_ctx = Context {
        shell: Shell::PowerShell,
        cwd: Some("D:/w/proj"),
        workspace: None,
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let ps_comment = check_command("gc <#x#> a.bak", &ps_ctx);
    assert_eq!(ps_comment.verdict, Verdict::Block);
}

#[test]
fn clewsh_unquoted_relative_backslash_paths_match_parser() {
    let ctx = clewsh_proj_ctx();
    for blocked in [
        "cat .\\.env",
        "cat ..\\.env",
        "cat < .\\.env",
        "rg x .\\.env",
        "cat .\\id_rsa",
        "cat .ssh\\id_rsa",
        "cat .aws\\credentials",
        "cat $D\\id_rsa",
        "D=.ssh; cat $D\\id_rsa",
    ] {
        let dec = check_command(blocked, &ctx);
        assert_eq!(dec.verdict, Verdict::Block, "must block: {blocked}");
    }

    for allowed in ["cat .\\env", "rg x .\\env", "printf '%s' \\\\'hi'"] {
        let dec = check_command(allowed, &ctx);
        assert_eq!(dec.verdict, Verdict::Allow, "must allow: {allowed}");
    }
}

#[test]
fn copy_single_brace_backup_idiom_allows_normal_and_blocks_secret_source() {
    for ctx in [clewsh_proj_ctx(), posix_proj_ctx()] {
        for allowed in [
            "cp a.txt{,.bak}",
            "cp config.toml{,.bak}",
            "cp -a \"$f\"{,.bak}",
        ] {
            let dec = check_command(allowed, &ctx);
            assert_eq!(dec.verdict, Verdict::Allow, "must allow: {allowed}");
        }
        for blocked in [
            "cp .env{,.bak}",
            "cp server.key{,.bak}",
            "f=.env; cp -a \"$f\"{,.bak}",
            "cp a.txt{.bak,}",
            "cp a.txt{,.bak} dir",
            "cp -t dir a.txt{,.bak}",
            "cp prod.{,env.bak}",
            "cp {a,b}.txt{,.bak}",
            "cp *.txt{,.bak}",
        ] {
            let dec = check_command(blocked, &ctx);
            assert_eq!(dec.verdict, Verdict::Block, "must block: {blocked}");
        }
    }
}

#[test]
fn powershell_slash_file_option_blocks_secrets_and_allows_scripts() {
    let ctx = clewsh_proj_ctx();
    for blocked in [
        "powershell /file .env",
        "powershell /f .env",
        "powershell.exe /File:.env",
        "pwsh /f:.env",
    ] {
        let dec = check_command(blocked, &ctx);
        assert_eq!(dec.verdict, Verdict::Block, "must block: {blocked}");
    }
    for allowed in ["powershell /file build.ps1", "pwsh /f:build.ps1"] {
        let dec = check_command(allowed, &ctx);
        assert_eq!(dec.verdict, Verdict::Allow, "must allow: {allowed}");
    }
}

#[test]
fn check_argv_post_expansion_brackets_behave_like_plain_segments() {
    let ctx = Context {
        shell: Shell::ClewSh,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let bracket_out = check_argv(&["rm", "-rf", "D:/a/b/[id]"], &ctx);
    let plain_out = check_argv(&["rm", "-rf", "D:/a/b/id"], &ctx);
    assert_eq!(bracket_out.verdict, Verdict::Warn);
    assert_eq!(bracket_out.verdict, plain_out.verdict);

    let inside = check_argv(&["rm", "-rf", "D:/w/proj/[id]"], &ctx);
    assert_eq!(inside.verdict, Verdict::Allow);

    let shallow = check_argv(&["rm", "-rf", "D:/a/[id]"], &ctx);
    assert_eq!(shallow.verdict, Verdict::Ask);

    let grep_walk = check_argv(&["grep", "-r", "foo", "D:/a/b/[id]"], &ctx);
    assert_eq!(grep_walk.verdict, Verdict::Allow);
    assert_eq!(grep_walk.walks.len(), 1);
    assert_eq!(grep_walk.walks[0].dir, "D:/a/b/[id]");
    assert!(grep_walk.walks[0].include.is_empty());
}
