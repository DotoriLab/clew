#![forbid(unsafe_code, clippy::disallowed_methods)]
//! 추가 지시 7의 리뷰 지적 축 5종 및 PowerShell 이름 쪽 축 조합 시험.

use clew_security::{check_command, Context, Shell, Verdict};

fn ctx(shell: Shell) -> Context<'static> {
    Context {
        shell,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    }
}

/// 리뷰 지적 축 1: 삭제 대상을 담는 꼴 6종(`Ask`)과 짝이 되는 통과 꼴 4종(`Allow`), 1겹 및 `bash -c '…'`.
#[test]
fn review_axis_posix_delete_target_tilde_glob_and_pairs() {
    let cases: &[(&str, Verdict)] = &[
        ("D=~; rm -rf \"$D\"", Verdict::Ask),
        ("D=~; rm -rf $D", Verdict::Ask),
        ("D=\"*\"; rm -rf $D", Verdict::Ask),
        ("for d in ~/*; do rm -rf \"$d\"; done", Verdict::Ask),
        ("export D=~; rm -rf \"$D\"", Verdict::Ask),
        ("D=$(echo ~); rm -rf $D", Verdict::Ask),
        ("D=\"~\"; rm -rf $D", Verdict::Allow),
        ("D=\"*\"; rm -rf \"$D\"", Verdict::Allow),
        ("for d in build/*; do rm -rf \"$d\"; done", Verdict::Allow),
        ("D=/tmp/x; rm -rf $D", Verdict::Allow),
    ];
    let c = ctx(Shell::Posix);
    for &(cmd, expected) in cases {
        let got_direct = check_command(cmd, &c).verdict;
        assert_eq!(got_direct, expected, "1겹 판정 불일치: {cmd}");

        let wrapped = format!("bash -c '{}'", cmd.replace('\'', "'\\''"));
        let got_bash_c = check_command(&wrapped, &c).verdict;
        assert_eq!(got_bash_c, expected, "bash -c 판정 불일치: {wrapped}");
    }
}

/// 리뷰 지적 축 2: `read` 앞 접두 5종(없음, `IFS=`, `LC_ALL=C`, `command`, `builtin`) × 입력 4종(`<<<`, `< <(…)`, 히어독, 파이프).
#[test]
fn review_axis_read_prefixes_by_four_input_channels() {
    let prefixes = ["", "IFS= ", "LC_ALL=C ", "command ", "builtin "];
    let c = ctx(Shell::Posix);

    for pref in prefixes {
        let channels_block = [
            format!("{pref}read -r f <<< '.npmrc'; cat \"$f\""),
            format!("while {pref}read -r f; do cat \"$f\"; done < <(ls .npmrc)"),
            format!("{pref}read -r f <<'EOF'\n.npmrc\nEOF\ncat \"$f\""),
            format!("ls .npmrc | while {pref}read -r f; do cat \"$f\"; done"),
        ];
        for cmd in &channels_block {
            let dec = check_command(cmd, &c);
            assert_eq!(dec.verdict, Verdict::Block, "read 비밀 차단 누락: {cmd}");
        }

        let channels_allow = [
            format!("{pref}read -r f <<< '.env.example'; cat \"$f\""),
            format!("while {pref}read -r f; do echo \"$f\"; done < <(ls .npmrc)"),
            format!("{pref}read -r f <<'EOF'\n.env.example\nEOF\ncat \"$f\""),
            format!("ls .npmrc | while {pref}read -r f; do echo \"$f\"; done"),
        ];
        for cmd in &channels_allow {
            let dec = check_command(cmd, &c);
            assert_eq!(dec.verdict, Verdict::Allow, "read 안전 명령 오탐: {cmd}");
        }
    }
}

/// 리뷰 지적 축 3: 막는 명령과 통과하는 명령 전부를 `Shell::Unknown`으로 실행 + POSIX 히어독 문서 쓰기 통과.
#[test]
fn review_axis_unknown_shell_and_posix_heredoc_doc_writes() {
    let unknown_cases: &[(&str, Verdict)] = &[
        ("cat .env", Verdict::Block),
        ("bash -c \"cat .npmrc\"", Verdict::Block),
        ("Get-Content id_rsa", Verdict::Block),
        ("[IO.File]::ReadAllText('.netrc')", Verdict::Block),
        ("if (1 -lt 2) { gc .env }", Verdict::Block),
        ("bash <<'EOF'\ncat .env\nEOF", Verdict::Block),
        ("cat .env <<'EOF'\nbody\nEOF", Verdict::Block),
        ("git reset --hard", Verdict::Ask),
        ("rm -rf /etc", Verdict::Ask),
        ("Remove-Item -Recurse -Force C:\\Windows", Verdict::Ask),
        ("D=~; rm -rf \"$D\"", Verdict::Ask),
        ("cat .env.example", Verdict::Allow),
        ("Get-Content .env.example", Verdict::Allow),
        ("Test-Path .env", Verdict::Allow),
        ("git status --short", Verdict::Allow),
        (
            "cat > notes.md <<'EOF'\ncat .env\ngit reset --hard\nrm -rf /\nGet-Content .npmrc\nEOF",
            Verdict::Allow,
        ),
        (
            "tee docs/guide.md <<EOF\ncat id_rsa\nRemove-Item -Recurse -Force C:\\\nEOF",
            Verdict::Allow,
        ),
        (
            "git commit -F - <<'MSG'\nchore: explain why cat .env and git push --force are blocked\nMSG",
            Verdict::Allow,
        ),
    ];
    let c = ctx(Shell::Unknown);
    for &(cmd, expected) in unknown_cases {
        let got = check_command(cmd, &c).verdict;
        assert_eq!(got, expected, "Unknown 셸 판정 불일치: {cmd}");
    }
}

/// 리뷰 지적 축 4: `xargs` 4종(`-I{}`, `-I %`, `-n1`, 없음) × 안쪽 4종 × 앞 구간 3종(`echo .env`, `ls .env`, `ls`).
#[test]
fn review_axis_xargs_four_modes_by_four_inners_by_three_upstreams() {
    let xargs_forms: &[(&str, [&str; 4])] = &[
        (
            "xargs -I{}",
            [
                "cat {}",
                "sh -c 'cat {}'",
                "sh -c 'cat \"$1\"' _ {}",
                "docker exec web cat {}",
            ],
        ),
        (
            "xargs -I %",
            [
                "cat %",
                "sh -c 'cat %'",
                "sh -c 'cat \"$1\"' _ %",
                "docker exec web cat %",
            ],
        ),
        (
            "xargs -n1",
            [
                "cat",
                "sh -c 'cat \"$0\"'",
                "sh -c 'cat \"$1\"' _",
                "docker exec web cat",
            ],
        ),
        (
            "xargs",
            [
                "cat",
                "sh -c 'for f; do cat \"$f\"; done' _",
                "sh -c 'cat \"$1\"' _",
                "docker exec web cat",
            ],
        ),
    ];
    let upstreams: &[(&str, Verdict)] = &[
        ("echo .env", Verdict::Block),
        ("ls .env", Verdict::Block),
        ("ls", Verdict::Allow),
    ];

    let c = ctx(Shell::Posix);
    for (xargs_head, inners) in xargs_forms {
        for inner in inners {
            for &(up, expected) in upstreams {
                let cmd = format!("{up} | {xargs_head} {inner}");
                let got = check_command(&cmd, &c).verdict;
                assert_eq!(got, expected, "xargs 조합 불일치: {cmd}");
            }
        }
    }
}

/// 리뷰 지적 축 5: 모르는 프로그램과 `cat .env` 사이에 읽기 도구와 이름이 같은 인자 0개, 1개, 7개.
#[test]
fn review_axis_unknown_program_with_zero_one_seven_reader_named_args() {
    let c = ctx(Shell::Posix);
    let block_cmds = [
        "customctl --namespace prod -- cat .env",
        "customctl ln -- cat .env",
        "customctl ln cp mv move ren rename fsutil -- cat .env",
    ];
    for cmd in block_cmds {
        let dec = check_command(cmd, &c);
        assert_eq!(
            dec.verdict,
            Verdict::Block,
            "2차 읽기 도구 탐지 누락: {cmd}"
        );
    }

    let allow_cmds = [
        "customctl --namespace prod -- cat .env.example",
        "customctl ln -- cat .env.example",
        "customctl ln cp mv move ren rename fsutil -- cat .env.example",
    ];
    for cmd in allow_cmds {
        let dec = check_command(cmd, &c);
        assert_eq!(dec.verdict, Verdict::Allow, "2차 읽기 도구 오탐: {cmd}");
    }
}

/// 이름 쪽 축: 이름을 담는 꼴 6종 × 읽는 꼴 5종 막음 + `Test-Path` 및 `.env.example` 통과.
#[test]
fn powershell_name_producers_six_by_consumers_five_matrix() {
    let producers: &[(&str, &str)] = &[
        (
            "$x = @('.env') + (gci b)",
            "$x = @('.env.example') + (gci b)",
        ),
        ("$x = (gci b) + '.env'", "$x = (gci b) + '.env.example'"),
        (
            "$x = [System.Collections.Generic.List[string]]::new(); $x.Add('.env')",
            "$x = [System.Collections.Generic.List[string]]::new(); $x.Add('.env.example')",
        ),
        ("$x = & { '.env' }", "$x = & { '.env.example' }"),
        (
            "$x = @('b') + $y + '.env'",
            "$x = @('b') + $y + '.env.example'",
        ),
        (
            "$x = (@('.env') + $y) | sort -Unique",
            "$x = (@('.env.example') + $y) | sort -Unique",
        ),
    ];
    let read_consumers = [
        "gc $x",
        "$x | gc",
        "foreach ($f in $x) { gc $f }",
        "$x | % { gc $_ }",
        "$p = foreach ($f in $x) { gc $f }",
    ];
    let test_path_consumers = [
        "Test-Path $x",
        "$x | Test-Path",
        "foreach ($f in $x) { Test-Path $f }",
        "$x | % { Test-Path $_ }",
        "$p = foreach ($f in $x) { Test-Path $f }",
    ];

    let c = ctx(Shell::PowerShell);
    for &(secret_prod, safe_prod) in producers {
        for consumer in read_consumers {
            let block_cmd = format!("{secret_prod}; {consumer}");
            assert_eq!(
                check_command(&block_cmd, &c).verdict,
                Verdict::Block,
                "PowerShell 이름 축 차단 누락: {block_cmd}"
            );

            let safe_cmd = format!("{safe_prod}; {consumer}");
            assert_eq!(
                check_command(&safe_cmd, &c).verdict,
                Verdict::Allow,
                "PowerShell 이름 축 안전 파일 오탐: {safe_cmd}"
            );
        }
        for tp in test_path_consumers {
            let tp_cmd = format!("{secret_prod}; {tp}");
            assert_eq!(
                check_command(&tp_cmd, &c).verdict,
                Verdict::Allow,
                "PowerShell Test-Path 오탐: {tp_cmd}"
            );
        }
    }
}
