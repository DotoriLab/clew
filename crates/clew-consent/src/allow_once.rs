//! 1회 허용 표식(`~/.clew/allow_once.json`, D1 · D13) 발급 · 조회 · 1회 소비 계약.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clew_contracts::{
    compute_command_hash, parse_allow_once_token, parse_allow_once_token_at, AllowOnceToken,
    Approval, ApprovalTier, ContractError, ALLOW_ONCE_DEFAULT_TTL_SECS, ALLOW_ONCE_MAX_TTL_SECS,
};
use clew_kernel::atomic::{is_link, strip_bom, write_atomic_bytes};
use clew_kernel::clock::{from_unix_timestamp, resolve_now_for, TEST_NOW_ENV};
use clew_kernel::{acquire_lock, HeldLock};
use clew_platform::{file_link_count, path_link_count, restrict_to_owner};

use crate::audit::ensure_clew_dir_ready;
use crate::error::ConsentError;

pub const ALLOW_ONCE_FILE_MAX_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowOnceConsume {
    /// 표식이 존재하여 즉시 삭제(1회 소비)되었고, 만료 전(<=900초)이며 명령 해시가 정확히 일치한다.
    Matched(AllowOnceToken),
    /// 표식 파일이 존재하지 않는다.
    Missing,
    /// 표식을 읽고 즉시 삭제했으나 명령 해시가 일치하지 않는다.
    HashMismatch,
    /// 표식을 읽고 즉시 삭제했으나 만료되었거나 최대 TTL(900초)을 초과했다.
    ExpiredOrInvalidTtl(String),
    /// 표식을 읽고 즉시 삭제했으나 크기 초과 · JSON 손상 · 스키마 위반이다.
    Malformed(String),
}

pub fn allow_once_file_at(home: &Path) -> PathBuf {
    home.join(".clew").join("allow_once.json")
}

/// 등급 2 `Approval`을 검증한 뒤 `~/.clew/allow_once.json`을 원자 교체 + 소유자 전용 ACL로 발급한다.
pub fn issue_allow_once_locked(
    home: &Path,
    _lock: &HeldLock,
    approval: &Approval,
    command: &str,
    ttl_secs: Option<u64>,
    test_now: Option<&str>,
) -> Result<AllowOnceToken, ConsentError> {
    approval.require_tier(ApprovalTier::Tier2)?;
    if approval.action() != "allow_once" {
        return Err(ConsentError::Contract(ContractError::Validation(format!(
            "1회 허용 표식 발급은 action=allow_once 승인만 허용됨: 실제={}",
            approval.action()
        ))));
    }
    if command.trim().is_empty() {
        return Err(ConsentError::Contract(ContractError::Validation(
            "1회 허용 표식의 대상 명령이 비어 있음".to_string(),
        )));
    }
    let ttl = ttl_secs.unwrap_or(ALLOW_ONCE_DEFAULT_TTL_SECS);
    if ttl == 0 || ttl > ALLOW_ONCE_MAX_TTL_SECS {
        return Err(ConsentError::Contract(ContractError::Validation(format!(
            "allow_once 유효 기간({ttl}초)은 1~{ALLOW_ONCE_MAX_TTL_SECS}초 범위여야 함"
        ))));
    }

    let _clew_dir = ensure_clew_dir_ready(home)?;
    let token_path = allow_once_file_at(home);
    if is_link(&token_path) {
        return Err(ConsentError::LinkedPath(token_path));
    }
    if path_link_count(&token_path)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", token_path.display())))?
        > 1
    {
        return Err(ConsentError::LinkedPath(token_path));
    }

    let now = resolve_now_for(home, test_now);
    let issued_iso = now.format_iso_utc();
    let exp_secs = now
        .unix_secs
        .checked_add(ttl as i64)
        .ok_or_else(|| ConsentError::Io("만료 시각 오버플로".to_string()))?;
    let expires_at = from_unix_timestamp(exp_secs, 0).format_iso_utc();

    let token = AllowOnceToken {
        command_hash: compute_command_hash(command),
        expires_at,
    };
    token.validate_ttl(&issued_iso)?;

    let mut payload = serde_json::to_string(&token)
        .map_err(|e| ConsentError::Contract(ContractError::Json(e.to_string())))?;
    payload.push('\n');

    write_atomic_bytes(&token_path, payload.as_bytes(), false)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", token_path.display())))?;
    restrict_to_owner(&token_path)
        .map_err(|e| ConsentError::Io(format!("allow_once.json ACL 설정 실패: {e}")))?;
    Ok(token)
}

pub fn issue_allow_once_at(
    home: &Path,
    approval: &Approval,
    command: &str,
    ttl_secs: Option<u64>,
) -> Result<AllowOnceToken, ConsentError> {
    let clew_dir = ensure_clew_dir_ready(home)?;
    let lock = acquire_lock(Some(&clew_dir.join("clew.lock")))?;
    let test_now = env::var(TEST_NOW_ENV).ok();
    issue_allow_once_locked(
        home,
        &lock,
        approval,
        command,
        ttl_secs,
        test_now.as_deref(),
    )
}

/// 표식 파일을 삭제하지 않고 현재 유효성(`now_utc` 기준 만료 · 상한 900초 · 스키마)만 조회한다.
pub fn peek_allow_once_at(
    home: &Path,
    now_utc: &str,
) -> Result<Option<AllowOnceToken>, ConsentError> {
    let clew_dir = home.join(".clew");
    let token_path = allow_once_file_at(home);
    if is_link(home) || is_link(&clew_dir) || is_link(&token_path) {
        return Err(ConsentError::LinkedPath(token_path));
    }
    let file = match File::open(&token_path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ConsentError::Io(format!("{}: {e}", token_path.display()))),
    };
    if file_link_count(&file)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", token_path.display())))?
        > 1
    {
        return Err(ConsentError::LinkedPath(token_path));
    }
    let mut buf = Vec::new();
    file.take((ALLOW_ONCE_FILE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", token_path.display())))?;
    if buf.len() > ALLOW_ONCE_FILE_MAX_BYTES {
        return Err(ConsentError::Contract(ContractError::Validation(
            "allow_once.json이 4KB 크기 상한을 초과함".to_string(),
        )));
    }
    let text = std::str::from_utf8(&buf).map_err(|_| {
        ConsentError::Contract(ContractError::Validation(
            "allow_once.json UTF-8 인코딩 오류".to_string(),
        ))
    })?;
    let token = parse_allow_once_token_at(strip_bom(text), now_utc)?;
    Ok(Some(token))
}

/// `allow_once.json`을 읽는 즉시 삭제(1회 소비)하고 `command` 해시 및 `now_utc` 유효 기간을 판정한다.
pub fn consume_allow_once_at(
    home: &Path,
    command: &str,
    now_utc: &str,
) -> Result<AllowOnceConsume, ConsentError> {
    let clew_dir = home.join(".clew");
    let token_path = allow_once_file_at(home);
    if is_link(home) || is_link(&clew_dir) || is_link(&token_path) {
        return Err(ConsentError::LinkedPath(token_path));
    }
    let file = match File::open(&token_path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AllowOnceConsume::Missing),
        Err(e) => return Err(ConsentError::Io(format!("{}: {e}", token_path.display()))),
    };
    if file_link_count(&file)
        .map_err(|e| ConsentError::Io(format!("{}: {e}", token_path.display())))?
        > 1
    {
        return Err(ConsentError::LinkedPath(token_path));
    }
    let mut buf = Vec::new();
    // `take`가 `file` 소유권을 가져가 `read_to_end` 종료 즉시 핸들이 닫히므로 Windows에서도 바로 삭제된다.
    let read_res = file
        .take((ALLOW_ONCE_FILE_MAX_BYTES + 1) as u64)
        .read_to_end(&mut buf);
    match fs::remove_file(&token_path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AllowOnceConsume::Missing),
        Err(e) => {
            return Err(ConsentError::Io(format!(
                "allow_once.json 1회 소비 삭제 실패 ({}): {e}",
                token_path.display()
            )))
        }
    }

    if let Err(e) = read_res {
        return Ok(AllowOnceConsume::Malformed(e.to_string()));
    }
    if buf.len() > ALLOW_ONCE_FILE_MAX_BYTES {
        return Ok(AllowOnceConsume::Malformed(
            "allow_once.json 4KB 크기 상한 초과".to_string(),
        ));
    }
    let Ok(text) = std::str::from_utf8(&buf) else {
        return Ok(AllowOnceConsume::Malformed(
            "allow_once.json UTF-8 인코딩 오류".to_string(),
        ));
    };
    let parsed = match parse_allow_once_token(strip_bom(text)) {
        Ok(tok) => tok,
        Err(e) => return Ok(AllowOnceConsume::Malformed(e.to_string())),
    };
    if let Err(e) = parsed.validate_ttl(now_utc) {
        return Ok(AllowOnceConsume::ExpiredOrInvalidTtl(e.to_string()));
    }
    if parsed.command_hash == compute_command_hash(command) {
        Ok(AllowOnceConsume::Matched(parsed))
    } else {
        Ok(AllowOnceConsume::HashMismatch)
    }
}
