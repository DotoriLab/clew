//! V6-06 `clew profile import` 등급 2 승인 잠금 병합 · 정확 경로 스테이징 커밋 도메인.

use std::fs;
use std::path::{Path, PathBuf};

use clew_contracts::{has_region_marker, Approval, ApprovalTier, AUDIT_LOG_MAX_BYTES, ORCA_ROLES};
use clew_kernel::acquire_lock;
use clew_kernel::atomic::{is_link, write_atomic_bytes};
use clew_kernel::profile_audit::{
    approvals_file_at, audit_dir_at, AUDIT_LOG_OVERFLOW_RECOVERY_MSG,
};
use clew_kernel::profile_git::run_profile_git_at;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_kernel::HeldLock;
use serde_json::Value;

use crate::profile_snap::{
    format_profile_repo_err, is_safe_profile_rule_filename, py_repr_json_key,
    ValidatedProfileSnapshot,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileImportOutcome {
    pub committed_sha: Option<String>,
    pub commit_message: String,
    pub rule_count: usize,
}

fn check_audit_ready_at(home: &Path) -> Result<(), String> {
    let clew_dir = home.join(".clew");
    let audit_dir = audit_dir_at(home);
    let approvals = approvals_file_at(home);
    for p in [
        home,
        clew_dir.as_path(),
        audit_dir.as_path(),
        approvals.as_path(),
    ] {
        if is_link(p) {
            return Err(format!(
                "심볼릭 링크·정션 경로는 감사 기록을 거부한다: {}",
                approvals.display()
            ));
        }
    }
    if approvals.exists() {
        let meta = fs::metadata(&approvals).map_err(|e| e.to_string())?;
        if meta.len() as usize >= AUDIT_LOG_MAX_BYTES {
            return Err(AUDIT_LOG_OVERFLOW_RECOVERY_MSG.to_string());
        }
    }
    Ok(())
}

/// 등급 2 `Approval` 검증 후 `clew.lock` 아래 스냅샷 대상 파일만 정확히 스테이징·커밋하고 커밋 감사 콜백을 실행한다.
pub fn import_profile_snapshot_locked_at<F>(
    home: &Path,
    src_filename: &str,
    snap: &ValidatedProfileSnapshot,
    approval: &Approval,
    record_commit: F,
) -> Result<(ProfileImportOutcome, Option<String>), String>
where
    F: FnOnce(&HeldLock, &str, &str) -> Result<(), String>,
{
    if approval.tier() < ApprovalTier::Tier2 || !approval.method().is_human_verified() {
        return Err(format!(
            "profile import에는 등급 2 사람 확인 승인이 필수다 (실제 등급: {})",
            approval.tier().as_u8()
        ));
    }
    for (name, body) in &snap.rules {
        if !is_safe_profile_rule_filename(name) || has_region_marker(body) {
            return Err(format!(
                "규칙 본문에 관리 구간 마커 문자열이 있거나 파일 이름이 올바르지 않다: {}",
                py_repr_json_key(name)
            ));
        }
    }
    let clew_root = home.join(".clew");
    let held = acquire_lock(Some(&clew_root.join("clew.lock"))).map_err(|e| e.to_string())?;
    check_audit_ready_at(home)?;

    let profile_root = clew_root.join("profile");
    let mut exact_rels = vec!["profile.json".to_string()];
    for name in snap.rules.keys() {
        exact_rels.push(format!("rules/{name}"));
    }
    let mut pre_status_args = vec!["status", "--porcelain", "--"];
    for rel in &exact_rels {
        pre_status_args.push(rel.as_str());
    }
    let pre_dirty =
        run_profile_git_at(&profile_root, &pre_status_args, None).map_err(|e| e.to_string())?;
    if !pre_dirty.stdout_utf8_lossy().trim().is_empty() {
        return Err(
            "가져올 대상 파일(profile.json 또는 대상 규칙)에 커밋되지 않은 변경이 있어 가져오기를 거부한다"
                .to_string(),
        );
    }

    let loaded = read_profile_repo_at(home).map_err(format_profile_repo_err)?;
    let mut cur_map = loaded
        .raw
        .as_object()
        .cloned()
        .ok_or_else(|| "profile.json 최상위가 객체가 아니다".to_string())?;

    if let Some(inc_extras) = snap.profile.get("extras").and_then(Value::as_array) {
        let mut merged: Vec<Value> = cur_map
            .get("extras")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in inc_extras {
            if !merged.contains(item) {
                merged.push(item.clone());
            }
        }
        cur_map.insert("extras".to_string(), Value::Array(merged));
    }
    if let Some(inc_orca) = snap.profile.get("orca").and_then(Value::as_object) {
        if let Some(roles_val) = inc_orca.get("roles") {
            let Some(roles_obj) = roles_val.as_object() else {
                return Err("orca.roles 필드가 객체가 아니다".to_string());
            };
            for (rk, rv) in roles_obj {
                if !ORCA_ROLES.contains(&rk.as_str()) || rv.as_str().is_none_or(str::is_empty) {
                    return Err(format!("허용되지 않는 orca.roles 항목이다: {rk}"));
                }
            }
        }
        let mut cur_orca = cur_map
            .get("orca")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (k, v) in inc_orca {
            if k != "vault" {
                cur_orca.insert(k.clone(), v.clone());
            }
        }
        cur_map.insert("orca".to_string(), Value::Object(cur_orca));
    }

    let encoded_prof = format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(cur_map)).map_err(|e| e.to_string())?
    );
    let rules_root = profile_root.join("rules");
    fs::create_dir_all(&rules_root).map_err(|e| e.to_string())?;

    let mut backups: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(exact_rels.len());
    for rel in &exact_rels {
        let full = profile_root.join(rel);
        let prev = if full.exists() {
            Some(fs::read(&full).map_err(|e| e.to_string())?)
        } else {
            None
        };
        backups.push((full, prev));
    }

    let msg = format!(
        "profile: import {} rules from {src_filename}",
        snap.rules.len()
    );
    let commit_step = (|| -> Result<Option<String>, String> {
        write_atomic_bytes(
            &profile_root.join("profile.json"),
            encoded_prof.as_bytes(),
            false,
        )
        .map_err(|e| e.to_string())?;
        for (name, body) in &snap.rules {
            write_atomic_bytes(&rules_root.join(name), body.as_bytes(), false)
                .map_err(|e| e.to_string())?;
        }

        let mut add_args = vec!["add", "-A", "--"];
        for rel in &exact_rels {
            add_args.push(rel.as_str());
        }
        run_profile_git_at(&profile_root, &add_args, None).map_err(|e| e.to_string())?;

        let mut st_args = vec!["status", "--porcelain", "--"];
        for rel in &exact_rels {
            st_args.push(rel.as_str());
        }
        let st = run_profile_git_at(&profile_root, &st_args, None).map_err(|e| e.to_string())?;
        if st.stdout_utf8_lossy().trim().is_empty() {
            return Ok(None);
        }

        let mut commit_args = vec!["commit", "-m", msg.as_str(), "--"];
        for rel in &exact_rels {
            commit_args.push(rel.as_str());
        }
        run_profile_git_at(&profile_root, &commit_args, None).map_err(|e| e.to_string())?;
        let head = run_profile_git_at(&profile_root, &["rev-parse", "HEAD"], None)
            .map_err(|e| e.to_string())?
            .stdout_utf8_lossy()
            .trim()
            .to_ascii_lowercase();
        Ok(Some(head))
    })();

    let committed_sha = match commit_step {
        Ok(sha_opt) => sha_opt,
        Err(err) => {
            for (path, prev) in &backups {
                match prev {
                    Some(bytes) => {
                        let _ = write_atomic_bytes(path, bytes, false);
                    }
                    None => {
                        let _ = fs::remove_file(path);
                    }
                }
            }
            let mut reset_args = vec!["reset", "-q", "--"];
            for rel in &exact_rels {
                reset_args.push(rel.as_str());
            }
            let _ = run_profile_git_at(&profile_root, &reset_args, None);
            return Err(err);
        }
    };

    let mut audit_err = None;
    if let Some(ref head) = committed_sha {
        if let Err(err) = record_commit(&held, head, &msg) {
            audit_err = Some(err);
        }
    }

    Ok((
        ProfileImportOutcome {
            committed_sha,
            commit_message: msg,
            rule_count: snap.rules.len(),
        },
        audit_err,
    ))
}
