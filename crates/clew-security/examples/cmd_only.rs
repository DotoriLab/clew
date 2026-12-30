#![forbid(unsafe_code)]
//! 정규식 기동 시간 비교 기준 1: `clew-security` 명령 판정만 실행 (`values` 정규식 미컴파일).

use std::hint::black_box;

use clew_security::{check_command, Context, Shell};

fn main() {
    let ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let decision = check_command(black_box("git status --short"), black_box(&ctx));
    black_box(decision);
}
