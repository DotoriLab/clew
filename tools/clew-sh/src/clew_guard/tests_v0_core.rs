use super::*;

#[test]
fn v0_19_bypass_11_cmd_caret_and_attached_payloads_blocked() {
    assert!(check_command("python -c \"x = \\\"it's\\\"\"").is_ok());
    assert!(check_command("cmd /c echo ok").is_ok());
    for blocked in [
        "cmd /c \"t^ype .e^nv\"",
        "cmd /c type .env",
        "cmd /c\"t^ype .env\"",
        "cmd /d/c \"type .env\"",
        "cmd /d/s/c\"type .env\"",
        "cmd /ctype .env",
        "cmd /C type .env",
        "cmd /k\"type .env & exit\"",
        "cmd /k type .env",
        "cmd /c \"type notes.txt",
        "powershell -Command Get-Content .env",
        "pwsh -NoProfile -Command Get-Content id_rsa",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-19: cmd/PowerShell 래퍼 페이로드 변형이 차단되어야 함: {blocked}"
        );
    }
    // VER2-13: 바깥 POSIX가 `a' .env b'`를 공백 든 단일 인자 `"a .env b"`로 묶어 `cmd /c`에 넘긴다.
    assert!(check_command("cmd /c type a' .env b'").is_ok());
}

#[test]
fn v0_20_bypass_12_secret_link_and_junction_blocked() {
    for allowed in [
        "powershell -Command \"New-Item -ItemType File .env.local\"",
        "fsutil file createnew notes.txt 0",
        "ls ~/.aws",
        "ln notes.txt copy.txt",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
    }
    for blocked in [
        "fsutil hardlink create leak.txt .env",
        "ln .env leak.txt",
        "ln -s ~/.ssh/id_rsa leak_key",
        "cmd /c mklink /H leak.txt .env",
        "cmd /c mklink /J leak_aws ~/.aws",
        "cmd /c mklink /J leak_ssh ~/.ssh",
        "cmd /c mklink /J leak_bak ~/.clew/backup",
        "powershell -Command \"New-Item -ItemType HardLink -Path leak.txt -Target .env\"",
        "powershell -Command \"ni -ItemType Junction -Path leak_dir -Target ~/.aws\"",
        "powershell -Command \"New-Item -ItemType SymbolicLink -Path leak_b -Target C:/demo/.clew/backup\"",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-20: 비밀 파일·폴더 링크 및 정션 생성이 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_21_bypass_13_multiline_repl_secret_input_blocked() {
    assert!(check_secret_input("echo \".env\" >> .gitignore\necho ok").is_ok());
    assert!(check_secret_input("ignored = ['.env']\nprint('hello')").is_ok());
    for blocked in [
        "p = '.env'\nprint(open(p).read())\n",
        "target = \"id_rsa\"\ncontent = Path(target).read_text()\n",
    ] {
        assert!(
            check_secret_input(blocked).is_err(),
            "V0-21: 여러 줄로 나눈 REPL 비밀 읽기 입력이 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_04_allows_safe_commands_and_checks_cwd_path_rules() {
    use std::ffi::OsString;
    let cwd = Path::new("D:/proj");
    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
    // 지시서 명시 필수 통과 사례: 배경 세션 sleep, curl --cacert, scp -i, rsync --exclude, rg process.env, python -c "x = \"it's\""
    assert!(check_secret_command("sleep 120").is_ok());
    assert!(check_cmd_raw("timeout /t 120", cwd).is_ok());
    assert!(check_argv(
        Path::new("C:/Windows/System32/curl.exe"),
        &os_args(&["--cacert", "ca.pem", "https://example.invalid"]),
        cwd
    )
    .is_ok());
    assert!(check_argv(
        Path::new("scp.exe"),
        &os_args(&["-i", "deploy.pem", "notes.txt", "host:/tmp/"]),
        cwd
    )
    .is_ok());
    assert!(check_argv(
        Path::new("rsync.exe"),
        &os_args(&["--exclude", ".env", "./", "host:/app/"]),
        cwd
    )
    .is_ok());
    assert!(check_argv(Path::new("rg.exe"), &os_args(&["process.env", "src"]), cwd).is_ok());
    assert!(check_argv(
        Path::new("python.exe"),
        &os_args(&["-c", "x = \"it's\""]),
        cwd
    )
    .is_ok());

    // cwd에 붙인 7장 경로 규칙(.aws/credentials, .clew/backup/**) 차단 확인
    assert!(check_argv(
        Path::new("findstr.exe"),
        &os_args(&["KEY", "credentials"]),
        Path::new("D:/demo/.aws")
    )
    .is_err());
    assert!(check_argv(
        Path::new("cat.cmd"),
        &os_args(&["settings.json"]),
        Path::new("D:/demo/.clew/backup/20261223")
    )
    .is_err());
}

#[test]
fn v0_19_powershell_positional_command_blocked() {
    for allowed in [
        "powershell -NoProfile \"Get-Date\"",
        "powershell -File build.ps1 .env.example",
        "powershell .\\build.ps1",
        "pwsh build.ps1 -e prod",
        "powershell -ep Bypass .\\build.ps1 -e prod",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
    }
    for blocked in [
        "powershell \"Get-Content .env\"",
        "powershell -NoProfile \"gc .env\"",
        "powershell Get-Content .env",
        "powershell -ep Bypass \"gc .env\"",
        "pwsh -NoProfile \"Get-Content id_rsa\"",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-19: PowerShell 암묵적 위치 명령 페이로드가 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_09_timeout_wrapped_destructive_git_blocked() {
    for allowed in [
        "timeout 5 git status",
        "timeout 5 git clean -n",
        "timeout -k 2 --preserve-status 5 git clean -fn",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
        assert!(check_secret_command(allowed).is_ok(), "{allowed}");
    }
    for blocked in [
        "timeout 5 git reset --hard",
        "timeout 5 git clean -f",
        "timeout -k 2 -s TERM 5 git push --force",
        "timeout --kill-after=2 --signal=9 --foreground --preserve-status -v 10s git -C . reset --hard",
    ] {
        let err1 = check_command(blocked).err().unwrap_or_default();
        let err2 = check_secret_command(blocked).err().unwrap_or_default();
        assert!(
            err1.contains("기본 셸 도구") && err2.contains("기본 셸 도구"),
            "V0-09: timeout 뒤의 파괴적 git 명령이 차단되어야 함: {blocked} (err1={err1}, err2={err2})"
        );
    }
}

#[test]
fn v0_20_clew_folder_junction_and_link_blocked() {
    for allowed in ["ls ~/.clew", "ls ~/.clew/skills"] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
    }
    for blocked in [
        "cmd /c mklink /J leak ~/.clew",
        "ln -s ~/.clew leak_clew",
        "powershell -Command \"ni -ItemType Junction -Path leak -Target ~/.clew\"",
        "powershell -Command \"New-Item -ItemType SymbolicLink -Path leak -Target C:/demo/.clew\"",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-20: .clew 폴더 자체의 링크·정션 생성이 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_19_powershell_command_all_prefixes_blocked() {
    for allowed in [
        "powershell -co \"Get-Date\"",
        "pwsh /Co \"Get-Date\"",
        "powershell -NoProfile -com \"Write-Output ok\"",
        "powershell -con AdminRoles \"Get-Date\"",
        "powershell -config AdminRoles \"Get-Date\"",
        "powershell -ConfigurationName AdminRoles .\\build.ps1 -e prod",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
    }
    for flag in [
        "-c", "-co", "-com", "-comm", "-comma", "-comman", "-command", "/co", "-Co", "/cO",
        "-CoMmAn",
    ] {
        for shell in ["powershell", "pwsh"] {
            let cmd = format!("{shell} -NoProfile {flag} \"gc .env\"");
            assert!(
                check_command(&cmd).is_err(),
                "V0-19: {shell} {flag} 접두어의 비밀 파일 읽기가 차단되어야 함: {cmd}"
            );
        }
    }
    assert!(
        check_command("powershell -config AdminRoles \"gc .env\"").is_err(),
        "V0-19: -config 값을 건너뛴 뒤의 위치 명령은 차단되어야 함"
    );
}

#[test]
fn v0_09_review_01_git_clean_exclude_values_not_treated_as_dry_run() {
    for allowed in [
        "git clean -n -f",
        "git clean -e -f -n",
        "git clean -n -e keep",
        "git clean -nfd -e keep",
        "git clean -e keep --dry-run -f",
        "git clean -ne -f",
        "git clean -e -f",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
        assert!(check_secret_command(allowed).is_ok(), "{allowed}");
    }
    for blocked in [
        "git clean -f",
        "git clean -e -n -f",
        "git clean --exclude -n --force",
        "git clean --exclude=-n -f",
        "git clean -fe -n",
        "git clean -xfe --dry-run",
        "git clean -f -e --dry-run",
        "git clean -e-n -f",
        "git clean -xfd -e node_modules",
        "git -C . clean -e -n -f",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-09 [1]: 제외 패턴 값 뒤의 강제 git clean이 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_19_review_02_powershell_colon_attached_path_and_pattern() {
    use std::ffi::OsString;
    let cwd = Path::new("D:/proj");
    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };

    for allowed in [
        "powershell -NoProfile -Command \"Select-String -Pattern:.env -Path:README.md\"",
        "powershell -NoProfile -Command \"Select-String -Patt:.env -Path:README.md\"",
        "powershell -NoProfile -Command \"Select-String -Pattern .env -Path README.md\"",
        "powershell -NoProfile -Command \"Get-Content -Path:README.md -Encoding:utf8\"",
    ] {
        assert!(check_command(allowed).is_ok(), "{allowed}");
    }
    assert!(check_argv(
        Path::new("powershell.exe"),
        &os_args(&[
            "-NoProfile",
            "-Command",
            "Select-String -Pattern:.env -Path:README.md"
        ]),
        cwd
    )
    .is_ok());

    for blocked in [
        "powershell -NoProfile -Command \"gc -Path:.env\"",
        "powershell -NoProfile -Command \"Get-Content -LiteralPath:.env\"",
        "powershell -NoProfile -Command \"Get-Content -LP:.env\"",
        "powershell -NoProfile -Command \"Get-Content -LiteralPath:C:\\a\\b\\.env\"",
        "powershell -NoProfile -Command \"Select-String -Pattern DUMMY -Path:mcp_config.json\"",
        "powershell -NoProfile -Command \"Select-String -Pattern:DUMMY -Path:.env\"",
        "powershell -NoProfile -Command \"Select-String .env -Pattern:DUMMY\"",
        "powershell -NoProfile -Command \"Get-Content -Path:'.env'\"",
        "powershell -NoProfile -Command \"Get-Content -Path:.aws/credentials\"",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-19 [2]: PowerShell -이름:값 꼴의 비밀 경로 읽기가 차단되어야 함: {blocked}"
        );
    }
    assert!(
        check_argv(
            Path::new("powershell.exe"),
            &os_args(&["-NoProfile", "-Command", "gc -Path:.env"]),
            cwd
        )
        .is_err(),
        "V0-04/19 [2]: check_argv에서도 -Path:.env가 차단되어야 함"
    );
    assert!(
        check_argv(
            Path::new("powershell.exe"),
            &os_args(&["-NoProfile", "-Command", "gc -Path:credentials"]),
            Path::new("D:/demo/.aws")
        )
        .is_err(),
        "V0-04/19 [2]: check_argv에서 cwd(.aws) 기준 -Path:credentials도 차단되어야 함"
    );
}

#[test]
fn v0_20_review_03_link_verb_checked_only_in_command_position() {
    for allowed in [
        "echo ln .env",
        "echo mklink .aws",
        "grep -rn \"ln\" .aws",
        "ls ln .aws",
        "echo fsutil hardlink .env",
        "printf '%s\\n' ln .env",
        "command -v ln",
    ] {
        assert!(
            check_command(allowed).is_ok(),
            "V0-20 [3]: 실행 동사가 아닌 자리의 링크 단어는 통과해야 함: {allowed}"
        );
    }
    for blocked in [
        "ln .env x",
        "sudo ln .env x",
        "sudo -E -u root ln -sf .env x",
        "env A=1 ln .env x",
        "timeout 5 ln -s .env x",
        "nice -n 10 ln .env x",
        "/usr/bin/ln .env x",
        "cmd /c mklink /H l.txt .env",
        "cmd /c \"mklink /J l .aws\"",
        "powershell -NoProfile -Command \"New-Item -ItemType HardLink -Path l.txt -Target .env\"",
        "powershell -NoProfile -Command \"ni -ItemType:Junction l -Target:.aws\"",
        "powershell -NoProfile -Command \"New-Item -ItemType:HardLink -Path:l.txt -Value:.env\"",
    ] {
        assert!(
            check_command(blocked).is_err(),
            "V0-20 [3]: 실행 동사 자리의 비밀 링크 생성은 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_20_review_05_link_regression_in_control_flow_and_find_exec() {
    for allowed in [
        "echo ln .env",
        "echo mklink .aws",
        "grep -rn \"ln\" .aws",
        "ls ln .aws",
        "printf '%s' ln .env",
        "rg ln .aws",
        "find . -name ln -newer .env",
        "find . -name .env -exec echo ln {} +",
        "git log --grep ln -- .aws",
        "command -v ln",
        "echo New-Item -ItemType HardLink -Target .env",
        "powershell -NoProfile -Command \"Write-Output New-Item -ItemType HardLink -Target .env\"",
        "powershell -NoProfile -Command \"if ($true) { echo ln .env }\"",
        "bash -c 'if true; then echo ln .env; fi'",
        "bash -c 'for i in 1; do printf \"%s\" ln .env; done'",
        "cmd /c \"if exist .env echo mklink /H l.txt .env\"",
        "cmd /c \"if exist .env (echo mklink /H l.txt .env)\"",
        "cmd /c \"for %f in (.env) do echo mklink /H l.txt %f\"",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-20 [5]: 출력·검색·목록·조회 명령의 링크 단어는 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "bash -c 'if true; then ln .env x; fi'",
        "bash -c 'for i in 1; do ln .env x; done'",
        "bash -c '! ln .env x'",
        "bash -c 'while true; do ln -s .aws leak; done'",
        "powershell -Command \"[void](New-Item -ItemType HardLink -Path l.txt -Target .env)\"",
        "powershell -Command \"echo (New-Item -ItemType HardLink -Path l.txt -Target .env)\"",
        "powershell -Command \"if ($true) { New-Item -ItemType HardLink -Path l.txt -Target .env }\"",
        "powershell -Command \"1..1 | ForEach-Object { ni -ItemType Junction -Path l -Target .clew }\"",
        "cmd /c \"if exist .env mklink /H l.txt .env\"",
        "cmd /c \"for %f in (.env) do mklink /H l.txt %f\"",
        "cmd /c \"@mklink /H l.txt .env\"",
        "cmd /c \"mklink/J l .aws\"",
        "find . -name README.md -exec ln .env x ;",
        "find . -name README.md -execdir ln -s .ssh leak +",
        "find . -name README.md -ok ln .env x ;",
        "find . -name README.md -exec echo {} + -exec ln .env x +",
        "find . -name .env -exec ln {} x ;",
    ] {
        assert!(
            check_command(blocked).is_err() && check_secret_command(blocked).is_err(),
            "V0-20 [5]: 제어문·블록·find -exec 안의 비밀 링크 생성은 차단되어야 함: {blocked}"
        );
    }
}

#[test]
fn v0_09_review_06_destructive_git_after_shell_control_keywords() {
    for allowed in [
        "bash -c 'if true; then echo git clean -f; fi'",
        "bash -c 'if git diff --quiet; then echo ok; fi'",
        "bash -c '! git status'",
        "bash -c 'for i in 1; do echo git reset --hard; done'",
        "powershell -Command \"if ($true) { Write-Output git clean -f }\"",
        "cmd /c \"if exist .git echo git clean -f\"",
    ] {
        assert!(
            check_command(allowed).is_ok() && check_secret_command(allowed).is_ok(),
            "V0-09 [6]: 파괴적이지 않거나 출력 명령 뒤의 git은 통과해야 함: {allowed}"
        );
    }

    for blocked in [
        "bash -c 'if true; then git clean -f; fi'",
        "bash -c '! git clean -f'",
        "bash -c 'for i in 1; do git reset --hard; done'",
        "bash -c 'while true; do git push --force; done'",
        "bash -c 'until false; do git clean -xfd; done'",
        "bash -c 'if false; then echo a; elif true; then git reset --hard; else git clean -f; fi'",
        "bash -c 'if git clean -f; then echo ok; fi'",
        "bash -c 'if true; then sudo timeout 5 git clean -f; fi'",
        "powershell -Command \"if ($true) { git clean -f }\"",
        "powershell -Command \"[void](git reset --hard)\"",
        "cmd /c \"@git clean -f\"",
        "cmd /c \"if exist .git git clean -f\"",
        "cmd /c \"for %i in (1) do git reset --hard\"",
        "find . -maxdepth 1 -exec git clean -f ;",
    ] {
        let err1 = check_command(blocked).expect_err(blocked);
        let err2 = check_secret_command(blocked).expect_err(blocked);
        assert!(
            err1.contains("기본 셸 도구") && err2.contains("기본 셸 도구"),
            "V0-09 [6]: 셸 제어어 뒤의 파괴적 git이 차단되어야 함: {blocked} -> {err1}"
        );
    }
}
