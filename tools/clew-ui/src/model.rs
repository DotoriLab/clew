//! 도메인 모델과, `scanner` · `toggler`가 공유하는 정본 상수 · 경로(`clew-contracts` · `clew-agents` 위임).

use clew_agents::hook_settings_file_at;
use clew_contracts::{AgentId, SnapshotAgentSignals, SnapshotCollection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub use clew_contracts::EXTRA_NAMES as KNOWN_EXTRAS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Agent {
    Claude,
    Codex,
    Antigravity,
    Shared,
}

impl From<AgentId> for Agent {
    fn from(id: AgentId) -> Self {
        match id {
            AgentId::Claude => Self::Claude,
            AgentId::Codex => Self::Codex,
            AgentId::Antigravity => Self::Antigravity,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Origin {
    ClewManaged,
    UserAdded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Category {
    ClewExtra,
    Hook,
    Skill,
    Plugin,
    McpServer,
    Privacy,
}

/// 토글에 필요한 좌표. 직렬화되므로 설정 값(훅 본문 · env)은 담지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ToggleAction {
    ClewExtra {
        name: String,
    },
    Privacy {
        consented: bool,
    },
    /// `parent/name` ↔ `parent/<stash>/name`
    Folder {
        parent: PathBuf,
        name: String,
        stash: &'static str,
    },
    ClaudePlugin {
        id: String,
    },
    JsonMcp {
        name: String,
    },
    TomlMcp {
        name: String,
    },
    Hook {
        group: Option<String>,
        event: String,
        fingerprint: String,
        /// 내용이 같은 훅 가운데 몇 번째인지 (켜진 훅 · 보관 훅 각각 0부터).
        occurrence: usize,
    },
    None,
}

#[derive(Debug, Clone, Serialize)]
pub struct HarnessItem {
    pub id: String,
    pub name: String,
    pub agent: Agent,
    pub origin: Origin,
    pub category: Category,
    pub external: bool,
    pub enabled: bool,
    pub toggleable: bool,
    pub source_path: PathBuf,
    pub summary: String,
    pub detail: String,
    pub tokens: u64,
    pub action: ToggleAction,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentTokenCost {
    pub agent: Agent,
    pub region_bytes: u64,
    pub region_tokens: u64,
    pub file_bytes: u64,
    pub file_tokens: u64,
    pub skill_tokens: u64,
    pub agent_tokens: u64,
    pub total_tokens: u64,
    pub synced: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanWarning {
    pub source_path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingProposal {
    pub id: String,
    pub kind: String,
    pub agent: String,
    pub created: String,
    pub summary: String,
    pub preview: String,
    pub snoozed_until: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModeInfo {
    pub name: String,
    pub skill_count: usize,
    pub estimated_tokens: u64,
    pub skills: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ScanReport {
    pub v: u32,
    pub items: Vec<HarnessItem>,
    pub warnings: Vec<ScanWarning>,
    pub token_costs: Vec<AgentTokenCost>,
    pub pending_count: usize,
    pub rule_count: Option<usize>,
    pub last_signal: Option<String>,
    pub collection: SnapshotCollection,
    pub signals: Vec<SnapshotAgentSignals>,
    pub pending_proposals: Vec<PendingProposal>,
    pub active_modes: Vec<String>,
    pub available_modes: Vec<String>,
    pub mode_infos: Vec<ModeInfo>,
    pub pool_skill_count: usize,
}

impl Default for ScanReport {
    fn default() -> Self {
        Self {
            v: 1,
            items: Vec::new(),
            warnings: Vec::new(),
            token_costs: Vec::new(),
            pending_count: 0,
            rule_count: None,
            last_signal: None,
            collection: SnapshotCollection {
                enabled: false,
                consent: None,
                paused: false,
                text: "꺼짐 (동의 미기록)".to_string(),
            },
            signals: Vec::new(),
            pending_proposals: Vec::new(),
            active_modes: vec!["all".to_string()],
            available_modes: Vec::new(),
            mode_infos: Vec::new(),
            pool_skill_count: 0,
        }
    }
}

/// 비활성 사용자 훅 1개. `~/.clew/ui-disabled/hooks.json`의 원소다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashedHook {
    pub id: String,
    pub file: PathBuf,
    pub event: String,
    pub group: Option<String>,
    pub index: usize,
    pub entry: Value,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct HookStash {
    pub hooks: Vec<StashedHook>,
}

pub const DISABLED_SKILLS: &str = clew_packs::DISABLED_SKILLS_DIR;
pub const DISABLED_PLUGINS: &str = ".clew-disabled-plugins";
pub const DISABLED_MCP_KEY: &str = "_clew_disabled_mcp";

pub struct HookFile {
    pub agent: Agent,
    pub path: PathBuf,
    /// Antigravity는 `hooks` 키 대신 최상위 그룹 아래에 이벤트가 있다.
    pub grouped: bool,
}

pub fn hook_files(home: &Path) -> [HookFile; 3] {
    [
        HookFile {
            agent: Agent::Claude,
            path: hook_settings_file_at(home, AgentId::Claude),
            grouped: false,
        },
        HookFile {
            agent: Agent::Codex,
            path: hook_settings_file_at(home, AgentId::Codex),
            grouped: false,
        },
        HookFile {
            agent: Agent::Antigravity,
            path: hook_settings_file_at(home, AgentId::Antigravity),
            grouped: true,
        },
    ]
}

pub fn hook_stash_path(home: &Path) -> PathBuf {
    home.join(".clew/ui-disabled/hooks.json")
}

/// `clew_kernel::paths::local_dir()`의 상위 로컬 데이터 기준 폴더(`<base>/clew`의 `<base>`).
pub fn resolve_local_app_data(home: &Path) -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"))
    } else if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"))
    }
}

/// 훅 원소의 식별값 (FNV-1a). 판이 바뀌어도 같아야 해서 `DefaultHasher`를 쓰지 않는다.
pub fn fingerprint(entry: &Value) -> String {
    let hash = entry
        .to_string()
        .bytes()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    format!("{hash:016x}")
}
