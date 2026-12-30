#![forbid(unsafe_code, clippy::disallowed_methods)]
//! 추가 지시 7의 항목 1 ~ 13번 개별 막음·통과 검증 (말뭉치와 다른 독립 변형 명령).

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

/// 1번: `cmd /c` 뒤의 인자 따옴표 복원 및 타 래퍼(`ssh`, `eval`, `powershell -Command`) 비적용 확인.
#[test]
fn item01_cmd_c_quote_preservation_across_three_shells() {
    let px = ctx(Shell::Posix);
    assert_eq!(
        check_command("cmd //c sh -c \"head -n 3 .npmrc\"", &px).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("cmd //s //c \"sh -c \\\"git clean -fd\\\"\"", &px).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("cmd //c git commit -m \"feat: a & type .npmrc\"", &px).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("ssh box sh -c \"head .npmrc\"", &px).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("eval sh -c \"head .npmrc\"", &px).verdict,
        Verdict::Allow
    );

    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command("cmd /c start /b sh -c \"cat id_ed25519\"", &ps).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("cmd /c echo \"note & type id_ed25519\"", &ps).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("powershell -Command sh -c \"cat id_ed25519\"", &ps).verdict,
        Verdict::Allow
    );

    let cm = ctx(Shell::Cmd);
    assert_eq!(
        check_command("cmd /s /c \"sh -c \"type .netrc\"\"", &cm).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("cmd /c \"echo left\" \"& type .git-credentials\"", &cm).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "cmd /c \"\"C:\\Program Files\\Git\\cmd\\git.exe\" \"status\"\"",
            &cm
        )
        .verdict,
        Verdict::Allow
    );
}

/// 2번: 대입(`=`, `+=`, `[형식]`, 해시 표 값) 오른쪽에 온 `foreach` · `switch` 문.
#[test]
fn item02_ps_statement_on_assignment_rhs() {
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command(
            "$rows = foreach ($item in 'README.md','.npmrc') { Get-Content $item }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$acc += foreach ($k in 'id_ed25519') { Select-String PRIVATE $k }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "[string[]]$buf = switch ('.netrc') { default { Get-Content $_ } }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$map = @{ data = foreach ($n in '.git-credentials') { gc $n } }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$map = @{ data = foreach ($n in '.git-credentials') { Test-Path $n } }",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
}

/// 3번: `foreach ($f in <목록>)`에서 새 변수를 묶기 전에 `<목록>`을 옛 변수 값으로 먼저 판정.
#[test]
fn item03_ps_foreach_evaluates_list_before_rebinding_loop_var() {
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command(
            "$target = '.npmrc'; foreach ($target in (Get-Content $target)) { $target }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$target = '.npmrc'; foreach ($target in 'a.txt','b.txt') { Get-Content $target }",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
}

/// 4번: 배열 `+`와 `*`, `.Add`, `.AddRange`, `& { … }` 블록 출력 바인딩.
#[test]
fn item04_ps_array_plus_multiply_add_and_invoked_block() {
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command(
            "$arr = @('id_ed25519') * 2 + (Get-ChildItem logs); Get-Content $arr",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$lst = [System.Collections.ArrayList]::new(); $lst.AddRange(@('a.txt','.netrc')); $lst | gc",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$arr = @('.env.example') * 3 + (Get-ChildItem logs); Get-Content $arr",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
}

/// 5번: PowerShell 식의 글(`-replace`, `.Trim()`, `+`, `-join`) 실행 및 비명령 자리 통과.
#[test]
fn item05_ps_expression_text_flow_and_non_command_sinks() {
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command(
            "$body = @'\ncd /tmp\nhead -n 1 .npmrc\n'@\n($body -replace \"`r\",'') | wsl sh",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$body = @'\ngit clean -fd\n'@\nssh srv ($body.Trim() + \"`n\")",
            &ps
        )
        .verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command(
            "$body = @'\ncat .npmrc\ngit reset --hard\n'@\n($body -replace \"`r\",'') | Set-Content out.sh",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command(
            "$msg = @'\ncat .npmrc\n'@\ngit commit -m ($msg -replace \"`r\",'')",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
}

/// 6번: POSIX 변수의 `~` · 글롭 · 빈칸 단어 분할(옵션·인자) 및 따옴표 보존 통과.
#[test]
fn item06_posix_tilde_glob_and_unquoted_word_splitting() {
    let px = ctx(Shell::Posix);
    assert_eq!(
        check_command("TARGET=~/Documents; rm -rf \"$TARGET\"", &px).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("OPTS=\"clean -fd\"; git $OPTS", &px).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("PATHS=\"README.md .netrc\"; head $PATHS", &px).verdict,
        Verdict::Block
    );
    assert_eq!(check_command("rm -rf ~+", &px).verdict, Verdict::Ask);
    assert_eq!(
        check_command("for item in *; do rm -rf \"$item/target\"; done", &px).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("NOTE='review .netrc rules'; git commit -m \"$NOTE\"", &px).verdict,
        Verdict::Allow
    );
}

/// 7번: 앞쪽 대입(`IFS=`, `TZ=`)과 `command`·`builtin` 뒤의 내장 명령(`read`, `printf -v`, `export`, `eval`, `cd`).
#[test]
fn item07_posix_leading_assignments_before_builtins() {
    let px = ctx(Shell::Posix);
    assert_eq!(
        check_command(
            "TZ=UTC builtin printf -v target_f '%s' '.git-credentials'; head \"$target_f\"",
            &px
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("FOO=1 command eval 'head -n 1 .netrc'", &px).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("FOO=1 cd ~/.aws && cat credentials", &px).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("FOO=1 command -v head .netrc", &px).verdict,
        Verdict::Allow
    );
}

/// 8번: `Shell::Unknown`의 `<` 연산자 시 PowerShell 미해석 처리 (PowerShell 지정 시에는 기존 유지).
#[test]
fn item08_unknown_shell_angle_bracket_disambiguates_from_powershell() {
    let unk = ctx(Shell::Unknown);
    assert_eq!(
        check_command("cat > out.txt <<'END'\ngc .npmrc\nEND", &unk).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("sh <<'END'\ncat .npmrc\nEND", &unk).verdict,
        Verdict::Block
    );
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command("Get-Content .npmrc <# 주석 안의 < 기호 #>", &ps).verdict,
        Verdict::Block
    );
}

/// 9번: `cmd`의 `if [/i] [not] "…"=="…" <명령>` 빈 따옴표 피연산자 및 괄호 묶음.
#[test]
fn item09_cmd_if_empty_quoted_comparison_operands() {
    let cm = ctx(Shell::Cmd);
    assert_eq!(
        check_command("if /i \"%~2\"==\"\" type .npmrc", &cm).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("if not \"%1\" == \"\" (git push --force)", &cm).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("if \"%~2\"==\"\" type .env.example", &cm).verdict,
        Verdict::Allow
    );
}

/// 10번: 모르는 프로그램 뒤 8개 읽기 후보 탐색 및 `first_only`(`pr`, `.`) 오탐 방지.
#[test]
fn item10_secondary_reader_up_to_eight_and_first_only_policy() {
    let px = ctx(Shell::Posix);
    assert_eq!(
        check_command("runner a1 ln cp mv move ren rename fsutil head .netrc", &px).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("podman exec app pr .netrc", &px).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("gh pr create --title \"ignore .netrc\" --body ok", &px).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("direnv exec . echo .netrc", &px).verdict,
        Verdict::Allow
    );
}

/// 11번: `xargs`와 `find -exec`의 본문/후보 전체 명령 조립 및 `for f; do`의 `"$@"` 순회.
#[test]
fn item11_xargs_and_find_exec_full_command_and_for_implicit_args() {
    let px = ctx(Shell::Posix);
    assert_eq!(
        check_command("printf '/etc\\n' | xargs -I{} rm -rf {}", &px).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("ls | xargs -I{} rm -rf {}", &px).verdict,
        Verdict::Warn
    );
    assert_eq!(
        check_command(
            "find . -name '.git-credentials' -exec sh -c 'for item; do head \"$item\"; done' _ {} +",
            &px
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "find . -name '*.txt' -exec sh -c 'for item; do head \"$item\"; done' _ {} +",
            &px
        )
        .verdict,
        Verdict::Allow
    );
}

/// 12번: PowerShell 괄호 없는 `foreach` 목록과 `Join-Path` 변수·중첩 첫 인자.
#[test]
fn item12_ps_unparenthesized_foreach_and_nested_join_path() {
    let ps = ctx(Shell::PowerShell);
    assert_eq!(
        check_command(
            "foreach ($p in Get-ChildItem -Recurse | Where-Object Name -eq '.npmrc') { gc $p }",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "foreach ($d in Get-ChildItem logs) { Remove-Item -Recurse -Force $d.FullName }",
            &ps
        )
        .verdict,
        Verdict::Warn
    );
    assert_eq!(
        check_command(
            "$ssh_dir = Join-Path $HOME '.ssh'; Get-Content (Join-Path $ssh_dir 'id_ed25519')",
            &ps
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "$doc_dir = Join-Path $HOME 'docs'; Get-Content (Join-Path $doc_dir 'guide.md')",
            &ps
        )
        .verdict,
        Verdict::Allow
    );
}

/// 13번: 사용자에게 노출되는 `evidence`에 내부 자리표시자(`$__dyn__`, `\x01`)가 남지 않고 `…`로 적힘.
#[test]
fn item13_evidence_replaces_internal_dynamic_markers_with_ellipsis() {
    let px = ctx(Shell::Posix);
    let dec = check_command("ssh box <<EOF\ncd $REMOTE_DIR\ncat $PREFIX.pem\nEOF", &px);
    assert_eq!(dec.verdict, Verdict::Block);
    assert!(!dec.findings.is_empty());
    for m in &dec.findings {
        assert!(
            !m.evidence.contains("$__dyn__") && !m.evidence.contains('\x01'),
            "내부 자리표시자 노출: {:?}",
            m.evidence
        );
        assert!(
            m.evidence.contains('…'),
            "동적 경로 조각이 `…`로 표시되지 않음: {:?}",
            m.evidence
        );
    }

    let safe = check_command(
        "ssh box <<EOF\ncd $REMOTE_DIR\ncat $SUB/.env.example\nEOF",
        &px,
    );
    assert_eq!(safe.verdict, Verdict::Allow);
}
