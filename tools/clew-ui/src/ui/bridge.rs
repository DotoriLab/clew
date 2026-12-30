//! JS ↔ Rust IPC 브리지 (`Preview → Apply` 2단계 + `clew-consent` 승인 게이트, V7-05).
//! 불변식: 모든 상태 변경은 직전 `Preview`/`PreviewToggle`이 발급한 1회용 SHA-256 `token`이 일치할 때만 실행한다.

use super::actions::{build_preview, ExecutionKind, PendingMutation};
use super::actions_exec::{execute_pending_mutation, ExecutionOutput};
use super::consent_gate::ConsentRuntimeOptions;
use super::job::{Job, JobOutcome};
use super::message::{MutationAction, Request, Response, View};
use super::packs_ops::check_packs_in_process;
use crate::scanner::scan_home_with_now;
use crate::ui_state::{CategoryFilter, UiState};
use serde_json::json;
use std::path::PathBuf;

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
    consent_opts: ConsentRuntimeOptions,
    pending_mutation: Option<PendingMutation>,
    preview_seq: u64,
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
            consent_opts: ConsentRuntimeOptions::default(),
            pending_mutation: None,
            preview_seq: 0,
            job: None,
        }
    }

    /// 임시 HOME 통합 시험 전용 무창 생성자 (등급 2는 여전히 OS 인증 부재로 거부된다).
    pub fn new_headless_for_test(
        home: PathBuf,
        local_app_data: Option<PathBuf>,
        test_now: Option<String>,
    ) -> Self {
        let mut app = Self::new(home, local_app_data);
        app.consent_opts = ConsentRuntimeOptions {
            force_no_window: true,
            test_tier1_assume_yes: true,
            test_now,
        };
        app
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn rescan_now(&mut self) {
        self.state.report = scan_home_with_now(
            &self.home,
            self.state.local_app_data.as_deref(),
            self.consent_opts.test_now.as_deref(),
        );
    }

    fn clear_pending(&mut self) {
        self.pending_mutation = None;
        self.state.cancel_confirm();
    }

    /// 해석하지 못한 메시지(또는 제거된 구 1단계 변이 요청)는 아무것도 바꾸지 않고 거부한다.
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
            JobOutcome::Mutation {
                label,
                is_review,
                result,
            } => {
                if is_review {
                    return Some(match result {
                        Ok(ExecutionOutput::Review(review)) => Response::ReviewResult {
                            ok: true,
                            review: Some(review),
                            error: None,
                        },
                        Ok(ExecutionOutput::Banner(msg)) => Response::ReviewResult {
                            ok: false,
                            review: None,
                            error: Some(msg),
                        },
                        Err(msg) => Response::ReviewResult {
                            ok: false,
                            review: None,
                            error: Some(msg),
                        },
                    });
                }
                self.rescan_now();
                self.state.status_banner = Some(match result {
                    Ok(ExecutionOutput::Banner(text)) => (true, text),
                    Ok(ExecutionOutput::Review(_)) => (true, format!("{label}: 완료")),
                    Err(err) => (false, format!("{label} — 실패: {err}")),
                });
            }
            JobOutcome::ReadOnly { label, result } => {
                self.rescan_now();
                self.state.status_banner = Some(match result {
                    Ok(out) => (true, summarize_cli_output(&label, &out)),
                    Err(msg) => (false, msg),
                });
            }
        }
        Some(self.report())
    }

    fn dispatch(&mut self, request: Request) -> Response {
        match request {
            Request::Scan => {
                self.clear_pending();
                self.rescan_now();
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
            Request::CheckPacks => {
                if self.busy() {
                    return error("다른 작업을 실행하는 중이다");
                }
                let home = self.home.clone();
                self.job = Some(Job::spawn_readonly("외부 번들 점검", move || {
                    check_packs_in_process(&home)
                }));
                return Response::Applying {
                    id: "packs:check".into(),
                };
            }
            Request::PreviewToggle { id } => {
                return self.preview(MutationAction::Toggle { id });
            }
            Request::Preview { action } => {
                return self.preview(action);
            }
            Request::CancelToggle | Request::CancelPreview => {
                self.clear_pending();
                return Response::Cancelled;
            }
            Request::ApplyToggle { id, token } | Request::Apply { id, token } => {
                return self.apply(id, token);
            }
        }
        Response::View { view: self.view() }
    }

    fn preview(&mut self, action: MutationAction) -> Response {
        if self.busy() {
            return error("다른 변경을 적용하는 중이다");
        }
        self.clear_pending();
        self.preview_seq = self.preview_seq.wrapping_add(1);
        match build_preview(&self.home, &self.state, self.preview_seq, action) {
            Ok(pending) => {
                let response = Response::Preview {
                    id: pending.id.clone(),
                    token: pending.token.clone(),
                    tier: pending.consent.tier.as_u8(),
                    title: pending.title.clone(),
                    target_path: pending.target_path.to_string_lossy().into_owned(),
                    preview: pending.preview.clone(),
                    reversible: pending.reversible,
                };
                self.pending_mutation = Some(pending);
                response
            }
            Err(msg) => error(msg),
        }
    }

    fn apply(&mut self, id: String, token: String) -> Response {
        if self.busy() {
            return error("다른 변경을 적용하는 중이다");
        }
        if token.is_empty() {
            return error("미리보기 토큰이 없다");
        }
        let matches = self
            .pending_mutation
            .as_ref()
            .is_some_and(|p| p.id == id && p.token == token);
        if !matches {
            return error("확인한 미리보기와 일치하지 않는다");
        }
        let Some(mut pending) = self.pending_mutation.take() else {
            return error("확인한 변경이 없다");
        };

        let home = self.home.clone();
        let local = self.state.local_app_data.clone();
        let opts = self.consent_opts.clone();
        let label = pending.label.clone();
        let is_review = matches!(pending.kind, ExecutionKind::ReviewProposal { .. });
        self.job = Some(Job::spawn_mutation(label, is_review, move || {
            execute_pending_mutation(&home, local.as_deref(), &mut pending, &opts)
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
    use super::super::actions::{is_valid_mode_arg, is_valid_proposal_id};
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
        let mut app = App::new_headless_for_test(dir.path().into(), None, None);

        let scan = send(&mut app, r#"{"type":"Scan"}"#);
        let items = scan["report"]["items"].as_array().unwrap();
        let found = items.iter().find(|i| i["name"] == "mine").unwrap();
        let id = found["id"].as_str().unwrap();
        let preview_req = json!({"type": "PreviewToggle", "id": id}).to_string();

        let prev = send(&mut app, &preview_req);
        assert_eq!(prev["type"], "Preview");
        let token = prev["token"].as_str().unwrap().to_string();

        for bad in [
            "",
            "{",
            "null",
            r#"{"type":"Nope"}"#,
            r#"{"type":"ApplyToggle"}"#,
            r#"{"type":"ApplyToggle","id":1}"#,
            r#"{"type":"ApplyToggle","id":"x","token":"y","force":true}"#,
        ] {
            assert_eq!(send(&mut app, bad)["type"], "Error", "{bad}");
        }
        assert!(!app.busy() && skill.exists());

        let apply_req = json!({"type": "ApplyToggle", "id": id, "token": token}).to_string();
        assert_eq!(send(&mut app, &apply_req)["type"], "Applying");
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
    fn pending_proposals_scanned_and_bad_preview_inputs_rejected() {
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

        let mut app = App::new_headless_for_test(
            dir.path().into(),
            None,
            Some("2026-12-20T00:00:00Z".into()),
        );
        let scan = send(&mut app, r#"{"type":"Scan"}"#);
        assert_eq!(scan["report"]["pending_count"], 1);
        let props = scan["report"]["pending_proposals"].as_array().unwrap();
        assert_eq!(props.len(), 1);
        assert_eq!(props[0]["id"], "20261213T000000Z-abc123");
        assert_eq!(props[0]["summary"], "테스트 제안");

        for bad in [
            r#"{"type":"Preview","action":{"kind":"ApproveProposal","id":"../etc"}}"#,
            r#"{"type":"Preview","action":{"kind":"RejectProposal","id":"--flag"}}"#,
            r#"{"type":"Preview","action":{"kind":"SnoozeProposal","id":"ok-id","days":0}}"#,
            r#"{"type":"Preview","action":{"kind":"SnoozeProposal","id":"ok-id","days":31}}"#,
            r#"{"type":"Preview","action":{"kind":"ApplyMode","mode":"--help"}}"#,
            r#"{"type":"Preview","action":{"kind":"ApplyMode","mode":""}}"#,
            r#"{"type":"Preview","action":{"kind":"ApplyMode","mode":"core;rm"}}"#,
        ] {
            assert_eq!(send(&mut app, bad)["type"], "Error", "{bad}");
        }
        assert!(is_valid_proposal_id("20261213T000000Z-abc123"));
        assert!(!is_valid_proposal_id("--bad"));
    }

    #[test]
    fn modes_and_skill_pool_scanned_safely() {
        let dir = tempfile::tempdir().unwrap();
        let pool = dir.path().join(".clew/skills");
        std::fs::create_dir_all(pool.join("spec")).unwrap();
        std::fs::write(pool.join("spec/SKILL.md"), "---\ndescription: \"s\"\n---\n").unwrap();
        std::fs::create_dir_all(pool.join("anvil")).unwrap();
        std::fs::write(
            pool.join("anvil/SKILL.md"),
            "---\ndescription: \"a\"\n---\n",
        )
        .unwrap();
        std::fs::create_dir_all(pool.join(".hidden")).unwrap();
        std::fs::write(
            dir.path().join(".clew/mode.json"),
            r#"{"active":["core","design"]}"#,
        )
        .unwrap();

        let mut app = App::new_headless_for_test(dir.path().into(), None, None);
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
