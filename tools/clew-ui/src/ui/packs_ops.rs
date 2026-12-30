//! 외부 스킬 팩 원격 점검 · 미리보기 시점 스테이징 · 번들 고정 설치 (V7-04 · V7-05).

use std::path::{Path, PathBuf};

use clew_consent::Approval;
use clew_contracts::sha256_hex;
use clew_kernel::pack_store::{MAX_BYTES, MAX_FILES};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_packs::{
    check_updates_at, install_unlisted_staged_bundle_at, pack_state_at,
    stage_pack_bundle_with_options, stage_summary, targets_for_pack_at, PackManifestItem,
    PackUpdateStatus, StagedPackBundle, GIT_TIMEOUT,
};

use super::actions_exec::ExecutionOutput;

pub(super) struct StagedUpgradePreview {
    pub title: String,
    pub preview: String,
    pub targets: Vec<PathBuf>,
    pub fingerprint_digest: String,
    pub bundles: Vec<StagedPackBundle>,
}

/// `Preview` 단계에서 업데이트 가능한 외부 팩을 미리 스테이징해
/// 팩 이름 · 출처 URL · 40자 커밋 SHA · 파일/본문 요약과 고정된 `StagedPackBundle`을 돌려준다.
pub(super) fn stage_upgrade_packs_preview(home: &Path) -> Result<StagedUpgradePreview, String> {
    let profile = read_profile_repo_at(home)
        .map_err(|e| format!("packs 실패: {e} (profile이 없으면 `clew init`을 먼저 실행한다)"))?;
    let allow_file = is_temp_home_for(home, &[home]);
    let rows = check_updates_at(home, None, allow_file, GIT_TIMEOUT);
    if rows.is_empty() {
        return Err("설치된 외부 팩이 없다".into());
    }
    let mut updates = Vec::new();
    for row in rows {
        if row.status == PackUpdateStatus::CheckFailed {
            return Err(format!("{}: 원격 확인 실패 ({})", row.name, row.error));
        }
        if row.status == PackUpdateStatus::UpdateAvailable {
            updates.push(row);
        }
    }
    if updates.is_empty() {
        return Err("업데이트할 외부 팩이 없다 (모두 최신)".into());
    }

    let env_tmp = std::env::temp_dir();
    let custom_temp =
        is_temp_home_for(home, &[home, env_tmp.as_path()]).then_some(env_tmp.as_path());

    let mut preview_lines = Vec::new();
    let mut targets = vec![home.join(".clew")];
    let mut digest_material = String::new();
    let mut bundles = Vec::with_capacity(updates.len());

    for (idx, row) in updates.into_iter().enumerate() {
        if idx > 0 {
            preview_lines.push(String::new());
        }
        let pack = PackManifestItem {
            name: row.name.clone(),
            kind: "skill".to_string(),
            description: format!("외부 팩 업그레이드 ({})", row.name),
            source: row.source.clone(),
            commit: Some(row.latest.clone()),
            path: row.path.clone(),
            license: row.license.clone(),
            agents: profile.agents.clone(),
            bundle: None,
            bundle_path: None,
        };
        let bundle = stage_pack_bundle_with_options(
            None,
            &pack,
            allow_file,
            MAX_FILES,
            MAX_BYTES,
            GIT_TIMEOUT,
            custom_temp,
        )
        .map_err(|e| format!("{} 스테이징 실패: {e}", row.name))?;

        preview_lines.push(format!("팩: {} ({})", row.name, row.license));
        preview_lines.push(format!("출처: {}", row.source));
        preview_lines.push(format!("커밋: {} -> {}", row.current, row.latest));
        digest_material.push_str(&format!("{}:{}:{}:", row.name, row.source, row.latest));

        for (sub_pack, staged) in &bundle.items {
            if bundle.items.len() > 1 {
                preview_lines.push(format!("하위 스킬: {}", sub_pack.name));
            }
            for folder in targets_for_pack_at(home, sub_pack) {
                let state = pack_state_at(sub_pack, &folder).as_korean();
                preview_lines.push(format!("대상: {} ({state})", folder.display()));
                targets.push(folder);
            }
            let summary =
                stage_summary(staged).map_err(|e| format!("{} 요약 실패: {e}", sub_pack.name))?;
            preview_lines.extend(summary);
            for (rel, hash) in &staged.hashes {
                digest_material.push_str(&format!("{rel}={hash};"));
            }
        }
        bundles.push(bundle);
    }

    Ok(StagedUpgradePreview {
        title: format!("외부 번들 업그레이드 ({}개)", bundles.len()),
        preview: preview_lines.join("\n"),
        targets,
        fingerprint_digest: sha256_hex(digest_material.as_bytes()),
        bundles,
    })
}

/// `Preview`에서 확정·스테이징된 `bundles`만 설치한다 (`check_updates_at` 재호출 금지).
pub(super) fn apply_staged_pack_bundles(
    home: &Path,
    bundles: &mut [StagedPackBundle],
    approval: &Approval,
    test_now: Option<&str>,
) -> Result<ExecutionOutput, String> {
    if bundles.is_empty() {
        return Err("스테이징된 외부 팩 번들이 없다".into());
    }
    let mut upgraded = 0usize;
    for bundle in bundles.iter_mut() {
        let mut warnings = Vec::new();
        install_unlisted_staged_bundle_at(home, bundle, approval, &mut warnings, test_now)
            .map_err(|e| format!("packs 업그레이드 실패: {e}"))?;
        upgraded += 1;
    }
    Ok(ExecutionOutput::Banner(format!(
        "외부 번들 업그레이드 완료: {upgraded}개 갱신"
    )))
}

pub(super) fn check_packs_in_process(home: &Path) -> Result<String, String> {
    let allow_file = is_temp_home_for(home, &[home]);
    let rows = check_updates_at(home, None, allow_file, GIT_TIMEOUT);
    if rows.is_empty() {
        return Ok("설치된 외부 팩이 없다".into());
    }
    let mut lines = Vec::new();
    for row in rows {
        let cur: String = row.current.chars().take(7).collect();
        let lat: String = row.latest.chars().take(7).collect();
        lines.push(format!(
            "{}  {} -> {}  {}",
            row.name,
            if cur.is_empty() { "-" } else { &cur },
            if lat.is_empty() { "-" } else { &lat },
            row.status.as_korean()
        ));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_platform::{os_temp_candidates, real_account_home};
    use serde_json::json;
    use std::fs;
    use std::process::Command;

    fn run_git(repo: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn staged_bundle_remains_pinned_to_preview_commit_and_cleans_temp_on_drop() {
        let base = real_account_home()
            .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let sb = base.join(format!("clew-ui-packs-pin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sb);
        let home = sb.join("home");
        let upstream = sb.join("upstream");
        fs::create_dir_all(home.join(".clew/profile")).unwrap();
        fs::write(
            home.join(".clew/profile/profile.json"),
            r#"{"v":1,"agents":["claude"],"language":"ko","extras":[]}"#,
        )
        .unwrap();
        fs::create_dir_all(&upstream).unwrap();

        run_git(&upstream, &["init"]);
        run_git(&upstream, &["config", "user.name", "test"]);
        run_git(&upstream, &["config", "user.email", "noreply@example.com"]);

        let v1 = "---\ndescription: \"v1\"\n---\n초기 v1\n";
        fs::write(upstream.join("SKILL.md"), v1).unwrap();
        run_git(&upstream, &["add", "SKILL.md"]);
        run_git(&upstream, &["commit", "-m", "v1"]);
        let sha1 = run_git(&upstream, &["rev-parse", "HEAD"]);

        let posix = upstream.to_string_lossy().replace('\\', "/");
        let url = if posix.starts_with('/') {
            format!("file://{posix}")
        } else {
            format!("file:///{posix}")
        };
        let installed = home.join(".claude/skills/pinned-pack");
        fs::create_dir_all(&installed).unwrap();
        fs::write(installed.join("SKILL.md"), v1).unwrap();
        fs::write(
            installed.join(".clew-pack.json"),
            json!({
                "v": 1,
                "name": "pinned-pack",
                "source": url,
                "commit": sha1,
                "license": "MIT",
                "files": { "SKILL.md": sha256_hex(v1.as_bytes()) }
            })
            .to_string(),
        )
        .unwrap();

        let v2 = "---\ndescription: \"v2\"\n---\n확정된 v2 본문\n";
        fs::write(upstream.join("SKILL.md"), v2).unwrap();
        run_git(&upstream, &["add", "SKILL.md"]);
        run_git(&upstream, &["commit", "-m", "v2"]);
        let sha2 = run_git(&upstream, &["rev-parse", "HEAD"]);

        let staged_preview = stage_upgrade_packs_preview(&home).unwrap();
        assert!(staged_preview.preview.contains("확정된 v2 본문"));
        assert!(staged_preview.preview.contains(&sha2));
        let stage_temp = staged_preview.bundles[0].temp_dir().unwrap().to_path_buf();
        assert!(stage_temp.is_dir());

        // 스테이징 이후 업스트림에 v3가 올라와도 이미 스테이징된 번들의 커밋과 해시는 v2에 고정된다.
        let v3 = "---\ndescription: \"v3\"\n---\n승인 후 올라온 미검토 v3\n";
        fs::write(upstream.join("SKILL.md"), v3).unwrap();
        run_git(&upstream, &["add", "SKILL.md"]);
        run_git(&upstream, &["commit", "-m", "v3"]);

        let (ref item, ref staged) = staged_preview.bundles[0].items[0];
        assert_eq!(item.commit.as_deref(), Some(sha2.as_str()));
        let staged_bytes = fs::read(staged.source.join("SKILL.md")).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&staged_bytes).replace("\r\n", "\n"),
            v2
        );
        assert_eq!(staged.hashes["SKILL.md"], sha256_hex(&staged_bytes));

        drop(staged_preview);
        assert!(
            !stage_temp.exists(),
            "PendingMutation 취소·소멸 시 임시 스테이징 폴더가 자동 삭제되어야 함"
        );
        let _ = fs::remove_dir_all(&sb);
    }
}
