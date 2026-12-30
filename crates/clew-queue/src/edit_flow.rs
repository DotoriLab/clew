//! `clew edit <id>` 편집기 명령 해석 · 수정 가능성 검증 · 2단계 상태 전이 (`clew/commands/edit.py` 대응, V6-02).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use clew_kernel::acquire_lock;
use clew_kernel::atomic::strip_bom;
use clew_platform::random_hex;
use serde_json::Value;

use crate::cleanup::{load_raw_at, RawPendingEntry};
use crate::preview::render_preview_at;
use crate::proposal_build::revise_entry_at;
use crate::queue_write::write_raw_entry_at;
use crate::transitions::{
    compute_fingerprint, ensure_profile_initialized, map_lock_err, map_raw_load_err,
    prune_signals_at, FileFingerprint, PreparedEdit, QueueTransitionError, EDITOR_TOO_FAST_SECS,
};

/// Python `shlex.split(EDITOR, posix=False)` + 바깥 따옴표 제거 동등 파서 (`commands/edit.py:editor_command`).
pub fn parse_editor_command(editor_env: Option<&str>) -> Vec<String> {
    let raw = editor_env.unwrap_or("").trim();
    let default_ed = if cfg!(windows) { "notepad" } else { "vi" };
    if raw.is_empty() {
        return vec![default_ed.to_string()];
    }
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) => {
                cur.push(ch);
                if ch == q {
                    quote = None;
                }
            }
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                cur.push(ch);
            }
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let cleaned: Vec<String> = tokens
        .into_iter()
        .map(|t| {
            let bytes = t.as_bytes();
            if bytes.len() > 1
                && (bytes[0] == b'"' || bytes[0] == b'\'')
                && bytes[0] == bytes[bytes.len() - 1]
            {
                t[1..t.len() - 1].to_string()
            } else {
                t
            }
        })
        .filter(|t| !t.is_empty())
        .collect();
    if cleaned.is_empty() {
        vec![default_ed.to_string()]
    } else {
        cleaned
    }
}

/// 편집기를 열기 전에 수정 가능한 `append` · `replace` 제안인지 검사한다 (`commands/edit.py:_load_editable`).
pub fn load_editable_at(
    pending_dir: &Path,
    proposal_id: &str,
) -> Result<(RawPendingEntry, String, FileFingerprint), QueueTransitionError> {
    let entry =
        load_raw_at(pending_dir, proposal_id).map_err(|e| map_raw_load_err(proposal_id, e))?;
    if entry.map.get("id").and_then(Value::as_str) != Some(proposal_id) {
        return Err(QueueTransitionError::Value(
            "제안 파일의 id가 틀렸다".to_string(),
        ));
    }
    if entry.map.get("kind").and_then(Value::as_str) == Some("remove") {
        return Err(QueueTransitionError::Value(
            "remove 제안은 고칠 본문이 없다".to_string(),
        ));
    }
    let Some(text) = entry
        .map
        .get("payload")
        .and_then(Value::as_object)
        .and_then(|p| p.get("text"))
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return Err(QueueTransitionError::Value(
            "제안 파일의 형식이 틀렸다".to_string(),
        ));
    };
    let fp = compute_fingerprint(&pending_dir.join(format!("{proposal_id}.json")))?;
    Ok((entry, text, fp))
}

fn finish_prepare_edit(
    home: &Path,
    proposal_id: &str,
    entry: RawPendingEntry,
    original_text: String,
    fingerprint: FileFingerprint,
    candidate_text: &str,
) -> Result<PreparedEdit, QueueTransitionError> {
    let normalized = candidate_text.replace("\r\n", "\n");
    if normalized.trim_matches('\n') == original_text.trim_matches('\n') {
        return Err(QueueTransitionError::Editor("바뀐 내용이 없다".to_string()));
    }
    let revised_entry =
        revise_entry_at(home, &entry.map, &normalized).map_err(QueueTransitionError::Value)?;
    let preview = render_preview_at(
        &home.join(".clew").join("profile"),
        revised_entry.get("payload"),
    )
    .map_err(|e| QueueTransitionError::Value(e.to_string()))?;
    Ok(PreparedEdit {
        proposal_id: proposal_id.to_string(),
        original_entry: entry.map,
        original_text,
        fingerprint,
        revised_entry,
        preview,
    })
}

/// `clew edit <id> --text <새 본문>` 1단계 준비 (`commands/edit.py`).
pub fn prepare_edit_with_text_at(
    home: &Path,
    proposal_id: &str,
    new_text: &str,
) -> Result<PreparedEdit, QueueTransitionError> {
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let (entry, original_text, fp) = load_editable_at(&clew_root.join("pending"), proposal_id)?;
    finish_prepare_edit(home, proposal_id, entry, original_text, fp, new_text)
}

/// `clew edit <id>` 편집기 실행 1단계 준비(주입된 `run_editor` 콜백으로 단위 시험 중 실제 창 팝업 원천 차단).
pub fn prepare_edit_with_editor_at<F>(
    home: &Path,
    proposal_id: &str,
    editor_env: Option<&str>,
    run_editor: F,
) -> Result<PreparedEdit, QueueTransitionError>
where
    F: FnOnce(&[String], &Path) -> io::Result<(i32, f64)>,
{
    ensure_profile_initialized(home)?;
    let clew_root = home.join(".clew");
    let _held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(map_lock_err)?;
    let (entry, original_text, fp) = load_editable_at(&clew_root.join("pending"), proposal_id)?;

    let token = random_hex(6)?;
    let tmp_path = std::env::temp_dir().join(format!("clew-edit-{token}.md"));
    fs::write(&tmp_path, original_text.as_bytes())?;
    let before_fp = compute_fingerprint(&tmp_path)?;
    let cmd = parse_editor_command(editor_env);

    let edit_outcome = (|| -> Result<String, QueueTransitionError> {
        let (exit_code, elapsed_secs) = match run_editor(&cmd, &tmp_path) {
            Ok(pair) => pair,
            Err(_) => {
                return Err(QueueTransitionError::Editor(
                    "편집기를 열지 못했다. `--text`를 쓴다".to_string(),
                ))
            }
        };
        if exit_code != 0 {
            return Err(QueueTransitionError::Editor(
                "편집기를 열지 못했다. `--text`를 쓴다".to_string(),
            ));
        }
        let after_fp = compute_fingerprint(&tmp_path)?;
        let untouched = after_fp == before_fp;
        if untouched && elapsed_secs <= EDITOR_TOO_FAST_SECS {
            return Err(QueueTransitionError::Editor(
                "편집기가 바로 끝났다. 창을 닫을 때까지 기다리는 편집기를 `EDITOR`로 정하거나 `--text`를 쓴다"
                    .to_string(),
            ));
        }
        let raw_bytes = fs::read(&tmp_path)?;
        let raw_str = std::str::from_utf8(&raw_bytes)
            .map_err(|e| QueueTransitionError::Value(e.to_string()))?;
        Ok(strip_bom(raw_str).replace("\r\n", "\n"))
    })();

    let _ = fs::remove_file(&tmp_path);
    let edited_text = edit_outcome?;
    finish_prepare_edit(home, proposal_id, entry, original_text, fp, &edited_text)
}

/// 이미 `clew.lock`을 보유한 상태에서 확인 중 원본 불변을 재검증하고 수정본을 먼저 큐에 저장한다 (`commands/edit.py:101-106`).
pub fn write_verified_edit_locked_at(
    pending_dir: &Path,
    local_root: &Path,
    prepared: &PreparedEdit,
    now_secs: i64,
) -> Result<PathBuf, QueueTransitionError> {
    let (current, current_original, current_fp) =
        load_editable_at(pending_dir, &prepared.proposal_id)?;
    if current_fp != prepared.fingerprint
        || current.map != prepared.original_entry
        || current_original != prepared.original_text
    {
        return Err(QueueTransitionError::ChangedDuringConfirm(
            "확인하는 동안 제안 파일이 바뀌었다. 다시 `edit`해서 확인한다.".to_string(),
        ));
    }
    let _ = prune_signals_at(local_root, now_secs);
    Ok(write_raw_entry_at(pending_dir, &prepared.revised_entry)?)
}
