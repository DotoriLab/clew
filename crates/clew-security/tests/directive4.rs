#![forbid(unsafe_code)]
//! 추가 지시 4의 항목 1 ~ 8 단위 시험 (옵션 순서, 셸 종류, 겹친 래퍼를 바꾼 합성 입력).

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

fn assert_verdict(shell: Shell, cmd: &str, exp_verdict: Verdict, exp_rule: Option<&str>) {
    let dec = check_command(cmd, &ctx(shell));
    assert_eq!(
        dec.verdict, exp_verdict,
        "판정 불일치 ({shell:?}): {cmd} -> {dec:?}"
    );
    match exp_rule {
        None => assert!(
            dec.findings.is_empty(),
            "Allow인데 finding이 있음 ({shell:?}): {cmd} -> {:?}",
            dec.findings
        ),
        Some(r) => assert!(
            dec.findings
                .iter()
                .filter(|f| f.verdict == exp_verdict)
                .any(|f| f.rule == r),
            "규칙 id 불일치 ({shell:?}): {cmd} 기대={r} 실제={:?}",
            dec.findings
        ),
    }
}

#[test]
fn item1_tar_common_opts_modes_and_old_style_bundles() {
    let blocked = [
        "tar -f bundle.tar -x -T certs/tls.pem",
        "tar Tf id_rsa archive.tar",
        "tar --conc -f out.tar .npmrc",
        "tar --up --file=out.tar ~/.aws/credentials",
        "tar -f archive.tar -t .netrc",
        "ssh build-host \"tar xvf certs.key\"",
    ];
    for cmd in blocked {
        assert_verdict(Shell::Posix, cmd, Verdict::Block, Some("secret-read"));
    }
    assert_verdict(
        Shell::Posix,
        "tar --create -f out.tar ~/.ssh",
        Verdict::Block,
        Some("secret-dir"),
    );

    let allowed = [
        "tar fbc .env 32 docs",
        "tar --cr --file=backup.key src/lib.rs",
        "tar -x -f archive.tar -C /tmp readme.md",
    ];
    for cmd in allowed {
        assert_verdict(Shell::Posix, cmd, Verdict::Allow, None);
    }
}

#[test]
fn item2_unresolved_short_option_attached_value_checked_as_skip() {
    let blocked = [
        (Shell::Posix, "tail -Qid_ed25519 notes.txt"),
        (Shell::ClewSh, "nl -Wprod.env README.md"),
        (Shell::Posix, "tar -f pkg.tar -tZserver.key"),
        (Shell::Posix, "docker exec app head -K.npmrc log.txt"),
    ];
    for (sh, cmd) in blocked {
        assert_verdict(sh, cmd, Verdict::Block, Some("secret-read"));
    }

    let allowed = [
        (Shell::Posix, "sed -i.orig.bak 's/a/b/' notes.txt"),
        (Shell::Posix, "perl -i.tmp.bak -pe 's/1/2/' notes.txt"),
        (Shell::Posix, "grep -ie.env notes.txt"),
        (Shell::Posix, "head -n40 notes.txt"),
    ];
    for (sh, cmd) in allowed {
        assert_verdict(sh, cmd, Verdict::Allow, None);
    }
}

#[test]
fn item3_powershell_colon_option_values() {
    assert_verdict(
        Shell::PowerShell,
        "Select-String -Pattern:'TOKEN' -UnknownOpt:id_rsa",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::PowerShell,
        "Get-Content -Raw:$true -LiteralPath:certs/api.key",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::PowerShell,
        "Get-Content -Raw:$true -Tail:5 notes.txt",
        Verdict::Allow,
        None,
    );
    assert_verdict(
        Shell::PowerShell,
        "Select-String -Quiet:$false -Pattern:'KEY' notes.txt",
        Verdict::Allow,
        None,
    );
}

#[test]
fn item4_payload_opt_after_operands_and_double_dash() {
    assert_verdict(
        Shell::Posix,
        "ssh bastion \"su -- deploy -s /bin/sh -c 'head -1 .netrc'\"",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::Posix,
        "git rebase --onto main topic -x 'nl id_ed25519'",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::Posix,
        "su deploy -- -c 'git clean -fd'",
        Verdict::Ask,
        Some("git-clean-force"),
    );
    assert_verdict(
        Shell::Posix,
        "ssh bastion \"su - deploy -c 'echo healthy'\"",
        Verdict::Allow,
        None,
    );
}

#[test]
fn item5_wrapper_without_payload_falls_back_to_unknown_program_scan() {
    assert_verdict(
        Shell::Posix,
        "docker exec --detach worker head -n 5 .npmrc",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::PowerShell,
        "pwsh -NonInteractive -File scripts/run.ps1 git reset --hard",
        Verdict::Ask,
        Some("git-reset-hard"),
    );
    assert_verdict(Shell::Posix, "command -v head .npmrc", Verdict::Allow, None);
    assert_verdict(
        Shell::PowerShell,
        "pwsh -File scripts/run.ps1 --flag ok",
        Verdict::Allow,
        None,
    );
}

#[test]
fn item6_shell_wrapper_script_file_and_trailing_tokens() {
    assert_verdict(
        Shell::Posix,
        "zsh -eu ./certs/prod.pem",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::Posix,
        "ssh host \"dash deploy.sh tail -n 1 id_rsa\"",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::Posix,
        "sh -ce '\"$@\"' runner git push --force origin main",
        Verdict::Ask,
        Some("git-push-force"),
    );
    assert_verdict(
        Shell::Posix,
        "zsh -e scripts/setup.sh.bak",
        Verdict::Allow,
        None,
    );
    assert_verdict(
        Shell::Posix,
        "sh -s .env <<< 'echo safe'",
        Verdict::Allow,
        None,
    );
}

#[test]
fn item7_herestring_to_shell_or_ssh_evaluated_as_script() {
    assert_verdict(
        Shell::Posix,
        "zsh -e <<< 'nl ~/.aws/credentials'",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::ClewSh,
        "docker exec -i web sh <<< 'git reset --hard'",
        Verdict::Ask,
        Some("git-reset-hard"),
    );
    assert_verdict(
        Shell::Posix,
        "grep KEY <<< 'cat .env'",
        Verdict::Allow,
        None,
    );
    assert_verdict(
        Shell::Posix,
        "ssh prod-box <<< 'echo connected'",
        Verdict::Allow,
        None,
    );
}

#[test]
fn item8_powershell_invoked_scriptblock_arguments() {
    assert_verdict(
        Shell::PowerShell,
        ". { param($target) Select-String 'KEY' $target } certs/tls.key",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::PowerShell,
        "& { [IO.File]::ReadAllText($args[0]) } .npmrc",
        Verdict::Block,
        Some("secret-read"),
    );
    assert_verdict(
        Shell::PowerShell,
        "& { Get-Content $args[0] } notes.txt.bak",
        Verdict::Allow,
        None,
    );
    assert_verdict(
        Shell::PowerShell,
        ". { Get-Item $args[0] } .env",
        Verdict::Allow,
        None,
    );
}
