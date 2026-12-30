//! `clew-ui` 승인 게이트: 모든 변이 `Apply` 실행 직전에 `clew-consent`를 거쳐 `Approval`을 발급받는다 (V7-05).

use std::path::{Path, PathBuf};

use clew_consent::{
    request_approval_with_options_at, Approval, ApprovalTier, AssumeYesPolicy, ConsentRequest,
};

#[derive(Debug, Clone)]
pub struct ConsentRuntimeOptions {
    /// 임시 HOME 시험에서만 창 호출을 건너뛴다 (`clew-consent`가 실제 계정 HOME에서는 무시).
    pub force_no_window: bool,
    /// 임시 HOME 시험에서 등급 1 `TempHomeOnly` 자동 확인 여부 (등급 2에는 절대 적용하지 않음).
    pub test_tier1_assume_yes: bool,
    pub test_now: Option<String>,
}

impl Default for ConsentRuntimeOptions {
    fn default() -> Self {
        let force_no_window = std::env::var("CLEW_NO_WINDOW").ok().as_deref() == Some("1");
        Self {
            force_no_window,
            test_tier1_assume_yes: false,
            test_now: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConsentSpec {
    pub tier: ApprovalTier,
    pub action_id: String,
    pub policy: AssumeYesPolicy,
    pub title: String,
    pub summary: String,
    pub targets: Vec<PathBuf>,
}

impl ConsentSpec {
    pub fn new(
        tier: ApprovalTier,
        action_id: impl Into<String>,
        policy: AssumeYesPolicy,
        title: impl Into<String>,
        summary: impl Into<String>,
        targets: Vec<PathBuf>,
    ) -> Self {
        Self {
            tier,
            action_id: action_id.into(),
            policy,
            title: title.into(),
            summary: summary.into(),
            targets,
        }
    }
}

/// `clew-consent`를 호출해 정식 `Approval`을 발급받는다.
/// 등급 2는 임시 HOME · 무인 모드에서도 절대 자동 승인되지 않으며 OS 인증이 없으면 거부된다.
pub fn acquire_consent_at(
    home: &Path,
    spec: &ConsentSpec,
    opts: &ConsentRuntimeOptions,
) -> Result<Approval, String> {
    let targets = if spec.targets.is_empty() {
        vec![home.join(".clew")]
    } else {
        spec.targets.clone()
    };
    let assume_yes = opts.test_tier1_assume_yes
        && spec.tier == ApprovalTier::Tier1
        && spec.policy != AssumeYesPolicy::Forbidden;

    let req = ConsentRequest::new(spec.tier, &spec.action_id, &spec.title, &spec.summary)
        .with_assume_yes(assume_yes)
        .with_assume_yes_policy(spec.policy)
        .with_targets(targets);

    let approval = request_approval_with_options_at(
        home,
        &req,
        opts.force_no_window,
        true,
        opts.test_now.as_deref(),
    )
    .map_err(|err| {
        format!(
            "등급 {} 승인 거부 ({}): {err}",
            spec.tier.as_u8(),
            spec.action_id
        )
    })?;

    if approval.tier() < spec.tier {
        return Err(format!(
            "등급 {} 이상의 승인이 필요하다 (실제 등급: {})",
            spec.tier.as_u8(),
            approval.tier().as_u8()
        ));
    }
    Ok(approval)
}
