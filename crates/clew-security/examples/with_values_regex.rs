#![forbid(unsafe_code)]
//! 정규식 기동 시간 비교 기준 2: `clew-security` 명령 판정 + `regex`로 `values` 전체 1회 컴파일 · 스캔.

use std::hint::black_box;

use clew_security::{check_command, scan_secrets, Context, Shell};

fn main() {
    let ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let decision = check_command(black_box("git status --short"), black_box(&ctx));
    let hits = scan_secrets(black_box("status = ok"), black_box(&[]));
    black_box((decision, hits));
}
