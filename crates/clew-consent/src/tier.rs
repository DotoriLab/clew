//! 승인 등급 판정 표 (`PLAN_v2.md` 4.8절, `V5_spec.md` 2절).

use clew_contracts::{ApprovalTier, SafetyMode};

use crate::error::ConsentError;

/// clew 주요 동작의 등급 분류 입력.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentAction {
    // --- 등급 0: 읽기 · 무변경 · 보호 강화 ---
    ReadOnly,
    NoOp,
    EnableGuardExtra,
    SafetyModeChange {
        from: SafetyMode,
        to: SafetyMode,
    },

    // --- 등급 1: 보호 약화 없는 일반 설정 반영 ---
    /// 최초 설치(`--yes`가 실제 HOME에서도 허용되는 유일한 등급 1 경로, `PLAN_v2.md` 4.8절).
    InitFirstInstall,
    InitStandard,
    SyncApproved,
    PackManifestInstall,
    PackManifestRemove,
    ModeOrPresetSwitch,
    UpdateFastForward,
    DoctorSafeFix,
    PrivacyWipe,
    PrivacyConsent,

    // --- 등급 2: 보호 약화 · 제거 · 미승인 규칙 · 외부 신뢰 확장 ---
    DisableExtra,
    Uninstall,
    AllowWritePath,
    InstallDevMode,
    SyncUnapprovedRules,
    IssueAllowOnce,
    BaselineInitOrReset,
    ApproveOrRewriteRule,
    ExternalMcpRegister,
    UnlistedPackInstall,
    ExternalSendConsent,
}

impl ConsentAction {
    pub const fn action_id(&self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::NoOp => "noop",
            Self::EnableGuardExtra => "enable_extra",
            Self::SafetyModeChange { from, to } => {
                if (*to as u8) < (*from as u8) {
                    "safety_downgrade"
                } else {
                    "safety_upgrade"
                }
            }
            Self::InitFirstInstall => "init_first_install",
            Self::InitStandard => "init",
            Self::SyncApproved => "sync",
            Self::PackManifestInstall => "pack_install",
            Self::PackManifestRemove => "pack_remove",
            Self::ModeOrPresetSwitch => "mode_switch",
            Self::UpdateFastForward => "update",
            Self::DoctorSafeFix => "doctor_fix",
            Self::PrivacyWipe => "privacy_wipe",
            Self::PrivacyConsent => "privacy_consent",
            Self::DisableExtra => "disable_extra",
            Self::Uninstall => "uninstall",
            Self::AllowWritePath => "allow_write",
            Self::InstallDevMode => "install_dev",
            Self::SyncUnapprovedRules => "sync_unapproved",
            Self::IssueAllowOnce => "allow_once",
            Self::BaselineInitOrReset => "baseline",
            Self::ApproveOrRewriteRule => "approve_rule",
            Self::ExternalMcpRegister => "external_mcp",
            Self::UnlistedPackInstall => "unlisted_pack",
            Self::ExternalSendConsent => "external_send",
        }
    }
}

/// `safety_gate_mode` 변경 등급 판정: 올림·유지(`warn -> deny` 등)는 등급 0, 내림·`off` 전환은 등급 2.
pub const fn classify_safety_mode_change(current: SafetyMode, target: SafetyMode) -> ApprovalTier {
    if (target as u8) < (current as u8) {
        ApprovalTier::Tier2
    } else {
        ApprovalTier::Tier0
    }
}

/// `sync_all()` 반영 등급 판정: 바뀔 계획이 없으면 등급 0, 미승인 규칙 커밋이 섞였으면 등급 2, 일반 반영은 등급 1.
pub const fn classify_sync_tier(
    has_plan_changes: bool,
    has_unapproved_rule_commits: bool,
) -> ApprovalTier {
    if !has_plan_changes {
        ApprovalTier::Tier0
    } else if has_unapproved_rule_commits {
        ApprovalTier::Tier2
    } else {
        ApprovalTier::Tier1
    }
}

/// `init` 등급 판정: `--without`(가드/선택 기능 해제) 또는 미승인 규칙 반영이 있으면 등급 2, 일반 설치는 등급 1.
pub const fn classify_init_tier(
    has_without_extra: bool,
    has_plan_changes: bool,
    has_unapproved_rule_commits: bool,
) -> ApprovalTier {
    if has_without_extra || (has_plan_changes && has_unapproved_rule_commits) {
        ApprovalTier::Tier2
    } else {
        ApprovalTier::Tier1
    }
}

pub const fn classify_tier(action: &ConsentAction) -> ApprovalTier {
    match action {
        ConsentAction::ReadOnly | ConsentAction::NoOp | ConsentAction::EnableGuardExtra => {
            ApprovalTier::Tier0
        }
        ConsentAction::SafetyModeChange { from, to } => classify_safety_mode_change(*from, *to),
        ConsentAction::InitFirstInstall
        | ConsentAction::InitStandard
        | ConsentAction::SyncApproved
        | ConsentAction::PackManifestInstall
        | ConsentAction::PackManifestRemove
        | ConsentAction::ModeOrPresetSwitch
        | ConsentAction::UpdateFastForward
        | ConsentAction::DoctorSafeFix
        | ConsentAction::PrivacyWipe
        | ConsentAction::PrivacyConsent => ApprovalTier::Tier1,
        ConsentAction::DisableExtra
        | ConsentAction::Uninstall
        | ConsentAction::AllowWritePath
        | ConsentAction::InstallDevMode
        | ConsentAction::SyncUnapprovedRules
        | ConsentAction::IssueAllowOnce
        | ConsentAction::BaselineInitOrReset
        | ConsentAction::ApproveOrRewriteRule
        | ConsentAction::ExternalMcpRegister
        | ConsentAction::UnlistedPackInstall
        | ConsentAction::ExternalSendConsent => ApprovalTier::Tier2,
    }
}

/// 문자열 `action_id`(`clew _consent --action <id>` 포함)에 대해 알려진 최소 요구 등급을 돌려준다.
pub fn known_action_min_tier(action_id: &str) -> Option<ApprovalTier> {
    match action_id.trim() {
        "read_only" | "noop" | "enable_extra" | "safety_upgrade" => Some(ApprovalTier::Tier0),
        "init_first_install" | "init" | "sync" | "pack_install" | "pack_remove" | "mode_switch"
        | "lens_switch" | "update" | "doctor_fix" | "privacy_wipe" | "privacy_consent"
        | "reject" => Some(ApprovalTier::Tier1),
        "disable_extra" | "init_without" | "uninstall" | "allow_write" | "install_dev"
        | "safety_downgrade" | "safety_off" | "sync_unapproved" | "allow_once" | "baseline"
        | "baseline_init" | "baseline_reset" | "approve_rule" | "approve" | "edit" | "rollback"
        | "evolve_rewrite" | "project_approve" | "external_mcp" | "unlisted_pack"
        | "external_send" => Some(ApprovalTier::Tier2),
        _ => None,
    }
}

/// 알려진 고위험 동작 ID에 대해 최소 요구 등급보다 낮은 등급으로 우회 요청하는 것을 차단한다.
pub fn enforce_action_tier_floor(
    requested: ApprovalTier,
    action_id: &str,
) -> Result<ApprovalTier, ConsentError> {
    if let Some(minimum) = known_action_min_tier(action_id) {
        if requested < minimum {
            return Err(ConsentError::TierViolation {
                requested,
                minimum,
                action: action_id.to_string(),
            });
        }
    }
    Ok(requested)
}
