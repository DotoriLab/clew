//! 세 에이전트의 스킬 폴더와 비활성 보관 폴더.

use super::{estimate_tokens, origin, ScanContext, SUMMARY_CHARS};
use crate::model::*;
use crate::{fs_safe, mask};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;

const SKILL_READ_LIMIT: u64 = 64 * 1024;

struct ScannedSkill {
    item: HarnessItem,
    pack_source: Option<String>,
    bundle: Option<String>,
}

/// 세 에이전트의 스킬을 스캔하고, 2개 이상 에이전트에 공통 설치된 `clew` 팩은 `Agent::Shared` 1개로 통합한다.
/// 에이전트별 턴당 스킬 토큰 합계 `[Claude, Codex, Antigravity]`는 통합 전 기준으로 정확히 돌려준다.
pub(super) fn scan(context: &mut ScanContext) -> [u64; 3] {
    let roots = [
        (0usize, Agent::Claude, context.home.join(".claude/skills")),
        (1usize, Agent::Codex, context.home.join(".agents/skills")),
        (
            2usize,
            Agent::Antigravity,
            context.home.join(".gemini/config/skills"),
        ),
    ];
    let mut per_agent_tokens = [0u64; 3];
    let mut collected: Vec<ScannedSkill> = Vec::new();

    for (idx, agent, root) in roots {
        if !root.is_dir() {
            context.warn(&root, "폴더 없음");
            continue;
        }
        for (dir, enabled) in [(root.clone(), true), (root.join(DISABLED_SKILLS), false)] {
            for child in context.child_dirs(&dir) {
                let Some((description, tokens)) = skill_description(context, &child.path) else {
                    continue;
                };
                if enabled {
                    per_agent_tokens[idx] += tokens;
                }
                let pack_file = child.path.join(".clew-pack.json");
                let has_pack_mark = pack_file.exists();
                let (pack_source, bundle) = if has_pack_mark {
                    read_pack_meta(&child.path, &pack_file)
                } else {
                    (None, None)
                };
                let managed = has_pack_mark || child.name == "evolve";
                let external = pack_source
                    .as_deref()
                    .is_some_and(|s| !s.is_empty() && s != "local");
                let state = if enabled { "on" } else { "off" };
                let detail = if external {
                    let src = mask::text(pack_source.as_deref().unwrap_or_default());
                    format!("외부 오픈소스 팩 (`clew packs`) · {src}")
                } else if managed {
                    "clew 팩이 관리한다 (`clew packs`)".into()
                } else {
                    String::new()
                };
                collected.push(ScannedSkill {
                    item: HarnessItem {
                        id: format!("skill:{agent:?}:{state}:{}", child.name),
                        name: child.name.clone(),
                        agent,
                        origin: origin(managed),
                        category: Category::Skill,
                        external,
                        enabled,
                        toggleable: !managed,
                        source_path: child.path,
                        summary: description,
                        detail,
                        tokens,
                        action: ToggleAction::Folder {
                            parent: root.clone(),
                            name: child.name,
                            stash: DISABLED_SKILLS,
                        },
                    },
                    pack_source,
                    bundle,
                });
            }
        }
    }

    // 2개 이상 에이전트에 공통 설치된 clew 관리 팩(로컬 · 외부) 또는 번들 하위 스킬은 Shared 1개로 묶어 중복을 없앤다.
    let mut groups: BTreeMap<(String, bool, bool), Vec<usize>> = BTreeMap::new();
    for (idx, entry) in collected.iter().enumerate() {
        if entry.item.origin == Origin::ClewManaged {
            let group_name = entry
                .bundle
                .clone()
                .unwrap_or_else(|| entry.item.name.clone());
            groups
                .entry((group_name, entry.item.enabled, entry.item.external))
                .or_default()
                .push(idx);
        }
    }

    let mut emitted = vec![false; collected.len()];
    for (idx, entry) in collected.iter().enumerate() {
        if emitted[idx] {
            continue;
        }
        if entry.item.origin == Origin::ClewManaged {
            let group_name = entry
                .bundle
                .clone()
                .unwrap_or_else(|| entry.item.name.clone());
            let key = (group_name.clone(), entry.item.enabled, entry.item.external);
            if let Some(members) = groups.get(&key) {
                if members.len() >= 2 {
                    let mut agent_names: Vec<&str> = Vec::new();
                    let mut skill_names: Vec<String> = Vec::new();
                    let mut unique_skill_tokens: BTreeMap<String, u64> = BTreeMap::new();
                    for &m in members {
                        let a = match collected[m].item.agent {
                            Agent::Claude => "Claude",
                            Agent::Codex => "Codex",
                            Agent::Antigravity => "Antigravity",
                            Agent::Shared => "공유",
                        };
                        if !agent_names.contains(&a) {
                            agent_names.push(a);
                        }
                        let sname = &collected[m].item.name;
                        if !skill_names.contains(sname) {
                            skill_names.push(sname.clone());
                        }
                        unique_skill_tokens
                            .entry(sname.clone())
                            .or_insert(collected[m].item.tokens);
                    }
                    let agents_label = agent_names.join(" · ");
                    let state = if entry.item.enabled { "on" } else { "off" };
                    let detail = if entry.bundle.is_some() {
                        let src = mask::text(entry.pack_source.as_deref().unwrap_or_default());
                        format!(
                            "외부 오픈소스 번들 {}개 스킬 ({agents_label}): {} · {src}",
                            skill_names.len(),
                            skill_names.join(", ")
                        )
                    } else if entry.item.external {
                        let src = mask::text(entry.pack_source.as_deref().unwrap_or_default());
                        format!("외부 오픈소스 팩 ({agents_label}) · {src}")
                    } else {
                        format!("직접 제작 전체 공유 로컬 팩 ({agents_label})")
                    };
                    let mut shared = entry.item.clone();
                    shared.id = format!("skill:Shared:{state}:{group_name}");
                    shared.name = group_name;
                    shared.agent = Agent::Shared;
                    shared.detail = detail;
                    shared.tokens = unique_skill_tokens.values().sum();
                    shared.action = ToggleAction::None;
                    context.report.items.push(shared);
                    for &m in members {
                        emitted[m] = true;
                    }
                    continue;
                }
            }
        }
        emitted[idx] = true;
        context.report.items.push(entry.item.clone());
    }

    let mut seen_names: HashSet<String> = HashSet::new();
    for entry in &collected {
        seen_names.insert(entry.item.name.clone());
    }

    // 공용 풀(`~/.clew/skills/`)에 보관 중인 비활성 스킬도 목록에 노출해 비활성 모드 칩 클릭 시 빈 화면이 뜨지 않게 한다.
    let pool_dir = context.home.join(".clew/skills");
    if pool_dir.is_dir() {
        for child in context.child_dirs(&pool_dir) {
            if seen_names.contains(&child.name) {
                continue;
            }
            let Some((description, tokens)) = skill_description(context, &child.path) else {
                continue;
            };
            let pack_file = child.path.join(".clew-pack.json");
            let (pack_source, _) = if pack_file.exists() {
                read_pack_meta(&child.path, &pack_file)
            } else {
                (None, None)
            };
            let external = pack_source
                .as_deref()
                .is_some_and(|s| !s.is_empty() && s != "local");
            context.report.items.push(HarnessItem {
                id: format!("skill:Pool:off:{}", child.name),
                name: child.name,
                agent: Agent::Shared,
                origin: origin(true),
                category: Category::Skill,
                external,
                enabled: false,
                toggleable: false,
                source_path: child.path,
                summary: description,
                detail: "공용 풀 보관 중 (모드에서 켜면 활성화 · 현재 상시 0 tok)".into(),
                tokens,
                action: ToggleAction::None,
            });
        }
    }

    per_agent_tokens
}

fn read_pack_meta(skill_dir: &Path, pack_file: &Path) -> (Option<String>, Option<String>) {
    if !fs_safe::is_inside(pack_file, skill_dir) {
        return (None, None);
    }
    let mut bytes = Vec::new();
    if fs::File::open(pack_file)
        .and_then(|f| f.take(SKILL_READ_LIMIT).read_to_end(&mut bytes))
        .is_err()
    {
        return (None, None);
    }
    let Ok(val) =
        serde_json::from_str::<Value>(fs_safe::strip_bom(&String::from_utf8_lossy(&bytes)))
    else {
        return (None, None);
    };
    let source = val
        .get("source")
        .and_then(Value::as_str)
        .map(str::to_string);
    let bundle = val
        .get("bundle")
        .and_then(Value::as_str)
        .map(str::to_string);
    (source, bundle)
}

/// `SKILL.md`가 없으면 None (스킬이 아니다). 폴더 밖을 가리키는 링크는 읽지 않는다.
fn skill_description(context: &mut ScanContext, skill_dir: &Path) -> Option<(String, u64)> {
    let file = skill_dir.join("SKILL.md");
    fs::symlink_metadata(&file).ok()?;
    if !fs_safe::is_inside(&file, skill_dir) {
        context.warn(&file, "스킬 폴더 밖을 가리켜 읽지 않는다");
        return None;
    }
    let mut bytes = Vec::new();
    if let Err(error) =
        fs::File::open(&file).and_then(|f| f.take(SKILL_READ_LIMIT).read_to_end(&mut bytes))
    {
        context.warn(&file, format!("읽기 실패: {}", error.kind()));
    }
    let description = frontmatter_description(&String::from_utf8_lossy(&bytes));
    let tokens = estimate_tokens(&description);
    let summary = mask::text(&description)
        .chars()
        .take(SUMMARY_CHARS)
        .collect();
    Some((summary, tokens))
}

pub(crate) fn frontmatter_description(text: &str) -> String {
    let mut lines = fs_safe::strip_bom(text).lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return String::new();
    }
    let mut front = lines.take_while(|line| line.trim_end() != "---");
    let Some(first) = front.find_map(|line| line.strip_prefix("description:")) else {
        return String::new();
    };
    let first = first.trim();
    // 블록 스칼라(`>` · `|`)와 여러 줄 값은 들여 쓴 줄을 이어 붙인다.
    let head = if first.starts_with(['>', '|']) {
        ""
    } else {
        first
    };
    let rest = front.take_while(|line| line.starts_with([' ', '\t']));
    let joined = std::iter::once(head)
        .chain(rest.map(str::trim))
        .collect::<Vec<_>>()
        .join(" ");
    joined.trim().trim_matches(['"', '\'']).to_string()
}
