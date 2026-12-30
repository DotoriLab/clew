//! V5-11 `~/.clew/backup/` 최근 10개 상한 · 오래된 순 정리 · 고정 스냅샷/흩어진 옛 백업 보존 회귀 시험.

use std::fs;
use std::path::PathBuf;

use clew_contracts::serde_json::{Map, Value};
use clew_kernel::backup::{
    backup_root_at, create_backup_snapshot_at, list_rotating_backups_at,
    parse_backup_stamp_and_seq, prune_backups_at, with_backup_run_at, MAX_BACKUPS,
};
use clew_kernel::pack_store::MARK;
use clew_kernel::pack_store_write::{
    backup_folder_at, copy_skill_tree_with_mark, dispose_pack_folder_at,
};
use clew_platform::{os_temp_candidates, real_account_home};

fn make_temp_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v511-bak-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn backup_cap_keeps_latest_10_prunes_oldest_first_and_never_touches_scattered_or_shim_backups() {
    assert_eq!(MAX_BACKUPS, 10);
    assert_eq!(
        parse_backup_stamp_and_seq("20261228T000000Z"),
        Some(("20261228T000000Z".to_string(), 0))
    );
    assert_eq!(
        parse_backup_stamp_and_seq("lenses-20261228T000000Z-12.json"),
        Some(("20261228T000000Z".to_string(), 12))
    );

    let sb = make_temp_sandbox("cap");
    let home = sb.join("home");
    fs::create_dir_all(&home).unwrap();

    // 1) 건드리면 안 되는 에이전트 폴더의 흩어진 옛 백업 4종 + V4-06 고정 PATH/shim 스냅샷 시드
    let scattered = [
        home.join(".claude").join("settings.json.bak"),
        home.join(".claude").join(".CLAUDE.md.clew-bak"),
        home.join(".codex").join("config.toml.bak.1"),
        home.join(".gemini")
            .join("config")
            .join("hooks.json.backup"),
    ];
    for p in &scattered {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"keep-scattered-legacy-backup").unwrap();
    }
    let pinned_shim_snap = backup_root_at(&home)
        .join("shim")
        .join("path_shim_snapshot.json");
    fs::create_dir_all(pinned_shim_snap.parent().unwrap()).unwrap();
    fs::write(&pinned_shim_snap, br#"{"v":1,"pinned":true}"#).unwrap();

    // 2) 서로 다른 시각 8건 + 동일 초(`-1` ~ `-6`, 두 자릿수 순번 정렬 검증 포함) 스냅샷/팩 폴더 혼합 총 15건 생성
    let mut created = Vec::new();
    for minute in 0..8u32 {
        let ts = format!("2026-12-28T01:{minute:02}:00Z");
        let p = create_backup_snapshot_at(&home, "cfg", format!("m{minute}").as_bytes(), Some(&ts))
            .unwrap();
        created.push(p);
    }
    for seq_idx in 0..7u32 {
        if seq_idx == 3 {
            let pack_src = sb.join("modified_pack");
            fs::create_dir_all(&pack_src).unwrap();
            fs::write(pack_src.join("SKILL.md"), b"user-modified").unwrap();
            let p = backup_folder_at(
                &home,
                &pack_src,
                "custom-pack",
                Some("2026-12-28T02:00:00Z"),
            )
            .unwrap();
            clew_kernel::backup::finish_backup_after_replace_at(&home, &p);
            created.push(p);
        } else {
            let p = create_backup_snapshot_at(
                &home,
                "same-sec",
                format!("s{seq_idx}").as_bytes(),
                Some("2026-12-28T02:00:00Z"),
            )
            .unwrap();
            created.push(p);
        }
    }
    assert_eq!(created.len(), 15);

    // 3) 정확히 최신 10개(인덱스 5..15)만 살아남고 가장 오래된 5개(인덱스 0..5)가 순서대로 정리되었는지 확인!
    let remaining = list_rotating_backups_at(&home).unwrap();
    assert_eq!(remaining.len(), MAX_BACKUPS);
    for old_deleted in &created[0..5] {
        assert!(
            !old_deleted.exists(),
            "오래된 백업이 정리되어야 함: {}",
            old_deleted.display()
        );
    }
    for recent_kept in &created[5..15] {
        assert!(
            recent_kept.exists(),
            "최근 10개 백업은 모두 보존되어야 함: {}",
            recent_kept.display()
        );
    }

    // 4) 소유자 전용 ACL 적용 확인
    #[cfg(windows)]
    assert!(
        clew_platform::verify_owner_only_dacl(&backup_root_at(&home)).unwrap(),
        "~/.clew/backup 루트에 소유자 전용 DACL이 적용되어야 함"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(backup_root_at(&home))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    // 5) 흩어진 옛 백업 및 고정 shim 스냅샷은 1바이트도 건드리지 않아야 한다.
    for p in &scattered {
        assert_eq!(fs::read(p).unwrap(), b"keep-scattered-legacy-backup");
    }
    assert_eq!(
        fs::read(&pinned_shim_snap).unwrap(),
        br#"{"v":1,"pinned":true}"#
    );

    // 추가 정리 호출 시 10개 이하이므로 삭제 0건
    assert!(prune_backups_at(&home, MAX_BACKUPS).unwrap().is_empty());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn moving_12_user_modified_packs_in_same_second_preserves_all_12_and_prunes_old_backups_once_at_end(
) {
    let sb = make_temp_sandbox("same-run-12");
    let home = sb.join("home");
    let skills_root = home.join(".claude").join("skills");
    let staged_clean = sb.join("staged_clean");
    fs::create_dir_all(&skills_root).unwrap();
    fs::create_dir_all(&staged_clean).unwrap();
    fs::write(staged_clean.join("SKILL.md"), b"clean-v2\n").unwrap();

    // 1) 이전 실행에서 만들어진 오래된 백업 6개를 먼저 시드한다.
    let mut old_backups = Vec::new();
    for idx in 0..6u32 {
        let ts = format!("2026-12-27T10:{idx:02}:00Z");
        let old = create_backup_snapshot_at(
            &home,
            "prev-run",
            format!("old-{idx}").as_bytes(),
            Some(&ts),
        )
        .unwrap();
        old_backups.push(old);
    }
    assert_eq!(list_rotating_backups_at(&home).unwrap().len(), 6);

    // 2) 같은 초(`2026-12-28T03:00:00Z`)에 사용자 수정 팩 12개를 준비한다 (6개는 교체, 6개는 dispose).
    let mut pack_dirs = Vec::new();
    for idx in 0..12usize {
        let pdir = skills_root.join(format!("mod-pack-{idx:02}"));
        fs::create_dir_all(&pdir).unwrap();
        fs::write(
            pdir.join(MARK),
            format!(
                "{{\"v\":1,\"name\":\"mod-pack-{idx:02}\",\"source\":\"local\",\"commit\":null,\"license\":\"MIT\",\"files\":{{\"SKILL.md\":\"{}\"}}}}\n",
                "0".repeat(64)
            ),
        )
        .unwrap();
        fs::write(
            pdir.join("SKILL.md"),
            format!("user-modified-content-{idx:02}\n").as_bytes(),
        )
        .unwrap();
        pack_dirs.push(pdir);
    }

    let same_second = Some("2026-12-28T03:00:00Z");
    let mut warnings = Vec::new();
    let mut base_mark = Map::new();
    base_mark.insert("name".to_string(), Value::String("mod-pack".to_string()));
    base_mark.insert("source".to_string(), Value::String("local".to_string()));
    base_mark.insert("commit".to_string(), Value::Null);
    base_mark.insert("license".to_string(), Value::String("MIT".to_string()));

    with_backup_run_at(&home, || -> Result<(), String> {
        for (idx, pdir) in pack_dirs.iter().enumerate() {
            if idx < 6 {
                copy_skill_tree_with_mark(
                    &home,
                    &staged_clean,
                    pdir,
                    &base_mark,
                    true,
                    &mut warnings,
                    same_second,
                )?;
            } else {
                dispose_pack_folder_at(
                    &home,
                    pdir,
                    &format!("mod-pack-{idx:02}"),
                    &mut warnings,
                    same_second,
                )
                .map_err(|e| e.to_string())?;
            }
            // 실행 도중에는 이전 실행 백업 6개조차 아직 지워지지 않아야 한다(실행 끝 1회만 정리!).
            let mid_count = list_rotating_backups_at(&home).unwrap().len();
            assert_eq!(
                mid_count,
                6 + idx + 1,
                "실행 도중에는 백업 정리가 일어나면 안 됨 (idx={idx})"
            );
        }
        Ok(())
    })
    .unwrap();

    // 3) 실행 끝 1회 정리 후: 이전 실행의 백업 6개는 모두 정리되고,
    //    이번 실행에서 같은 초에 옮긴 사용자 수정 팩 12개는 단 하나도 유실되지 않고 12개 전부 보존되어야 한다!
    assert_eq!(warnings.len(), 12);
    for old in &old_backups {
        assert!(
            !old.exists(),
            "이전 실행의 오래된 백업은 실행 끝에 정리되어야 함: {}",
            old.display()
        );
    }
    let remaining = list_rotating_backups_at(&home).unwrap();
    assert_eq!(
        remaining.len(),
        12,
        "이번 실행에서 옮긴 12개 수정 팩 백업이 모두 보존되어야 함: {remaining:?}"
    );
    for idx in 0..12usize {
        let expected_text = format!("user-modified-content-{idx:02}\n");
        let found = remaining.iter().any(|bak| {
            fs::read_to_string(bak.join("SKILL.md"))
                .map(|s| s == expected_text)
                .unwrap_or(false)
        });
        assert!(found, "mod-pack-{idx:02} 백업 본문이 보존되어야 함");
    }

    // 4) 실행 도중 실패(Err)가 나면 실행 끝 정리가 수행되지 않아 기존 백업도 유실되지 않는지 확인한다.
    let res_err: Result<(), &str> = with_backup_run_at(&home, || {
        let extra_src = sb.join("extra_fail_pack");
        fs::create_dir_all(&extra_src).unwrap();
        fs::write(extra_src.join("SKILL.md"), b"keep-on-err").unwrap();
        let _ = backup_folder_at(&home, &extra_src, "extra-pack", same_second).unwrap();
        Err("교체 도중 실패 시뮬레이션")
    });
    assert!(res_err.is_err());
    assert_eq!(
        list_rotating_backups_at(&home).unwrap().len(),
        13,
        "교체 실패 시 어떤 백업도 정리·삭제되면 안 됨"
    );

    let _ = fs::remove_dir_all(&sb);
}
