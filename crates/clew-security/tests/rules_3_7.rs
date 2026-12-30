#![forbid(unsafe_code)]
//! 명세 3.6 · 3.7절의 모든 문법 · 상태 · 래퍼 · 대상 · 비밀 규칙 1:1 검증 시험.

use clew_security::{
    check_argv, check_command, check_input, policy, scan_secrets, secret_path, Context, Shell,
    ValueHit, ValueKind, Verdict, WalkRequest,
};

fn ctx_for(shell: Shell) -> Context<'static> {
    Context {
        shell,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    }
}

#[test]
fn rule_3_7_size_limit_64kb() {
    let ctx = ctx_for(Shell::Posix);
    let ok_cmd = format!("echo {}", "a".repeat(65_536 - 5));
    assert_eq!(check_command(&ok_cmd, &ctx).verdict, Verdict::Allow);

    let over_cmd = format!("echo {}", "a".repeat(65_536 - 4));
    let dec = check_command(&over_cmd, &ctx);
    assert_eq!(dec.verdict, Verdict::Block);
    assert_eq!(dec.findings[0].rule, "too-large");
}

#[test]
fn rule_3_7_shell_clewsh_backslash_and_odd_backtick() {
    let ctx = ctx_for(Shell::ClewSh);
    assert_eq!(
        check_command("cat D:\\w\\proj\\README.md", &ctx).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("rg \"odd ` backtick\" src", &ctx).verdict,
        Verdict::Allow
    );
    let blocked = check_command("cat D:\\w\\proj\\.env", &ctx);
    assert_eq!(blocked.verdict, Verdict::Block);
    assert_eq!(blocked.findings[0].rule, "secret-read");
}

#[test]
fn rule_3_7_shell_unknown_dual_eval() {
    let ctx = ctx_for(Shell::Unknown);
    // PowerShell 백틱 이스케이프 때문에 POSIX만 따옴표 불균형이면 PowerShell 결과를 따른다.
    assert_eq!(
        check_command("Write-Output \"hello `\" world\"", &ctx).verdict,
        Verdict::Allow
    );
    // 둘 다 해석되면 더 높은 판정을 따른다.
    let dec = check_command("gc .env", &ctx);
    assert_eq!(dec.verdict, Verdict::Block);
    // 둘 다 따옴표가 깨지면 ask(unbalanced-quote).
    let unbal = check_command("echo 'unclosed", &ctx);
    assert_eq!(unbal.verdict, Verdict::Ask);
    assert_eq!(unbal.findings[0].rule, "unbalanced-quote");
}

#[test]
fn rule_3_7_lex_posix_heredoc() {
    let ctx = ctx_for(Shell::Posix);
    assert_eq!(
        check_command("cat <<'EOF'\nrm -rf /\ncat .env\nEOF", &ctx).verdict,
        Verdict::Allow
    );
    // 따옴표 없는 구분자에서는 본문의 $(...)만 판정한다.
    let subst_hd = check_command("cat <<EOF\nhello $(cat .env)\nEOF", &ctx);
    assert_eq!(subst_hd.verdict, Verdict::Block);
    // 받는 프로그램이 셸이면 본문 전체를 스크립트로 판정한다.
    let sh_hd = check_command("bash <<'EOF'\ngit reset --hard\nEOF", &ctx);
    assert_eq!(sh_hd.verdict, Verdict::Ask);
    assert_eq!(sh_hd.findings[0].rule, "git-reset-hard");
}

#[test]
fn rule_3_7_lex_ansi_c_and_line_continuation() {
    let ctx = ctx_for(Shell::Posix);
    let ansi = check_command("cat $'\\x2e\\x65\\x6e\\x76'", &ctx);
    assert_eq!(ansi.verdict, Verdict::Block);
    let cont = check_command("git \\\nreset \\\n--hard", &ctx);
    assert_eq!(cont.verdict, Verdict::Ask);
    assert_eq!(cont.findings[0].rule, "git-reset-hard");
}

#[test]
fn rule_3_7_lex_comments() {
    assert_eq!(
        check_command("echo ok # rm -rf / && cat .env", &ctx_for(Shell::Posix)).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command(
            "<# cat .env #> Write-Output ok",
            &ctx_for(Shell::PowerShell)
        )
        .verdict,
        Verdict::Allow
    );
}

#[test]
fn rule_3_7_lex_powershell_constructs() {
    let ctx = ctx_for(Shell::PowerShell);
    assert_eq!(
        check_command("$s = @'\ncat .env\n'@", &ctx).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("gc README.md,.env", &ctx).verdict,
        Verdict::Block
    );
    // 파이프 입력이 블록 안의 Remove-Item으로 전달되면 dynamic(warn)으로 분류된다.
    let piped = check_command("gci target | % { Remove-Item -Recurse -Force }", &ctx);
    assert_eq!(piped.verdict, Verdict::Warn);
    assert_eq!(piped.findings[0].rule, "ps-remove-recurse-force");
}

#[test]
fn rule_3_7_lex_cmd_constructs() {
    let ctx = ctx_for(Shell::Cmd);
    assert_eq!(
        check_command("t^y^p^e .e^n^v", &ctx).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("type,a.txt;.env", &ctx).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("set F=.env & type %F%", &ctx).verdict,
        Verdict::Block
    );
    // %VAR:~n%는 dynamic으로 취급 (명세 8.3절 닫지 않는 한계와 일치)
    let sub_rm = check_command("set D=D:\\w\\proj\\sub & rd /s /q %D:~0,4%", &ctx);
    assert_eq!(sub_rm.verdict, Verdict::Warn);
}

#[test]
fn rule_3_7_lex_redirections() {
    let ctx = ctx_for(Shell::Posix);
    assert_eq!(check_command("cat < .env", &ctx).verdict, Verdict::Block);
    assert_eq!(check_command("cat 0<.env", &ctx).verdict, Verdict::Block);
    assert_eq!(
        check_command("echo TEMPLATE > .env", &ctx).verdict,
        Verdict::Allow
    );
    assert_eq!(check_command("cat <<< .env", &ctx).verdict, Verdict::Allow);
}

#[test]
fn rule_3_7_lex_unbalanced_quote_and_max_depth_16() {
    let pos_ctx = ctx_for(Shell::Posix);
    let u = check_command("cat \".env", &pos_ctx);
    assert_eq!(u.verdict, Verdict::Ask);
    assert_eq!(u.findings[0].rule, "unbalanced-quote");

    let cmd_ctx = ctx_for(Shell::Cmd);
    let d16 = format!("{}echo ok", "cmd /c ".repeat(16));
    assert_eq!(check_command(&d16, &cmd_ctx).verdict, Verdict::Allow);
    let d17 = format!("{}echo ok", "cmd /c ".repeat(17));
    let over = check_command(&d17, &cmd_ctx);
    assert_eq!(over.verdict, Verdict::Block);
    assert_eq!(over.findings[0].rule, "too-deep");
}

#[test]
fn rule_3_7_command_substitution() {
    let ctx = ctx_for(Shell::Posix);
    assert_eq!(check_command("echo $(date)", &ctx).verdict, Verdict::Allow);
    assert_eq!(
        check_command("cat $(echo .env)", &ctx).verdict,
        Verdict::Block
    );
    // $(pwd)는 cwd(작업 폴더 자신 -> ask), $(mktemp -d)는 temp 아래(allow)로 푼다.
    assert_eq!(check_command("rm -rf $(pwd)", &ctx).verdict, Verdict::Ask);
    assert_eq!(
        check_command("rm -rf $(mktemp -d)", &ctx).verdict,
        Verdict::Allow
    );
}

#[test]
fn rule_3_7_vars_scope_and_limits() {
    let pos_ctx = ctx_for(Shell::Posix);
    // POSIX 하위 셸 안의 대입은 밖을 바꾸지 않는다.
    assert_eq!(
        check_command("F=.env; (F=a.txt); cat $F", &pos_ctx).verdict,
        Verdict::Block
    );
    // PowerShell 괄호 안의 대입과 cd는 밖에 남는다.
    let ps_ctx = ctx_for(Shell::PowerShell);
    assert_eq!(
        check_command("$f = '.env'; ($f = 'a.txt'); gc $f", &ps_ctx).verdict,
        Verdict::Allow
    );

    // 값 개수 8개 초과: 비밀 이름은 유지해 막고, 삭제 대상에서는 dynamic(warn)으로 본다.
    assert_eq!(
        check_command(
            "for x in a1 a2 a3 a4 a5 a6 a7 a8 .env; do cat \"$x\"; done",
            &pos_ctx
        )
        .verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command(
            "for d in s1 s2 s3 s4 s5 s6 s7 s8 s9; do rm -rf \"$d\"; done",
            &pos_ctx
        )
        .verdict,
        Verdict::Warn
    );

    // 값 크기 4,096바이트 초과 지수 확장 방어 (b=$a$a 반복 시 멈추고 dynamic 처리)
    let bomb =
        "a=0123456789abcdef; b=$a$a$a$a; c=$b$b$b$b; d=$c$c$c$c; e=$d$d$d$d; f=$e$e$e$e; rm -rf $f";
    assert_eq!(check_command(bomb, &pos_ctx).verdict, Verdict::Warn);
}

#[test]
fn rule_3_7_cd_pushd_popd_and_lost_cwd() {
    let aws_ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/h/.aws"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    // cwd를 잃어도 이름 규칙은 last_known_cwd(.aws)로 계속 본다.
    assert_eq!(
        check_command("cd $UNKNOWN; cat credentials", &aws_ctx).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("cd -; cat credentials", &aws_ctx).verdict,
        Verdict::Block
    );
    // 잃은 뒤의 상대 cd는 last_known_cwd에 이어 붙인다 (D:/h -> .aws -> credentials).
    let home_ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/h"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    assert_eq!(
        check_command("cd $UNKNOWN; cd .aws; cat credentials", &home_ctx).verdict,
        Verdict::Block
    );
    // 절대 경로나 풀 수 있는 ~로 옮기면 cwd를 다시 안다.
    assert_eq!(
        check_command("cd $UNKNOWN; cd ~; cat credentials", &aws_ctx).verdict,
        Verdict::Allow
    );
    // 삭제 대상은 cwd 상실로 보고 walks는 비운다.
    let lost_walk = check_command("cd $UNKNOWN; grep -r FAKE .", &ctx_for(Shell::Posix));
    assert_eq!(lost_walk.verdict, Verdict::Allow);
    assert!(lost_walk.walks.is_empty());
    assert_eq!(
        check_command("cd $UNKNOWN && rm -rf *", &ctx_for(Shell::Posix)).verdict,
        Verdict::Ask
    );
}

#[test]
fn rule_3_7_keywords_prefixes_and_multi_wrappers() {
    let pos_ctx = ctx_for(Shell::Posix);
    assert_eq!(
        check_command("echo then rm -rf /", &pos_ctx).verdict,
        Verdict::Allow
    );
    assert_eq!(
        check_command("if true; then git reset --hard; fi", &pos_ctx).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("env -S 'cat .env'", &pos_ctx).verdict,
        Verdict::Block
    );
    assert_eq!(
        check_command("ssh prod 'rm -rf build'", &pos_ctx).verdict,
        Verdict::Warn
    );
    assert_eq!(
        check_command("powershell -EncodedCommand ZQBjAGgAbwAgAG8AawA=", &pos_ctx).verdict,
        Verdict::Ask
    );
    assert_eq!(
        check_command("start \"Title\" cmd /c \"type .env\"", &ctx_for(Shell::Cmd)).verdict,
        Verdict::Block
    );
}

#[test]
fn rule_3_6_public_api_and_walks() {
    assert!(!policy().safety.destructive.is_empty());
    assert_eq!(secret_path("conf/server.key"), Some("secret-read"));
    assert_eq!(secret_path("README.md"), None);

    let ctx = ctx_for(Shell::Posix);
    let argv_dec = check_argv(&["wc", "-l", "src/*"], &ctx);
    assert_eq!(argv_dec.verdict, Verdict::Allow);
    assert_eq!(
        argv_dec.walks,
        vec![WalkRequest {
            dir: "D:/w/proj/src".to_string(),
            recursive: false,
            include: vec!["*".to_string()],
            exclude: Vec::new(),
        }]
    );

    let repl = check_input("p = '.env'\nopen('.env').read()", &ctx);
    assert_eq!(repl.verdict, Verdict::Block);
    assert_eq!(repl.findings[0].rule, "secret-code");

    let hits = scan_secrets("user_line custom_owner_id", &["custom_owner_id"]);
    assert_eq!(
        hits,
        vec![ValueHit {
            line: 1,
            kind: ValueKind::Username,
        }]
    );
}
