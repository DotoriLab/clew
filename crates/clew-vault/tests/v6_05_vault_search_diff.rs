//! V6-05 · V7-02 `clew-vault` 순수 Rust 직접 훑기 검색 자기완결 회귀 시험.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::time::UNIX_EPOCH;

use clew_kernel::atomic::is_link;
use clew_vault::{
    clean_snippet, extract_note_title, format_search_output, reindex_at, search_at, search_cli_at,
    search_in_vault, VaultSearchError, INDEX_FILENAME, MAX_FILE_BYTES,
};

fn make_sandbox(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("clew-v605-vault-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_profile_json(home: &Path, vault: Option<&Path>) {
    let pdir = home.join(".clew").join("profile");
    fs::create_dir_all(&pdir).unwrap();
    let content = match vault {
        Some(v) => {
            let escaped = v
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            format!("{{\n  \"language\": \"ko\",\n  \"agents\": [\"claude\"],\n  \"orca\": {{\n    \"vault\": \"{escaped}\"\n  }}\n}}\n")
        }
        None => "{\n  \"language\": \"ko\",\n  \"agents\": [\"claude\"]\n}\n".to_string(),
    };
    fs::write(pdir.join("profile.json"), content).unwrap();
}

fn populate_sample_vault(vault: &Path) {
    for sub in ["wiki", "project", "archive", "daily"] {
        fs::create_dir_all(vault.join(sub)).unwrap();
    }
    fs::write(
        vault.join("wiki").join("auth.md"),
        "# 인증 토큰 설계\n\n액세스 토큰을 만료 전에 갱신하고, 훅(hook)으로 검증한다.\n",
    )
    .unwrap();
    fs::write(
        vault.join("project").join("clew.md"),
        "---\ntitle: Clew 아키텍처\n---\n\nFTS5 특수문자 예시: key:value -flag (group) *wild* \"quoted\".\nLightweight SQLite trigram search engine.\n",
    )
    .unwrap();
    fs::write(
        vault.join("archive").join("old_note.md"),
        "# 과거 메모\n\n인증과 분리된 토큰을 보관하던 구형 방식.\n",
    )
    .unwrap();
    fs::write(
        vault.join("daily").join("ignored.md"),
        "# 일상 메모\n\n인증 토큰이 여기 있어도 대상 폴더 밖이라 검색되지 않는다.\n",
    )
    .unwrap();
}

fn snapshot_tree(root: &Path) -> BTreeMap<String, (u128, Vec<u8>)> {
    fn walk(base: &Path, cur: &Path, out: &mut BTreeMap<String, (u128, Vec<u8>)>) {
        let Ok(rd) = fs::read_dir(cur) else {
            return;
        };
        for entry in rd.filter_map(Result::ok) {
            let p = entry.path();
            if is_link(&p) {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.is_file() {
                let mtime_ns = fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, (mtime_ns, fs::read(&p).unwrap()));
            }
        }
    }
    let mut map = BTreeMap::new();
    walk(root, root, &mut map);
    map
}

fn create_dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return true;
        }
        Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

#[test]
fn short_korean_ascii_word_boundary_case_insensitive_and_special_chars() {
    let sb = make_sandbox("short");
    let home = sb.join("home");
    let local = sb.join("local");
    let vault = sb.join("vault");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&vault).unwrap();
    write_profile_json(&home, Some(&vault));
    populate_sample_vault(&vault);

    // UTF-8 BOM + 다중 바이트 한글 frontmatter 키 안전성 검증
    fs::write(
        vault.join("wiki").join("gate.md"),
        "\u{feff}---\na한글키: 값\ntitle: 관문 문서\n---\n# 관문\n\nfail-closed 방식으로 막는다. mail 서버, Kaiser 표기.\n",
    )
    .unwrap();
    fs::write(
        vault.join("wiki").join("agent.md"),
        "# 에이전트\n\nfail-closed 관문 뒤에 AI agent를 붙인다.\n",
    )
    .unwrap();
    assert_eq!(
        extract_note_title("---\na한글키: 값\ntitle: 한글제목\n---\n본문\n", "fb"),
        "한글제목"
    );

    let before = snapshot_tree(&vault);

    // 1글자·2글자 한글 및 조사 결합
    let one_ko = search_at(&home, "훅", 10).unwrap();
    assert_eq!(one_ko.len(), 1);
    assert_eq!(one_ko[0].rel_path, "wiki/auth.md");
    assert!(one_ko[0].snippet.contains("[훅]"));

    let two_ko = search_at(&home, "토큰", 10).unwrap();
    let two_paths: Vec<&str> = two_ko.iter().map(|h| h.rel_path.as_str()).collect();
    assert_eq!(two_paths, vec!["wiki/auth.md", "archive/old_note.md"]);

    let josa = search_at(&home, "토큰을", 10).unwrap();
    assert_eq!(josa.len(), 2);

    // 1~2글자 영문 대소문자 무시 + 단어 경계("fail"/"mail"/"Kaiser" 제외)
    for q in ["AI", "ai", "Ai"] {
        let hits = search_at(&home, q, 10).unwrap();
        assert_eq!(hits.len(), 1, "query={q}");
        assert_eq!(hits[0].rel_path, "wiki/agent.md");
        assert!(hits[0].snippet.contains("[AI]"));
    }
    let mixed = search_at(&home, "AI 관문", 10).unwrap();
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0].rel_path, "wiki/agent.md");

    // 대소문자 무시 영문 + FTS5/정규식 특수문자 리터럴 검색
    for q in [
        "TRIGRAM",
        "trigram",
        "key:value",
        "-flag",
        "(group)",
        "*wild*",
        "\"quoted\"",
    ] {
        let hits = search_at(&home, q, 10).unwrap();
        assert_eq!(hits.len(), 1, "special query={q}");
        assert_eq!(hits[0].rel_path, "project/clew.md");
        assert_eq!(hits[0].title, "Clew 아키텍처");
    }
    for hostile in ["\"\"\"", "***", "(((", "----", ":::", "a:b -c (d) * \"e\""] {
        assert!(search_at(&home, hostile, 10).unwrap().is_empty());
    }

    // limit 적용 및 CLI 포맷 확인
    let limited = search_at(&home, "토큰", 1).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].rel_path, "wiki/auth.md");
    let rendered = format_search_output("토큰", &limited);
    assert!(rendered.starts_with("wiki/auth.md  인증 토큰 설계\n  "));
    assert!(!rendered.contains(&vault.to_string_lossy().into_owned()));

    // 볼트 완전 읽기 전용 불변 및 로컬 캐시 미생성 검증
    assert_eq!(before, snapshot_tree(&vault));
    assert!(!local.join(INDEX_FILENAME).exists());

    let _ = fs::remove_dir_all(&sb);
}

#[test]
fn rejects_links_skips_oversized_strips_ansi_and_cleans_legacy_cache_on_reindex() {
    let sb = make_sandbox("edge");
    let home = sb.join("home");
    let local = sb.join("local");
    let vault = sb.join("vault");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&vault).unwrap();
    write_profile_json(&home, Some(&vault));
    populate_sample_vault(&vault);

    // 정확히 512KB는 허용, 512KB + 1바이트는 건너뛰기
    let exact_prefix = "# 경계통과\nexact512kbmarker ";
    let exact_pad = "a".repeat(MAX_FILE_BYTES - exact_prefix.len());
    fs::write(
        vault.join("wiki").join("exact.md"),
        format!("{exact_prefix}{exact_pad}"),
    )
    .unwrap();

    let huge_prefix = "# 초대형\nhuge512kbmarker ";
    let huge_pad = "b".repeat(MAX_FILE_BYTES + 1 - huge_prefix.len());
    fs::write(
        vault.join("wiki").join("huge.md"),
        format!("{huge_prefix}{huge_pad}"),
    )
    .unwrap();

    assert_eq!(
        search_in_vault(&vault, "exact512kbmarker", 10)
            .unwrap()
            .len(),
        1
    );
    assert!(search_in_vault(&vault, "huge512kbmarker", 10)
        .unwrap()
        .is_empty());

    // 볼트 밖 폴더를 가리키는 정션/심볼릭 링크 거부(하위 폴더 & 볼트 루트)
    let outside = sb.join("outside");
    fs::create_dir_all(outside.join("wiki")).unwrap();
    fs::write(
        outside.join("wiki").join("leak.md"),
        "# 외부유출\n\n외부정션유출표식\n",
    )
    .unwrap();
    let link_sub = vault.join("wiki").join("linked_out");
    assert!(create_dir_link(&outside.join("wiki"), &link_sub));
    assert!(search_in_vault(&vault, "외부정션유출표식", 10)
        .unwrap()
        .is_empty());

    let linked_vault = sb.join("linked_vault_root");
    assert!(create_dir_link(&outside, &linked_vault));
    let link_err = search_in_vault(&linked_vault, "외부", 10).unwrap_err();
    assert!(link_err.to_string().contains("심볼릭 링크 · 정션"));

    // ANSI CSI / OSC / Fe 및 제어 문자 제거
    let raw =
        "앞쪽 \x1b[31m위험색상\x1b[0m \x1b]0;악성제목\x07 \x1bM중간\x00널\x07벨\x7f삭제\n다음줄";
    let cleaned = clean_snippet(raw);
    assert!(!cleaned.contains('\x1b'));
    assert!(!cleaned.contains('\0'));
    assert!(!cleaned.contains('\x07'));
    assert!(!cleaned.contains('\x7f'));
    assert!(!cleaned.contains("[31m"));
    assert!(cleaned.contains("위험색상"));
    assert!(cleaned.contains("다음줄"));

    fs::write(
        vault.join("wiki").join("ansi.md"),
        "# ANSI 테스트\n\n안전 \x1b[31m이스케이프주입\x1b[0m 본문\x07 끝.\n",
    )
    .unwrap();
    let ansi_hits = search_in_vault(&vault, "이스케이프주입", 10).unwrap();
    assert_eq!(ansi_hits.len(), 1);
    assert!(!ansi_hits[0].snippet.contains('\x1b'));
    assert!(!ansi_hits[0].snippet.contains("[31m"));

    // 빈 검색어 · 잘못된 limit · 볼트 미설정 · profile 부재 오류 검증
    assert!(search_in_vault(&vault, "   \0  ", 10).unwrap().is_empty());
    assert!(matches!(
        search_cli_at(&home, "   ", 10),
        Err(VaultSearchError::EmptyQuery)
    ));
    assert!(matches!(
        search_in_vault(&vault, "토큰", 0),
        Err(VaultSearchError::InvalidLimit(0))
    ));

    // reindex: 구형 SQLite 파생 캐시(+ -wal, -shm) 정리 및 안내 반환
    fs::write(local.join("vault_index.sqlite3"), b"legacy-db").unwrap();
    fs::write(local.join("vault_index.sqlite3-wal"), b"legacy-wal").unwrap();
    fs::write(local.join("vault_index.sqlite3-shm"), b"legacy-shm").unwrap();
    let rep = reindex_at(&home, &local).unwrap();
    assert_eq!(rep.removed_cache_files.len(), 3);
    assert!(rep.removed_any());
    assert!(rep.message.contains("직접 훑기"));
    assert!(!local.join("vault_index.sqlite3").exists());
    assert!(!local.join("vault_index.sqlite3-wal").exists());

    // 캐시가 이미 없는 상태의 reindex 재호출도 안전하게 안내 반환
    let rep2 = reindex_at(&home, &local).unwrap();
    assert!(!rep2.removed_any());
    assert!(rep2.message.contains("직접 훑기"));

    // orca.vault 미설정 및 profile.json 부재 오류
    write_profile_json(&home, None);
    let unconf = search_cli_at(&home, "토큰", 10).unwrap_err();
    assert!(unconf.to_string().contains("orca.vault"));
    assert!(reindex_at(&home, &local).is_err());

    let empty_home = sb.join("empty_home");
    fs::create_dir_all(&empty_home).unwrap();
    let missing_prof = search_cli_at(&empty_home, "토큰", 10).unwrap_err();
    assert!(missing_prof.is_missing_profile());
    assert!(missing_prof
        .format_cli_error("search")
        .contains("clew init"));

    let _ = fs::remove_dir_all(&sb);
}
