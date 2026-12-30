//! 승인 판정 · `Approval` 발급 엔진 및 임시 HOME 전용 무인 변수(`CLEW_TEST_AUTO_APPROVE`) 경계.

use std::env;
use std::path::{Path, PathBuf};

use clew_contracts::schemas::is_bidi_char;
use clew_contracts::{Approval, ApprovalMethod, ApprovalTier};
use clew_kernel::clock::{resolve_now_for, TEST_NOW_ENV};
use clew_kernel::paths::is_temp_home_for;
use clew_kernel::HeldLock;
use clew_platform::{
    confirm_dialog_in_context, is_headless_display, os_authenticate_in_context,
    random_code_challenge, AuthOutcome, ChallengeOutcome, DialogOutcome,
};

use crate::audit::{record_approval_at, record_approval_locked};
use crate::error::ConsentError;
use crate::tier::{classify_tier, enforce_action_tier_floor, ConsentAction};

/// 임시 HOME에서만 등급 0·1 무인 승인을 허용하는 테스트 전용 환경 변수 (실제 HOME에서는 절대 무시).
pub const TEST_AUTO_APPROVE_ENV: &str = "CLEW_TEST_AUTO_APPROVE";

/// 등급 1에서 `--yes` 허용 정책 (등급 2는 이 정책과 무관하게 `--yes`를 항상 거부한다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssumeYesPolicy {
    /// `--yes` 플래그가 주어지면 실제 HOME에서도 등급 1 승인을 허용한다 (`InitFirstInstall` 최초 설치 전용).
    Allowed,
    /// 임시 HOME에서만 `--yes`를 허용하고 실제 계정 HOME에서는 사람 확인을 요구한다 (`PLAN_v2.md` 4.8절 기본값).
    TempHomeOnly,
    /// 등급 1이라도 `--yes`를 허용하지 않는다 (`privacy consent` 등).
    Forbidden,
}

#[derive(Debug, Clone)]
pub struct ConsentRequest {
    pub tier: ApprovalTier,
    pub action: String,
    pub title: String,
    pub summary: String,
    pub assume_yes: bool,
    pub assume_yes_policy: AssumeYesPolicy,
    pub targets: Vec<PathBuf>,
    record_tier2_audit: bool,
}

impl ConsentRequest {
    pub fn new(
        tier: ApprovalTier,
        action: impl Into<String>,
        title: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            tier,
            action: action.into(),
            title: title.into(),
            summary: summary.into(),
            assume_yes: false,
            assume_yes_policy: AssumeYesPolicy::TempHomeOnly,
            targets: Vec::new(),
            record_tier2_audit: true,
        }
    }

    pub fn for_action(
        action: &ConsentAction,
        title: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        let policy = match action {
            ConsentAction::InitFirstInstall => AssumeYesPolicy::Allowed,
            ConsentAction::PrivacyConsent => AssumeYesPolicy::Forbidden,
            _ => AssumeYesPolicy::TempHomeOnly,
        };
        Self::new(classify_tier(action), action.action_id(), title, summary)
            .with_assume_yes_policy(policy)
    }

    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    pub fn with_assume_yes_policy(mut self, policy: AssumeYesPolicy) -> Self {
        self.assume_yes_policy = policy;
        self
    }

    pub fn with_targets(mut self, targets: Vec<PathBuf>) -> Self {
        self.targets = targets;
        self
    }

    /// 크레이트 내부 단위 시험에서만 등급 2 부수 감사 쓰기를 생략할 수 있다 (제품 빌드에서는 비활성 불가, 1B-1).
    #[cfg(test)]
    pub(crate) fn with_tier2_audit(mut self, record_audit: bool) -> Self {
        self.record_tier2_audit = record_audit;
        self
    }
}

/// UI · OS 인증 · 대화형 난수 코드 추상화 (`clew-consent` 내부 전용 — 외부 크레이트 대역 우회 차단, 1B-1).
pub(crate) trait ConsentPrompter {
    fn is_windows_platform(&self) -> bool {
        cfg!(windows)
    }
    fn is_headless(&self) -> bool;
    fn confirm_dialog(&mut self, title: &str, body: &str) -> DialogOutcome;
    fn os_authenticate(&mut self, caption: &str, message: &str) -> AuthOutcome;
    fn random_code_challenge(&mut self, summary: &str) -> Result<ChallengeOutcome, String>;
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SystemConsentPrompter {
    allow_no_window_env: bool,
    force_no_window: bool,
    force_non_interactive: bool,
}

impl SystemConsentPrompter {
    pub(crate) fn new(allow_no_window_env: bool) -> Self {
        Self {
            allow_no_window_env,
            force_no_window: false,
            force_non_interactive: false,
        }
    }

    pub(crate) fn with_overrides(
        allow_no_window_env: bool,
        force_no_window: bool,
        force_non_interactive: bool,
    ) -> Self {
        Self {
            allow_no_window_env,
            force_no_window,
            force_non_interactive,
        }
    }
}

impl ConsentPrompter for SystemConsentPrompter {
    fn is_headless(&self) -> bool {
        is_headless_display()
    }

    fn confirm_dialog(&mut self, title: &str, body: &str) -> DialogOutcome {
        if self.force_no_window && self.allow_no_window_env {
            return DialogOutcome::Unavailable;
        }
        confirm_dialog_in_context(title, body, self.allow_no_window_env)
    }

    fn os_authenticate(&mut self, caption: &str, message: &str) -> AuthOutcome {
        if self.force_no_window && self.allow_no_window_env {
            return AuthOutcome::Unavailable;
        }
        os_authenticate_in_context(caption, message, self.allow_no_window_env)
    }

    fn random_code_challenge(&mut self, summary: &str) -> Result<ChallengeOutcome, String> {
        if self.force_non_interactive {
            return Ok(ChallengeOutcome::NotInteractive);
        }
        random_code_challenge(summary).map_err(|e| e.to_string())
    }
}

/// `home` 자신과 모든 `targets`가 실제 계정 홈이 아닌 OS 임시 루트 아래인지 검증한다.
pub fn is_temp_home_with_targets(home: &Path, targets: &[PathBuf]) -> bool {
    let mut all_refs: Vec<&Path> = Vec::with_capacity(1 + targets.len());
    all_refs.push(home);
    for t in targets {
        all_refs.push(t.as_path());
    }
    is_temp_home_for(home, &all_refs)
}

/// `CLEW_TEST_AUTO_APPROVE == "1"`이 유효한 임시 HOME 범위 안에서 켜졌는지 판정한다 (실제 HOME 절대 무시).
pub fn is_test_auto_approve_active(
    home: &Path,
    targets: &[PathBuf],
    env_val: Option<&str>,
) -> bool {
    env_val == Some("1") && is_temp_home_with_targets(home, targets)
}

pub(crate) fn sanitize_audit_summary(raw: &str) -> Option<String> {
    let mut collapsed = String::with_capacity(raw.len().min(256));
    let mut prev_space = true;
    for ch in raw.chars() {
        let is_space_or_ctrl = ch.is_whitespace() || ch.is_control() || is_bidi_char(ch);
        if is_space_or_ctrl {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= 240 {
        Some(trimmed.to_string())
    } else {
        Some(trimmed.chars().take(240).collect())
    }
}

fn prompt_random_code_for_tier<P: ConsentPrompter>(
    tier: ApprovalTier,
    req: &ConsentRequest,
    prompter: &mut P,
) -> Result<ApprovalMethod, ConsentError> {
    let challenge_context = if req.summary.trim().is_empty() {
        req.title.clone()
    } else {
        format!("{}\n{}", req.title, req.summary)
    };
    match prompter.random_code_challenge(&challenge_context) {
        Ok(ChallengeOutcome::Approved) => Ok(ApprovalMethod::RandomCode),
        Ok(ChallengeOutcome::Denied) => Err(ConsentError::Denied {
            tier,
            action: req.action.clone(),
        }),
        Ok(ChallengeOutcome::NotInteractive) => Err(ConsentError::UnattendedRejected {
            tier,
            action: req.action.clone(),
            reason: "확인 창을 열 수 없고 대화형 콘솔 TTY도 아니다".to_string(),
        }),
        Err(msg) => Err(ConsentError::Io(msg)),
    }
}

// 워크스페이스 전체에서 정식 등급·확인 판정을 모두 마친 뒤 Approval을 생성하는 유일한 발급 지점이다 (1B-1).
#[allow(clippy::disallowed_methods)]
fn mint_verified_approval(
    tier: ApprovalTier,
    action: &str,
    method: ApprovalMethod,
    now_iso: String,
) -> Result<Approval, ConsentError> {
    Ok(Approval::__mint_from_consent(
        tier, action, method, now_iso,
    )?)
}

pub(crate) fn request_approval_with_prompter<P: ConsentPrompter>(
    home: &Path,
    req: &ConsentRequest,
    test_auto_env: Option<&str>,
    test_now_env: Option<&str>,
    held_lock: Option<&HeldLock>,
    prompter: &mut P,
) -> Result<Approval, ConsentError> {
    let effective_tier = enforce_action_tier_floor(req.tier, &req.action)?;
    let now_iso = resolve_now_for(home, test_now_env).format_iso_utc();
    let in_temp_home = is_temp_home_with_targets(home, &req.targets);

    match effective_tier {
        ApprovalTier::Tier0 => {
            if req.assume_yes && req.assume_yes_policy == AssumeYesPolicy::Forbidden {
                return Err(ConsentError::AssumeYesForbidden {
                    tier: ApprovalTier::Tier0,
                    action: req.action.clone(),
                });
            }
            mint_verified_approval(
                ApprovalTier::Tier0,
                &req.action,
                ApprovalMethod::Immediate,
                now_iso,
            )
        }
        ApprovalTier::Tier1 => {
            let method = if req.assume_yes {
                match req.assume_yes_policy {
                    AssumeYesPolicy::Allowed => ApprovalMethod::AssumeYes,
                    AssumeYesPolicy::TempHomeOnly => {
                        if in_temp_home {
                            ApprovalMethod::AssumeYes
                        } else {
                            return Err(ConsentError::UnattendedRejected {
                                tier: ApprovalTier::Tier1,
                                action: req.action.clone(),
                                reason: "`--yes` 무인 승인은 최초 설치와 임시 HOME에서만 허용된다"
                                    .to_string(),
                            });
                        }
                    }
                    AssumeYesPolicy::Forbidden => {
                        return Err(ConsentError::AssumeYesForbidden {
                            tier: ApprovalTier::Tier1,
                            action: req.action.clone(),
                        });
                    }
                }
            } else if test_auto_env == Some("1") && in_temp_home {
                ApprovalMethod::TestAuto
            } else {
                match prompter.confirm_dialog(&req.title, &req.summary) {
                    DialogOutcome::Approved => ApprovalMethod::Dialog,
                    DialogOutcome::Denied => {
                        return Err(ConsentError::Denied {
                            tier: ApprovalTier::Tier1,
                            action: req.action.clone(),
                        });
                    }
                    DialogOutcome::Unavailable => {
                        // 화면이 있는 일반 Windows 실제 HOME 세션에서는 난수 코드로 낮추지 않는다 (1B-9).
                        let can_fallback_to_tty = !prompter.is_windows_platform()
                            || prompter.is_headless()
                            || in_temp_home;
                        if can_fallback_to_tty {
                            prompt_random_code_for_tier(ApprovalTier::Tier1, req, prompter)?
                        } else {
                            return Err(ConsentError::UnattendedRejected {
                                tier: ApprovalTier::Tier1,
                                action: req.action.clone(),
                                reason: "화면이 있는 Windows 세션에서 확인 창을 열지 못해 난수 코드 폴백을 거부한다"
                                    .to_string(),
                            });
                        }
                    }
                }
            };
            mint_verified_approval(ApprovalTier::Tier1, &req.action, method, now_iso)
        }
        ApprovalTier::Tier2 => {
            if req.assume_yes {
                return Err(ConsentError::AssumeYesForbidden {
                    tier: ApprovalTier::Tier2,
                    action: req.action.clone(),
                });
            }
            let method = match prompter.os_authenticate(&req.title, &req.summary) {
                AuthOutcome::Approved => ApprovalMethod::OsAuth,
                AuthOutcome::Denied => {
                    return Err(ConsentError::Denied {
                        tier: ApprovalTier::Tier2,
                        action: req.action.clone(),
                    });
                }
                AuthOutcome::Unavailable => {
                    if !prompter.is_windows_platform() && !prompter.is_headless() {
                        match prompter.confirm_dialog(&req.title, &req.summary) {
                            DialogOutcome::Approved => ApprovalMethod::Dialog,
                            DialogOutcome::Denied => {
                                return Err(ConsentError::Denied {
                                    tier: ApprovalTier::Tier2,
                                    action: req.action.clone(),
                                });
                            }
                            DialogOutcome::Unavailable => {
                                prompt_random_code_for_tier(ApprovalTier::Tier2, req, prompter)?
                            }
                        }
                    } else {
                        return Err(ConsentError::UnattendedRejected {
                            tier: ApprovalTier::Tier2,
                            action: req.action.clone(),
                            reason: "등급 2 변경에는 대화형 OS 인증이 필수다".to_string(),
                        });
                    }
                }
            };

            let approval =
                mint_verified_approval(ApprovalTier::Tier2, &req.action, method, now_iso)?;
            if req.record_tier2_audit {
                let clean_summary = sanitize_audit_summary(&req.summary);
                if let Some(lock) = held_lock {
                    record_approval_locked(home, lock, &approval, clean_summary.as_deref(), None)?;
                } else {
                    record_approval_at(home, &approval, clean_summary.as_deref(), None)?;
                }
            }
            Ok(approval)
        }
    }
}

pub fn request_approval_locked_at(
    home: &Path,
    lock: &HeldLock,
    req: &ConsentRequest,
) -> Result<Approval, ConsentError> {
    let test_auto = env::var(TEST_AUTO_APPROVE_ENV).ok();
    let test_now = env::var(TEST_NOW_ENV).ok();
    let allow_no_window = is_temp_home_with_targets(home, &req.targets);
    let mut prompter = SystemConsentPrompter::new(allow_no_window);
    request_approval_with_prompter(
        home,
        req,
        test_auto.as_deref(),
        test_now.as_deref(),
        Some(lock),
        &mut prompter,
    )
}

pub fn request_approval_at(home: &Path, req: &ConsentRequest) -> Result<Approval, ConsentError> {
    request_approval_with_options_at(home, req, false, false, None)
}

/// 인프로세스 CLI 문맥(`CliContext.no_window`, `stdin_is_tty`, `test_now`)을 반영해 승인을 요청한다.
/// `force_no_window`는 `home`과 모든 `targets`가 유효한 임시 HOME일 때만 창 호출을 건너뛴다.
pub fn request_approval_with_options_at(
    home: &Path,
    req: &ConsentRequest,
    force_no_window: bool,
    force_non_interactive: bool,
    test_now_override: Option<&str>,
) -> Result<Approval, ConsentError> {
    let test_auto = env::var(TEST_AUTO_APPROVE_ENV).ok();
    let env_now = env::var(TEST_NOW_ENV).ok();
    let effective_now = test_now_override.or(env_now.as_deref());
    let allow_no_window = is_temp_home_with_targets(home, &req.targets);
    let mut prompter = SystemConsentPrompter::with_overrides(
        allow_no_window,
        force_no_window,
        force_non_interactive,
    );
    request_approval_with_prompter(
        home,
        req,
        test_auto.as_deref(),
        effective_now,
        None,
        &mut prompter,
    )
}

pub fn request_approval(req: &ConsentRequest) -> Result<Approval, ConsentError> {
    let home = clew_kernel::paths::home_dir();
    request_approval_at(&home, req)
}
