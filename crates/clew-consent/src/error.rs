//! `clew-consent` 오류 타입 (`clew _consent` 종료 코드 2 · 3 분기 정합).

use std::fmt;
use std::path::PathBuf;

use clew_contracts::{ApprovalTier, ContractError};
use clew_kernel::profile_git::GitError;
use clew_kernel::KernelLockError;

#[derive(Debug)]
pub enum ConsentError {
    /// 등급 2(또는 `--yes` 금지 정책)에 `--yes`를 전달한 위반 (`clew _consent` exit 2).
    AssumeYesForbidden { tier: ApprovalTier, action: String },
    /// 알려진 고위험 동작에 낮은 등급을 요청한 위반 (`clew _consent` exit 2).
    TierViolation {
        requested: ApprovalTier,
        minimum: ApprovalTier,
        action: String,
    },
    /// 계약/인자 형식 위반 (`clew _consent` exit 2).
    Contract(ContractError),
    /// 사용자가 대화 상자 · OS 인증 · 난수 코드에서 취소하거나 틀린 값을 입력함 (`clew _consent` exit 3).
    Denied { tier: ApprovalTier, action: String },
    /// 무인/비대화형/헤드리스 환경에서 사람 확인을 받을 수 없어 거부됨 (`clew _consent` exit 3).
    UnattendedRejected {
        tier: ApprovalTier,
        action: String,
        reason: String,
    },
    /// 감사 기록 · 표식 · 부모 폴더가 심볼릭 링크 · 정션 · 하드링크임.
    LinkedPath(PathBuf),
    /// `~/.clew/clew.lock` 잠금 충돌 또는 오류.
    Lock(KernelLockError),
    /// `profile/` git 이력 조회 오류.
    Git(GitError),
    /// 파일 시스템 · ACL · 난수 생성 등 I/O 오류.
    Io(String),
}

impl ConsentError {
    /// `V5_spec.md` 2.2절 프로토콜: 인자 · 등급 위반 여부 (`exit 2` 대상).
    pub const fn is_argument_or_tier_violation(&self) -> bool {
        matches!(
            self,
            Self::AssumeYesForbidden { .. } | Self::TierViolation { .. } | Self::Contract(_)
        )
    }

    /// `V5_spec.md` 2.2절 프로토콜: 사용자 거부/취소 또는 무인 환경 거부 여부 (`exit 3` 대상).
    pub const fn is_denied_or_unattended(&self) -> bool {
        matches!(self, Self::Denied { .. } | Self::UnattendedRejected { .. })
    }
}

impl fmt::Display for ConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AssumeYesForbidden { tier, action } => write!(
                f,
                "등급 {} 동작({action})에는 `--yes` 무인 승인을 사용할 수 없다",
                tier.as_u8()
            ),
            Self::TierViolation {
                requested,
                minimum,
                action,
            } => write!(
                f,
                "동작({action})의 최소 요구 등급은 {}이나 등급 {}로 요청되었다",
                minimum.as_u8(),
                requested.as_u8()
            ),
            Self::Contract(err) => write!(f, "{err}"),
            Self::Denied { tier, action } => write!(
                f,
                "사람이 등급 {} 동작({action}) 승인을 취소하거나 거부했다",
                tier.as_u8()
            ),
            Self::UnattendedRejected {
                tier,
                action,
                reason,
            } => write!(
                f,
                "무인 환경에서 등급 {} 동작({action})을 진행할 수 없다: {reason}",
                tier.as_u8()
            ),
            Self::LinkedPath(path) => write!(
                f,
                "심볼릭 링크·정션·하드링크 경로는 거부한다: {}",
                path.display()
            ),
            Self::Lock(err) => write!(f, "{err}"),
            Self::Git(err) => write!(f, "{err}"),
            Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ConsentError {}

impl From<ContractError> for ConsentError {
    fn from(err: ContractError) -> Self {
        Self::Contract(err)
    }
}

impl From<KernelLockError> for ConsentError {
    fn from(err: KernelLockError) -> Self {
        Self::Lock(err)
    }
}

impl From<GitError> for ConsentError {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}
