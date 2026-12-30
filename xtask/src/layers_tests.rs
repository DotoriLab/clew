use std::collections::{BTreeMap, BTreeSet};

use clew_contracts::{parse_layers, LayersSpec, LAYERS_JSON};

use super::{
    cargo_tree_args, evaluate_layers, LayersInput, TargetSource, EXPECTED_NO_IO_CLIPPY_TOML,
};

fn valid_fixture() -> (LayersSpec, LayersInput) {
    let spec = parse_layers(LAYERS_JSON).expect("정본 layers.json");
    let metadata = r#"{
        "packages": [
            {
                "name": "clew-contracts",
                "manifest_path": "/ws/crates/clew-contracts/Cargo.toml",
                "targets": [
                    { "kind": ["lib"], "src_path": "/ws/crates/clew-contracts/src/lib.rs" }
                ],
                "dependencies": [
                    { "name": "serde", "path": null },
                    { "name": "serde_json", "path": null }
                ]
            },
            {
                "name": "clew-security",
                "manifest_path": "/ws/crates/clew-security/Cargo.toml",
                "targets": [
                    { "kind": ["lib"], "src_path": "/ws/crates/clew-security/src/lib.rs" }
                ],
                "dependencies": [
                    { "name": "clew-contracts", "path": "/ws/crates/clew-contracts" }
                ]
            },
            {
                "name": "xtask",
                "manifest_path": "/ws/xtask/Cargo.toml",
                "targets": [
                    { "kind": ["bin"], "src_path": "/ws/xtask/src/main.rs" }
                ],
                "dependencies": [
                    { "name": "clew-contracts", "path": "/ws/crates/clew-contracts" },
                    { "name": "clew-security", "path": "/ws/crates/clew-security" },
                    { "name": "serde_json", "path": null }
                ]
            }
        ]
    }"#
    .to_string();

    let mut tree_outputs = BTreeMap::new();
    tree_outputs.insert(
        "xtask".to_string(),
        "xtask v0.0.0 (/ws/xtask)\nclew-contracts v0.0.0 (/ws/crates/clew-contracts)\nclew-platform v0.0.0 (/ws/crates/clew-platform)\nclew-kernel v0.0.0 (/ws/crates/clew-kernel)\nclew-consent v0.0.0 (/ws/crates/clew-consent)\nclew-security v0.0.0 (/ws/crates/clew-security)\nserde v1.0.230\n"
            .to_string(),
    );
    tree_outputs.insert(
        "clew-sh".to_string(),
        "clew-sh v0.1.0 (/ws/tools/clew-sh)\nreqwest v0.13.2\ntokio v1.40.0\n".to_string(),
    );

    let mut entry_sources = BTreeMap::new();
    entry_sources.insert(
        "clew-contracts".to_string(),
        vec![TargetSource {
            rel_path: "clew-contracts/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(unsafe_code, clippy::disallowed_methods)]\n".to_string(),
        }],
    );
    entry_sources.insert(
        "clew-security".to_string(),
        vec![TargetSource {
            rel_path: "clew-security/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(unsafe_code, clippy::disallowed_methods)]\n".to_string(),
        }],
    );
    entry_sources.insert(
        "xtask".to_string(),
        vec![TargetSource {
            rel_path: "xtask/src/main.rs".to_string(),
            is_lib: false,
            content: "#![forbid(unsafe_code)]\nfn main() {}\n".to_string(),
        }],
    );

    let mut clippy_configs = BTreeMap::new();
    clippy_configs.insert(
        "clew-contracts".to_string(),
        Some(EXPECTED_NO_IO_CLIPPY_TOML.to_string()),
    );
    clippy_configs.insert(
        "clew-security".to_string(),
        Some(EXPECTED_NO_IO_CLIPPY_TOML.replace('\n', "\r\n")),
    );

    (
        spec,
        LayersInput {
            workspace_metadata_json: metadata,
            tree_outputs,
            entry_sources,
            clippy_configs,
            dot_clippy_crates: BTreeSet::new(),
        },
    )
}

#[test]
fn valid_workspace_passes_all_four_checks() {
    let (spec, input) = valid_fixture();
    assert_eq!(evaluate_layers(&spec, &input), Ok(()));
}

#[test]
fn reject_1_unlisted_edge() {
    let (spec, mut input) = valid_fixture();
    input.workspace_metadata_json = r#"{
        "packages": [
            {
                "name": "clew-contracts",
                "manifest_path": "/ws/crates/clew-contracts/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-contracts/src/lib.rs" }],
                "dependencies": []
            },
            {
                "name": "clew-platform",
                "manifest_path": "/ws/crates/clew-platform/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-platform/src/lib.rs" }],
                "dependencies": [
                    { "name": "clew-contracts", "path": "/ws/crates/clew-contracts" }
                ]
            },
            {
                "name": "clew-security",
                "manifest_path": "/ws/crates/clew-security/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-security/src/lib.rs" }],
                "dependencies": [
                    { "name": "clew-contracts", "path": "/ws/crates/clew-contracts" },
                    { "name": "clew-platform", "path": "/ws/crates/clew-platform" }
                ]
            }
        ]
    }"#
    .to_string();
    let errs = evaluate_layers(&spec, &input).expect_err("허용되지 않은 간선은 실패해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("목록에 없는 간선: clew-security -> clew-platform")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_2_unlisted_crate() {
    let (spec, mut input) = valid_fixture();
    input.workspace_metadata_json = r#"{
        "packages": [
            {
                "name": "clew-contracts",
                "manifest_path": "/ws/crates/clew-contracts/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-contracts/src/lib.rs" }],
                "dependencies": []
            },
            {
                "name": "clew-rogue",
                "manifest_path": "/ws/crates/clew-rogue/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-rogue/src/lib.rs" }],
                "dependencies": []
            }
        ]
    }"#
    .to_string();
    input.entry_sources.insert(
        "clew-rogue".to_string(),
        vec![TargetSource {
            rel_path: "clew-rogue/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(unsafe_code)]".to_string(),
        }],
    );
    let errs = evaluate_layers(&spec, &input).expect_err("목록 밖 크레이트는 실패해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("목록에 없는 크레이트: clew-rogue")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_3_clew_hook_forbidden_closure() {
    let (spec, mut input) = valid_fixture();
    input.tree_outputs.insert(
        "clew-hook".to_string(),
        "clew-hook v0.0.0 (/ws/apps/clew-hook)\nclew-agents v0.0.0 (/ws/crates/clew-agents)\nclew-consent v0.0.0 (/ws/crates/clew-consent)\n"
            .to_string(),
    );
    let errs = evaluate_layers(&spec, &input).expect_err("clew-hook 금지 폐포는 실패해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("clew-hook 폐포에 허용되지 않은 내부 크레이트: clew-consent")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_4_reqwest_in_network_denied_binary() {
    let (spec, mut input) = valid_fixture();
    input.tree_outputs.insert(
        "clew-hook".to_string(),
        "clew-hook v0.0.0 (/ws/apps/clew-hook)\nclew-security v0.0.0 (/ws/crates/clew-security)\nreqwest v0.13.2\n"
            .to_string(),
    );
    let errs = evaluate_layers(&spec, &input).expect_err("reqwest 링크는 실패해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("clew-hook 폐포에 금지된 외부 크레이트(network): reqwest")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_7_empty_dot_clippy_toml() {
    let (spec, mut input) = valid_fixture();
    input.dot_clippy_crates.insert("clew-contracts".to_string());
    let errs = evaluate_layers(&spec, &input).expect_err(".clippy.toml이 있으면 실패해야 함");
    assert!(
        errs.iter().any(|e| e.contains(".clippy.toml")),
        "실제 오류: {errs:?}"
    );

    let (spec, mut input) = valid_fixture();
    input.clippy_configs.insert(
        "clew-contracts".to_string(),
        Some("disallowed-methods = []\n".to_string()),
    );
    let errs = evaluate_layers(&spec, &input).expect_err("변조된 clippy.toml은 실패해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("clew-contracts/clippy.toml 내용이 정본 금지 목록과 다름")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_8_cfg_unix_build_optional_reqwest() {
    let ws_args = cargo_tree_args("/ws/apps/clew-hook/Cargo.toml", true);
    assert!(
        ws_args.windows(2).any(|w| w == ["--target", "all"]),
        "워크스페이스 구성원은 --target all을 써야 함: {ws_args:?}"
    );
    assert!(
        ws_args.iter().any(|a| a == "--all-features"),
        "워크스페이스 구성원은 --all-features를 써야 함: {ws_args:?}"
    );
    assert!(
        ws_args.windows(2).any(|w| w == ["-e", "normal,build"]),
        "워크스페이스 구성원은 -e normal,build를 써야 함: {ws_args:?}"
    );
    assert!(
        ws_args.iter().any(|a| a == "--locked"),
        "모든 호출에 --locked가 있어야 함: {ws_args:?}"
    );

    let ext_args = cargo_tree_args("/ws/tools/clew-ui/Cargo.toml", false);
    assert!(
        !ext_args.iter().any(|a| a == "--target"),
        "exclude 패키지는 호스트 대상만 봐야 함: {ext_args:?}"
    );
    assert!(ext_args.iter().any(|a| a == "--all-features"));
    assert!(ext_args.windows(2).any(|w| w == ["-e", "normal,build"]));
    assert!(ext_args.iter().any(|a| a == "--locked"));

    let (spec, mut input) = valid_fixture();
    input.tree_outputs.insert(
        "clew-hook".to_string(),
        "clew-hook v0.0.0 (/ws/apps/clew-hook)\n[build-dependencies]\nreqwest v0.0.0 (/ws/fake-reqwest)\n"
            .to_string(),
    );
    let errs =
        evaluate_layers(&spec, &input).expect_err("build/cfg/optional reqwest도 거부해야 함");
    assert!(
        errs.iter()
            .any(|e| e.contains("clew-hook 폐포에 금지된 외부 크레이트(network): reqwest")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_9_extra_bin_target_without_forbid_unsafe() {
    let (spec, mut input) = valid_fixture();
    input.workspace_metadata_json = input.workspace_metadata_json.replace(
        r#"{ "kind": ["bin"], "src_path": "/ws/xtask/src/main.rs" }"#,
        r#"{ "kind": ["bin"], "src_path": "/ws/xtask/src/main.rs" },
           { "kind": ["bin"], "src_path": "/ws/xtask/src/bin/x.rs" }"#,
    );
    input
        .entry_sources
        .get_mut("xtask")
        .unwrap()
        .push(TargetSource {
            rel_path: "xtask/src/bin/x.rs".to_string(),
            is_lib: false,
            content: "fn main() {}\n".to_string(),
        });
    let errs =
        evaluate_layers(&spec, &input).expect_err("src/bin/x.rs에 forbid가 없으면 실패해야 함");
    assert!(
        errs.iter().any(|e| e.contains("xtask/src/bin/x.rs")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn reject_10_missing_forbid_disallowed_methods() {
    let (spec, mut input) = valid_fixture();
    input.entry_sources.insert(
        "clew-contracts".to_string(),
        vec![TargetSource {
            rel_path: "clew-contracts/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(unsafe_code)]\n".to_string(),
        }],
    );
    let errs = evaluate_layers(&spec, &input).expect_err(
        "clew-contracts lib.rs에 forbid(clippy::disallowed_methods)가 없으면 실패해야 함",
    );
    assert!(
        errs.iter()
            .any(|e| e.contains("clippy::disallowed_methods")),
        "실제 오류: {errs:?}"
    );
}

#[test]
fn forbid_parser_handles_multiline_multiple_and_rejects_lookalikes() {
    let (spec, mut input) = valid_fixture();
    input.entry_sources.insert(
        "clew-contracts".to_string(),
        vec![TargetSource {
            rel_path: "clew-contracts/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(\n    unsafe_code,\n    clippy::disallowed_methods,\n)]\n"
                .to_string(),
        }],
    );
    input.entry_sources.insert(
        "clew-security".to_string(),
        vec![TargetSource {
            rel_path: "clew-security/src/lib.rs".to_string(),
            is_lib: true,
            content: "#![forbid(unsafe_code)]\n#![forbid(clippy::disallowed_methods)]\n"
                .to_string(),
        }],
    );
    assert_eq!(evaluate_layers(&spec, &input), Ok(()));

    for bad_src in [
        "#![forbid(unsafe_code_x)]\n",
        "#![deny(unsafe_code)]\n",
        "#[forbid(unsafe_code)]\nfn main() {}\n",
        "mod inner { #![forbid(unsafe_code)] }\nfn main() {}\n",
        "// #![forbid(unsafe_code)]\nfn main() {}\n",
    ] {
        let (spec, mut input) = valid_fixture();
        input.entry_sources.insert(
            "xtask".to_string(),
            vec![TargetSource {
                rel_path: "xtask/src/main.rs".to_string(),
                is_lib: false,
                content: bad_src.to_string(),
            }],
        );
        assert!(
            evaluate_layers(&spec, &input).is_err(),
            "거부해야 할 속성이 통과함: {bad_src:?}"
        );
    }
}

#[test]
fn workspace_merged_tools_honor_unsafe_exceptions_only_for_listed_packages() {
    let (spec, mut input) = valid_fixture();
    input.workspace_metadata_json = r#"{
        "packages": [
            {
                "name": "clew-contracts",
                "manifest_path": "/ws/crates/clew-contracts/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-contracts/src/lib.rs" }],
                "dependencies": []
            },
            {
                "name": "clew-security",
                "manifest_path": "/ws/crates/clew-security/Cargo.toml",
                "targets": [{ "kind": ["lib"], "src_path": "/ws/crates/clew-security/src/lib.rs" }],
                "dependencies": [
                    { "name": "clew-contracts", "path": "/ws/crates/clew-contracts" }
                ]
            },
            {
                "name": "clew-sh",
                "manifest_path": "/ws/tools/clew-sh/Cargo.toml",
                "targets": [{ "kind": ["bin"], "src_path": "/ws/tools/clew-sh/src/main.rs" }],
                "dependencies": [
                    { "name": "clew-security", "path": "/ws/crates/clew-security" }
                ]
            },
            {
                "name": "clew-ui",
                "manifest_path": "/ws/tools/clew-ui/Cargo.toml",
                "targets": [
                    { "kind": ["lib"], "src_path": "/ws/tools/clew-ui/src/lib.rs" },
                    { "kind": ["bin"], "src_path": "/ws/tools/clew-ui/src/main.rs" }
                ],
                "dependencies": []
            }
        ]
    }"#
    .to_string();
    input.entry_sources.insert(
        "clew-sh".to_string(),
        vec![TargetSource {
            rel_path: "tools/clew-sh/src/main.rs".to_string(),
            is_lib: false,
            content: "fn main() {}\n".to_string(),
        }],
    );
    input.entry_sources.insert(
        "clew-ui".to_string(),
        vec![
            TargetSource {
                rel_path: "tools/clew-ui/src/lib.rs".to_string(),
                is_lib: true,
                content: "pub mod model;\n".to_string(),
            },
            TargetSource {
                rel_path: "tools/clew-ui/src/main.rs".to_string(),
                is_lib: false,
                content: "fn main() {}\n".to_string(),
            },
        ],
    );
    assert_eq!(evaluate_layers(&spec, &input), Ok(()));
}
