//! V7-04 (R2-N-07): `mask.rs`가 하드코딩 접두어 배열 없이 `clew-security` 정본 규칙을 부르는지 검증한다.

use clew_contracts::ValueKind;
use clew_security::scan_secrets;
use clew_ui::mask;

const MASK_RS_SRC: &str = include_str!("../src/mask.rs");

fn has_policy_secret(text: &str) -> bool {
    scan_secrets(text, &[]).iter().any(|hit| {
        matches!(
            hit.kind,
            ValueKind::Token
                | ValueKind::PrivateKey
                | ValueKind::SecretAssign
                | ValueKind::Email
                | ValueKind::HomePath
                | ValueKind::UncPath
        )
    })
}

#[test]
fn mask_rs_has_no_hardcoded_secret_prefix_table() {
    assert!(
        !MASK_RS_SRC.contains("SECRET_PREFIXES"),
        "mask.rs에 자체 하드코딩 접두어 상수가 남아 있으면 안 됨"
    );
    for legacy_prefix in [
        "\"ghp_\"",
        "\"github_pat_\"",
        "\"AKIA\"",
        "\"AIza\"",
        "\"xoxb-\"",
    ] {
        assert!(
            !MASK_RS_SRC.contains(legacy_prefix),
            "mask.rs에 비밀 접두어 리터럴({legacy_prefix})이 남아 있으면 안 됨"
        );
    }
    assert!(
        MASK_RS_SRC.contains("clew_security"),
        "mask.rs는 clew-security를 직접 호출해야 함"
    );
}

#[test]
fn mask_text_delegates_to_clew_security_for_tokens_keys_assigns_and_urls() {
    let glpat = ["glpat-", "1234567890", "abcdefghij12"].concat();
    let sk = ["sk-", "proj-AAAA1111", "BBBB2222"].concat();
    let ghp = ["ghp_", "1234567890abcdef", "1234567890abcdef12"].concat();
    let pem = ["-----BEGIN ", "RSA PRIVATE ", "KEY-----"].concat();
    let assign_val = ["Abcd", "Efgh", "1234", "5678", "Xy"].concat();
    let assign_inline = format!("api_key={assign_val}");
    let assign_spaced = format!("api_key = \"{assign_val}\"");
    let url_pw = ["https://alice:", "Sup3rS3cr3t9", "@git.internal/repo.git"].concat();
    let email = ["alice.dev", "@", "corp-mail.io"].concat();

    for sample in [
        format!("내 스킬 설명 token {sk}"),
        format!("배포 토큰 {glpat} 안내"),
        format!("깃허브 {ghp}"),
        format!("키 헤더 {pem}"),
        format!("설정 {assign_inline} 유지"),
        format!("설정 {assign_spaced} 유지"),
        format!("원격 {url_pw}"),
        format!("문의 {email}"),
    ] {
        assert!(
            has_policy_secret(&sample),
            "원문 표본은 clew-security가 탐지해야 함: {sample}"
        );
        let masked = mask::text(&sample);
        assert!(
            !has_policy_secret(&masked),
            "마스킹 결과에 비밀·식별자가 남으면 안 됨: {masked}"
        );
    }

    // 무해한 설명 · 공개 저장소 주소 · 줄바꿈 diff 모양은 보존해야 한다.
    let skill_masked = mask::text(&format!("내 스킬 설명 token {sk}"));
    assert!(skill_masked.starts_with("내 스킬 설명"));
    assert!(!skill_masked.contains(&sk));

    assert_eq!(
        mask::text("https://github.com/DietrichGebert/ponytail.git"),
        "https://github.com/DietrichGebert/ponytail.git"
    );
    let diff = format!("+ 안전 규칙 줄\n+ {glpat}");
    let masked_diff = mask::text(&diff);
    assert!(
        masked_diff.contains('\n'),
        "여러 줄 diff 줄바꿈 보존: {masked_diff}"
    );
    assert!(masked_diff.starts_with("+ 안전 규칙 줄\n"));
    assert!(!masked_diff.contains(&glpat));

    // 접두어 없는 32자 이상 영숫자+숫자 혼합 장문 불투명 토큰도 보조 규칙으로 가려야 한다.
    let opaque_32 = ["customOpaqueKey", "9988776655", "AbCdEfGhIjKl"].concat();
    assert!(opaque_32.len() >= 32);
    let masked_opaque = mask::text(&format!("웹훅 키 {opaque_32} 끝"));
    assert_eq!(masked_opaque, "웹훅 키 *** 끝");
}
