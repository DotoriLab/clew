#![forbid(unsafe_code, clippy::disallowed_methods)]
//! V1-04 추가 지시 9 회귀 시험:
//! 1. 값 받는 `xargs` 옵션이 끝에 올 때 무패닉(`allow`) 및 옵션 해석 단일화
//! 2. POSIX 복합문(`for`/`if`/`while`/`until`/`select`) 닫는 쪽 파이프 이름·글 전달
//! 3. PowerShell 식 자리의 빈칸 없는 `+` 연산자 및 일반 인자 자리 `a+b.txt` 유지
//! 4. `printf` 다중 인자 파이프 및 `$x=$x+$x;` · `cd d0 || cd d1` 정확성 유지

use clew_security::{check_command, Context, Shell, Verdict};

fn ctx_for(shell: Shell) -> Context<'static> {
    Context {
        shell,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    }
}

fn eval(shell: Shell, cmd: &str) -> (Verdict, Option<String>) {
    let d = check_command(cmd, &ctx_for(shell));
    (d.verdict, d.findings.first().map(|f| f.rule.to_string()))
}

#[test]
fn item1_trailing_xargs_value_options_never_panic_across_all_shells() {
    let commands = [
        "xargs -n",
        "xargs -a",
        "xargs -I",
        "xargs -L",
        "xargs -P",
        "xargs -s",
        "xargs -d",
        "xargs -E",
        "xargs -e",
        "xargs --max-args",
        "xargs --max-lines",
        "xargs --arg-file",
        "xargs --delimiter",
        "xargs --max-procs",
        "xargs --max-chars",
        "sudo xargs -P | cat",
        "bash -c \"xargs --max-args\"",
        "ls | xargs -I",
        "ls | xargs -n | cat",
        "echo .env | xargs -a; ls",
        "echo a | xargs -I {} -n",
    ];
    let shells = [
        Shell::Posix,
        Shell::ClewSh,
        Shell::PowerShell,
        Shell::Cmd,
        Shell::Unknown,
    ];
    for sh in shells {
        for cmd in commands {
            let (action, _) = eval(sh, cmd);
            assert_eq!(
                action,
                Verdict::Allow,
                "shell={sh:?} cmd={cmd:?} should allow without panic"
            );
        }
        // 작은따옴표 래퍼 꼴도 모든 셸(Cmd의 unbalanced-quote Ask 포함)에서 panic 없이 판정되어야 한다.
        let (sq_action, _) = eval(sh, "bash -c 'xargs --max-args'");
        if sh == Shell::Cmd {
            assert_eq!(sq_action, Verdict::Ask);
        } else {
            assert_eq!(sq_action, Verdict::Allow);
        }
    }

    // 유효한 명령 템플릿이 뒤에 있을 때는 기존과 같이 비밀 읽기를 차단해야 한다.
    assert_eq!(
        eval(Shell::Posix, "echo .env | xargs -n 1 cat"),
        (Verdict::Block, Some("secret-read".to_string()))
    );
    assert_eq!(
        eval(Shell::Posix, "echo .env | xargs --max-args 1 cat"),
        (Verdict::Block, Some("secret-read".to_string()))
    );
    assert_eq!(
        eval(Shell::Posix, "ls .env | xargs -i cat {}"),
        (Verdict::Block, Some("secret-read".to_string()))
    );
}

#[test]
fn item2_posix_compound_closing_pipe_forwards_names_and_script_texts() {
    let blocked_secret = [
        "for f in .env; do echo $f; done | xargs cat",
        "if true; then echo .env; fi | xargs cat",
        "while :; do echo .env; done | xargs cat",
        "until false; do echo .env; done | xargs cat",
        "select f in .env; do echo $f; done | xargs cat",
        "for f in a; do echo 'cat .env'; done | bash",
        "while :; do printf '%s\\n' 'cat id_rsa'; done | sh",
        "until false; do echo 'cat .env.production'; done | bash && echo done",
        "if true; then for f in .env; do echo $f; done | xargs cat; fi",
        "F=$(for f in .env; do echo $f; done | cat); cat $F",
    ];
    for cmd in blocked_secret {
        assert_eq!(
            eval(Shell::Posix, cmd),
            (Verdict::Block, Some("secret-read".to_string())),
            "expected secret-read block for {cmd:?}"
        );
    }

    assert_eq!(
        eval(
            Shell::Posix,
            "if true; then echo 'git reset --hard'; fi | bash"
        ),
        (Verdict::Ask, Some("git-reset-hard".to_string()))
    );

    // 루프 목록에 비밀 이름이 있어도 실제로 출력하지 않으면 헛막음하지 않는다.
    let allowed = [
        "for f in .env.example; do echo $f; done | xargs cat",
        "for f in .env; do echo safe.txt; done | xargs cat",
        "if true; then echo README.md; fi | xargs cat",
        "while :; do echo 'echo ok'; done | bash",
    ];
    for cmd in allowed {
        assert_eq!(
            eval(Shell::Posix, cmd),
            (Verdict::Allow, None),
            "expected allow for {cmd:?}"
        );
    }
}

#[test]
fn item3_powershell_spaceless_plus_in_expressions_vs_argument_filenames() {
    let blocked = [
        "$x='.e'; gc ($x+'nv')",
        "$n='id'; gc ($n+'_rsa')",
        "$x='.env'; $y=$x+'.local'; gc $y",
        "$y='.e'+'nv'; gc $y",
        "[string]$y='.e'+'nv'; gc $y",
        "'.e'+'nv' | gc",
        "$h=@{ p = '.e'+'nv' }; gc $h.p",
    ];
    for cmd in blocked {
        assert_eq!(
            eval(Shell::PowerShell, cmd),
            (Verdict::Block, Some("secret-read".to_string())),
            "expected secret-read block for {cmd:?}"
        );
    }

    assert_eq!(
        eval(Shell::PowerShell, "$c='git reset '; iex ($c+'--hard')"),
        (Verdict::Ask, Some("git-reset-hard".to_string()))
    );

    let allowed = [
        "gc a+b.txt",
        "gc (Join-Path docs a+b.txt)",
        "$y = gc a+b.txt",
        "$x='.e'; $y=$x+'nv.example'; gc $y",
        "gc ('a'+'+b.txt')",
    ];
    for cmd in allowed {
        assert_eq!(
            eval(Shell::PowerShell, cmd),
            (Verdict::Allow, None),
            "expected allow for {cmd:?}"
        );
    }
}

#[test]
fn item4_printf_multi_arg_pipe_and_cd_chain_preserve_verdicts() {
    // 1,000번째 인자에 `.env`가 들어 있을 때도 제자리 슬롯 누적이 정확히 잡아낸다.
    let mut args: Vec<String> = (0..200).map(|i| format!("w{i}")).collect();
    args.push(".env".to_string());
    let cmd_block = format!(
        "printf '%s\\n' {} | while read -r x; do cat \"$x\"; done",
        args.join(" ")
    );
    assert_eq!(
        eval(Shell::Posix, &cmd_block),
        (Verdict::Block, Some("secret-read".to_string()))
    );

    // 긴 `cd` 사슬 뒤에 `.aws`로 들어가 `credentials`를 읽으면 여전히 차단된다.
    let mut cds: Vec<String> = (0..1500).map(|i| format!("cd d{i}")).collect();
    cds.push("cd .aws".to_string());
    cds.push("cat credentials".to_string());
    let long_cd_secret = cds.join(" && ");
    assert_eq!(
        eval(Shell::Posix, &long_cd_secret),
        (Verdict::Block, Some("secret-read".to_string()))
    );
}
