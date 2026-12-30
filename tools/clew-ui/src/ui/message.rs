//! IPC 메시지의 모양. 모든 변이는 `Preview`/`PreviewToggle` → `Apply`/`ApplyToggle`(`id` + `token`) 2단계다 (V7-05).

use crate::ui_state::{AgentFilter, CategoryFilter, OriginFilter};
use serde::{Deserialize, Serialize};
use serde_json::Value;

// `ui_state`의 필터에 serde 표현만 붙인다. 변형이 어긋나면 컴파일이 실패한다.
#[derive(Serialize, Deserialize)]
#[serde(remote = "OriginFilter")]
enum OriginDef {
    All,
    ClewManaged,
    UserAdded,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AgentFilter")]
enum AgentDef {
    All,
    Claude,
    Codex,
    Antigravity,
    Shared,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CategoryFilter")]
enum CategoryDef {
    All,
    ClewExtra,
    Skill,
    Plugin,
    McpServer,
    Hook,
    Privacy,
}

/// 2단계 `Preview → Apply`로만 실행 가능한 모든 상태 변이 및 외부 전송 동작.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub(super) enum MutationAction {
    Toggle { id: String },
    ApproveProposal { id: String },
    RejectProposal { id: String },
    SnoozeProposal { id: String, days: u8 },
    ReviewProposal { id: String },
    ApplyCompressedProposal { id: String, text: String },
    EvolveAuto,
    ApplyMode { mode: String },
    UpgradePacks,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub(super) enum Request {
    Scan,
    ToggleOrigin {
        #[serde(with = "OriginDef")]
        origin: OriginFilter,
    },
    SetFilter {
        #[serde(with = "AgentDef")]
        agent: AgentFilter,
        #[serde(with = "CategoryDef")]
        category: CategoryFilter,
        search: String,
        only_disabled: bool,
    },
    OpenExtras,
    CheckPacks,
    PreviewToggle {
        id: String,
    },
    Preview {
        action: MutationAction,
    },
    CancelToggle,
    CancelPreview,
    ApplyToggle {
        id: String,
        token: String,
    },
    Apply {
        id: String,
        token: String,
    },
}

#[derive(Serialize)]
pub struct View {
    #[serde(with = "OriginDef")]
    pub(super) origin: OriginFilter,
    #[serde(with = "AgentDef")]
    pub(super) agent: AgentFilter,
    #[serde(with = "CategoryDef")]
    pub(super) category: CategoryFilter,
    pub(super) search: String,
    pub(super) only_disabled: bool,
    pub(super) visible: Vec<String>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
pub enum Response {
    /// 스캔 결과. `notice`는 방금 끝난 변경의 (성공 여부, 문구)다.
    Report {
        report: Value,
        counts: Value,
        view: View,
        notice: Option<(bool, String)>,
    },
    View {
        view: View,
    },
    /// 1단계 미리보기 응답: `Apply`는 반드시 이 `id`와 64자 SHA-256 `token`을 함께 돌려보내야 한다.
    Preview {
        id: String,
        token: String,
        tier: u8,
        title: String,
        target_path: String,
        preview: String,
        reversible: bool,
    },
    Cancelled,
    Applying {
        id: String,
    },
    ReviewResult {
        ok: bool,
        review: Option<Value>,
        error: Option<String>,
    },
    Error {
        message: String,
    },
}
