use super::*;

#[test]
fn v0_18_l4_collapse_unquoted_eq_spaces_matches_legacy() {
    let cwd = Path::new("D:/proj");
    let fixed_cases = [
        "",
        "echo ok",
        "==",
        " == ",
        "\t==\t",
        "if == a",
        "if /i == a",
        "if not == a",
        "IF /I NOT a == b echo ok",
        "if a== a mklink /J x .aws",
        "if \"%A%\"== \"\" mklink /J x .aws",
        "if \"%A%\" == \"\" mklink /J x .aws",
        "if \"a == b\" == \"c == d\" echo ok",
        "if elif == 1 echo ok",
        "if knot == 1 echo ok",
        "if x/i == 1 echo ok",
        "if /ix == 1 echo ok",
        "if i == 1 echo ok",
        "if / == 1 echo ok",
        "if no == 1 echo ok",
        "if notx == 1 echo ok",
        "(if a == b) & (if not c == d) | (if /i e == f);if g == h",
        "if(a == b&(not == 1|if == 2);/i == 3",
        "if 한글 == 한글 echo ok",
        "if 가 == 나 == 다 echo ok",
        "if\u{00a0}a == b",
        "if a\u{3000}== b",
        "if\na == b\r\nif not c == d",
        "\"unbalanced == quote == tail",
        "a == \"b == c\" == d",
    ];
    for case in fixed_cases {
        let should_err = case.contains("mklink") || case.starts_with("\"unbalanced");
        assert_eq!(
            check_cmd_raw(case, cwd).is_err(),
            should_err,
            "L4 check_cmd_raw mismatch on fixed case: {case:?}"
        );
    }

    let prefixes = ["", " ", "  ", "\t", "(", "&", "|", ";", "\n", "\u{3000}"];
    let words = [
        "", "a", "i", "/", "if", "IF", "If", "iF", "/i", "/I", "x/i", "/ix", "no", "not", "NOT",
        "Not", "knot", "not1", "elif", "abcd", "abcde", "한", "한글", "\"x\"",
    ];
    let gaps = ["", " ", "   ", "\t", " \t "];
    let tails = ["", "b", "\"\"", " \"\" ", "b == c == d"];
    for p in prefixes {
        for w in words {
            for g1 in gaps {
                for g2 in gaps {
                    for t in tails {
                        let s = format!("{p}{w}{g1}=={g2}{t}");
                        assert_eq!(check_cmd_raw(&s, cwd).is_err(), p == "(", "{s:?}");
                    }
                    if w.eq_ignore_ascii_case("if") {
                        let blk = format!("{p}{w} a{g1}=={g2}b mklink /J x .aws");
                        let ok = format!("{p}{w} a{g1}=={g2}b echo ok");
                        assert!(check_cmd_raw(&blk, cwd).is_err(), "{blk:?}");
                        assert_eq!(check_cmd_raw(&ok, cwd).is_err(), p == "(", "{ok:?}");
                    }
                }
            }
        }
    }

    let chain = format!("if {}", vec!["a"; 128].join(" == "));
    assert!(check_cmd_raw(&chain, cwd).is_ok());
}

#[test]
fn v0_18_l1_l2_bak_write_exclude_sort_brace_and_ps_unquoted() {
    use std::ffi::OsString;

    let prompt_blocked = [
        "cat a.bak > b.txt",
        "cat a.bak > b.bak",
        "cat a.txt > a.bak; cat a.bak",
        "cat 2>/dev/null a.bak",
        "cat >out a.bak",
        "cat \">\" a.bak",
        "rg '>' a.bak",
        "cat <> a.bak",
        "cat a.txt > a.bak < r.bak",
        "cat a.txt > $(cat r.bak)",
        "rg foo -g '*.bak'",
        "rg foo --glob='*.bak'",
        "grep --include='*.bak' -r foo .",
        "grep --exclude-from=a.bak foo .",
        "grep foo -- --exclude a.bak",
        "grep -e --exclude a.bak",
        "grep -rne --exclude a.bak",
        "grep --exclude '*.txt' foo a.bak",
        "sort a.bak -o a.txt",
        "sort -o a.bak b.bak",
        "sort -- -o a.bak",
        "sort -T -o a.bak",
        "cp a.txt{.bak,}",
        "cp a.txt{,.bak} dir",
        "cp a.txt{,.bak,.old} dir",
        "cp .env{,.bak}",
        "cp server.key{,.bak}",
        "cp -t dir a.txt{,.bak}",
        "powershell -Command Copy-Item a.bak a.txt",
        "powershell -Command Copy-Item .env a.bak",
        "powershell -Command Get-Content a.bak",
        "powershell -Command Get-Content a.bak > a.txt",
        "powershell -Command \"Copy-Item a.txt a.bak; gc a.bak\"",
        "powershell -Command \"Get-Content a.bak | Set-Content b.txt\"",
        "powershell -Command \"Set-Content b.txt -Value (Get-Content a.bak)\"",
        "powershell -Command \"Remove-Item a.bak; [IO.File]::ReadAllText('b.bak')\"",
        "powershell -Command \"& { gc a.bak }\"",
    ];
    for blocked in prompt_blocked {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0 18차: 계속 막아야 하는 명령이 통과함: {blocked}"
        );
    }

    let extra_blocked = [
        "cat \\> a.bak",
        "cmd /c \"type ^> a.bak\"",
        "cat > \"\" a.bak",
        "cat \"\">\"\" a.bak",
        "cat a.txt > \"$(cat r.bak)\"",
        "rg foo --iglob='*.bak'",
        "rg foo -g'*.bak'",
        "Select-String -Pattern -Exclude a.bak",
        "sort -To y.bak",
        "sort -k -o a.bak",
        "sort --temporary-directory -o a.bak",
        "cp prod.{,env.bak}",
        "cp server.{,key.bak}",
        "cp {a,b}.txt{,.bak}",
        "cp *.txt{,.bak}",
        "powershell -Command \"New-Item -ItemType SymbolicLink -Path x -Target a.bak\"",
    ];
    for blocked in extra_blocked {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0 18차: 추가 경계 차단 명령이 통과함: {blocked}"
        );
    }

    let prompt_allowed = [
        "cat a.txt > a.bak",
        "cat a.txt >> a.bak",
        "cat \"$f\" > \"$f.bak\"",
        "cat > a.bak <<'E'",
        "head -5 a.txt > out.bak",
        "rg hello a.txt > out.bak",
        "jq . a.json > a.json.bak",
        "sed 's/a/b/' a.txt > a.bak",
        "git diff > d.bak",
        "python gen.py > out.bak",
        "python gen.py 2> err.bak",
        "cmd /c type a.txt > a.bak",
        "cmd /c \"type a.txt > a.bak\"",
        "bash -c \"cat a.txt > a.bak\"",
        "sort a.txt -o y.bak",
        "sort -oy.bak a.txt",
        "sort -uo y.bak a.txt",
        "sort --output=y.bak a.txt",
        "cat a.txt > .env.bak",
        "cat a.txt > server.key.bak",
        "cat a.txt > ~/.clew/backup/x.bak",
        "cat a.txt > *.bak",
        "cat a.txt > {a,b}.bak",
        "rg --glob='!.env.bak' foo",
        "rg -g'!server.key.bak' foo",
        "grep --exclude=.env.bak -r foo .",
        "grep --exclude=.git-credentials.bak -r foo .",
        "diff -x .env.bak a b",
        "rsync -a --exclude=.env.bak src/ dst/",
        "Copy-Item src dst -Exclude .env.bak",
        "Copy-Item src dst -Exclude:.env.bak",
        "sort a.txt -o .env.bak",
        "sort a.txt -o *.bak",
        "cp a.txt{,.bak}",
        "cp config.toml{,.bak}",
        "cp -a \"$f\"{,.bak}",
        "cp a{,.key}",
        "powershell -File x.ps1 a.bak",
        "powershell -Command \"Remove-Item .env.bak\"",
        "powershell -Command \"Move-Item .env a.bak\"",
        "powershell -Command \". Remove-Item a.bak\"",
        "powershell -Command \"& Remove-Item a.bak\"",
        "powershell -Command \"Set-Content a.bak -Value $(Get-Content b.txt)\"",
        "powershell -Command Copy-Item a.txt a.bak > .env.bak",
        "grep -rn foo . --exclude='*.bak'",
        "grep -rn --exclude '*.bak' foo .",
        "grep -rn --exclude-dir=x.bak foo .",
        "diff -r -x '*.bak' a b",
        "diff -r --exclude='*.bak' a b",
        "rsync -a --exclude='*.bak' src/ dst/",
        "rg --glob='!*.bak' foo",
        "rg -g'!*.bak' foo",
        "Copy-Item src dst -Recurse -Exclude *.bak",
        "Select-String -Path *.txt -Pattern foo -Exclude *.bak",
        "powershell -NoProfile -Command Copy-Item a.txt a.bak",
        "powershell -Command Copy-Item a.txt a.bak -Force",
        "pwsh -c cp a.txt a.bak",
        "powershell Copy-Item a.txt a.bak",
        "powershell -Command Get-Content a.txt > a.bak",
        "powershell -Command \"Get-Content a.txt > a.bak\"",
        "powershell -Command \"Remove-Item a.bak\"",
        "powershell -Command \"Move-Item a.txt a.bak\"",
        "powershell -Command \"if_not_used; Copy-Item a.txt a.bak\"",
        "powershell -Command \"Get-ChildItem *.bak\"",
        "powershell -Command \"Test-Path a.bak\"",
    ];
    for allowed in prompt_allowed {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0 18차: 통과해야 하는 명령이 차단됨: {allowed}"
        );
    }

    let extra_allowed = [
        "python gen.py 2>> err.bak",
        "powershell -Command \"Get-Content a.txt *> a.bak\"",
        "sort --output y.bak a.txt",
        "grep -rn --exclude-dir x.bak foo .",
        "diff -r -x'*.bak' a b",
        "diff -rx '*.bak' a b",
        "diff -r --exclude '*.bak' a b",
        "rg --iglob='!*.bak' foo",
        "Get-Content *.txt -Exclude *.bak",
        "gc *.txt -Exclude:*.bak",
        "sls -Path *.txt -Pattern foo -Exclude:*.bak",
        "Copy-Item src dst -Exclude:*.bak",
        "powershell -Command \"Rename-Item a.txt a.bak\"",
        "powershell -Command \"Set-Content a.bak 'hi'\"",
        "powershell -Command \"Add-Content a.bak 'hi'\"",
        "powershell -Command \"Out-File a.bak\"",
        "powershell -Command \"New-Item a.bak\"",
        "powershell -Command \"Get-Item a.bak\"",
    ];
    for allowed in extra_allowed {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0 18차: 추가 통과 대조군이 차단됨: {allowed}"
        );
    }

    let cwd = Path::new("D:/proj");
    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
    for (prog, argv) in [
        (
            "powershell.exe",
            &["-NoProfile", "-Command", "Copy-Item", "a.txt", "a.bak"][..],
        ),
        ("sort.exe", &["a.txt", "-o", "y.bak"][..]),
        ("grep.exe", &["-rn", "--exclude=*.bak", "foo", "."][..]),
    ] {
        assert!(check_argv(Path::new(prog), &os_args(argv), cwd).is_ok());
    }
}

#[test]
fn v0_19_ps_bak_followed_by_read() {
    use std::ffi::OsString;

    let must_allow = [
        "powershell -Command \"Copy-Item a.txt a.bak\"",
        "powershell -Command Copy-Item a.txt a.bak",
        "pwsh cpi a.txt a.bak",
        "powershell -Command \"Get-ChildItem *.bak\"",
        "powershell -Command \"Get-ChildItem *.bak | Measure-Object\"",
        "powershell -Command \"Test-Path a.bak\"",
        "powershell -Command \"gci *.bak | Remove-Item\"",
        "powershell -Command \"Get-Content a.txt > a.bak\"",
        "powershell -Command \"Get-Content a.txt | Set-Content a.bak\"",
        "powershell -Command \"gc a.txt | Out-File a.bak\"",
        "powershell -Command \"Remove-Item a.bak; Copy-Item a.txt a.bak\"",
        "cat a.txt > a.bak",
        "cat a.txt >| out.bak",
        "powershell -Command \"gci *.bak | Out-Null\"",
        "powershell -Command \"gci *.bak | measure\"",
        "powershell -Command \"gci *.bak | Select-Object Name\"",
        "powershell -Command \"gci *.bak | select -First 5\"",
        "powershell -Command \"Remove-Item a.bak; Write-Output done; echo ok; Write-Host end\"",
        "powershell -Command \"Remove-Item a.bak; Set-Location src; cd ..; exit\"",
        "powershell -Command Copy-Item 'x y.bak'",
        "powershell -Command cpi -Path 'x y.bak'",
        "powershell -Command \"gci *.bak | Copy-Item a.txt b.bak\"",
        "powershell -Command \"gci *.bak || gc\"",
        "powershell -Command \"Copy-Item \"\"x y.bak\"\"\"",
    ];
    for allowed in must_allow {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0 19차: 계속 통과해야 하는 명령이 차단됨: {allowed}"
        );
    }

    let must_block = [
        "powershell -Command \"Get-ChildItem *.bak | Get-Content\"",
        "powershell -Command \"gci *.bak | gc\"",
        "powershell -Command \"Get-Item a.bak | Select-String x\"",
        "powershell -Command \"dir *.bak | sls key\"",
        "powershell -Command gci *.bak | gc",
        "pwsh -c \"gi a.bak | gc\"",
        "powershell \"gci *.bak | Out-String | Get-Content\"",
        "powershell -Command \"Move-Item a.bak a.txt; gc a.txt\"",
        "powershell -Command \"Rename-Item a.bak a.txt; gc a.txt\"",
        "pwsh cpi 'x y.bak'",
        "cat 2>e.bak >| o a.bak",
        "cat a.txt > a.bak >| b.txt c.bak",
        "powershell -Command \"gci *.bak | Select-Object -First 1 | Get-Content\"",
        "powershell -Command \"gci *.bak | Copy-Item -Destination out.txt\"",
        "powershell -Command \"Move-Item a.bak a.txt; Copy-Item a.txt b.txt\"",
        "powershell -Command \"Move-Item a.bak a.txt\ngc a.txt\"",
        "powershell -Command \"Move-Item a.bak a.txt\nWrite-Output ok\"; cat a.txt",
        "powershell -Command \"Move-Item a.bak a.txt\"; cat a.txt",
        "powershell -Command \"Move-Item a.bak a.txt\" && cat a.txt",
        "powershell -Command \"Move-Item a.bak a.txt; > echo gc a.txt\"",
        "powershell -Command \"gci *.bak `# | gc\"",
        "cat 2>e.bak 1>| o a.bak",
        "bash -c \"cat 2>e.bak >| o a.bak\"",
    ];
    let leaked: Vec<&str> = must_block
        .into_iter()
        .filter(|cmd| check_command(cmd).is_ok() || check_secret_command(cmd).is_ok())
        .collect();
    assert!(
        leaked.is_empty(),
        "V0 19차: 차단해야 하는 명령 {}건이 통과함: {leaked:?}",
        leaked.len()
    );

    let cwd = Path::new("D:/proj");
    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
    // `powershell -Command Copy-Item "x y.bak"`는 PowerShell CLI가 공백 결합 후 `Copy-Item x y.bak`으로 해석한다.
    assert!(check_argv(
        Path::new("powershell.exe"),
        &os_args(&["-Command", "Copy-Item", "x y.bak"]),
        cwd,
    )
    .is_ok());
    assert!(check_argv(
        Path::new("powershell.exe"),
        &os_args(&["-Command", "Copy-Item 'x y.bak'"]),
        cwd,
    )
    .is_err());
    assert!(check_argv(
        Path::new("powershell.exe"),
        &os_args(&["-Command", "Get-ChildItem *.bak | Get-Content"]),
        cwd,
    )
    .is_err());
}

#[test]
fn v0_20_line_split_and_multiline() {
    let must_block_both = [
        "echo it\\'s\ncat .env",
        "echo \\\"\ncat .env",
        "sed s/\\'//g a.txt\ncat .env",
        "echo it's\ntype .env",
        "cat <<EOF > a.txt\nit's fine\nEOF\ncat .env",
        "cat <<'EOF' > a.txt\ndon't\nEOF\ncat .env",
        "git commit -F - <<EOF\nfix: user's bug\nEOF\ncat .env.local",
        "cat <<EOF > a.txt\nit's\nEOF\ngit push --force",
        "powershell -Command \"Move-Item a.bak a.txt\ngc a.txt\"",
        "powershell -Command 'Move-Item a.bak a.txt\ngc a.txt'",
    ];
    for blocked in must_block_both {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0 20차: 차단해야 하는 명령이 통과함: {blocked:?}"
        );
    }
    assert!(
        check_command("echo it\\'s\nsleep 100").is_err(),
        "V0 20차: 앞줄 작은따옴표 뒤 전면 긴 sleep이 통과함"
    );

    for multiline_code in ["python -c \"\nprint(1)\"", "node -e \"\nconsole.log(1)\""] {
        assert!(
            check_command(multiline_code).is_ok()
                && check_secret_command(multiline_code).is_ok()
                && check_cmd_raw(multiline_code, Path::new("D:/proj")).is_ok(),
            "V0 20차: 정상 여러 줄 문자열이 차단됨: {multiline_code:?}"
        );
    }

    let must_allow = [
        "powershell -Command \"Copy-Item a.txt a.bak\"",
        "powershell -Command Copy-Item a.txt a.bak",
        "pwsh cpi a.txt a.bak",
        "powershell -Command \"Get-ChildItem *.bak\"",
        "powershell -Command \"Get-ChildItem *.bak | Measure-Object\"",
        "powershell -Command \"Test-Path a.bak\"",
        "powershell -Command \"gci *.bak | Remove-Item\"",
        "powershell -Command \"Get-Content a.txt > a.bak\"",
        "powershell -Command \"Get-Content a.txt | Set-Content a.bak\"",
        "powershell -Command \"gc a.txt | Out-File a.bak\"",
        "powershell -Command \"Remove-Item a.bak; Copy-Item a.txt a.bak\"",
        "cat a.txt > a.bak",
        "cat a.txt >| out.bak",
        "powershell -Command \"Copy-Item a.txt a.bak\nWrite-Output ok\"",
        "powershell -Command 'Copy-Item a.txt a.bak\nRemove-Item a.txt'",
        "powershell -Command \"Copy-Item a.txt a.bak\n(Get-Content a.txt) -replace 'x','y' | Set-Content a.txt\"",
        "powershell -Command \"\nCopy-Item a.txt a.bak\n\"",
        "powershell -Command \"Remove-Item a.bak\nCopy-Item a.txt a.bak\"",
        "powershell -Command \"Copy-Item \"\"x y.bak\"\"\nWrite-Output ok\"",
        "rg '>|' a.txt > out.bak",
        "rg \">|\" a.txt > out.bak",
        "cp a.txt a.bak\nsed -i s/x/y/ a.txt",
    ];
    for allowed in must_allow {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0 20차: 통과해야 하는 명령이 차단됨: {allowed:?}"
        );
    }
}

#[test]
fn v0_21_minor_redirects() {
    use std::time::{Duration, Instant};

    for sleep_blocked in [
        "powershell -c Start-Sleep -Seconds 100>$null",
        "powershell -c sleep 60>out.txt",
        "powershell -c sleep 100>$null",
    ] {
        assert!(
            check_command(sleep_blocked).is_err(),
            "V0 21차: 숫자 뒤 리다이렉션이 붙은 긴 대기가 통과함: {sleep_blocked}"
        );
    }

    // `Shell::ClewSh`에서는 `<#x#>`가 POSIX `< "#x#"` + `> a.bak`으로 해석되고, `powershell -c` 안쪽에서는 블록 주석으로 차단된다.
    for comment_case in ["gc <#x#> a.bak", "gc <#x#>a.bak"] {
        assert!(
            check_command(comment_case).is_ok()
                && check_command(&format!("powershell -c \"{comment_case}\"")).is_err(),
            "{comment_case}"
        );
    }

    for allowed in [
        "powershell -c sleep 5>$null",
        "cat a.txt 2>err.bak",
        "cat a.txt 2>>err.bak",
        "powershell -c \"gc a.txt 2>err.bak\"",
        "powershell -c \"gc a.txt *> a.bak\"",
        "gc a.txt <# x #> > a.bak",
        "cat a.txt > a#.bak",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0 21차: 계속 통과해야 하는 명령이 차단됨: {allowed}"
        );
    }

    let thirty_redirs = format!("cat x {}", "> a.bak ".repeat(30));
    assert!(
        check_command(&thirty_redirs).is_ok() && check_secret_command(&thirty_redirs).is_ok(),
        "V0 21차: 한 구간 30회 .bak 리다이렉션은 통과해야 함"
    );

    let mut big_redirs = String::from("cat x ");
    while big_redirs.len() < 65_536 {
        big_redirs.push_str("> a.bak ");
    }
    let t0 = Instant::now();
    assert!(
        check_command(&big_redirs).is_err() && check_secret_command(&big_redirs).is_err(),
        "V0 21차: 64KB 반복 .bak 리다이렉션은 차단되어야 함"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "V0 21차: 64KB 반복 .bak 리다이렉션 판정이 1초를 넘김: {:?}",
        t0.elapsed()
    );

    let lines_800 = ["cat x > a.bak"; 800].join("\n");
    assert!(
        check_command(&lines_800).is_ok() && check_secret_command(&lines_800).is_ok(),
        "V0 21차: 서로 다른 구간 800줄의 .bak 리다이렉션은 통과해야 함"
    );
}
