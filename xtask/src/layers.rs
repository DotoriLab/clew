use std::collections::BTreeSet;
use std::process::ExitCode;

use clew_contracts::{parse_layers, AllowCrates, LayersSpec, LAYERS_JSON};

pub use crate::layers_input::LayersInput;
#[cfg(test)]
pub use crate::layers_input::{cargo_tree_args, TargetSource};
use crate::layers_input::{collect_input, workspace_root, CargoMetadata};

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;

/// `clew-contracts`와 `clew-security`가 똑같이 유지해야 하는 `clippy.toml` 정본.
pub const EXPECTED_NO_IO_CLIPPY_TOML: &str = r#"# clew-contracts · clew-security는 파일 · 시계 · 환경 변수 · 프로세스 · 네트워크를 직접 부르지 않는다.
disallowed-methods = [
    # 파일 시스템 읽기 · 쓰기
    { path = "std::fs::canonicalize", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::copy", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::create_dir", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::create_dir_all", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::exists", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::hard_link", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::metadata", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::read", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::read_dir", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::read_link", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::read_to_string", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::remove_dir", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::remove_dir_all", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::remove_file", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::rename", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::set_permissions", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::symlink_metadata", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::write", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::DirBuilder::new", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::DirBuilder::create", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::File::create", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::File::create_new", reason = "무상태 계층에서는 파일 시스템을 쓰지 않는다" },
    { path = "std::fs::File::open", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::fs::File::options", reason = "무상태 계층에서는 파일 시스템을 열지 않는다" },
    { path = "std::fs::OpenOptions::new", reason = "무상태 계층에서는 파일 시스템을 열지 않는다" },
    { path = "std::fs::OpenOptions::open", reason = "무상태 계층에서는 파일 시스템을 열지 않는다" },
    # Path 우회 읽기
    { path = "std::path::Path::exists", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::try_exists", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::is_file", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::is_dir", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::is_symlink", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::metadata", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::symlink_metadata", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::canonicalize", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::read_link", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::Path::read_dir", reason = "무상태 계층에서는 파일 시스템을 읽지 않는다" },
    { path = "std::path::absolute", reason = "무상태 계층에서는 현재 폴더와 파일 시스템을 읽지 않는다" },
    # 프로세스 · 시계 · 환경 변수
    { path = "std::process::Command::new", reason = "프로세스 실행은 clew-platform만 한다" },
    { path = "std::process::exit", reason = "무상태 계층에서는 프로세스를 종료하지 않는다" },
    { path = "std::process::abort", reason = "무상태 계층에서는 프로세스를 종료하지 않는다" },
    { path = "std::process::id", reason = "무상태 계층에서는 프로세스 상태를 읽지 않는다" },
    { path = "std::time::SystemTime::now", reason = "벽시계는 clew-kernel::clock만 읽는다" },
    { path = "std::time::SystemTime::elapsed", reason = "벽시계는 clew-kernel::clock만 읽는다" },
    { path = "std::time::Instant::now", reason = "시계는 무상태 계층에서 읽지 않는다" },
    { path = "std::time::Instant::elapsed", reason = "시계는 무상태 계층에서 읽지 않는다" },
    { path = "std::env::var", reason = "필요한 환경 값은 호출자가 인자로 넘긴다" },
    { path = "std::env::var_os", reason = "필요한 환경 값은 호출자가 인자로 넘긴다" },
    { path = "std::env::vars", reason = "필요한 환경 값은 호출자가 인자로 넘긴다" },
    { path = "std::env::vars_os", reason = "필요한 환경 값은 호출자가 인자로 넘긴다" },
    { path = "std::env::args", reason = "필요한 인자는 호출자가 넘긴다" },
    { path = "std::env::args_os", reason = "필요한 인자는 호출자가 넘긴다" },
    { path = "std::env::temp_dir", reason = "임시 폴더 경로는 Context로 넘긴다" },
    { path = "std::env::home_dir", reason = "홈 폴더 경로는 Context로 넘긴다" },
    { path = "std::env::current_exe", reason = "무상태 계층에서는 실행 파일 경로를 읽지 않는다" },
    { path = "std::env::current_dir", reason = "현재 폴더는 Context로 넘긴다" },
    { path = "std::env::set_current_dir", reason = "무상태 계층에서는 작업 폴더를 바꾸지 않는다" },
    { path = "std::env::set_var", reason = "무상태 계층에서는 환경 변수를 바꾸지 않는다" },
    { path = "std::env::remove_var", reason = "무상태 계층에서는 환경 변수를 바꾸지 않는다" },
    # 네트워크 연결
    { path = "std::net::TcpListener::bind", reason = "네트워크 연결을 금지한다" },
    { path = "std::net::TcpStream::connect", reason = "네트워크 연결을 금지한다" },
    { path = "std::net::TcpStream::connect_timeout", reason = "네트워크 연결을 금지한다" },
    { path = "std::net::UdpSocket::bind", reason = "네트워크 연결을 금지한다" },
    { path = "std::net::UdpSocket::connect", reason = "네트워크 연결을 금지한다" },
    { path = "std::net::ToSocketAddrs::to_socket_addrs", reason = "네트워크 이름 해석을 금지한다" },
]
"#;

pub(crate) const NO_IO_CRATES: &[&str] = &["clew-contracts", "clew-security"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum AttrToken {
    Ident(String),
    ColonColon,
    Punct(char),
}

fn try_skip_raw_string(chars: &[char], start: usize) -> Option<usize> {
    let mut i = match (chars.get(start), chars.get(start + 1)) {
        (Some('b' | 'c'), Some('r')) => start + 2,
        (Some('r'), _) => start + 1,
        _ => return None,
    };
    let mut hashes = 0usize;
    while chars.get(i) == Some(&'#') {
        hashes += 1;
        i += 1;
    }
    if chars.get(i) != Some(&'"') {
        return None;
    }
    i += 1;
    while i < chars.len() {
        if chars[i] == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    Some(chars.len())
}

fn tokenize_rust_for_attrs(src: &str) -> Vec<AttrToken> {
    let chars: Vec<char> = src.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if let Some(next_i) = try_skip_raw_string(&chars, i) {
            i = next_i;
        } else if matches!(ch, 'b' | 'c') && chars.get(i + 1) == Some(&'"') {
            i += 1;
        } else if ch == '"' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                } else if chars[i] == '"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
        } else if ch == '\'' {
            if chars.get(i + 1) == Some(&'\\') {
                i += 2;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if chars.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else if ch == ':' && chars.get(i + 1) == Some(&':') {
            tokens.push(AttrToken::ColonColon);
            i += 2;
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            i += 1;
            while chars
                .get(i)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                i += 1;
            }
            tokens.push(AttrToken::Ident(chars[start..i].iter().collect()));
        } else {
            tokens.push(AttrToken::Punct(ch));
            i += 1;
        }
    }
    tokens
}

fn parse_lint_path(slice: &[AttrToken]) -> Option<String> {
    if slice.is_empty() || slice.len().is_multiple_of(2) {
        return None;
    }
    let mut out = String::new();
    for (idx, tok) in slice.iter().enumerate() {
        if idx.is_multiple_of(2) {
            let AttrToken::Ident(seg) = tok else {
                return None;
            };
            out.push_str(seg);
        } else if *tok == AttrToken::ColonColon {
            out.push_str("::");
        } else {
            return None;
        }
    }
    Some(out)
}

/// 크레이트 최상위의 `#![forbid(…)]` 속성들을 모두 읽어 금지된 린트 경로 집합을 돌려준다.
pub(crate) fn collect_crate_forbid_lints(src: &str) -> BTreeSet<String> {
    let tokens = tokenize_rust_for_attrs(src);
    let mut lints = BTreeSet::new();
    let mut brace_depth = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        match &tokens[i] {
            AttrToken::Punct('{') => {
                brace_depth += 1;
                i += 1;
            }
            AttrToken::Punct('}') => {
                brace_depth = brace_depth.saturating_sub(1);
                i += 1;
            }
            AttrToken::Punct('#')
                if brace_depth == 0
                    && tokens.get(i + 1) == Some(&AttrToken::Punct('!'))
                    && tokens.get(i + 2) == Some(&AttrToken::Punct('[')) =>
            {
                i += 3;
                let attr_start = i;
                let mut bracket_depth = 1usize;
                while i < tokens.len() && bracket_depth > 0 {
                    match tokens[i] {
                        AttrToken::Punct('[') => bracket_depth += 1,
                        AttrToken::Punct(']') => bracket_depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                if bracket_depth != 0 {
                    break;
                }
                let attr_body = &tokens[attr_start..i - 1];
                if let [AttrToken::Ident(head), AttrToken::Punct('('), inner @ .., AttrToken::Punct(')')] =
                    attr_body
                {
                    if head == "forbid"
                        && !inner
                            .iter()
                            .any(|t| matches!(t, AttrToken::Punct('(' | ')')))
                    {
                        for part in inner.split(|t| *t == AttrToken::Punct(',')) {
                            if let Some(path) = parse_lint_path(part) {
                                lints.insert(path);
                            }
                        }
                    }
                }
            }
            _ => i += 1,
        }
    }
    lints
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn normalize_crate_key(name: &str) -> String {
    name.replace('_', "-")
}

/// `cargo tree --prefix none` 출력에서 등장한 패키지 이름 집합을 뽑는다.
pub fn parse_cargo_tree_crates(tree_stdout: &str) -> BTreeSet<String> {
    let mut crates = BTreeSet::new();
    for line in tree_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('[') {
            continue;
        }
        if let Some(pkg) = trimmed.split_whitespace().next() {
            crates.insert(pkg.to_string());
        }
    }
    crates
}

/// 3.12절의 계층 · 폐포 · `unsafe` · `clippy.toml` 4가지 검사를 순수 함수로 판정한다.
pub fn evaluate_layers(spec: &LayersSpec, input: &LayersInput) -> Result<(), Vec<String>> {
    let meta: CargoMetadata = serde_json::from_str(&input.workspace_metadata_json)
        .map_err(|e| vec![format!("cargo metadata JSON 해석 실패: {e}")])?;

    let mut errors = Vec::new();
    let workspace_names: BTreeSet<&str> = meta.packages.iter().map(|p| p.name.as_str()).collect();

    for pkg in &meta.packages {
        let Some(allowed) = spec.allowed_internal_deps(&pkg.name) else {
            errors.push(format!("목록에 없는 크레이트: {}", pkg.name));
            continue;
        };
        for dep in &pkg.dependencies {
            let is_internal = spec.is_known_package(&dep.name)
                || workspace_names.contains(dep.name.as_str())
                || dep.path.is_some();
            if is_internal && !allowed.contains(dep.name.as_str()) {
                errors.push(format!("목록에 없는 간선: {} -> {}", pkg.name, dep.name));
            }
        }
    }

    for (target_name, tree_out) in &input.tree_outputs {
        let (allow_rule, deny_groups): (AllowCrates, &[String]) =
            if let Some(bin) = spec.binaries.get(target_name) {
                (bin.allow.clone(), bin.deny_external.as_slice())
            } else if let Some(tool) = spec.tools.get(target_name) {
                (AllowCrates::List(tool.allow.clone()), &[])
            } else {
                errors.push(format!("layers.json에 없는 폐포 검사 대상: {target_name}"));
                continue;
            };

        let closure = parse_cargo_tree_crates(tree_out);
        for pkg in &closure {
            if pkg == target_name {
                continue;
            }
            let is_clew = spec.is_known_package(pkg)
                || workspace_names.contains(pkg.as_str())
                || pkg.starts_with("clew-");
            if is_clew {
                let permitted = match &allow_rule {
                    AllowCrates::All => spec.is_library_crate(pkg),
                    AllowCrates::List(list) => list.iter().any(|a| a == pkg),
                };
                if !permitted {
                    errors.push(format!(
                        "{target_name} 폐포에 허용되지 않은 내부 크레이트: {pkg}"
                    ));
                }
            }
            let norm_pkg = normalize_crate_key(pkg);
            for group_name in deny_groups {
                if let Some(banned) = spec.external_groups.get(group_name) {
                    if banned.iter().any(|b| normalize_crate_key(b) == norm_pkg) {
                        errors.push(format!(
                            "{target_name} 폐포에 금지된 외부 크레이트({group_name}): {pkg}"
                        ));
                    }
                }
            }
        }
    }

    for pkg in &meta.packages {
        let allow_unsafe = spec
            .crates
            .get(&pkg.name)
            .is_some_and(|info| info.allow_unsafe)
            || spec
                .exceptions
                .iter()
                .any(|ex| ex.rule == "unsafe" && ex.location == pkg.name);
        if allow_unsafe {
            continue;
        }
        let expected_targets = pkg
            .targets
            .iter()
            .filter(|t| t.kind.iter().any(|k| k == "lib" || k == "bin"))
            .count();
        match input.entry_sources.get(&pkg.name) {
            Some(files) if !files.is_empty() && files.len() >= expected_targets => {
                for entry in files {
                    if !collect_crate_forbid_lints(&entry.content).contains("unsafe_code") {
                        errors.push(format!(
                            "{}에 forbid(unsafe_code)가 없음 ({})",
                            entry.rel_path, pkg.name
                        ));
                    }
                }
            }
            _ => errors.push(format!(
                "{}에 검사할 진입 파일(lib · bin)이 없거나 누락됨",
                pkg.name
            )),
        }
    }

    let expected_clippy = normalize_newlines(EXPECTED_NO_IO_CLIPPY_TOML);
    for &crate_name in NO_IO_CRATES {
        if !workspace_names.contains(crate_name) {
            continue;
        }
        if input.dot_clippy_crates.contains(crate_name) {
            errors.push(format!(
                "{crate_name}/.clippy.toml 파일이 있음 (clippy.toml 금지 목록이 꺼짐)"
            ));
        }
        match input.clippy_configs.get(crate_name) {
            Some(Some(actual)) => {
                if normalize_newlines(actual) != expected_clippy {
                    errors.push(format!(
                        "{crate_name}/clippy.toml 내용이 정본 금지 목록과 다름"
                    ));
                }
            }
            _ => errors.push(format!("{crate_name}/clippy.toml 파일이 없음")),
        }
        let has_disallowed_forbid = input
            .entry_sources
            .get(crate_name)
            .and_then(|entries| entries.iter().find(|e| e.is_lib))
            .is_some_and(|lib_entry| {
                collect_crate_forbid_lints(&lib_entry.content)
                    .contains("clippy::disallowed_methods")
            });
        if !has_disallowed_forbid {
            errors.push(format!(
                "{crate_name}의 lib.rs에 forbid(clippy::disallowed_methods)가 없음"
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn run(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("사용법: cargo xtask layers");
        return ExitCode::from(2);
    }
    let spec = match parse_layers(LAYERS_JSON) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("layers.json 계약 오류: {e}");
            return ExitCode::from(1);
        }
    };
    let root = match workspace_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let input = match collect_input(&root, &spec) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    match evaluate_layers(&spec, &input) {
        Ok(()) => {
            println!("xtask layers: OK (위반 0건)");
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for err in &errors {
                eprintln!("xtask layers FAIL: {err}");
            }
            eprintln!("xtask layers: 위반 {}건", errors.len());
            ExitCode::from(1)
        }
    }
}
