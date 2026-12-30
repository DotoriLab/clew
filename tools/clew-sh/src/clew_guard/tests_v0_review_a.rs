use super::*;

#[test]
fn v0_09_review_11_double_dash_consumed_as_option_value() {
    for allowed in [
        "git clean -n -- -f",
        "git clean -- -f",
        "git clean -e -- -n -f",
        "git push origin -- --force",
        "git clean -e -f",
        "git clean --exclude -f",
        "git reset -- --hard",
        "git reset --pathspec-from-file --hard",
        "git push origin -of",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-09 [11]: 진짜 옵션 끝 -- 뒤이거나 강제 플래그가 값으로 소비된 명령은 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "git clean -e -- -f",
        "git clean --exclude -- --force",
        "git clean -d -e -- -e x -f",
        "git clean -fe --",
        "git push origin -o -- --force",
        "git push origin --push-option -- --force",
        "git push origin -fo --",
        "git push origin -- +main",
        "git reset --pathspec-from-file -- --hard",
        "git -C -- reset --hard",
    ] {
        let err1 = check_command(blocked).expect_err(blocked);
        let err2 = check_secret_command(blocked).expect_err(blocked);
        assert!(
            err1.contains("기본 셸 도구") && err2.contains("기본 셸 도구"),
            "V0-09 [11]: 옵션 값으로 쓰인 -- 뒤의 파괴적 플래그는 차단되어야 함: {blocked} -> {err1}"
        );
    }
}

#[test]
fn v0_20_review_12_link_verb_checked_only_in_execution_positions() {
    for allowed in [
        "mkdir ln .aws",
        "touch ln .env.local",
        "cp ln .aws",
        "git add ln .aws",
        "xargs -I {} mkdir ln .aws",
        "find . -name .env -exec mkdir ln {} +",
        "powershell -NoProfile -Command \"if ($a -eq 1) { mkdir ln .aws }\"",
        "bash -c 'eval \"mkdir ln .aws\"'",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-20 [12]: 실행 자리가 아닌 인자 자리의 링크 단어는 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "npm run ln .aws",
        "code ln .aws",
        "custom-tool ln .aws",
        "ln .env x",
        "sudo ln -s .aws x",
        "sudo -Eu root ln -s .aws x",
        "doas -u root ln -s .aws x",
        "xargs ln -s .aws x",
        "xargs -0n 1 ln -s .aws",
        "xargs -I{} ln -s .env {}",
        "xargs -I {} ln -s .env {}",
        "busybox ln -s .aws x",
        "winpty ln -s .aws x",
        "setsid ln -s .aws x",
        "stdbuf -oL ln -s .aws x",
        "start mklink /J x .aws",
        "start /b \"\" mklink /J x .aws",
        "call mklink /J x .aws",
        "find . -exec ln -s .aws x ;",
        "find . -exec sh -c 'ln -s .aws x' ;",
        "cmd /c \"@mklink /H l.txt .env\"",
        "cmd /c \"if exist .env mklink /H l.txt .env\"",
        "bash -c 'if true; then ln .env x; fi'",
        "bash -c '{ ln .env x; }'",
        "bash -c 'eval \"ln -s .aws x\"'",
        "powershell -Command \"[void](New-Item -ItemType HardLink -Path l.txt -Target .env)\"",
        "powershell -Command \"$x = New-Item -ItemType HardLink -Path l.txt -Target .env\"",
        "powershell -Command \"$x=New-Item -ItemType HardLink -Path l.txt -Target .env\"",
        "powershell -Command \"if ($a -eq 1) { New-Item -ItemType HardLink -Path l.txt -Target .env }\"",
        "powershell -Command \"if ($a -eq 1) { New-Item -ItemType HardLink -Path l.txt -Target .env; echo ok }\"",
        "powershell -Command \"Start-Process ln -ArgumentList '-s','.aws','x'\"",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-20 [12]: 실행 자리 및 실행기·괄호·중괄호 안의 비밀 링크 생성은 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_20_v0_09_review_13_cmd_if_else_ps_return_dot_and_three_runners() {
    for allowed in [
        "cmd /c \"if a equ a mkdir ln .aws\"",
        "cmd /c \"if exist .aws echo mklink\"",
        "cmd /c \"if defined A git clean -n -f\"",
        "cmd /c \"if exist x (echo a) else mkdir ln .aws\"",
        "wsl ls ln .aws",
        "wsl -d Ubuntu -- mkdir ln .aws",
        "watch -n 5 ls ln .aws",
        "watch -n 5 \"mkdir ln .aws\"",
        "flock l mkdir ln .aws",
        "flock l -c \"mkdir ln .aws\"",
        "powershell -Command \"return 'ln .aws'\"",
        "powershell -Command \". ./build.ps1\"",
        "mkdir ln .aws",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-20/09 [13]: 안전 명령 및 문자열 리터럴은 계속 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "cmd /c \"if a equ a mklink /J x .aws\"",
        "cmd /c \"IF /I NOT 10 GTR 20 mklink /J x .aws\"",
        "cmd /c \"if 1 lss 2 mklink /J x .aws\"",
        "cmd /c \"if 1 leq 2 mklink /J x .aws\"",
        "cmd /c \"if 2 geq 1 mklink /J x .aws\"",
        "cmd /c \"if errorlevel 1 mklink /J x .aws\"",
        "cmd /c \"if cmdextversion 2 mklink /J x .aws\"",
        "cmd /c \"if defined A mklink /J x .aws\"",
        "cmd /c \"if not a == b mklink /J x .aws\"",
        "cmd /c \"if /i \\\"%A%\\\"==\\\"\\\" mklink /J x .aws\"",
        "cmd /c \"if a equ a git clean -f\"",
        "cmd /c \"if errorlevel 0 git clean -f\"",
        "cmd /c \"if a neq b git reset --hard\"",
        "cmd /c \"if cmdextversion 1 git push --force\"",
        "cmd /c \"if exist x (echo a) else mklink /J x .aws\"",
        "cmd /c \"if exist x (echo a) else git clean -f\"",
        "cmd /c \"if exist x (echo a) else if a equ a mklink /J x .aws\"",
        "cmd /c \"if exist x (echo a)else mklink /J x .aws\"",
        "powershell -Command \"return New-Item -ItemType Junction -Path x -Target .aws\"",
        "powershell -Command \". New-Item -ItemType Junction -Path x -Target .aws\"",
        "powershell -Command \".'New-Item' -ItemType Junction -Path x -Target .aws\"",
        "powershell -Command \"return git clean -f\"",
        "powershell -Command \". git reset --hard\"",
        "wsl ln -s .aws x",
        "wsl -e ln -s .aws x",
        "wsl --exec git clean -f",
        "wsl -d Ubuntu -- ln -s .aws x",
        "wsl -d Ubuntu -u root --cd /tmp ln -s .aws x",
        "watch -n 5 ln -s .aws x",
        "watch -d -n 1 git clean -f",
        "watch -n 5 \"ln -s .aws x\"",
        "flock l ln -s .aws x",
        "flock -n -w 5 /tmp/l.lock git clean -f",
        "flock l -c \"ln -s .aws x\"",
        "flock -x l --command \"git reset --hard\"",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-20/09 [13]: cmd if/else, PowerShell return/., wsl/watch/flock 뒤 위험 명령은 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_20_v0_09_review_15_cmd_eq_spacing_inner_quotes_and_malformed_inputs() {
    use std::ffi::OsString;
    use std::time::Instant;

    for allowed in [
        "cmd /c \"if exist \"a b\" dir\"",
        "cmd /c \"if a== a echo mklink .aws\"",
        "cmd /c \"if exist \"a b\" echo mklink .aws\"",
        "cmd /c \"mkdir \"ln .aws\"\"",
        "cmd /c \"findstr \"KEY TOKEN\" README.md\"",
        "cmd /c \"if exist \"a b\" git clean -n\"",
        "cmd /c \"if \"a b\"== \"a b\" echo mklink .aws\"",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-20/09 [15]: 안쪽 따옴표 및 a== a 조건 뒤의 안전 명령은 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "cmd /c \"if a== a mklink /J x .aws\"",
        "cmd /c \"if a== a git clean -fd\"",
        "cmd /c \"if exist \"a b\" mklink /J x .aws\"",
        "cmd /c if exist \"a b\" mklink /J x .aws",
        "cmd /c \"if not exist \"a b\" git clean -fd\"",
        "cmd /c \"if \"a b\" equ \"a b\" mklink /J x .aws\"",
        "cmd /c \"if \"a b\"== \"a b\" mklink /J x .aws\"",
        "cmd /c \"git -C \"a b\" clean -fd\"",
        "cmd /c \"mkdir \"a b\" & mklink /J x .aws\"",
        "cmd /c \"type \"a b\" .env\"",
        "cmd /d/s/c\"if exist \"a b\" mklink /J x .aws\"",
        "sudo cmd /c \"if exist \"a b\" git clean -fd\"",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-20/09 [15]: cmd a== a 및 공백 든 안쪽 따옴표 뒤 위험 명령은 차단되어야 함: {blocked}"
        );
    }
    // 바깥 POSIX에서 이스케이프되지 않은 `""`는 빈 문자열로 벗겨져 `if %A%== mklink ...` 비교식이 된다.
    for unescaped_inner_empty in [
        "cmd /c \"if \"%A%\"==\"\" mklink /J x .aws\"",
        "cmd /c \"if not \"%A%\"==\"\" git clean -fd\"",
        "cmd /c \"if \"%A%\"== \"\" mklink /J x .aws\"",
        "cmd /c \"if \"%A%\" == \"\" mklink /J x .aws\"",
    ] {
        assert!(
            check_command(unescaped_inner_empty).is_ok(),
            "{unescaped_inner_empty}"
        );
    }

    assert!(check_cmd_raw("if a== a mklink /J x .aws", Path::new("D:/proj")).is_err());
    assert!(check_cmd_raw("if \"%A%\"== \"\" mklink /J x .aws", Path::new("D:/proj")).is_err());
    assert!(check_argv(
        Path::new("cmd.exe"),
        &[
            OsString::from("/c"),
            OsString::from("if exist \"a b\" mklink /J x .aws"),
        ],
        Path::new("D:/proj"),
    )
    .is_err());

    // 비정상 입력(따옴표만 여러 개, 16KB의 겹친 cmd /c)에서 패닉과 지연이 없어야 한다.
    let t0 = Instant::now();
    for quotes in ["\"", "\"\"", "\"\"\"", "\"\"\"\"", "\"\"\"\"\"\""] {
        let _ = check_command(quotes);
        let _ = check_command(&format!("cmd /c {quotes}"));
        let _ = check_cmd_raw(quotes, Path::new("D:/proj"));
    }
    let many_quotes = "\"".repeat(16_384);
    let _ = check_command(&many_quotes);
    let _ = check_command(&format!("cmd /c {many_quotes}"));

    let nested_unquoted = format!("{}echo ok", "cmd /c ".repeat(2_400));
    assert!(nested_unquoted.len() >= 16_384);
    assert!(check_command(&nested_unquoted).is_err());

    let mut nested_quoted = "echo ok".to_string();
    while nested_quoted.len() < 16_384 {
        nested_quoted = format!("cmd /c \"{nested_quoted}\"");
    }
    // 바깥 POSIX에서 이스케이프되지 않은 중첩 `"`는 1단계 `cmd /c "cmd /c cmd" /c ...` 인자로 풀려 통과한다.
    assert!(check_command(&nested_quoted).is_ok());

    let deep_parens = format!(
        "cmd /c \"{}echo ok{}\"",
        "(".repeat(8_192),
        ")".repeat(8_192)
    );
    // 명세 3.7 · 4.3절: 중첩 깊이 16을 넘는 8,192겹 괄호는 `too-deep`으로 차단한다.
    assert!(check_command(&deep_parens).is_err());
    let deep_parens_link = format!(
        "cmd /c \"{}mklink /J x .aws{}\"",
        "(".repeat(8_192),
        ")".repeat(8_192)
    );
    assert!(check_command(&deep_parens_link).is_err());
    let many_eq = format!("cmd /c \"if {}\"", vec!["a"; 4_000].join(" == "));
    assert!(many_eq.len() >= 16_384);
    assert!(check_command(&many_eq).is_ok());
    assert!(
        t0.elapsed().as_millis() < 500,
        "malformed / 16KB nested cmd /c took too long: {:?}",
        t0.elapsed()
    );
}

#[test]
fn v0_08_review_16_cp_family_allows_bak_only_destination() {
    use std::ffi::OsString;

    for allowed in [
        "cp a.txt a.txt.bak",
        "cp -p a.txt /tmp/a.bak",
        "cp -- a.txt a.bak",
        "cp a.txt a.bak 2>/dev/null",
        "cp a.txt a.bak > /dev/null 2>&1",
        "cp a.txt b.txt old.bak",
        "cp $f $f.bak",
        "for f in a.txt; do cp \"$f\" \"$f.bak\"; done",
        "sudo cp a.txt a.txt.bak",
        "bash -c \"cp a.txt a.txt.bak\"",
        "Copy-Item a.txt a.txt.bak -Force",
        "Copy-Item a.txt -Destination a.txt.bak",
        "Copy-Item -Path a.txt -Destination:a.txt.bak",
        "Copy-Item a.txt a.txt.bak -ErrorAction Stop",
        "Copy-Item -Path a.txt a.txt.bak",
        "cpi a.txt a.txt.bak",
        "powershell -NoProfile -Command \"Copy-Item a.txt a.txt.bak -Force\"",
        "powershell -NoProfile -Command \"Copy-Item -Path a.txt -Destination:a.txt.bak\"",
        "cmd /c copy /y a.txt a.txt.bak",
        "cmd /c \"copy a.txt a.txt.bak /y\"",
        "cp -b -S .bak a.txt b.txt",
        "cp -b --suffix=.bak a.txt b.txt",
        "cp a.txt .env",
        "cp a.txt .env.bak",
        "cp a.txt prod.env.bak",
        "cp a.txt server.key.bak",
        "cp a.txt ~/.clew/backup/a.bak",
        "scp a.txt host:/tmp/a.bak",
        "rsync a.txt a.bak",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-08 [16]: 받는 자리만 .bak·비밀 이름인 복사는 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "cp a.txt.bak a.txt",
        "cp a.bak b.bak",
        "cp a.txt old.bak dir",
        "cp a.bak",
        "cp a.bak 2> b.bak",
        "cp *.bak dir",
        "cp -t dir a.txt b.bak",
        "cp -rt dir a.txt b.bak",
        "cp --target-directory=dir b.bak",
        "cp --target-directory dir a.txt b.bak",
        "Copy-Item a.bak -Destination b.txt",
        "Copy-Item -Destination b.bak a.bak",
        "Copy-Item b.txt -Path a.bak",
        "Copy-Item b.txt -Path:a.bak",
        "Copy-Item out -LiteralPath a.bak",
        "Copy-Item out -LP:a.bak",
        "Copy-Item -Filter *.txt a.bak",
        "powershell -NoProfile -Command \"Copy-Item -Destination b.bak a.bak\"",
        "powershell -NoProfile -Command \"[IO.File]::ReadAllText('a.bak')\"",
        "cmd /c copy a.txt+b.bak c.txt",
        "cmd /c \"copy a.txt + b.bak\"",
        "cmd /c \"copy a.txt+ b.bak\"",
        "cmd /c copy a.bak /y",
        "cp a.txt a.bak && cat a.bak",
        "cp a.txt a.bak; head a.bak",
        "cp .env a.bak",
        "diff a.txt a.bak",
        "cat a.bak",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-08 [16]: 원본 .bak 읽기·다른 비밀 규칙·비-cp 명령은 계속 차단되어야 함: {blocked}"
        );
    }

    assert!(check_argv(
        Path::new("cp.exe"),
        &[OsString::from("a.txt"), OsString::from("a.txt.bak")],
        Path::new("D:/proj"),
    )
    .is_ok());
    assert!(check_argv(
        Path::new("cp.exe"),
        &[OsString::from("a.txt"), OsString::from("a.txt.bak")],
        Path::new("D:/demo/.clew/backup"),
    )
    .is_err());
}

#[test]
fn v0_08_review_17_cp_dest_rejects_read_subst_multitarget_and_copy_plus() {
    for allowed in [
        "Copy-Item (Join-Path $d a.txt) (Join-Path $d a.txt.bak)",
        "powershell -NoProfile -Command \"Copy-Item (Join-Path $d a.txt) (Join-Path $d a.txt.bak)\"",
        "cp \"$(dirname x)/a.txt\" a.bak",
        "cp a.txt a.txt.bak.$(date +%s)",
        "cp a.txt \"a.txt.bak.$(date +%s)\"",
        "cp a.txt \"a.txt.bak.`date +%s`\"",
        "(cp a.txt a.txt.bak)",
        "cp a.txt ${f}.bak",
        "cp a.txt \"${f}.bak\"",
        "$x=Get-Content README.md",
        "powershell -NoProfile -Command \"$x=Get-Content README.md\"",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-08 [17]: 비읽기 치환·단일 변수 확장 백업 및 일반 파일 대입 읽기는 통과해야 함: {allowed}"
        );
    }

    // 명세 4.2절 2·3행 및 4.4절: 쓰기 대상(`write_dest`)의 글롭·미확장 중괄호는 읽기가 아니므로 통과한다.
    for allowed_dest in [
        "cp a.txt {r.bak,out}",
        "cp a.txt {out,r.bak}",
        "cp a.txt dir/{r.bak,out}",
        "cp a.txt ${d}/{r.bak,out}",
        "cp a.txt {out,r.bak}.bak",
        "cp a.txt *.bak",
        "cp a.txt ?.bak",
        "cp a.txt r?.bak",
        "cp a.txt [r].bak",
        "Copy-Item a.txt -Destination *.bak",
        "Copy-Item -Path a.txt -Destination:*.bak",
    ] {
        assert!(
            check_command(allowed_dest).is_ok() && check_secret_command(allowed_dest).is_ok(),
            "{allowed_dest}"
        );
    }

    for blocked in [
        "Copy-Item a.txt (gc r.bak)",
        "powershell -NoProfile -Command \"Copy-Item a.txt (Get-Content r.bak)\"",
        "Copy-Item -Path a.txt -Destination (gc r.bak)",
        "cp a.txt \"$(cat r.bak)\"",
        "cp a.txt \"$( (cat r.bak) )\"",
        "cp a.txt \"`cat r.bak`\"",
        "cp a.txt \"`(cat r.bak)`\"",
        "cp a.txt ` cat r.bak`",
        "cp a.txt <(cat r.bak)",
        "bash -c 'cp a.txt \"$(cat r.bak)\"'",
        "cmd /c copy r.bak+src/b.c z.bak",
        "cmd /c \"copy /y .env+a.txt z.bak\"",
        "cmd /c \"copy a.txt + old/r.bak all.bak\"",
        "powershell -NoProfile -Command \"$x=Get-Content .env\"",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-08 [17]: 받는 자리의 읽기 치환·다중 확장·copy + 및 공백 없는 대입 비밀 읽기는 차단되어야 함: {blocked}"
        );
    }
    // 바깥 `Shell::ClewSh`(POSIX)에서 `$x=Get-Content .env`는 대입이 아니라 미정의 `$x` 확장 동적 명령이다.
    assert!(check_command("$x=Get-Content .env").is_ok());
}
