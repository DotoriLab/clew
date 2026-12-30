//! V5-04 · V7-02 쓰기 커널 `region` 속성·회귀 시험:
//! 관리 구간 밖 사용자 바이트 불변, 왕복 복원, 멱등성, 마커 손상·비UTF-8 거부, BOM·CRLF 보존 검증.

use std::fs;
use std::path::PathBuf;

use clew_kernel::region::{
    apply_region, delete_if_created_by_region, remove_region, remove_region_file,
    write_region_file, RegionError,
};
use clew_platform::{os_temp_candidates, real_account_home};

fn make_sandbox(tag: &str) -> PathBuf {
    let base = real_account_home()
        .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("clew-v504-reg-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn region_property_preserves_user_bytes_bom_crlf_and_rejects_corrupt_markers() {
    let samples: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("bom_only", b"\xef\xbb\xbf".to_vec()),
        (
            "lf_user",
            "# 사용자 규칙\n- 한글 UTF-8 항목\n".as_bytes().to_vec(),
        ),
        (
            "crlf_no_trailing_nl",
            "# Windows 규칙\r\n본문 끝 개행 없음".as_bytes().to_vec(),
        ),
        (
            "bom_crlf_inline_mention",
            "\u{feff}# 안내\r\n문장 안의 `<!-- BEGIN CLEW -->` 언급은 마커가 아니다.\r\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "existing_middle_lf",
            "머리글\n<!-- BEGIN CLEW -->\n옛 규칙\n<!-- END CLEW -->\n꼬리글\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "existing_middle_crlf_trailing_ws",
            "앞줄\r\n<!-- BEGIN CLEW --> \t\r\n옛 내용\r\n<!-- END CLEW -->  \r\n뒷줄"
                .as_bytes()
                .to_vec(),
        ),
        ("broken_only_begin", b"<!-- BEGIN CLEW -->\n".to_vec()),
        (
            "broken_reversed",
            b"<!-- END CLEW -->\n<!-- BEGIN CLEW -->\n".to_vec(),
        ),
        ("invalid_utf8", vec![0xff, 0xfe, b'\n']),
    ];

    let bodies = [
        "새 규칙 1줄",
        "\n\n한글 다중 줄\r\n둘째 줄: `코드` · 기호\n\n",
        "",
        "금지 마커 포함\n<!-- BEGIN CLEW -->\n오류",
    ];

    // 1) 속성 검증: 기존 마커가 없는 정상 UTF-8 사용자 문서에 apply_region -> remove_region 왕복 시 원본 바이트 100% 복원
    for (name, raw) in &samples {
        if std::str::from_utf8(raw).is_ok()
            && !name.starts_with("existing_")
            && !name.starts_with("broken_")
            && !raw.is_empty()
            && raw.as_slice() != b"\xef\xbb\xbf"
        {
            let applied = apply_region(raw, "관리 본문\n둘째 줄").expect("apply");
            let restored = remove_region(&applied).expect("remove");
            assert_eq!(
                &restored, raw,
                "apply -> remove 왕복 후 사용자 원본 바이트 불변 위반 ({name})"
            );
        }
    }

    // 2) 순수 Rust 골든 불변식: 손상 마커/비UTF-8/본문 내 마커 거부, BOM·개행 보존, 재적용 멱등성
    for (s_name, raw) in &samples {
        let is_broken_marker = s_name.starts_with("broken_");
        let is_invalid_utf8 = *s_name == "invalid_utf8";
        let is_bad_doc = is_broken_marker || is_invalid_utf8;
        let has_bom = raw.starts_with(b"\xef\xbb\xbf");
        let uses_crlf = raw.windows(2).any(|w| w == b"\r\n");

        if is_broken_marker {
            assert!(
                remove_region(raw).is_err(),
                "손상 마커 문서는 remove_region이 거부해야 함 ({s_name})"
            );
        } else if is_invalid_utf8 {
            assert_eq!(
                remove_region(raw).expect("마커 없는 비UTF-8 문서 remove_region 무변경"),
                *raw
            );
        } else {
            let removed = remove_region(raw).expect("정상 문서 remove_region");
            assert!(
                !String::from_utf8_lossy(&removed).contains("\n<!-- BEGIN CLEW -->\n"),
                "remove_region 뒤 독립 마커 줄이 남으면 안 됨 ({s_name})"
            );
        }

        for body in &bodies {
            let body_has_marker =
                body.contains("<!-- BEGIN CLEW -->") || body.contains("<!-- END CLEW -->");
            if is_bad_doc || body_has_marker {
                assert!(
                    apply_region(raw, body).is_err(),
                    "거부되어야 할 입력이 통과함 ({s_name}, {body:?})"
                );
            } else {
                let applied = apply_region(raw, body).expect("정상 입력 apply_region");
                assert_eq!(
                    applied.starts_with(b"\xef\xbb\xbf"),
                    has_bom,
                    "UTF-8 BOM 유무 보존 실패 ({s_name})"
                );
                if uses_crlf {
                    assert!(
                        applied.windows(2).any(|w| w == b"\r\n"),
                        "CRLF 개행 보존 실패 ({s_name})"
                    );
                }
                let reapplied = apply_region(&applied, body).expect("멱등 재적용");
                assert_eq!(reapplied, applied, "apply_region 멱등성 위반 ({s_name})");
            }
        }
    }

    // 기존 중간 구간 제거 시 앞·뒤 사용자 텍스트 정확 보존 검증
    assert_eq!(
        remove_region(samples[5].1.as_slice()).unwrap(),
        "머리글\n꼬리글\n".as_bytes()
    );
    assert_eq!(
        remove_region(samples[6].1.as_slice()).unwrap(),
        "앞줄\r\n뒷줄".as_bytes()
    );

    assert!(matches!(
        apply_region(b"ok\n", "<!-- END CLEW -->"),
        Err(RegionError::MarkerInBody)
    ));

    // 3) 파일 단위 원자 쓰기 및 빈 파일 자동 정리 검증
    let sb = make_sandbox("file");
    let reg_file = sb.join("CLAUDE.md");
    assert!(write_region_file(&reg_file, "규칙 본문", true).unwrap());
    assert!(!write_region_file(&reg_file, "규칙 본문", true).unwrap());
    assert!(remove_region_file(&reg_file, true).unwrap());
    assert!(delete_if_created_by_region(&reg_file).unwrap());
    assert!(!reg_file.exists());
    let _ = fs::remove_dir_all(&sb);
}
