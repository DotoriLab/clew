//! 1단계 변이 미리보기(`Preview`) 조립, 입력 검증, 대상 지문 고정, SHA-256 토큰 발급 (V7-05).

use std::fs;
use std::path::{Path, PathBuf};

use clew_consent::{
    classify_tier, inspect_unapproved_commits_at, ApprovalTier, AssumeYesPolicy, ConsentAction,
};
use clew_contracts::sha256_hex;
use clew_kernel::atomic::is_link;
use clew_kernel::profile_repo::read_profile_repo_at;
use clew_packs::StagedPackBundle;
use clew_queue::{
    prepare_approve_at, prepare_reject_at, FileFingerprint, PreparedApprove, PreparedReject,
};
use clew_rules::{load_modes_at, parse_mode_tokens, read_active_modes_at};

use crate::model::HarnessItem;
use crate::toggler::{preview_toggle, toggle_consent_spec};
use crate::ui_state::UiState;

use super::consent_gate::ConsentSpec;
use super::message::MutationAction;
use super::packs_ops::stage_upgrade_packs_preview;

const MAX_TOKEN_DIGEST_BYTES: u64 = 1024 * 1024;

pub(super) fn is_valid_proposal_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(super) fn is_valid_mode_arg(mode: &str) -> bool {
    if mode.is_empty() || mode.len() > 32 {
        return false;
    }
    let name = mode
        .strip_prefix('+')
        .or_else(|| mode.strip_prefix('-'))
        .unwrap_or(mode);
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(super) fn compute_target_fingerprint(path: &Path) -> Result<FileFingerprint, String> {
    if is_link(path) {
        return Err(format!("대상 파일이 링크다: {}", path.display()));
    }
    let bytes = fs::read(path).map_err(|e| format!("대상 파일 읽기 실패: {e}"))?;
    Ok(FileFingerprint {
        len: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
    })
}

#[derive(Debug)]
pub(super) enum ExecutionKind {
    Toggle(HarnessItem),
    ApproveProposal {
        id: String,
        prepared: PreparedApprove,
    },
    RejectProposal {
        id: String,
        prepared: PreparedReject,
    },
    SnoozeProposal {
        id: String,
        days: u8,
    },
    ReviewProposal {
        id: String,
    },
    ApplyCompressedProposal {
        id: String,
        text: String,
    },
    EvolveAuto,
    ApplyMode {
        mode: String,
    },
    UpgradePacks {
        bundles: Vec<StagedPackBundle>,
    },
}

#[derive(Debug)]
pub(super) struct PendingMutation {
    pub id: String,
    pub token: String,
    pub label: String,
    pub title: String,
    pub target_path: PathBuf,
    pub preview: String,
    pub reversible: bool,
    pub expected_fp: Option<(PathBuf, FileFingerprint)>,
    pub consent: ConsentSpec,
    pub kind: ExecutionKind,
}

struct PendingSeed {
    id: String,
    label: &'static str,
    title: String,
    target_path: PathBuf,
    preview: String,
    reversible: bool,
    expected_fp: Option<(PathBuf, FileFingerprint)>,
    extra_digest: String,
    tier: ApprovalTier,
    consent_action: &'static str,
    policy: AssumeYesPolicy,
    targets: Vec<PathBuf>,
    kind: ExecutionKind,
}

impl PendingSeed {
    fn into_pending(self, seq: u64) -> PendingMutation {
        let token = mint_preview_token(
            seq,
            &self.id,
            self.tier,
            &self.target_path,
            &self.preview,
            &self.extra_digest,
        );
        let consent = ConsentSpec::new(
            self.tier,
            self.consent_action,
            self.policy,
            self.title.clone(),
            self.preview.clone(),
            self.targets,
        );
        PendingMutation {
            id: self.id,
            token,
            label: self.label.to_string(),
            title: self.title,
            target_path: self.target_path,
            preview: self.preview,
            reversible: self.reversible,
            expected_fp: self.expected_fp,
            consent,
            kind: self.kind,
        }
    }
}

fn state_ko(enabled: bool) -> &'static str {
    if enabled {
        "켜짐"
    } else {
        "꺼짐"
    }
}

fn target_state_digest(path: &Path) -> String {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_TOKEN_DIGEST_BYTES => {
            fs::read(path).map(|b| sha256_hex(&b)).unwrap_or_default()
        }
        Ok(meta) => format!("dir:{}:{}", meta.is_dir(), meta.len()),
        Err(_) => "missing".to_string(),
    }
}

fn mint_preview_token(
    seq: u64,
    id: &str,
    tier: ApprovalTier,
    target_path: &Path,
    preview: &str,
    extra_digest: &str,
) -> String {
    let digest = target_state_digest(target_path);
    let material = format!(
        "clew-ui-v705:{seq}:{id}:{}:{}:{preview}:{digest}:{extra_digest}",
        tier.as_u8(),
        target_path.display()
    );
    sha256_hex(material.as_bytes())
}

fn require_profile_git(home: &Path) -> Result<(), String> {
    if !home.join(".clew/profile/.git").is_dir() {
        return Err("profile 저장소가 없다. `clew init`을 먼저 실행한다.".into());
    }
    Ok(())
}

fn require_proposal_file_fp(home: &Path, id: &str) -> Result<(PathBuf, FileFingerprint), String> {
    if !is_valid_proposal_id(id) {
        return Err("잘못된 제안 ID다".into());
    }
    require_profile_git(home)?;
    let path = home.join(".clew/pending").join(format!("{id}.json"));
    if !path.is_file() {
        return Err(format!("없는 제안 ID다: {id}"));
    }
    let fp = compute_target_fingerprint(&path)?;
    Ok((path, fp))
}

pub(super) fn build_preview(
    home: &Path,
    state: &UiState,
    seq: u64,
    action: MutationAction,
) -> Result<PendingMutation, String> {
    let clew_dir = home.join(".clew");
    match action {
        MutationAction::Toggle { id } => {
            let Some(item) = state.item(&id).cloned() else {
                return Err("항목이 없다. 새로고침한다".into());
            };
            if !item.toggleable {
                return Err(preview_toggle(&item));
            }
            let (consent_action, targets) = toggle_consent_spec(home, &item)?;
            let tier = classify_tier(&consent_action);
            let policy = match consent_action {
                ConsentAction::InitFirstInstall => AssumeYesPolicy::Allowed,
                _ => AssumeYesPolicy::TempHomeOnly,
            };
            let preview = preview_toggle(&item);
            let title = format!(
                "{}  {} → {}",
                item.name,
                state_ko(item.enabled),
                state_ko(!item.enabled)
            );
            let target_path = item.source_path.clone();
            let token = mint_preview_token(seq, &id, tier, &target_path, &preview, "");
            let consent = ConsentSpec::new(
                tier,
                consent_action.action_id(),
                policy,
                title.clone(),
                preview.clone(),
                targets,
            );
            Ok(PendingMutation {
                id,
                token,
                label: item.name.clone(),
                title,
                target_path,
                preview,
                reversible: true,
                expected_fp: None,
                consent,
                kind: ExecutionKind::Toggle(item),
            })
        }
        MutationAction::ApproveProposal { id } => {
            if !is_valid_proposal_id(&id) {
                return Err("잘못된 제안 ID다".into());
            }
            require_profile_git(home)?;
            let target_path = clew_dir.join("pending").join(format!("{id}.json"));
            let fp = compute_target_fingerprint(&target_path)?;
            let prepared =
                prepare_approve_at(home, &id).map_err(|e| format!("approve 실패: {e}"))?;
            if fp != compute_target_fingerprint(&target_path)? {
                return Err(
                    "ChangedDuringConfirm: 미리보기 중 제안 파일이 바뀌었다. 다시 시도한다.".into(),
                );
            }
            let preview = prepared.preview.clone();
            let sha = fp.sha256.clone();
            Ok(PendingSeed {
                id: format!("approve:{id}"),
                label: "제안 승인",
                title: format!("제안 승인 ({id})"),
                target_path: target_path.clone(),
                preview,
                reversible: false,
                expected_fp: Some((target_path.clone(), fp)),
                extra_digest: sha,
                tier: ApprovalTier::Tier2,
                consent_action: "approve",
                policy: AssumeYesPolicy::Forbidden,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::ApproveProposal { id, prepared },
            }
            .into_pending(seq))
        }
        MutationAction::RejectProposal { id } => {
            if !is_valid_proposal_id(&id) {
                return Err("잘못된 제안 ID다".into());
            }
            require_profile_git(home)?;
            let prepared = prepare_reject_at(home, &id).map_err(|e| format!("reject 실패: {e}"))?;
            let fp = prepared.fingerprint.clone();
            let sha = fp.sha256.clone();
            let target_path = clew_dir.join("pending").join(format!("{id}.json"));
            let preview = prepared.summary.clone();
            Ok(PendingSeed {
                id: format!("reject:{id}"),
                label: "제안 거절",
                title: format!("제안 거절 ({id})"),
                target_path: target_path.clone(),
                preview,
                reversible: false,
                expected_fp: Some((target_path.clone(), fp)),
                extra_digest: sha,
                tier: ApprovalTier::Tier1,
                consent_action: "reject",
                policy: AssumeYesPolicy::TempHomeOnly,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::RejectProposal { id, prepared },
            }
            .into_pending(seq))
        }
        MutationAction::SnoozeProposal { id, days } => {
            if !(1..=30).contains(&days) {
                return Err("잘못된 보류 요청이다".into());
            }
            let (target_path, fp) = require_proposal_file_fp(home, &id)?;
            let sha = fp.sha256.clone();
            Ok(PendingSeed {
                id: format!("later:{id}"),
                label: "제안 보류",
                title: format!("제안 보류 ({id} · {days}일)"),
                target_path: target_path.clone(),
                preview: format!("제안 `{id}` 알림 및 활성 건수에서 {days}일 동안 보류한다."),
                reversible: false,
                expected_fp: Some((target_path.clone(), fp)),
                extra_digest: sha,
                tier: ApprovalTier::Tier0,
                consent_action: "noop",
                policy: AssumeYesPolicy::TempHomeOnly,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::SnoozeProposal { id, days },
            }
            .into_pending(seq))
        }
        MutationAction::ReviewProposal { id } => {
            let (target_path, fp) = require_proposal_file_fp(home, &id)?;
            let sha = fp.sha256.clone();
            Ok(PendingSeed {
                id: format!("review:{id}"),
                label: "AI 리뷰",
                title: format!("제3자 AI 리뷰 ({id})"),
                target_path: target_path.clone(),
                preview: format!(
                    "제안 `{id}`와 현재 개인 규칙을 로컬 외부 에이전트 CLI로 전송해 리뷰한다 (등급 2 외부 전송 동의 필요)."
                ),
                reversible: false,
                expected_fp: Some((target_path.clone(), fp)),
                extra_digest: sha,
                tier: ApprovalTier::Tier2,
                consent_action: "external_send",
                policy: AssumeYesPolicy::Forbidden,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::ReviewProposal { id },
            }
            .into_pending(seq))
        }
        MutationAction::ApplyCompressedProposal { id, text } => {
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() || trimmed.len() > 2000 {
                return Err("잘못된 압축 적용 요청이다".into());
            }
            let (target_path, fp) = require_proposal_file_fp(home, &id)?;
            let sha = fp.sha256.clone();
            Ok(PendingSeed {
                id: format!("compress:{id}"),
                label: "압축본 승인",
                title: format!("압축본 재작성 및 승인 ({id})"),
                target_path: target_path.clone(),
                preview: format!("제안 ID: {id}\n새 압축 규칙 본문:\n{trimmed}"),
                reversible: false,
                expected_fp: Some((target_path.clone(), fp)),
                extra_digest: sha,
                tier: ApprovalTier::Tier2,
                consent_action: "evolve_rewrite",
                policy: AssumeYesPolicy::Forbidden,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::ApplyCompressedProposal { id, text: trimmed },
            }
            .into_pending(seq))
        }
        MutationAction::EvolveAuto => {
            require_profile_git(home)?;
            let target_path = clew_dir.join("pending");
            Ok(PendingSeed {
                id: "evolve:deep".to_string(),
                label: "AI 심화 분석",
                title: "AI 심화 분석 (evolve --deep)".to_string(),
                target_path,
                preview: "최근 14일 신호 요약과 현재 개인 규칙을 로컬 외부 에이전트 CLI로 전송해 심화 분석한다 (등급 2 외부 전송 동의 필요).".to_string(),
                reversible: false,
                expected_fp: None,
                extra_digest: String::new(),
                tier: ApprovalTier::Tier2,
                consent_action: "external_send",
                policy: AssumeYesPolicy::Forbidden,
                targets: vec![clew_dir],
                kind: ExecutionKind::EvolveAuto,
            }
            .into_pending(seq))
        }
        MutationAction::ApplyMode { mode } => {
            if !is_valid_mode_arg(&mode) {
                return Err("잘못된 모드 이름이다".into());
            }
            read_profile_repo_at(home).map_err(|e| {
                format!("mode 실패: {e} (profile이 없으면 `clew init`을 먼저 실행한다)")
            })?;
            let known = load_modes_at(home);
            let current = read_active_modes_at(&clew_dir.join("mode.json"));
            let next_modes = parse_mode_tokens(std::slice::from_ref(&mode), &current, &known)?;
            let unapproved_rules = inspect_unapproved_commits_at(home)
                .map(|r| r.touches_rules)
                .unwrap_or(false);
            let (tier, consent_action, policy) = if unapproved_rules {
                (
                    ApprovalTier::Tier2,
                    "sync_unapproved",
                    AssumeYesPolicy::Forbidden,
                )
            } else {
                (
                    ApprovalTier::Tier1,
                    "mode_switch",
                    AssumeYesPolicy::TempHomeOnly,
                )
            };
            let target_path = clew_dir.join("mode.json");
            Ok(PendingSeed {
                id: format!("mode:{mode}"),
                label: "모드 전환",
                title: format!(
                    "모드 전환 ({} → {})",
                    current.join("+"),
                    next_modes.join("+")
                ),
                target_path: target_path.clone(),
                preview: format!(
                    "활성 모드: {} → {} (`~/.clew/skills/` 공용 풀 기준 에이전트 스킬 배치 전환)",
                    current.join(", "),
                    next_modes.join(", ")
                ),
                reversible: false,
                expected_fp: None,
                extra_digest: String::new(),
                tier,
                consent_action,
                policy,
                targets: vec![clew_dir, target_path],
                kind: ExecutionKind::ApplyMode { mode },
            }
            .into_pending(seq))
        }
        MutationAction::UpgradePacks => {
            let staged = stage_upgrade_packs_preview(home)?;
            Ok(PendingSeed {
                id: "packs:upgrade".to_string(),
                label: "외부 번들 업그레이드",
                title: staged.title,
                target_path: clew_dir.join("skills"),
                preview: staged.preview,
                reversible: false,
                expected_fp: None,
                extra_digest: staged.fingerprint_digest,
                tier: ApprovalTier::Tier2,
                consent_action: "unlisted_pack",
                policy: AssumeYesPolicy::Forbidden,
                targets: staged.targets,
                kind: ExecutionKind::UpgradePacks {
                    bundles: staged.bundles,
                },
            }
            .into_pending(seq))
        }
    }
}
