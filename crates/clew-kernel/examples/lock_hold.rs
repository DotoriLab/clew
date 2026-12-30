#![forbid(unsafe_code)]
//! V2-04 잠금 상호 운용 시험용 소형 Rust 잠금 홀더/탐침 예제.
//!
//! 사용법:
//! - `lock_hold probe <lock_path>`: 비블로킹 획득을 시도해 성공 시 `"ACQUIRED"`(exit 0),
//!   `Busy` 시 `"BUSY"`(exit 10), 링크 거부 시 `"LINKED"`(exit 11), 그 외 오류 시 exit 12.
//! - `lock_hold hold <lock_path>`: 잠금을 잡은 뒤 stdout에 `"LOCKED\n"`을 flush하고,
//!   stdin에서 한 줄(또는 EOF)이 들어올 때까지 보유한 뒤 해제하고 `"RELEASED\n"`(exit 0)을 출력한다.

use std::env;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use clew_kernel::lock::{acquire, KernelLockError};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("사용법: lock_hold <probe|hold> <lock_path>");
        return ExitCode::from(2);
    }
    let mode = args[1].as_str();
    let lock_path = Path::new(&args[2]);

    match mode {
        "probe" => match acquire(Some(lock_path)) {
            Ok(_guard) => {
                println!("ACQUIRED");
                ExitCode::SUCCESS
            }
            Err(KernelLockError::Busy) => {
                println!("BUSY");
                ExitCode::from(10)
            }
            Err(KernelLockError::Linked(p)) => {
                eprintln!("LINKED: {}", p.display());
                ExitCode::from(11)
            }
            Err(KernelLockError::Io(err)) => {
                eprintln!("IO: {err}");
                ExitCode::from(12)
            }
        },
        "hold" => match acquire(Some(lock_path)) {
            Ok(guard) => {
                println!("LOCKED");
                let _ = io::stdout().flush();
                let mut line = String::new();
                let _ = io::stdin().lock().read_line(&mut line);
                drop(guard);
                println!("RELEASED");
                let _ = io::stdout().flush();
                ExitCode::SUCCESS
            }
            Err(KernelLockError::Busy) => {
                println!("BUSY");
                ExitCode::from(10)
            }
            Err(KernelLockError::Linked(p)) => {
                eprintln!("LINKED: {}", p.display());
                ExitCode::from(11)
            }
            Err(KernelLockError::Io(err)) => {
                eprintln!("IO: {err}");
                ExitCode::from(12)
            }
        },
        _ => {
            eprintln!("알 수 없는 모드: {mode}");
            ExitCode::from(2)
        }
    }
}
