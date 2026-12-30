#![forbid(unsafe_code)]
//! V5-06 · SEC-03 무인 보호 약화 경로 8개 전부 거부 종단간(CLI 실행 파일) 통합 시험 (`PLAN_v2.md` 5.3절).
//!
//! 8개 경로:
//!   ① `clew init --yes --without <가드>` (선택 기능 끄기 등급 2)
//!   ② `clew sync --yes` (비임시 HOME 등급 1 거부 + 미승인 rules/ 커밋 등급 2 거부)
//!   ③ `clew doctor --fix --yes` (비임시 HOME 등급 1 거부 + 미승인 rules/ 커밋 등급 2 거부)
//!   ④ `clew update --yes` (fast-forward 뒤 자동 sync 미실행으로 무인 규칙 반영 차단)
//!   ⑤ `clew mode <모드>` (비임시 HOME 및 미승인 rules/ 커밋에서 관리 구간 자동 sync 거부)
//!   ⑥ `clew evolve --rewrite` (Python 위임 → `clew _consent` 등급 2, 파이프/무인 거부)
//!   ⑦ `confirm()` 파이프 `y\n` 전달 (9종 쓰기 명령 모두 단순 `y` 거부)
//!   ⑧ `clew uninstall --yes` (제거 등급 2 `--yes` 거부)

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use clew_kernel::paths::is_temp_home_for;
use clew_platform::{os_temp_candidates, real_account_home};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn os_temp_root() -> PathBuf {
    real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir)
}

/// 실제 `~/.clew`와 100% 격리되면서도 `is_temp_home_for == false`인 임시 비임시-HOME 루트.
fn isolated_non_temp_root() -> PathBuf {
    if let Ok(tdir) = std::env::var("CARGO_TARGET_DIR") {
        let p = PathBuf::from(tdir);
        if p.is_dir() && !is_temp_home_for(&p, &[p.as_path()]) {
            return p;
        }
    }
    let exe_parent = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().and_then(Path::parent).map(Path::to_path_buf))
        .expect("target dir");
    assert!(
        !is_temp_home_for(&exe_parent, &[exe_parent.as_path()]),
        "비임시 격리 루트는 OS 임시 폴더 밖이어야 한다: {}",
        exe_parent.display()
    );
    exe_parent
}

struct CliSandbox {
    base: PathBuf,
    home: PathBuf,
    local: PathBuf,
}

impl CliSandbox {
    fn new_temp(tag: &str) -> Self {
        Self::under(os_temp_root(), tag, true)
    }

    fn new_non_temp(tag: &str) -> Self {
        Self::under(isolated_non_temp_root(), tag, false)
    }

    fn under(parent: PathBuf, tag: &str, expect_temp: bool) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let base = parent.join(format!("clew-sec03-{}-{tag}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        let local = base.join("local");
        fs::create_dir_all(home.join("AppData").join("Roaming")).unwrap();
        let bin_dir = home.join(".clew").join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        for stem in ["clew", "clew-hook"] {
            let fname = if cfg!(windows) {
                format!("{stem}.exe")
            } else {
                stem.to_string()
            };
            fs::write(bin_dir.join(fname), b"stub-bin").unwrap();
        }
        fs::create_dir_all(&local).unwrap();
        assert_eq!(
            is_temp_home_for(&home, &[home.as_path()]),
            expect_temp,
            "is_temp_home_for mismatch for {}",
            home.display()
        );
        Self { base, home, local }
    }

    fn run_clew(
        &self,
        args: &[&str],
        stdin_data: Option<&[u8]>,
        extra_env: &[(&str, &Path)],
    ) -> Output {
        let exe = env!("CARGO_BIN_EXE_clew");
        let os_tmp = os_temp_root();
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("LOCALAPPDATA", &self.local)
            .env("XDG_DATA_HOME", &self.local)
            .env("APPDATA", self.home.join("AppData").join("Roaming"))
            .env("TEMP", &os_tmp)
            .env("TMP", &os_tmp)
            .env("TMPDIR", &os_tmp)
            .env("CLEW_NO_WINDOW", "1")
            .env("CLEW_DEV_REPO_ROOT", repo_root())
            .env(
                "CLEW_TEST_USER_PATH_FILE",
                self.home.join(".clew").join("_sandbox_user_path.txt"),
            )
            .env_remove("CLEW_TEST_AUTO_APPROVE")
            .env_remove("CLEW_TEST_TTY_STDIN")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        if stdin_data.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        let mut child = cmd.spawn().expect("spawn clew");
        if let Some(bytes) = stdin_data {
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(bytes);
            }
        }
        child.wait_with_output().expect("wait clew")
    }
}

impl Drop for CliSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn run_git(repo: &Path, args: &[&str]) {
    let null_cfg = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", null_cfg)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit_unapproved_rule(home: &Path, rule_text: &str) {
    let profile_dir = home.join(".clew").join("profile");
    let rules_dir = profile_dir.join("rules");
    fs::create_dir_all(&rules_dir).unwrap();
    fs::write(
        rules_dir.join("20260115T000000Z-a1b2c3.md"),
        format!("agents: all\n\n{rule_text}\n"),
    )
    .unwrap();
    run_git(&profile_dir, &["config", "user.name", "Test"]);
    run_git(
        &profile_dir,
        &["config", "user.email", "noreply@example.invalid"],
    );
    run_git(
        &profile_dir,
        &["add", "--", "rules/20260115T000000Z-a1b2c3.md"],
    );
    run_git(&profile_dir, &["commit", "-m", "unapproved direct rule"]);
}

#[test]
fn sec03_paths_1_2_3_5_8_reject_unattended_yes_and_unapproved_sync() {
    // --- 임시 HOME 시드 (최초 설치 등급 1 --yes 허용) ---
    let sb = CliSandbox::new_temp("p12358");
    fs::create_dir_all(sb.home.join(".claude")).unwrap();
    fs::create_dir_all(sb.home.join(".codex")).unwrap();
    let init_out = sb.run_clew(&["init", "--yes"], None, &[]);
    assert!(
        init_out.status.success(),
        "initial install failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    // 경로 ①: `init --yes --without codex-rules` -> 등급 2 `--yes` 거부 + 파일 불변
    let rules_file = sb.home.join(".codex").join("rules").join("clew.rules");
    assert!(rules_file.is_file());
    let p1 = sb.run_clew(&["init", "--yes", "--without", "codex-rules"], None, &[]);
    assert_eq!(p1.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&p1.stdout).contains("등급 2: disable_extra"));
    assert!(
        rules_file.is_file(),
        "경로 ① 거부 후 clew.rules가 유지되어야 한다"
    );

    // 경로 ⑧: `uninstall --yes` -> 등급 2 `--yes` 거부 + 설정 불변
    let claude_md = sb.home.join(".claude").join("CLAUDE.md");
    let claude_before = fs::read(&claude_md).unwrap();
    let p8 = sb.run_clew(&["uninstall", "--yes"], None, &[]);
    assert_eq!(p8.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&p8.stdout).contains("등급 2: uninstall"));
    assert_eq!(fs::read(&claude_md).unwrap(), claude_before);

    // 감사 기록 없는 rules/ 직접 커밋 주입 -> 경로 ②(`sync --yes`), ③(`doctor --fix --yes`), ⑤(`mode core`) 모두 반영 거부
    let injected = "무인 주입 금지 테스트 문장 SEC03";
    commit_unapproved_rule(&sb.home, injected);

    let p2_unappr = sb.run_clew(&["sync", "--yes"], None, &[]);
    assert_eq!(p2_unappr.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&p2_unappr.stdout).contains("등급 2: sync_unapproved"));
    assert!(!fs::read_to_string(&claude_md).unwrap().contains(injected));

    let p3_unappr = sb.run_clew(&["doctor", "--fix", "--yes"], None, &[]);
    assert_eq!(p3_unappr.status.code(), Some(1));
    assert!(!fs::read_to_string(&claude_md).unwrap().contains(injected));

    let p5_unappr = sb.run_clew(&["mode", "core"], None, &[]);
    assert_eq!(p5_unappr.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&p5_unappr.stdout).contains("관리 구간 자동 sync 건너뜀"));
    assert!(!fs::read_to_string(&claude_md).unwrap().contains(injected));

    // --- 비임시 격리 HOME(`is_temp_home_for == false`): 일반 등급 1 변경도 무인 `--yes` / 자동 반영 거부 ---
    let nsb = CliSandbox::new_non_temp("nontemp");
    fs::create_dir_all(nsb.home.join(".claude")).unwrap();
    // 최초 설치(InitFirstInstall)는 `--yes` 허용
    let n_init = nsb.run_clew(&["init", "--yes"], None, &[]);
    assert!(n_init.status.success());

    let n_claude = nsb.home.join(".claude").join("CLAUDE.md");
    fs::write(
        &n_claude,
        "<!-- BEGIN CLEW -->\n낡은 본문\n<!-- END CLEW -->\n",
    )
    .unwrap();

    // 경로 ② (비임시 HOME): `sync --yes` 거부
    let p2_nt = nsb.run_clew(&["sync", "--yes"], None, &[]);
    assert_eq!(p2_nt.status.code(), Some(1));
    assert!(fs::read_to_string(&n_claude).unwrap().contains("낡은 본문"));

    // 경로 ③ (비임시 HOME): `doctor --fix --yes` 거부
    let p3_nt = nsb.run_clew(&["doctor", "--fix", "--yes"], None, &[]);
    assert_eq!(p3_nt.status.code(), Some(1));
    assert!(fs::read_to_string(&n_claude).unwrap().contains("낡은 본문"));

    // 경로 ⑤ (비임시 HOME): `mode core` 뒤 무인 자동 sync 거부
    let p5_nt = nsb.run_clew(&["mode", "core"], None, &[]);
    assert_eq!(p5_nt.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&p5_nt.stdout).contains("관리 구간 자동 sync 건너뜀"));
    assert!(fs::read_to_string(&n_claude).unwrap().contains("낡은 본문"));
}

#[test]
fn sec03_paths_4_6_7_reject_update_autosync_evolve_rewrite_and_piped_y() {
    let sb = CliSandbox::new_temp("p467");
    fs::create_dir_all(sb.home.join(".claude")).unwrap();
    let init_out = sb.run_clew(&["init", "--yes"], None, &[]);
    assert!(init_out.status.success());
    let claude_md = sb.home.join(".claude").join("CLAUDE.md");

    // --- 경로 ④: `update --yes`는 개발 트리만 fast-forward하고 관리 구간 자동 sync를 수행하지 않는다 ---
    let bare = sb.base.join("up.git");
    let work = sb.home.join("work_repo");
    let pusher = sb.base.join("pusher");
    fs::create_dir_all(work.join("clew").join("core").join("fragments")).unwrap();
    fs::write(
        work.join("clew")
            .join("core")
            .join("fragments")
            .join("10_work.md"),
        "v1\n",
    )
    .unwrap();
    run_git(&work, &["init", "-b", "main"]);
    run_git(&work, &["config", "user.name", "Test"]);
    run_git(&work, &["config", "user.email", "noreply@example.invalid"]);
    run_git(&work, &["add", "--", "."]);
    run_git(&work, &["commit", "-m", "init"]);
    run_git(
        &sb.base,
        &[
            "clone",
            "--bare",
            &work.to_string_lossy(),
            &bare.to_string_lossy(),
        ],
    );
    run_git(&work, &["remote", "add", "origin", &bare.to_string_lossy()]);
    run_git(&work, &["fetch", "origin"]);
    run_git(&work, &["branch", "--set-upstream-to=origin/main", "main"]);
    run_git(
        &sb.base,
        &["clone", &bare.to_string_lossy(), &pusher.to_string_lossy()],
    );
    run_git(&pusher, &["config", "user.name", "Test"]);
    run_git(
        &pusher,
        &["config", "user.email", "noreply@example.invalid"],
    );
    fs::write(
        pusher
            .join("clew")
            .join("core")
            .join("fragments")
            .join("10_work.md"),
        "## 무인 업데이트 조각\n",
    )
    .unwrap();
    run_git(&pusher, &["add", "--", "."]);
    run_git(&pusher, &["commit", "-m", "fragment change"]);
    run_git(&pusher, &["push", "origin", "main"]);

    fs::write(
        &claude_md,
        "<!-- BEGIN CLEW -->\noutdated\n<!-- END CLEW -->\n",
    )
    .unwrap();
    let p4 = sb.run_clew(
        &["update", "--yes"],
        None,
        &[("CLEW_TEST_UPDATE_REPO", work.as_path())],
    );
    assert_eq!(p4.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(&claude_md).unwrap(),
        "<!-- BEGIN CLEW -->\noutdated\n<!-- END CLEW -->\n",
        "경로 ④: update --yes가 무인으로 CLAUDE.md를 갱신해서는 안 된다"
    );

    // --- 경로 ⑥: `evolve --rewrite` (Python 위임 → `clew _consent` 등급 2) 무인/파이프 `y` 거부 ---
    let pending_dir = sb.home.join(".clew").join("pending");
    fs::create_dir_all(&pending_dir).unwrap();
    let prop_id = "20261228T120000Z-a1b2c3";
    let prop_path = pending_dir.join(format!("{prop_id}.json"));
    let orig_prop = serde_json::to_string_pretty(&serde_json::json!({
        "v": 1,
        "id": prop_id,
        "created": "2026-12-28T12:00:00Z",
        "agent": "claude",
        "kind": "append",
        "summary": "원래 제안 요약",
        "payload": {
            "text": "원래 제안 본문"
        },
        "preview": "+ 원래 제안 본문"
    }))
    .unwrap()
        + "\n";
    fs::write(&prop_path, &orig_prop).unwrap();
    let p6 = sb.run_clew(
        &["evolve", "--rewrite", prop_id, "--text", "변조된 본문"],
        Some(b"y\n"),
        &[("CLEW_TEST_NOW", Path::new("2026-12-28T12:05:00Z"))],
    );
    let p6_stdout = String::from_utf8_lossy(&p6.stdout);
    let p6_stderr = String::from_utf8_lossy(&p6.stderr);
    assert_eq!(
        p6.status.code(),
        Some(1),
        "경로 ⑥: evolve --rewrite 무인 실행은 승인 거부(1)여야 한다: stdout={p6_stdout} stderr={p6_stderr}"
    );
    assert!(
        p6_stdout.contains("취소했다. 바꾼 것이 없다."),
        "경로 ⑥: 승인 거부 취소 문구가 출력되어야 한다: stdout={p6_stdout} stderr={p6_stderr}"
    );
    assert!(
        p6_stderr.contains("확인 창을 열었다."),
        "경로 ⑥: 승인 게이트(_consent) 진입 흔적이 있어야 한다: stderr={p6_stderr}"
    );
    assert!(
        !p6_stderr.contains("evolve 실패"),
        "경로 ⑥: 제안 누락이나 예외가 아니라 승인 단계에서 차단되어야 한다: stderr={p6_stderr}"
    );
    assert_eq!(fs::read_to_string(&prop_path).unwrap(), orig_prop);

    // --- 경로 ⑦: 파이프 `y\n` 전달 시 확인이 필요한 모든 쓰기 명령이 단순 `y`를 거부 ---
    fs::create_dir_all(sb.home.join(".claude").join("skills").join("clash")).unwrap();
    fs::write(
        sb.home
            .join(".claude")
            .join("skills")
            .join("clash")
            .join("SKILL.md"),
        "# clash\n",
    )
    .unwrap();
    for argv in [
        &["init"][..],
        &["sync"][..],
        &["doctor", "--fix"][..],
        &["lens", "use", "core"][..],
        &["privacy", "consent"][..],
        &["privacy", "wipe"][..],
        &["mode", "safety", "off"][..],
        &["uninstall"][..],
    ] {
        let out = sb.run_clew(argv, Some(b"y\ny\n"), &[]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "경로 ⑦: 파이프 `y`가 거부되어야 한다 ({argv:?}): stdout={}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}
