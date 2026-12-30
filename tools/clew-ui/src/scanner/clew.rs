//! `clew` 자체 상태: 선택 기능(`clew-contracts::EXTRA_NAMES`)과 수집(`clew-kernel::state`).

use super::ScanContext;
use crate::mask;
use crate::model::*;
use clew_contracts::{is_known_extra_name, ConsentValue, DEFAULT_EXTRAS};
use clew_kernel::state::read_consent_and_pause_at;
use std::path::Path;

pub(super) fn scan_extras(context: &mut ScanContext) {
    let path = context.home.join(".clew/profile/profile.json");
    let profile = context.read_json(&path);
    let enabled: Vec<String> = match &profile {
        None => Vec::new(),
        Some(data) => match data.get("extras") {
            None => DEFAULT_EXTRAS.iter().map(|s| (*s).to_string()).collect(),
            Some(value) => value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        },
    };
    let unknown = enabled
        .iter()
        .map(String::as_str)
        .filter(|name| !is_known_extra_name(name));
    for name in KNOWN_EXTRAS.iter().copied().chain(unknown) {
        let known = is_known_extra_name(name);
        let shown = mask::text(name);
        context.report.items.push(HarnessItem {
            id: format!("extra:{shown}"),
            name: shown,
            agent: Agent::Shared,
            origin: Origin::ClewManaged,
            category: Category::ClewExtra,
            external: false,
            enabled: enabled.iter().any(|e| e == name),
            toggleable: known && profile.is_some(),
            source_path: path.clone(),
            summary: if known {
                "clew 선택 기능"
            } else {
                "이 판이 모르는 선택 기능"
            }
            .into(),
            detail: String::new(),
            tokens: 0,
            action: if known {
                ToggleAction::ClewExtra { name: name.into() }
            } else {
                ToggleAction::None
            },
        });
    }
}

pub(super) fn scan_privacy(context: &mut ScanContext, path: &Path) {
    let Some(state) = context.read_json(path) else {
        return;
    };
    let (consent_rec, kernel_paused) = read_consent_and_pause_at(path);
    let consented = match consent_rec {
        Some(c) => c.value == ConsentValue::Yes,
        None => {
            state
                .pointer("/consent/value")
                .and_then(serde_json::Value::as_str)
                == Some("yes")
        }
    };
    let paused = kernel_paused
        || state
            .get("pause")
            .is_some_and(|pause| *pause != serde_json::Value::Bool(false));
    let summary = match (consented, paused) {
        (false, _) => "동의 없음: 수집하지 않는다",
        (true, true) => "멈춤",
        (true, false) => "수집 중",
    };
    context.report.items.push(HarnessItem {
        id: "privacy:collection".into(),
        name: "수집".into(),
        agent: Agent::Shared,
        origin: Origin::ClewManaged,
        category: Category::Privacy,
        external: false,
        enabled: consented && !paused,
        toggleable: consented,
        source_path: path.to_path_buf(),
        summary: summary.into(),
        detail: if consented {
            String::new()
        } else {
            "터미널에서 `clew privacy consent`를 실행한다".into()
        },
        tokens: 0,
        action: ToggleAction::Privacy { consented },
    });
}
