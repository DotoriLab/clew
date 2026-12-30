#![forbid(unsafe_code)]
//! V2-04 · V7-02: Rust `clew_kernel::lock` 다중 프로세스(`lock_hold` 예제 바이너리) 양방향 잠금 경합 및 링크 거부 통합 시험.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use clew_kernel::lock::{acquire, KernelLockError};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("워크스페이스 루트")
        .to_path_buf()
}

fn profile_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            if matches!(
                anc.file_name().and_then(|n| n.to_str()),
                Some("debug" | "release")
            ) {
                return anc.to_path_buf();
            }
        }
    }
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("target"))
        .join("debug")
}

fn lock_hold_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let exe_name = if cfg!(windows) {
            "lock_hold.exe"
        } else {
            "lock_hold"
        };
        let target_debug = profile_dir();
        let existing = target_debug.join("examples").join(exe_name);
        if existing.is_file() {
            return existing;
        }
        let root = workspace_root();
        let status = Command::new("cargo")
            .args([
                "build",
                "--locked",
                "--offline",
                "-p",
                "clew-kernel",
                "--example",
                "lock_hold",
            ])
            .current_dir(&root)
            .status()
            .expect("cargo build --example lock_hold 실행");
        assert!(status.success(), "lock_hold 예제 빌드 실패");
        assert!(
            existing.is_file(),
            "lock_hold 바이너리를 찾을 수 없음: {}",
            existing.display()
        );
        existing
    })
}

fn helper_cmd(mode: &str, lock_path: &Path) -> Command {
    let mut cmd = Command::new(lock_hold_bin());
    cmd.arg(mode).arg(lock_path);
    cmd
}

#[test]
fn parent_holds_lock_blocks_child_process_then_release_allows_reacquire() {
    let dir = std::env::temp_dir().join(format!("clew-lock-p2c-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock_path = dir.join("clew.lock");

    let guard = acquire(Some(&lock_path)).expect("부모 첫 잠금 획득 실패");
    let status = helper_cmd("probe", &lock_path)
        .status()
        .expect("자식 lock_hold probe 실행 실패");
    assert_eq!(
        status.code(),
        Some(10),
        "부모가 잠금을 보유한 동안 자식 프로세스는 Busy(exit 10)를 반환해야 함"
    );

    drop(guard);
    assert!(
        lock_path.is_file(),
        "잠금 해제 후에도 파일은 지워지지 않아야 함"
    );

    let status_after = helper_cmd("probe", &lock_path)
        .status()
        .expect("해제 후 자식 lock_hold probe 실행 실패");
    assert_eq!(
        status_after.code(),
        Some(0),
        "부모 잠금 해제 후 자식 프로세스가 재획득해야 함"
    );

    let _guard_again = acquire(Some(&lock_path)).expect("자식 해제 후 부모 재획득 실패");
    drop(_guard_again);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn child_process_holds_lock_blocks_parent_then_release_allows_reacquire() {
    let dir = std::env::temp_dir().join(format!("clew-lock-c2p-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock_path = dir.join("clew.lock");

    let mut child = helper_cmd("hold", &lock_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("자식 lock_hold hold 실행 실패");

    let mut stdout = BufReader::new(child.stdout.take().expect("child stdout"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("LOCKED 신호 대기 실패");
    assert_eq!(line.trim(), "LOCKED");

    let contended = acquire(Some(&lock_path));
    assert!(
        matches!(contended, Err(KernelLockError::Busy)),
        "자식 프로세스 보유 중 부모는 Busy여야 함: {:?}",
        contended.err()
    );

    {
        let mut stdin = child.stdin.take().expect("child stdin");
        writeln!(stdin, "go").unwrap();
    }
    let exit = child.wait().expect("자식 lock_hold 종료 대기 실패");
    assert!(exit.success());

    let guard = acquire(Some(&lock_path)).expect("자식 해제 후 부모 잠금 재획득 실패");
    drop(guard);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lock_rejects_missing_parent_hardlink_and_symlink_or_junction() {
    let dir = std::env::temp_dir().join(format!("clew-lock-links-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // 1. 부모 폴더 미존재 시 자동 생성하지 않고 NotFound 반환
    let missing = dir.join("no_such_dir").join("clew.lock");
    match acquire(Some(&missing)) {
        Err(KernelLockError::Io(err)) => assert_eq!(err.kind(), ErrorKind::NotFound),
        other => panic!("NotFound 기대, 실제={:?}", other.err()),
    }

    // 2. 하드링크된 잠금 파일 거부
    let real_lock = dir.join("real.lock");
    fs::write(&real_lock, b"").unwrap();
    let hard_peer = dir.join("peer.lock");
    fs::hard_link(&real_lock, &hard_peer).unwrap();
    assert!(matches!(
        acquire(Some(&real_lock)),
        Err(KernelLockError::Linked(_))
    ));
    assert_eq!(
        helper_cmd("probe", &real_lock)
            .status()
            .expect("자식 하드링크 거부 점검")
            .code(),
        Some(11),
        "자식 프로세스도 하드링크된 잠금 파일을 exit 11로 거부해야 함"
    );
    fs::remove_file(&hard_peer).unwrap();
    assert!(acquire(Some(&real_lock)).is_ok());

    // 3. 링크 또는 Windows 정션 부모 폴더 거부
    let real_sub = dir.join("real_sub");
    fs::create_dir_all(&real_sub).unwrap();
    let link_sub = dir.join("link_sub");

    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link_sub)
            .arg(&real_sub)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("mklink /J 실행 실패");
        assert!(status.success(), "정션 생성 실패");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&real_sub, &link_sub).expect("심볼릭 링크 폴더 생성 실패");
    }

    assert!(
        matches!(
            acquire(Some(&link_sub.join("clew.lock"))),
            Err(KernelLockError::Linked(_))
        ),
        "링크·정션 부모 폴더는 거부되어야 함"
    );
    assert_eq!(
        helper_cmd("probe", &link_sub.join("clew.lock"))
            .status()
            .expect("자식 링크 거부 점검")
            .code(),
        Some(11),
        "자식 프로세스도 링크·정션 부모 경로를 exit 11로 거부해야 함"
    );

    // 잠금 경로 자체가 정션/심볼릭 링크인 경우도 부모·자식 프로세스 모두 거부
    #[cfg(unix)]
    {
        let sym_lock = dir.join("sym.lock");
        std::os::unix::fs::symlink(&real_lock, &sym_lock).unwrap();
        assert!(matches!(
            acquire(Some(&sym_lock)),
            Err(KernelLockError::Linked(_))
        ));
        assert_eq!(
            helper_cmd("probe", &sym_lock)
                .status()
                .expect("자식 심볼릭 링크 자체 거부 점검")
                .code(),
            Some(11),
            "자식 프로세스도 심볼릭 링크 잠금 경로 자체를 exit 11로 거부해야 함"
        );
    }
    #[cfg(windows)]
    {
        assert!(matches!(
            acquire(Some(&link_sub)),
            Err(KernelLockError::Linked(_))
        ));
        assert_eq!(
            helper_cmd("probe", &link_sub)
                .status()
                .expect("자식 정션 자체 거부 점검")
                .code(),
            Some(11),
            "자식 프로세스도 정션 잠금 경로 자체를 exit 11로 거부해야 함"
        );
        let _ = fs::remove_dir(&link_sub);
    }

    let _ = fs::remove_dir_all(&dir);
}
