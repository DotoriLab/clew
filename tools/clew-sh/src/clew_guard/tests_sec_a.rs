use super::test_support::*;
use super::*;

#[test]
fn sec_2_git_abbrev() {
    let blocked = [
        "git reset --har",
        "git reset --h HEAD~1",
        "git push --forc",
        "git push --force-w",
        "git push --force-w=main",
        "git clean --forc -d",
        "git --attr-source HEAD reset --hard",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_2 차단 실패: {cmd}"
        );
    }

    let allowed = [
        "git reset --soft HEAD~1",
        "git push --follow-tags",
        "git push --force-if-includes",
        "git clean -n --forc",
        "git reset HEAD -- --hard",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_2 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_3_wrapper_glob_and_var() {
    use std::ffi::OsString;
    use std::time::{Duration, Instant};

    let blocked = [
        "bash -c 'cat .en*'",
        "bash -c \"cat .e*\"",
        "cmd /c \"type .e*\"",
        "powershell -c \"gc .e*\"",
        "bash -c \"cat .[e]nv\"",
        "bash -c 'F=.env; cat $F'",
        "bash -c 'F=.env && cat \"${F}\"'",
        "bash -c 'for f in .env a; do cat $f; done'",
        "powershell -c \"$p='.env'; gc $p\"",
        "cmd /c \"set F=.env& type %F%\"",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_3 차단 실패: {cmd}"
        );
    }

    let base = std::env::temp_dir().join(format!("clew_sec3_{}", std::process::id()));
    let _cleanup = TempDirCleanup(base.clone());
    let _ = std::fs::remove_dir_all(&base);
    let secret_dir = base.join("with_secret");
    let clean_dir = base.join("clean");
    let src_dir = secret_dir.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&clean_dir).unwrap();
    std::fs::write(secret_dir.join("server.key"), "FAKE=key\n").unwrap();
    std::fs::write(secret_dir.join("readme.md"), "ok\n").unwrap();
    std::fs::write(src_dir.join("main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(clean_dir.join("a.txt"), "ok\n").unwrap();

    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
    assert!(
        check_argv(Path::new("bash"), &os_args(&["-c", "cat *"]), &secret_dir).is_err(),
        "sec_3 server.key 폴더의 cat * 차단 실패"
    );

    let allowed = [
        "bash -c \"cat *.md\"",
        "bash -c 'F=.env; echo x > $F'",
        "bash -c 'F=.env; cp .env.example $F'",
        "bash -c \"sed 's/.*//' a.txt\"",
        "bash -c \"jq '.[0]' a.json\"",
        "cat .env.ex*",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_3 통과 실패: {cmd}"
        );
    }
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "wc -l src/*"]),
            &secret_dir
        )
        .is_ok(),
        "sec_3 비밀 없는 src/* 통과 실패"
    );
    assert!(
        check_argv(Path::new("bash"), &os_args(&["-c", "cat *"]), &clean_dir).is_ok(),
        "sec_3 비밀 없는 폴더의 cat * 통과 실패"
    );

    // 명세 4.2절 14행: 변수 이름의 수는 제한하지 않으므로 33개 대입 자체는 통과한다.
    let mut many_vars = String::new();
    for idx in 0..33 {
        many_vars.push_str(&format!("V{idx}=.env; "));
    }
    many_vars.push_str("echo ok");
    assert!(
        check_command(&many_vars).is_ok(),
        "sec_3 비밀 변수 33개 통과 실패"
    );

    // 64KB 반복 입력 4종이 각각 1초 안에 끝나야 한다.
    let make_64k = |prefix: &str, unit: &str| -> String {
        let mut s = String::from(prefix);
        while s.len() < 65_536 {
            s.push_str(unit);
        }
        s
    };
    for (label, big) in [
        ("cat .e*", make_64k("", "cat .e* ")),
        ("F=.env;", make_64k("", "F=.env; ")),
        ("gci a |", make_64k("", "gci a | ")),
        ("$F", make_64k("F=.env; echo ", "$F ")),
    ] {
        let t0 = Instant::now();
        let _ = check_command(&big);
        assert!(
            t0.elapsed() < Duration::from_secs(1),
            "sec_3 64KB ({label}) 1초 초과: {:?}",
            t0.elapsed()
        );
    }
}

#[test]
fn sec_4_grep_abbrev() {
    let blocked = [
        "grep --regex=FAKE .env",
        "grep --regex FAKE .env",
        "grep --reg=FAKE .env",
        "egrep FAKE .env",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_4 차단 실패: {cmd}"
        );
    }

    let allowed = [
        "grep --regex=.env a.txt",
        "grep --regex .env a.txt",
        "egrep '\\.env' a.txt",
        "grep -c self.env a.py",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_4 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_5_extra_read_verbs() {
    let blocked = [
        "dd if=.env",
        "shuf .env",
        "base32 .env",
        "tar -cf - .env",
        "tar cf x.tar .env",
        "xargs -a .env echo",
        "column -t .env",
        "pr .env",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_5 차단 실패: {cmd}"
        );
    }

    let allowed = [
        "dd if=a.bin of=.env",
        "tar --exclude=.env -czf x.tgz .",
        "tar --exclude .env -czf x.tgz src",
        "tar -tf a.tar",
        "tar -xf a.tar",
        "split -l 100 a.txt",
        "sha256sum .env",
        "ls -l .env",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_5 통과 실패: {cmd}"
        );
    }
}

#[test]
fn sec_6_git_secret_read() {
    use std::ffi::OsString;

    let blocked = [
        "git show HEAD:.env",
        "git show :0:.env",
        "git cat-file -p HEAD:.env",
        "git -C sub show HEAD:conf/server.key",
        "git diff .env",
        "git diff HEAD~1 -- .env",
        "git log -p -- .env",
        "git blame .env",
        "git grep KEY -- .env",
        "git diff --no-index a.txt .env",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_6 차단 실패: {cmd}"
        );
    }
    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
    assert!(
        check_argv(
            Path::new("git.exe"),
            &os_args(&["show", "HEAD:.env"]),
            Path::new("D:/proj")
        )
        .is_err(),
        "sec_6 check_argv 차단 실패"
    );

    let allowed = [
        "git show HEAD",
        "git show HEAD:.env.example",
        "git log --oneline -- .env",
        "git diff --stat -- .env",
        "git diff -- . ':(exclude).env'",
        "git diff -- . ':!.env'",
        "git add .env.example",
        "git rm --cached .env",
        "git check-ignore .env",
        "git ls-files .env",
        "git log -p --grep .env",
        "git grep .env",
        "git status",
        "git commit -m \"ignore .env\"",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_6 통과 실패: {cmd}"
        );
    }
}

#[tokio::test]
async fn sec_7_whole_dir_secret() {
    use std::ffi::OsString;

    let base = std::env::temp_dir().join(format!("clew_sec7_{}", std::process::id()));
    let _cleanup = TempDirCleanup(base.clone());
    let _ = std::fs::remove_dir_all(&base);

    let dir = base.join("env_root");
    std::fs::create_dir_all(dir.join("emptyd")).unwrap();
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join(".env"), "FAKE=secret_val\n").unwrap();
    std::fs::write(dir.join("note.py"), "FAKE = 1\n").unwrap();
    std::fs::write(dir.join("readme.md"), "hello\n").unwrap();
    std::fs::write(dir.join("notes.txt.bak"), "old\n").unwrap();
    std::fs::write(dir.join("a").join("note.py"), "FAKE = 1\n").unwrap();
    std::fs::write(dir.join("b").join("note.py"), "FAKE = 2\n").unwrap();
    std::fs::write(dir.join("src").join("lib.rs"), "// FAKE\n").unwrap();

    let aws_root = base.join("aws_root");
    std::fs::create_dir_all(aws_root.join("emptyd")).unwrap();
    std::fs::create_dir_all(aws_root.join(".aws")).unwrap();
    std::fs::write(aws_root.join(".aws").join("credentials"), "FAKE=aws\n").unwrap();

    let cd_root = base.join("cd_root");
    std::fs::create_dir_all(cd_root.join("clean")).unwrap();
    std::fs::create_dir_all(cd_root.join("clean").join("sub")).unwrap();
    std::fs::write(cd_root.join("clean").join("sub").join(".env"), "FAKE=sub\n").unwrap();
    std::fs::create_dir_all(cd_root.join("sibling_clean")).unwrap();
    std::fs::write(cd_root.join("sibling_clean").join("a.txt"), "FAKE\n").unwrap();

    let os_args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };

    let blocked_in_dir: &[(&str, &[&str])] = &[
        ("diff", &["-r", "-N", "emptyd", "."]),
        ("git", &["grep", "--no-index", "FAKE"]),
        ("grep.exe", &["-r", "FAKE", "."]),
        ("bash", &["-c", "grep -r FAKE ."]),
        ("grep", &["-rz", "FAKE", "."]),
        ("bash", &["-c", "tar -cf - . | tar -xOf -"]),
        ("cmd", &["/c", "findstr /s FAKE *"]),
        ("powershell", &["-c", "gci -Recurse | gc"]),
        ("powershell", &["-c", "gci -r | % { gc $_.FullName }"]),
        ("bash", &["-c", "find . -type f -exec cat {} +"]),
    ];
    for (prog, args) in blocked_in_dir {
        assert!(
            check_argv(Path::new(prog), &os_args(args), &dir).is_err(),
            "sec_7 차단 실패: {prog} {args:?}"
        );
    }
    assert!(
        check_argv(
            Path::new("git"),
            &os_args(&["diff", "--no-index", "emptyd", ".aws"]),
            &aws_root
        )
        .is_err(),
        "sec_7 git diff --no-index emptyd .aws 차단 실패"
    );
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "cd sub && grep -r FAKE ."]),
            &cd_root.join("clean")
        )
        .is_err(),
        "sec_7 cd sub && grep -r FAKE . 차단 실패"
    );
    assert!(
        check_argv(
            Path::new("bash"),
            &os_args(&["-c", "cd ../clean/sub && grep -r FAKE ."]),
            &cd_root.join("sibling_clean")
        )
        .is_err(),
        "sec_7 cd 상대 경로 추적 차단 실패"
    );

    let allowed_in_dir: &[(&str, &[&str])] = &[
        ("bash", &["-c", "grep -r FAKE src"]),
        ("bash", &["-c", "grep -r --include=*.py FAKE ."]),
        ("bash", &["-c", "grep -r --exclude=.env FAKE ."]),
        ("diff", &["-rq", "a", "b"]),
        ("diff", &["-r", "--exclude=.env", "a", "."]),
        ("tar", &["-czf", "x.tgz", "."]),
        ("powershell", &["-c", "gci -Recurse -Filter *.py | sls foo"]),
        ("powershell", &["-c", "gci -r *.md | gc"]),
        ("bash", &["-c", "find . -name '*.rs' -exec grep foo {} +"]),
        ("cmd", &["/c", "findstr /s foo *.py"]),
        ("git", &["grep", "FAKE"]),
    ];
    for (prog, args) in allowed_in_dir {
        assert!(
            check_argv(Path::new(prog), &os_args(args), &dir).is_ok(),
            "sec_7 통과 실패: {prog} {args:?}"
        );
    }

    let dir_str = dir.to_string_lossy().to_string();
    for builtin_cmd in ["rg FAKE", "grep -r FAKE ."] {
        let out =
            crate::shell::run_command_with_root(builtin_cmd, Some(&dir_str), None, Some(&dir))
                .await
                .unwrap();
        assert_eq!(
            out.exit_code, 0,
            "sec_7 내장 명령 통과 실패 ({builtin_cmd}): stderr={}",
            out.stderr
        );
        assert!(
            !out.stdout.contains("secret_val") && out.stdout.contains("FAKE"),
            "sec_7 내장 명령 출력 이상 ({builtin_cmd}): stdout={}",
            out.stdout
        );
    }
}

#[test]
fn sec_8_piped_secret_path() {
    let blocked = [
        "powershell -c \"gci .env | gc\"",
        "powershell -c \"Get-Item .env | gc\"",
        "powershell -c \"Get-ChildItem -Path .env | Get-Content\"",
        "powershell -c \"gi .env | cat\"",
        "powershell -c \"gci .env | % { gc $_ }\"",
        "bash -c \"ls .env | xargs cat\"",
        "bash -c \"echo .env | xargs cat\"",
        "bash -c \"find . -name .env | xargs cat\"",
        "powershell -c \"gci .e* | gc\"",
    ];
    for cmd in blocked {
        assert!(
            check_command(cmd).is_err() && check_secret_command(cmd).is_err(),
            "sec_8 차단 실패: {cmd}"
        );
    }

    let allowed = [
        "bash -c \"ls .env | cat\"",
        "powershell -c \"gci .env | select Name\"",
        "bash -c \"git ls-files | grep -v .env | xargs cat\"",
        "bash -c \"find . -not -name .env | xargs grep foo\"",
        "powershell -c \"gci a.txt | gc\"",
        "bash -c \"echo .env >> .gitignore\"",
        "bash -c \"echo .env | grep env\"",
    ];
    for cmd in allowed {
        assert!(
            check_command(cmd).is_ok() && check_secret_command(cmd).is_ok(),
            "sec_8 통과 실패: {cmd}"
        );
    }
}
