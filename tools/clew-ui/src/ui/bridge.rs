//! JS ↔ Rust IPC. 상태 규칙은 `ui_state`, 창은 `mod.rs`.
//! 불변식: `ApplyToggle`은 직전에 `PreviewToggle`로 확인 창에 올린 항목만 실행한다.

use super::job::{Job, JobOutcome};
use super::message::{Request, Response, View};
use crate::toggler::{apply_toggle, SystemCliRunner};
use crate::ui_state::{CategoryFilter, PendingToggle, UiState};
use serde_json::json;
use std::path::PathBuf;

fn is_valid_proposal_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_valid_mode_arg(mode: &str) -> bool {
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

fn summarize_cli_output(label: &str, out: &str) -> String {
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return format!("{label}: 완료");
    }
    if label == "외부 번들 점검" {
        if lines.len() == 1 && !lines[0].contains("->") {
            return format!("{label}: {}", lines[0]);
        }
        let mut updates = Vec::new();
        let mut failed = 0usize;
        for line in &lines {
            let name = line.split_whitespace().next().unwrap_or("");
            if line.contains("업데이트 있음") {
                updates.push(name);
            } else if line.contains("확인 실패") {
                failed += 1;
            }
        }
        let total = lines.len();
        if updates.is_empty() && failed == 0 {
            return format!("외부 번들 {total}개 모두 최신");
        }
        let mut parts = Vec::new();
        if !updates.is_empty() {
            parts.push(format!(
                "업데이트 {}개 ({})",
                updates.len(),
                updates.join(", ")
            ));
        }
        if failed > 0 {
            parts.push(format!("실패 {failed}개"));
        }
        return format!("외부 번들 {total}개 점검: {}", parts.join(" · "));
    }
    format!("{label}: {}", lines[0])
}

fn error(message: impl Into<String>) -> Response {
    Response::Error {
        message: message.into(),
    }
}

pub struct App {
    home: PathBuf,
    state: UiState,
    /// 백그라운드에서 적용 중인 변경. 있는 동안 새 변경을 받지 않는다.
    job: Option<Job>,
}

impl App {
    /// 스캔은 화면이 `Scan`을 보낼 때 한다.
    pub fn new(home: PathBuf, local_app_data: Option<PathBuf>) -> Self {
        let state = UiState {
            local_app_data,
            ..UiState::default()
        };
        Self {
            home,
            state,
            job: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// 해석하지 못한 메시지는 아무것도 바꾸지 않고 거부한다.
    pub fn handle(&mut self, message: &str) -> Response {
        match serde_json::from_str(message) {
            Ok(request) => self.dispatch(request),
            Err(cause) => error(format!("잘못된 요청: {cause}")),
        }
    }

    /// 적용이 끝났으면 다시 스캔한 결과를 돌려준다. 기다리지 않는다.
    pub fn poll(&mut self) -> Option<Response> {
        let outcome = self.job.as_ref()?.poll()?;
        self.job = None;
        match outcome {
            JobOutcome::Toggle(pending, result) => {
                self.state.finish_toggle(&self.home, &pending, &result);
            }
            JobOutcome::Cli { label, result } => {
                if label == "AI 리뷰" {
                    return Some(match result {
                        Ok(out) => match serde_json::from_str::<serde_json::Value>(out.trim()) {
                            Ok(review) => Response::ReviewResult {
                                ok: true,
                                review: Some(review),
                                error: None,
                            },
                            Err(err) => Response::ReviewResult {
                                ok: false,
                                review: None,
                                error: Some(format!("리뷰 JSON 파싱 실패: {err}")),
                            },
                        },
                        Err(msg) => Response::ReviewResult {
                            ok: false,
                            review: None,
                            error: Some(msg),
                        },
                    });
                }
                self.state.rescan(&self.home);
                let banner = match result {
                    Ok(out) => (true, summarize_cli_output(&label, &out)),
                    Err(msg) => (false, msg),
                };
                self.state.status_banner = Some(banner);
            }
        }
        Some(self.report())
    }

    fn dispatch(&mut self, request: Request) -> Response {
        match request {
            Request::Scan => {
                self.state.cancel_confirm();
                self.state.rescan(&self.home);
                return self.report();
            }
            Request::ToggleOrigin { origin } => self.state.toggle_origin(origin),
            Request::SetFilter {
                agent,
                category,
                search,
                only_disabled,
            } => {
                self.state.agent = agent;
                self.state.category = category;
                self.state.search = search;
                self.state.only_disabled = only_disabled;
            }
            Request::OpenExtras => self.state.open_clew_extras(),
            Request::PreviewToggle { id } => return self.preview(id),
            Request::CancelToggle => {
                self.state.cancel_confirm();
                return Response::Cancelled;
            }
            Request::ApplyToggle { id } => return self.apply(id),
            Request::EvolveAuto => {
                return self.run_cli_action(
                    "AI 심화 분석",
                    "evolve:deep",
                    vec!["evolve", "--deep"],
                );
            }
            Request::ApproveProposal { id } => {
                if !is_valid_proposal_id(&id) {
                    return error("잘못된 제안 ID다");
                }
                return self.run_cli_action(
                    "제안 승인",
                    format!("approve:{id}"),
                    vec!["approve", &id],
                );
            }
            Request::RejectProposal { id } => {
                if !is_valid_proposal_id(&id) {
                    return error("잘못된 제안 ID다");
                }
                return self.run_cli_action(
                    "제안 거절",
                    format!("reject:{id}"),
                    vec!["reject", &id],
                );
            }
            Request::SnoozeProposal { id, days } => {
                if !is_valid_proposal_id(&id) || !(1..=30).contains(&days) {
                    return error("잘못된 보류 요청이다");
                }
                let days_str = days.to_string();
                return self.run_cli_action(
                    "제안 보류",
                    format!("later:{id}"),
                    vec!["later", &id, "--days", &days_str],
                );
            }
            Request::ReviewProposal { id } => {
                if !is_valid_proposal_id(&id) {
                    return error("잘못된 제안 ID다");
                }
                return self.run_cli_action(
                    "AI 리뷰",
                    format!("review:{id}"),
                    vec!["evolve", "--review", &id],
                );
            }
            Request::ApplyCompressedProposal { id, text } => {
                let trimmed = text.trim();
                if !is_valid_proposal_id(&id) || trimmed.is_empty() || trimmed.len() > 2000 {
                    return error("잘못된 압축 적용 요청이다");
                }
                if self.busy() {
                    return error("다른 작업을 실행하는 중이다");
                }
                let home = self.home.clone();
                let owned_id = id.clone();
                let owned_text = trimmed.to_string();
                self.job = Some(Job::spawn_cli("압축본 승인", move || {
                    let runner = SystemCliRunner::new(&home);
                    runner.run_capture(&[
                        "evolve",
                        "--rewrite",
                        &owned_id,
                        "--text",
                        &owned_text,
                    ])?;
                    runner.run_capture(&["approve", &owned_id])
                }));
                return Response::Applying {
                    id: format!("compress:{id}"),
                };
            }
            Request::ApplyMode { mode } => {
                if !is_valid_mode_arg(&mode) {
                    return error("잘못된 모드 이름이다");
                }
                return self.run_cli_action(
                    "모드 전환",
                    format!("mode:{mode}"),
                    vec!["mode", &mode],
                );
            }
            Request::CheckPacks => {
                return self.run_cli_action(
                    "외부 번들 점검",
                    "packs:check",
                    vec!["packs", "check"],
                );
            }
            Request::UpgradePacks => {
                return self.run_cli_action(
                    "외부 번들 업그레이드",
                    "packs:upgrade",
                    vec!["packs", "upgrade", "--all"],
                );
            }
        }
        Response::View { view: self.view() }
    }

    fn run_cli_action(
        &mut self,
        label: &str,
        action_id: impl Into<String>,
        args: Vec<&str>,
    ) -> Response {
        if self.busy() {
            return error("다른 작업을 실행하는 중이다");
        }
        let home = self.home.clone();
        let owned_args: Vec<String> = args.into_iter().map(str::to_string).collect();
        self.job = Some(Job::spawn_cli(label, move || {
            let refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
            SystemCliRunner::new(&home).run_capture(&refs)
        }));
        Response::Applying {
            id: action_id.into(),
        }
    }

    fn preview(&mut self, id: String) -> Response {
        if self.busy() {
            return error("다른 변경을 적용하는 중이다");
        }
        self.state.cancel_confirm();
        self.state.request_toggle(&id);
        match &self.state.confirm_pending {
            Some(pending) => Response::Preview {
                preview: pending.preview.clone(),
                id,
            },
            None => error(self.state.status_banner.take().unwrap_or_default().1),
        }
    }

    /// `clew` CLI는 몇 초가 걸릴 수 있어서 화면 스레드 밖에서 적용한다.
    fn apply(&mut self, id: String) -> Response {
        if self.busy() {
            return error("다른 변경을 적용하는 중이다");
        }
        let confirmed = self.state.confirm_pending.as_ref();
        if confirmed.is_none_or(|pending| pending.item.id != id) {
            return error("확인한 변경이 없다");
        }
        let Some(pending) = self.state.take_confirmed() else {
            return error("확인한 변경이 없다");
        };
        let home = self.home.clone();
        self.job = Some(Job::spawn(pending, move |pending: &PendingToggle| {
            apply_toggle(&home, &pending.item, &SystemCliRunner::new(&home))
        }));
        Response::Applying { id }
    }

    fn view(&self) -> View {
        let items = self.state.filtered_items();
        View {
            origin: self.state.origin,
            agent: self.state.agent,
            category: self.state.category,
            search: self.state.search.clone(),
            only_disabled: self.state.only_disabled,
            visible: items.into_iter().map(|item| item.id.clone()).collect(),
        }
    }

    fn report(&mut self) -> Response {
        use CategoryFilter::*;
        let report = match serde_json::to_value(&self.state.report) {
            Ok(report) => report,
            Err(cause) => return error(format!("직렬화 실패: {cause}")),
        };
        let c = self.state.counts();
        let count = |filter| self.state.count(filter);
        let counts = json!({
            "total": c.total, "enabled": c.enabled, "disabled": c.disabled,
            "managed": c.managed, "user": c.user, "warnings": c.warnings,
            "categories": {
                "All": count(All), "ClewExtra": count(ClewExtra), "Skill": count(Skill),
                "Plugin": count(Plugin), "McpServer": count(McpServer),
                "Hook": count(Hook), "Privacy": count(Privacy),
            },
        });
        Response::Report {
            report,
            counts,
            view: self.view(),
            notice: self.state.status_banner.take(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn send(app: &mut App, message: &str) -> Value {
        serde_json::to_value(app.handle(message)).unwrap()
    }

    #[test]
    fn scan_preview_apply_round_trip_and_bad_messages_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join(".claude/skills/mine");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "x").unwrap();
        let mut app = App::new(dir.path().into(), None);

        let scan = send(&mut app, r#"{"type":"Scan"}"#);
        let items = scan["report"]["items"].as_array().unwrap();
        let found = items.iter().find(|i| i["name"] == "mine").unwrap();
        let id = found["id"].as_str().unwrap();
        let preview = json!({"type": "PreviewToggle", "id": id}).to_string();
        let apply = json!({"type": "ApplyToggle", "id": id}).to_string();

        assert_eq!(send(&mut app, &preview)["type"], "Preview");
        for bad in [
            "",
            "{",
            "null",
            r#"{"type":"Nope"}"#,
            r#"{"type":"ApplyToggle"}"#,
            r#"{"type":"ApplyToggle","id":1}"#,
            r#"{"type":"ApplyToggle","id":"x","force":true}"#,
        ] {
            assert_eq!(send(&mut app, bad)["type"], "Error", "{bad}");
        }
        assert!(!app.busy() && skill.exists());

        assert_eq!(send(&mut app, &apply)["type"], "Applying");
        let done = loop {
            if let Some(response) = app.poll() {
                break serde_json::to_value(response).unwrap();
            }
            std::thread::yield_now();
        };
        assert_eq!(done["type"], "Report");
        assert_eq!(done["notice"][0], true);
        assert!(!skill.exists());
    }

    #[test]
    fn pending_proposals_scanned_and_bad_proposal_ids_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let pending_dir = dir.path().join(".clew/pending");
        std::fs::create_dir_all(&pending_dir).unwrap();
        let sample = json!({
            "v": 1,
            "id": "20261213T000000Z-abc123",
            "created": "2026-12-13T00:00:00Z",
            "agent": "claude",
            "kind": "append",
            "summary": "테스트 제안",
            "preview": "+ 테스트 규칙",
            "payload": {"target": "rules/20261213T000000Z-abc123.md", "op": "append", "text": "테스트"}
        });
        std::fs::write(
            pending_dir.join("20261213T000000Z-abc123.json"),
            sample.to_string(),
        )
        .unwrap();

        let mut app = App::new(dir.path().into(), None);
        let scan = send(&mut app, r#"{"type":"Scan"}"#);
        assert_eq!(scan["report"]["pending_count"], 1);
        let props = scan["report"]["pending_proposals"].as_array().unwrap();
        assert_eq!(props.len(), 1);
        assert_eq!(props[0]["id"], "20261213T000000Z-abc123");
        assert_eq!(props[0]["summary"], "테스트 제안");

        for bad in [
            r#"{"type":"ApproveProposal","id":"../etc"}"#,
            r#"{"type":"RejectProposal","id":"--flag"}"#,
            r#"{"type":"SnoozeProposal","id":"ok-id","days":0}"#,
            r#"{"type":"SnoozeProposal","id":"ok-id","days":31}"#,
            r#"{"type":"ApplyMode","mode":"--help"}"#,
            r#"{"type":"ApplyMode","mode":""}"#,
            r#"{"type":"ApplyMode","mode":"core;rm"}"#,
        ] {
            assert_eq!(send(&mut app, bad)["type"], "Error", "{bad}");
        }
    }

    #[test]
    fn modes_and_skill_pool_scanned_safely() {
        let dir = tempfile::tempdir().unwrap();
        let pool = dir.path().join(".clew/skills");
        std::fs::create_dir_all(pool.join("spec")).unwrap();
        std::fs::create_dir_all(pool.join("anvil")).unwrap();
        std::fs::create_dir_all(pool.join(".hidden")).unwrap();
        std::fs::write(
            dir.path().join(".clew/mode.json"),
            r#"{"active":["core","design"]}"#,
        )
        .unwrap();

        let mut app = App::new(dir.path().into(), None);
        let scan = send(&mut app, r#"{"type":"Scan"}"#);
        assert_eq!(scan["report"]["pool_skill_count"], 2);
        assert_eq!(scan["report"]["active_modes"], json!(["core", "design"]));
        assert!(scan["report"]["available_modes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "core"));
        assert!(is_valid_mode_arg("core"));
        assert!(is_valid_mode_arg("+design"));
        assert!(is_valid_mode_arg("-docs"));
        assert!(!is_valid_mode_arg("--flag"));
        assert!(!is_valid_mode_arg("+-bad"));

        let check_out = "egm  aaa -> aaa  최신\nhumanizer  bbb -> ccc  업데이트 있음\nponytail  ddd -> eee  업데이트 있음\n";
        let sum = summarize_cli_output("외부 번들 점검", check_out);
        assert!(
            sum.contains("3개 점검")
                && sum.contains("업데이트 2개")
                && sum.contains("humanizer, ponytail"),
            "{sum}"
        );
    }
}
