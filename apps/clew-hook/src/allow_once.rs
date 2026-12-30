//! `clew-hook` 전용 1회 허용 표식(`~/.clew/allow_once.json`, D1 · D13) 소비자.
//!
//! `clew-hook`의 링크 폐포에 `clew-consent`를 포함하지 않고(`PLAN_v2.md` 4.1절 규칙 8),
//! `clew-contracts`(`AllowOnceToken`, `parse_allow_once_token`, `compute_command_hash`, TTL<=900초)와
//! `clew-kernel`/`clew-platform`의 링크·하드링크 검증만 사용해 `clew-consent::allow_once`와
//! 동일한 경로·형식·1회 소비 계약을 수행한다.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clew_contracts::{compute_command_hash, parse_allow_once_token, AllowOnceToken};
use clew_kernel::atomic::{is_link, strip_bom};
use clew_platform::file_link_count;

pub const ALLOW_ONCE_FILE_MAX_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowOnceConsume {
    /// 표식이 유효하여 읽는 즉시 삭제(1회 소비)되었고 만료 전(<=900초)이며 명령 해시가 일치한다.
    Matched(AllowOnceToken),
    /// 표식 파일이 존재하지 않는다.
    Missing,
    /// 표식을 읽고 즉시 삭제했으나 명령 해시가 일치하지 않는다.
    HashMismatch,
    /// 표식을 읽고 즉시 삭제했으나 만료되었거나 최대 TTL(900초)을 초과했다.
    ExpiredOrInvalidTtl(String),
    /// 표식을 읽고 즉시 삭제했으나 크기 초과 · 인코딩 오류 · JSON 손상 · 스키마 위반이다.
    Malformed(String),
    /// 링크/하드링크 표식, 비정규 파일, 빈 명령 또는 I/O·삭제 실패로 거부됨.
    Rejected(String),
}

pub fn allow_once_file_at(home: &Path) -> PathBuf {
    home.join(".clew").join("allow_once.json")
}

/// `~/.clew/allow_once.json`을 검증하고 읽는 즉시 삭제(1회 소비)한 뒤 `command` 해시와 `now_utc` 유효 기간을 판정한다.
pub fn consume_allow_once_at(home: &Path, command: &str, now_utc: &str) -> AllowOnceConsume {
    if command.trim().is_empty() {
        return AllowOnceConsume::Rejected("빈 명령은 1회 허용 표식 대상이 아님".to_string());
    }

    let clew_dir = home.join(".clew");
    let token_path = allow_once_file_at(home);
    if is_link(home) || is_link(&clew_dir) || is_link(&token_path) {
        return AllowOnceConsume::Rejected(format!(
            "링크·정션 경로의 표식은 거부됨: {}",
            token_path.display()
        ));
    }

    let file = match File::open(&token_path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return AllowOnceConsume::Missing,
        Err(e) => {
            return AllowOnceConsume::Rejected(format!("{}: {e}", token_path.display()));
        }
    };

    match file.metadata() {
        Ok(meta) if !meta.is_file() => {
            return AllowOnceConsume::Rejected(format!(
                "일반 파일이 아닌 표식 거부: {}",
                token_path.display()
            ));
        }
        Ok(_) => {}
        Err(e) => {
            return AllowOnceConsume::Rejected(format!("{}: {e}", token_path.display()));
        }
    }

    match file_link_count(&file) {
        Ok(n) if n > 1 => {
            return AllowOnceConsume::Rejected(format!(
                "하드링크 표식 거부 (nlink={n}): {}",
                token_path.display()
            ));
        }
        Ok(_) => {}
        Err(e) => {
            return AllowOnceConsume::Rejected(format!("{}: {e}", token_path.display()));
        }
    }

    let mut buf = Vec::new();
    // `take`가 `file` 소유권을 소비해 읽기 종료 즉시 핸들이 닫히므로 Windows에서도 곧바로 삭제된다.
    let read_res = file
        .take((ALLOW_ONCE_FILE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf);

    if is_link(&clew_dir) || is_link(&token_path) {
        return AllowOnceConsume::Rejected(format!(
            "삭제 직전 링크 치환 탐지: {}",
            token_path.display()
        ));
    }

    match fs::remove_file(&token_path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return AllowOnceConsume::Missing,
        Err(e) => {
            return AllowOnceConsume::Rejected(format!(
                "allow_once.json 1회 소비 삭제 실패 ({}): {e}",
                token_path.display()
            ));
        }
    }

    if let Err(e) = read_res {
        return AllowOnceConsume::Malformed(e.to_string());
    }
    if buf.len() > ALLOW_ONCE_FILE_MAX_BYTES {
        return AllowOnceConsume::Malformed("allow_once.json 4KB 크기 상한 초과".to_string());
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return AllowOnceConsume::Malformed("allow_once.json UTF-8 인코딩 오류".to_string());
    };
    let parsed = match parse_allow_once_token(strip_bom(text)) {
        Ok(tok) => tok,
        Err(e) => return AllowOnceConsume::Malformed(e.to_string()),
    };
    if let Err(e) = parsed.validate_ttl(now_utc) {
        return AllowOnceConsume::ExpiredOrInvalidTtl(e.to_string());
    }
    if parsed.command_hash == compute_command_hash(command) {
        AllowOnceConsume::Matched(parsed)
    } else {
        AllowOnceConsume::HashMismatch
    }
}
