//! 가역 변경. 읽기 · 파싱 · 링크 검사 · 승인 등급 검사 중 하나라도 실패하면 원본을 건드리지 않는다.
//! 공개 변이 진입점은 `clew_consent::Approval`을 필수로 받는 `apply_toggle_approved` 하나뿐이다 (V7-04 · V7-05).

mod domain_ops;
mod fs_toggle;
mod hook_toggle;
mod json_toggle;
#[cfg(test)]
mod tests_local;
mod toml_toggle;

use crate::model::*;
use clew_consent::{classify_tier, Approval};
use clew_contracts::is_known_extra_name;
use std::path::Path;

pub use domain_ops::toggle_consent_spec;
use domain_ops::{apply_clew_extra_in_process, apply_privacy_in_process};

pub type Result<T = ()> = std::result::Result<T, String>;

#[cfg(test)]
pub(crate) trait CliRunner {
    fn run(&self, args: &[&str]) -> Result;
}

/// 단위 시험 전용 인프로세스 도메인 실행기 (`#[cfg(test)]` 격리).
#[cfg(test)]
pub(crate) struct DomainCliRunner {
    home: std::path::PathBuf,
    local_app_data: Option<std::path::PathBuf>,
    force_no_window: bool,
    test_now: Option<String>,
}

#[cfg(test)]
impl DomainCliRunner {
    pub fn new_headless_for_test(
        home: &Path,
        local_app_data: Option<std::path::PathBuf>,
        test_now: Option<String>,
    ) -> Self {
        Self {
            home: home.to_path_buf(),
            local_app_data,
            force_no_window: true,
            test_now,
        }
    }
}

#[cfg(test)]
impl CliRunner for DomainCliRunner {
    fn run(&self, args: &[&str]) -> Result {
        use clew_consent::{request_approval_with_options_at, ConsentRequest};
        match args {
            ["privacy", "pause"] => {
                apply_privacy_in_process(&self.home, self.local_app_data.as_deref(), true)
            }
            ["privacy", "resume"] => {
                apply_privacy_in_process(&self.home, self.local_app_data.as_deref(), false)
            }
            ["init", flag @ ("--with" | "--without"), name] => {
                let currently_enabled = *flag == "--without";
                let dummy_item = HarnessItem {
                    id: format!("extra:{name}"),
                    name: (*name).to_string(),
                    agent: Agent::Shared,
                    origin: Origin::ClewManaged,
                    category: Category::ClewExtra,
                    external: false,
                    enabled: currently_enabled,
                    toggleable: true,
                    source_path: self.home.join(".clew/profile/profile.json"),
                    summary: String::new(),
                    detail: String::new(),
                    tokens: 0,
                    action: ToggleAction::ClewExtra {
                        name: (*name).to_string(),
                    },
                };
                let (action, targets) = toggle_consent_spec(&self.home, &dummy_item)?;
                let req = ConsentRequest::for_action(
                    &action,
                    "clew 선택 기능 변경",
                    format!("init {flag} {name}"),
                )
                .with_targets(targets);
                let approval = request_approval_with_options_at(
                    &self.home,
                    &req,
                    self.force_no_window,
                    true,
                    self.test_now.as_deref(),
                )
                .map_err(|e| format!("승인 거부: {e}"))?;
                apply_clew_extra_in_process(
                    &self.home,
                    self.local_app_data.as_deref(),
                    name,
                    currently_enabled,
                    &approval,
                    self.test_now.as_deref(),
                )
            }
            other => Err(format!(
                "지원하지 않는 도메인 명령이다: {}",
                other.join(" ")
            )),
        }
    }
}

fn cli_args(item: &HarnessItem) -> Result<Vec<&str>> {
    match &item.action {
        ToggleAction::ClewExtra { name } if is_known_extra_name(name) => {
            if item.enabled {
                Ok(vec!["init", "--without", name])
            } else {
                Ok(vec!["init", "--with", name])
            }
        }
        ToggleAction::Privacy { .. } if item.enabled => Ok(vec!["privacy", "pause"]),
        ToggleAction::Privacy { consented: true } => Ok(vec!["privacy", "resume"]),
        // 동의는 사람이 직접 읽고 답해야 하므로 대신 실행하지 않는다.
        ToggleAction::Privacy { consented: false } => {
            Err("터미널에서 `clew privacy consent`를 직접 실행한다".into())
        }
        _ => Err("clew에 넘길 수 없는 항목이다".into()),
    }
}

fn stale() -> String {
    "화면의 상태와 파일이 다르다. 다시 스캔한다".into()
}

/// 확인 창에 보일 1줄: 대상과 동작.
pub fn preview_toggle(item: &HarnessItem) -> String {
    let verb = if item.enabled { "끄기" } else { "켜기" };
    if !item.toggleable {
        return format!("{}: 여기서 바꿀 수 없다", item.name);
    }
    let path = item.source_path.display();
    let change = match &item.action {
        ToggleAction::ClewExtra { .. } => match cli_args(item) {
            Ok(args) => format!(
                "`clew {}` 실행 (모든 에이전트 규칙·훅 전체 동기화 포함 · clew 확인 창에서 한 번 더 승인한다)",
                args.join(" ")
            ),
            Err(guide) => guide,
        },
        ToggleAction::Privacy { .. } => match cli_args(item) {
            Ok(args) => format!("`clew {}` 실행", args.join(" ")),
            Err(guide) => guide,
        },
        ToggleAction::Folder {
            parent,
            name,
            stash,
        } => {
            let (from, to) = fs_toggle::folder_move(parent, name, stash, item.enabled);
            format!("{} → {} 폴더 이동", from.display(), to.display())
        }
        ToggleAction::ClaudePlugin { id } => {
            format!("{path}의 enabledPlugins.{id} = {}", !item.enabled)
        }
        ToggleAction::JsonMcp { name } => {
            let (from, to) = json_toggle::mcp_move(item.enabled);
            format!("{path}의 {from}.{name} → {to}.{name} 이동")
        }
        ToggleAction::TomlMcp { name } => {
            let edit = if item.enabled {
                "enabled = false 설정"
            } else {
                "enabled 키 제거"
            };
            format!("{path}의 [mcp_servers.{name}]에 {edit}")
        }
        ToggleAction::Hook { event, .. } => {
            let edit = if item.enabled {
                "항목을 보관 파일로 옮기기"
            } else {
                "항목을 보관 파일에서 되돌리기"
            };
            format!("{path}의 {event} 훅 {edit}")
        }
        ToggleAction::None => "동작 없음".into(),
    };
    format!("{verb}: {change}")
}

/// 검증된 `clew-consent::Approval`을 받아 인프로세스 도메인 크레이트 및 로컬 파일 편집기로 토글을 적용한다.
pub fn apply_toggle_approved(
    home: &Path,
    local_app_data: Option<&Path>,
    item: &HarnessItem,
    approval: &Approval,
    test_now: Option<&str>,
) -> Result {
    let (required_action, _) = toggle_consent_spec(home, item)?;
    let required_tier = classify_tier(&required_action);
    if approval.tier() < required_tier {
        return Err(format!(
            "{}: 등급 {} 이상의 승인이 필요하다 (전달됨: 등급 {})",
            item.name,
            required_tier.as_u8(),
            approval.tier().as_u8()
        ));
    }

    match &item.action {
        ToggleAction::ClewExtra { name } => apply_clew_extra_in_process(
            home,
            local_app_data,
            name,
            item.enabled,
            approval,
            test_now,
        ),
        ToggleAction::Privacy { consented: true } => {
            apply_privacy_in_process(home, local_app_data, item.enabled)
        }
        ToggleAction::Privacy { consented: false } => {
            Err("터미널에서 `clew privacy consent`를 직접 실행한다".into())
        }
        _ => apply_local_asset_toggle(home, item),
    }
}

#[cfg(test)]
pub(crate) fn apply_toggle(home: &Path, item: &HarnessItem, cli: &dyn CliRunner) -> Result {
    if !item.toggleable {
        return Err(format!("{}: 여기서 바꿀 수 없는 항목이다", item.name));
    }
    match &item.action {
        ToggleAction::ClewExtra { .. } | ToggleAction::Privacy { .. } => cli.run(&cli_args(item)?),
        _ => apply_local_asset_toggle(home, item),
    }
}

fn apply_local_asset_toggle(home: &Path, item: &HarnessItem) -> Result {
    let path = &item.source_path;
    match &item.action {
        ToggleAction::Folder {
            parent,
            name,
            stash,
        } => fs_toggle::move_folder(parent, name, stash, item.enabled),
        ToggleAction::ClaudePlugin { id } => json_toggle::toggle_plugin(path, id, item.enabled),
        ToggleAction::JsonMcp { name } => json_toggle::toggle_mcp(path, name, item.enabled),
        ToggleAction::TomlMcp { name } => toml_toggle::toggle_mcp(path, name, item.enabled),
        ToggleAction::Hook {
            group,
            event,
            fingerprint,
            occurrence,
        } => {
            let target = hook_toggle::HookTarget {
                file: path,
                group: group.as_deref(),
                event,
                fingerprint,
                occurrence: *occurrence,
            };
            if item.enabled {
                hook_toggle::disable(home, &target, &item.id)
            } else {
                hook_toggle::enable(home, &target)
            }
        }
        ToggleAction::ClewExtra { .. } | ToggleAction::Privacy { .. } | ToggleAction::None => {
            Err("동작이 없는 항목이다".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_contracts::ConsentValue;
    use clew_install::record_consent_at;
    use clew_kernel::state::read_consent_and_pause_at;
    use clew_platform::{os_temp_candidates, real_account_home};
    use std::fs;
    use std::path::PathBuf;

    fn make_temp_sandbox(tag: &str) -> PathBuf {
        let base = real_account_home()
            .and_then(|real| os_temp_candidates(&real).into_iter().find(|p| p.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("clew-ui-toggler-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn domain_cli_runner_toggles_privacy_in_process_without_external_binary() {
        let sb = make_temp_sandbox("privacy");
        let home = sb.join("home");
        let local_base = sb.join("local");
        let local_clew = local_base.join("clew");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&local_clew).unwrap();
        record_consent_at(&local_clew, ConsentValue::Yes, Some("2026-12-29T00:00:00Z")).unwrap();

        let runner = DomainCliRunner::new_headless_for_test(&home, Some(local_base), None);
        runner.run(&["privacy", "pause"]).unwrap();
        assert!(read_consent_and_pause_at(&local_clew.join("state.json")).1);

        runner.run(&["privacy", "resume"]).unwrap();
        assert!(!read_consent_and_pause_at(&local_clew.join("state.json")).1);

        let _ = fs::remove_dir_all(&sb);
    }

    #[test]
    fn domain_cli_runner_rejects_unattended_tier2_extra_disable() {
        let sb = make_temp_sandbox("tier2");
        let home = sb.join("home");
        fs::create_dir_all(home.join(".clew/profile")).unwrap();
        fs::write(
            home.join(".clew/profile/profile.json"),
            r#"{"v":1,"agents":["claude"],"language":"ko","extras":["verify-gate"]}"#,
        )
        .unwrap();

        let runner = DomainCliRunner::new_headless_for_test(
            &home,
            Some(sb.join("local")),
            Some("2026-12-29T00:00:00Z".into()),
        );
        let err = runner
            .run(&["init", "--without", "verify-gate"])
            .unwrap_err();
        assert!(
            err.contains("승인 거부") && err.contains("등급 2"),
            "무인 등급 2 선택 기능 해제는 거부되어야 함: {err}"
        );

        let _ = fs::remove_dir_all(&sb);
    }
}
