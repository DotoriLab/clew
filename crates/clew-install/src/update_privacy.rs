//! `clew update` 저장소 fast-forward 및 `clew privacy` 수집 상태 · 동의 · `wipe` 도메인 쓰기
//! (`clew/core/update.py` · `clew/core/datastore.py` · `clew/commands/privacy.py`, V5-05).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use clew_contracts::{AgentId, Approval, ApprovalTier, ConsentValue};
use clew_kernel::atomic::is_link;
use clew_kernel::profile_repo::git_at_raw;
use clew_kernel::state::{new_salt_at, read_consent_at, set_consent_at, set_pause_at};
use regex::Regex;

const FETCH_TIMEOUT: Duration = Duration::from_secs(120);
const GIT_SHORT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePreview {
    pub root: PathBuf,
    pub branch: String,
    pub old_head: String,
    pub new_head: String,
    pub log: Vec<String>,
    pub stat: String,
    pub fragments: bool,
    pub skills: bool,
}

fn fragment_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:clew/core/fragments/|crates/clew-rules/fragments/)|^(?:clew/adapters|crates/clew-agents/templates)/[^/]+/(?:vault/)?[^/]+\.md$",
        )
        .expect("fragment regex")
    })
}

fn skill_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:clew/adapters|crates/clew-agents/templates)/[^/]+/evolve/|^(?:clew/adapters|crates/clew-agents/templates)/codex/clew\.rules$|^(?:clew/agents|crates/clew-install/agent_defs)/",
        )
        .expect("skill regex")
    })
}

fn require_git_raw(
    reason: &str,
    root: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    git_at_raw(root, args, None, timeout)
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .map_err(|err| format!("{reason} ({err})"))
}

fn require_git(
    reason: &str,
    root: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    require_git_raw(reason, root, args, timeout).map(|s| s.trim().to_string())
}

/// 개발 저장소 상태를 검증하고 `git fetch` 뒤 fast-forward 미리보기 정보를 계산한다 (`update.py:check`).
pub fn check_update_at(repo_root: &Path) -> Result<UpdatePreview, String> {
    if !repo_root.join(".git").exists() {
        return Err(format!("git 저장소가 아니다: {}", repo_root.display()));
    }
    let branch = require_git(
        "브랜치에 있지 않다 (detached HEAD)",
        repo_root,
        &["symbolic-ref", "-q", "HEAD"],
        GIT_SHORT_TIMEOUT,
    )?;
    let dirty = require_git(
        "작업 폴더 상태를 읽지 못했다",
        repo_root,
        &["status", "--porcelain", "--untracked-files=no"],
        GIT_SHORT_TIMEOUT,
    )?;
    if !dirty.is_empty() {
        return Err(format!(
            "추적 파일에 커밋하지 않은 변경이 있다: {}",
            repo_root.display()
        ));
    }
    require_git(
        "업스트림이 없다",
        repo_root,
        &["rev-parse", "--verify", "-q", "@{u}"],
        GIT_SHORT_TIMEOUT,
    )?;
    require_git(
        "fetch 실패",
        repo_root,
        &["fetch", "--quiet"],
        FETCH_TIMEOUT,
    )?;
    let old_head = require_git(
        "HEAD를 읽지 못했다",
        repo_root,
        &["rev-parse", "HEAD"],
        GIT_SHORT_TIMEOUT,
    )?;
    let new_head = require_git(
        "업스트림을 읽지 못했다",
        repo_root,
        &["rev-parse", "@{u}"],
        GIT_SHORT_TIMEOUT,
    )?;

    if old_head == new_head {
        return Ok(UpdatePreview {
            root: repo_root.to_path_buf(),
            branch,
            old_head,
            new_head,
            log: Vec::new(),
            stat: String::new(),
            fragments: false,
            skills: false,
        });
    }

    require_git(
        "fast-forward가 아니다 (로컬 커밋이 있다)",
        repo_root,
        &["merge-base", "--is-ancestor", &old_head, &new_head],
        GIT_SHORT_TIMEOUT,
    )?;
    let names_raw = require_git_raw(
        "변경 목록을 읽지 못했다",
        repo_root,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            &old_head,
            &new_head,
        ],
        GIT_SHORT_TIMEOUT,
    )?;
    let names: Vec<&str> = names_raw.split('\0').filter(|s| !s.is_empty()).collect();

    let range = format!("{old_head}..{new_head}");
    let log_raw = require_git(
        "기록을 읽지 못했다",
        repo_root,
        &["log", "--oneline", &range],
        GIT_SHORT_TIMEOUT,
    )?;
    let log = if log_raw.is_empty() {
        Vec::new()
    } else {
        log_raw.lines().map(str::to_owned).collect()
    };
    let stat = require_git(
        "변경 통계를 읽지 못했다",
        repo_root,
        &["diff", "--stat", &old_head, &new_head],
        GIT_SHORT_TIMEOUT,
    )?;
    let fragments = names.iter().any(|n| fragment_regex().is_match(n));
    let skills = names.iter().any(|n| skill_regex().is_match(n));

    Ok(UpdatePreview {
        root: repo_root.to_path_buf(),
        branch,
        old_head,
        new_head,
        log,
        stat,
        fragments,
        skills,
    })
}

/// 등급 1 이상 `Approval`을 검증한 뒤 미리보기 시점의 브랜치·HEAD 불변을 확인하고 fast-forward 병합한다 (`update.py:apply`).
pub fn apply_update_at(preview: &UpdatePreview, approval: &Approval) -> Result<(), String> {
    if approval.tier() < ApprovalTier::Tier1 {
        return Err("update 반영에는 등급 1 이상의 승인이 필요하다".to_string());
    }
    let cur_branch = require_git(
        "브랜치에 있지 않다 (detached HEAD)",
        &preview.root,
        &["symbolic-ref", "-q", "HEAD"],
        GIT_SHORT_TIMEOUT,
    )?;
    if cur_branch != preview.branch {
        return Err("미리보기 뒤에 브랜치가 바뀌었다. `clew update`를 다시 실행한다".to_string());
    }
    let cur_head = require_git(
        "HEAD를 읽지 못했다",
        &preview.root,
        &["rev-parse", "HEAD"],
        GIT_SHORT_TIMEOUT,
    )?;
    if cur_head != preview.old_head {
        return Err("미리보기 뒤에 HEAD가 바뀌었다. `clew update`를 다시 실행한다".to_string());
    }
    require_git(
        "merge 실패",
        &preview.root,
        &[
            "merge",
            "--ff-only",
            "--no-overwrite-ignore",
            "--quiet",
            &preview.new_head,
        ],
        GIT_SHORT_TIMEOUT,
    )?;
    Ok(())
}

// --- privacy 도메인 쓰기 (`datastore.py` + `commands/privacy.py`) ---

pub fn pause_collection_at(local_data_dir: &Path) -> io::Result<()> {
    set_pause_at(&local_data_dir.join("state.json"), true)
}

pub fn resume_collection_at(local_data_dir: &Path) -> io::Result<()> {
    set_pause_at(&local_data_dir.join("state.json"), false)
}

pub fn record_consent_at(
    local_data_dir: &Path,
    value: ConsentValue,
    at_utc_iso: Option<&str>,
) -> io::Result<()> {
    set_consent_at(&local_data_dir.join("state.json"), value, at_utc_iso)
}

pub fn consent_notice_at(local_data_dir: &Path) -> String {
    let signals_dir = local_data_dir.join("signals");
    [
        "clew가 모으는 신호",
        "  - 필드: v · ts(시각) · agent · kind · proj(프로젝트 폴더의 salt 해시 8자)",
        "  - 에이전트에 따라: permission_mode · terminationReason · executionNum · error_class(오류 분류 이름)",
        &format!("  - 저장 위치: {}", signals_dir.display()),
        "  - 보존: 60일",
        "  - 저장하지 않는 것: 원문 · 경로 · 세션 ID",
        "동의가 예일 때만 수집한다. 동의해도 멈춤이면 수집하지 않는다 (clew privacy resume).",
    ]
    .join("\n")
}

pub fn consent_text_at(local_data_dir: &Path) -> String {
    match read_consent_at(&local_data_dir.join("state.json")) {
        Some(rec) => {
            let label = match rec.value {
                ConsentValue::Yes => "예",
                ConsentValue::No => "아니오",
            };
            format!("{label} ({})", rec.at)
        }
        None => "미기록".to_string(),
    }
}

fn match_simple_glob(name: &str, pattern: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return name == pattern;
    }
    if !name.starts_with(parts[0]) || !name.ends_with(parts[parts.len() - 1]) {
        return false;
    }
    let min_len: usize = parts.iter().map(|p| p.len()).sum();
    if name.len() < min_len {
        return false;
    }
    let mut cursor = parts[0].len();
    let end_limit = name.len() - parts[parts.len() - 1].len();
    for mid in &parts[1..parts.len() - 1] {
        if mid.is_empty() {
            continue;
        }
        let Some(rel) = name[cursor..end_limit].find(mid) else {
            return false;
        };
        cursor += rel + mid.len();
    }
    true
}

fn glob_regular_files(folder: &Path, pattern: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut matched = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if match_simple_glob(fname, pattern) && p.is_file() {
            matched.push(p);
        }
    }
    matched.sort();
    matched
}

/// `datastore.py:_scan` 8개 범주의 삭제 대상 파일 목록과 링크·정션 거부 오류를 함께 계산한다.
pub fn scan_wipe_targets_at(
    home: &Path,
    local_data_dir: &Path,
) -> (Vec<(String, Vec<PathBuf>)>, Vec<String>) {
    let signals = local_data_dir.join("signals");
    let queue = home.join(".clew").join("pending");
    let inbox = queue.join("inbox");

    let notified_names: Vec<String> = AgentId::ALL
        .into_iter()
        .map(|a| format!("notified.{}.json", a.as_str()))
        .collect();

    type RuleRow<'a> = (Vec<&'a Path>, &'a Path, String);
    let categories: Vec<(&str, Vec<RuleRow<'_>>)> = vec![
        (
            "신호",
            vec![
                (
                    vec![local_data_dir, &signals],
                    &signals,
                    "signals.*.jsonl".to_string(),
                ),
                (
                    vec![local_data_dir, &signals],
                    &signals,
                    "signals.*.jsonl.*.tmp".to_string(),
                ),
            ],
        ),
        (
            "대기 제안",
            vec![
                (vec![&queue], &queue, "*.json".to_string()),
                (vec![&queue], &queue, "*.tmp".to_string()),
                (vec![&queue, &inbox], &inbox, "*.json".to_string()),
            ],
        ),
        (
            "알림 시각",
            notified_names
                .iter()
                .map(|n| (vec![local_data_dir], local_data_dir, n.clone()))
                .collect(),
        ),
        (
            "주간 카운터",
            vec![
                (
                    vec![local_data_dir],
                    local_data_dir,
                    "stats.json".to_string(),
                ),
                (
                    vec![local_data_dir],
                    local_data_dir,
                    "stats.json.*.tmp".to_string(),
                ),
            ],
        ),
        (
            "규칙 사용 기록",
            vec![
                (
                    vec![local_data_dir],
                    local_data_dir,
                    "rule_use.json".to_string(),
                ),
                (
                    vec![local_data_dir],
                    local_data_dir,
                    "rule_use.json.*.tmp".to_string(),
                ),
            ],
        ),
        (
            "볼트 인덱스",
            [
                "vault_index.sqlite3",
                "vault_index.sqlite3-journal",
                "vault_index.sqlite3-wal",
                "vault_index.sqlite3-shm",
            ]
            .into_iter()
            .map(|p| (vec![local_data_dir], local_data_dir, p.to_string()))
            .collect(),
        ),
        (
            "훅 예외 기록",
            vec![(
                vec![local_data_dir],
                local_data_dir,
                "hook_errors.*.jsonl*".to_string(),
            )],
        ),
        (
            "안전 경고 기록",
            vec![(
                vec![local_data_dir],
                local_data_dir,
                "safety_warns.*.jsonl*".to_string(),
            )],
        ),
    ];

    let mut plan = Vec::new();
    let mut linked: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut linked_order = Vec::new();

    for (name, sources) in categories {
        let mut files = Vec::new();
        for (guards, folder, pattern) in sources {
            if let Some(&bad) = guards.iter().find(|&&g| is_link(g)) {
                let bad_buf = bad.to_path_buf();
                if !linked.contains_key(&bad_buf) {
                    linked.insert(
                        bad_buf.clone(),
                        format!("링크 · 정션 폴더라 지우지 않았다: {}", bad.display()),
                    );
                    linked_order.push(bad_buf);
                }
                continue;
            }
            files.extend(glob_regular_files(folder, &pattern));
        }
        plan.push((name.to_string(), files));
    }

    let errors = linked_order
        .into_iter()
        .filter_map(|k| linked.remove(&k))
        .collect();
    (plan, errors)
}

pub fn wipe_plan_at(home: &Path, local_data_dir: &Path) -> Vec<(String, Vec<PathBuf>)> {
    scan_wipe_targets_at(home, local_data_dir).0
}

pub type WipeSummary = (Vec<(String, usize)>, Vec<String>);

/// 등급 1 이상 `Approval`을 검증한 뒤 먼저 salt를 회전하고 8개 범주의 수집 데이터를 일괄 삭제한다 (`datastore.py:wipe`).
pub fn wipe_at(
    home: &Path,
    local_data_dir: &Path,
    approval: &Approval,
) -> Result<WipeSummary, String> {
    if approval.tier() < ApprovalTier::Tier1 {
        return Err("privacy wipe에는 등급 1 이상의 승인이 필요하다".to_string());
    }
    new_salt_at(&local_data_dir.join("state.json")).map_err(|e| e.to_string())?;
    let (plan, mut errors) = scan_wipe_targets_at(home, local_data_dir);
    let mut removed = Vec::new();
    for (name, files) in plan {
        let mut count = 0usize;
        for path in files {
            match fs::remove_file(&path) {
                Ok(()) => count += 1,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => errors.push(format!("지우지 못했다: {}: {e}", path.display())),
            }
        }
        removed.push((name, count));
    }
    Ok((removed, errors))
}
