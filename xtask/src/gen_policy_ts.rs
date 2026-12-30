use std::fs;
use std::path::Path;
use std::process::ExitCode;

use clew_contracts::{
    parse_secrets_policy, DirMatch, InDirRule, ReaderKind, SecretNames, SecretsPolicy,
    SECRETS_POLICY_JSON,
};

use crate::layers_input::workspace_root;

pub const TARGET_REL_PATHS: &[&str] = &[
    "packs/agent-guard/src/secret-rules.ts",
    "packs/claude-plugins/clew-band/hooks/secret-rules.ts",
];

/// 줄 어디에 있어도 읽기로 보는 동사다. V0부터 있던 목록이라 좁히지 않는다.
/// 나머지 `simple` 동사는 `pr`·`sort`·`fmt`처럼 다른 도구의 하위 명령이나 보통 낱말로도 쓰인다.
/// 그래서 명령 조각의 첫 낱말일 때만, 그 조각 안의 인자만 본다.
const ANYWHERE_VERBS: &[&str] = &[
    "cat",
    "type",
    "gc",
    "get-content",
    "head",
    "tail",
    "less",
    "more",
    "bat",
    "select-string",
    "grep",
    "rg",
    "base64",
    "xxd",
    "od",
    "strings",
    "slice",
];

const TS_FUNCTIONS_TEMPLATE: &str = r#"function cleanPart(part: string): string {
  const name = part.split(':')[0]
  let end = name.length
  while (end > 0 && (name[end - 1] === '.' || name[end - 1] === ' ')) end--
  return name.slice(0, end)
}

// `.aws/x/../credentials`처럼 돌아가는 경로도 같은 자리로 본다
function pathSegments(path: string): string[] {
  const out: string[] = []
  for (const part of path.split(/[\\/]/).filter(p => p !== '')) {
    if (part === '..') {
      if (out.length > 1 || !/^[A-Za-z]:$/.test(out[0] ?? '')) out.pop()
      continue
    }
    const cleaned = out.length === 0 && /^[A-Za-z]:$/.test(part) ? part : cleanPart(part)
    if (cleaned !== '') out.push(cleaned)
  }
  return out
}

function matchesSecretPathSegments(parts: string[]): boolean {
  const n = parts.length
  for (const tail of SECRET_TAIL) {
    if (n >= tail.length && tail.every((seg, i) => parts[n - tail.length + i].toLowerCase() === seg)) {
      return true
    }
  }
  for (const inside of SECRET_INSIDE) {
    for (let i = 0; i + inside.length < n; i++) {
      if (inside.every((seg, j) => parts[i + j].toLowerCase() === seg)) {
        return true
      }
    }
  }
  return false
}

export function secretPath(given: string): string | null {
  // `C:.env`는 그 드라이브의 현재 폴더에 있는 `.env`다
  const path = given.replace(/^[A-Za-z]:(?![\\/]|$)/, '')
  const raw = path.split(/[\\/]/).pop() ?? ''
  const name = cleanPart(raw)
  if (name === '' || SAFE_SUFFIX.test(name)) return null
  if (SECRET_NAME.test(name) || BACKUP_NAME.test(name)) return name
  const segments = pathSegments(path)
  const lowName = name.toLowerCase()
  const rooted = /^[\\/]/.test(path) || /^[A-Za-z]:[\\/]/.test(path)
  const dirs = segments
    .slice(0, -1)
    .filter((p, idx) => !(idx === 0 && /^[A-Za-z]:$/.test(p)))
    .map(p => p.toLowerCase())
  for (const rule of IN_DIR) {
    if (lowName !== rule.name) continue
    if (rule.bare && !rooted && (dirs.length === 0 || (dirs.length === 1 && dirs[0] === '~'))) return name
    if (dirs.some(d => rule.exact.includes(d) || rule.contains.some(sub => d.includes(sub)))) return name
  }
  return matchesSecretPathSegments(segments) ? name : null
}

export function secretInCommand(command: string): string | null {
  if (READ_VERB.test(command)) return secretInWords(command)
  for (const part of command.split(/[;|&()\r\n]+/)) {
    const hit = FIRST_READ_VERB.test(part) ? secretInWords(part) : null
    if (hit !== null) return hit
  }
  return null
}

function secretInWords(text: string): string | null {
  let patternNext = false
  for (const token of text.split(/[\s;|&()<>]+/)) {
    let word = token.replace(/^['"]|['"]$/g, '')
    // 검색 명령의 첫 인자는 파일이 아니라 찾을 글이다 (grep -r "c.env" src)
    const isPattern = patternNext && word !== '' && !word.startsWith('-')
    if (SEARCH_VERB.test(word)) patternNext = true
    else if (isPattern) patternNext = false
    const colonOpt = /^-(?<name>[A-Za-z]+):(?<val>.*)$/.exec(word)
    if (colonOpt?.groups) {
      const low = colonOpt.groups.name.toLowerCase()
      if (low === 'pattern' || (low.length >= 4 && 'pattern'.startsWith(low))) continue
      word = colonOpt.groups.val.replace(/^['"]|['"]$/g, '')
    }
    // 백슬래시 1개로 시작하면 검색 패턴의 정규식(\.env)이다. 경로는 C:\, .\, \\server(UNC)로 시작한다
    if (/^\\(?!\\)/.test(word)) continue
    const hit = secretPath(word)
    if (hit === null) continue
    // 찾을 글 · 옵션(--exclude=.env) · 제외(!a.env) · 대입(F=.env)은 `*.env` 꼴이어도 파일로 보지 않는다
    if ((isPattern || /^[-!]|=/.test(hit)) && /^[^.].*\.env$/i.test(hit)) continue
    return hit
  }
  return null
}
"#;

fn escape_js_regex(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        if matches!(
            ch,
            '\\' | '/'
                | '.'
                | '*'
                | '+'
                | '?'
                | '^'
                | '$'
                | '{'
                | '}'
                | '('
                | ')'
                | '|'
                | '['
                | ']'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn quote_ts_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\\' || ch == '\'' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('\'');
    out
}

fn build_secret_name_regex(names: &SecretNames) -> String {
    let mut branches: Vec<String> = Vec::new();
    for item in &names.exact {
        branches.push(escape_js_regex(&item.to_ascii_lowercase()));
    }
    for pref in &names.prefix {
        branches.push(format!("{}.*", escape_js_regex(&pref.to_ascii_lowercase())));
    }
    if !names.suffix.is_empty() {
        let mut suf_branches = Vec::new();
        for suf in &names.suffix {
            let low = suf.to_ascii_lowercase();
            let esc = escape_js_regex(&low);
            // `.env` 접미사는 `.scripts.env` 같은 점 시작 식을 비밀로 보지 않는다 (명세 3.5절).
            if low == ".env" {
                suf_branches.push(format!("[^.].*{esc}"));
            } else {
                suf_branches.push(format!(".+{esc}"));
            }
        }
        let suf_expr = format!("(?:{})", suf_branches.join("|"));
        if names.suffix_not.is_empty() {
            branches.push(suf_expr);
        } else {
            let not_joined = names
                .suffix_not
                .iter()
                .map(|s| escape_js_regex(&s.to_ascii_lowercase()))
                .collect::<Vec<_>>()
                .join("|");
            branches.push(format!("(?!(?:{not_joined})$){suf_expr}"));
        }
    }
    format!("/^(?:{})$/i", branches.join("|"))
}

fn format_segment_matrix(items: &[String]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|p| {
            let segs = p
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| quote_ts_str(&s.to_ascii_lowercase()))
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{segs}]")
        })
        .collect();
    format!("[{}]", rows.join(", "))
}

fn format_in_dir_rules(rules: &[InDirRule]) -> String {
    if rules.is_empty() {
        return "[]".to_string();
    }
    let mut lines = Vec::with_capacity(rules.len());
    for rule in rules {
        let mut exact = Vec::new();
        let mut contains = Vec::new();
        for dm in &rule.dirs {
            match dm {
                DirMatch::Exact(s) => exact.push(quote_ts_str(&s.to_ascii_lowercase())),
                DirMatch::Contains(s) => contains.push(quote_ts_str(&s.to_ascii_lowercase())),
            }
        }
        lines.push(format!(
            "  {{ name: {}, bare: {}, exact: [{}], contains: [{}] }},",
            quote_ts_str(&rule.name.to_ascii_lowercase()),
            rule.bare,
            exact.join(", "),
            contains.join(", ")
        ));
    }
    format!("[\n{}\n]", lines.join("\n"))
}

pub fn simple_read_verbs(policy: &SecretsPolicy) -> Vec<String> {
    let mut verbs = Vec::new();
    for reader in &policy.readers {
        if reader.simple {
            for name in &reader.names {
                verbs.push(name.to_ascii_lowercase());
            }
        }
    }
    verbs
}

/// 첫 인자가 파일이 아니라 찾을 글인 `simple` 동사.
fn simple_search_verbs(policy: &SecretsPolicy) -> Vec<String> {
    policy
        .readers
        .iter()
        .filter(|r| r.simple && r.kind == Some(ReaderKind::Search))
        .flat_map(|r| r.names.iter().map(|n| n.to_ascii_lowercase()))
        .collect()
}

pub fn render_secret_rules_ts(policy: &SecretsPolicy) -> String {
    let secret_name_re = build_secret_name_regex(&policy.names);
    let backup_joined = policy
        .names
        .backup_contains
        .iter()
        .map(|s| escape_js_regex(&s.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join("|");
    let backup_re = format!("/(?:{backup_joined})/i");
    let safe_joined = policy
        .safe_suffix
        .iter()
        .map(|s| escape_js_regex(&s.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join("|");
    let safe_re = format!("/(?:{safe_joined})$/i");
    let tail_ts = format_segment_matrix(&policy.paths.tail);
    let inside_ts = format_segment_matrix(&policy.paths.inside);
    let in_dir_ts = format_in_dir_rules(&policy.in_dir);
    let (anywhere, first_only): (Vec<String>, Vec<String>) = simple_read_verbs(policy)
        .into_iter()
        .partition(|v| ANYWHERE_VERBS.contains(&v.as_str()));
    let join_verbs = |verbs: &[String]| {
        verbs
            .iter()
            .map(|v| escape_js_regex(v))
            .collect::<Vec<_>>()
            .join("|")
    };
    let read_verb_re = format!(
        "/(^|[\\s;|&(])({})(\\.exe)?(?=[\\s]|$)/i",
        join_verbs(&anywhere)
    );
    let first_verb_re = format!(
        "/^\\s*(?:[A-Za-z_]\\w*=\\S*\\s+)*(?:{})(?:\\.exe)?(?=\\s|$)/i",
        join_verbs(&first_only)
    );
    let search_verb_re = format!(
        "/^(?:{})(?:\\.exe)?$/i",
        join_verbs(&simple_search_verbs(policy))
    );

    let mut out = String::new();
    out.push_str("// 생성물이다. `cargo xtask gen-policy-ts`로 다시 만든다.\n");
    out.push_str("// secret-guard 규칙: 비밀 파일(.env, .credentials.json, 개인 키, 백업)을 읽는 경로와 명령을 찾는다. 읽기만 막는다.\n");
    out.push_str(
        "// 입출력이 없는 순수 함수다. 정본: crates/clew-contracts/data/policy/secrets.json.\n\n",
    );
    out.push_str(&format!("const SECRET_NAME = {secret_name_re}\n"));
    out.push_str(&format!("const BACKUP_NAME = {backup_re}\n"));
    out.push_str(&format!("const SAFE_SUFFIX = {safe_re}\n"));
    out.push_str(&format!(
        "const SECRET_TAIL: readonly (readonly string[])[] = {tail_ts}\n"
    ));
    out.push_str(&format!(
        "const SECRET_INSIDE: readonly (readonly string[])[] = {inside_ts}\n"
    ));
    out.push_str(&format!(
        "const IN_DIR: readonly {{ name: string; bare: boolean; exact: readonly string[]; contains: readonly string[] }}[] = {in_dir_ts}\n"
    ));
    out.push_str("// 파일 내용을 출력하는 명령. 이 명령이 있을 때만 셸 명령을 막는다\n");
    out.push_str(&format!("const READ_VERB = {read_verb_re}\n"));
    out.push_str("// 보통 낱말로도 쓰이는 명령(gh pr, cargo fmt). 명령 조각의 첫 낱말일 때만 그 조각을 본다\n");
    out.push_str(&format!("const FIRST_READ_VERB = {first_verb_re}\n"));
    out.push_str(&format!("const SEARCH_VERB = {search_verb_re}\n\n"));
    out.push_str(&TS_FUNCTIONS_TEMPLATE.replace("\r\n", "\n"));
    out
}

fn normalize_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

pub fn run_in_root(root: &Path, check_only: bool) -> Result<(), String> {
    let policy = parse_secrets_policy(SECRETS_POLICY_JSON)
        .map_err(|e| format!("내장 secrets.json 해석 실패: {e}"))?;
    let expected = render_secret_rules_ts(&policy);

    if check_only {
        let mut mismatches = Vec::new();
        for rel in TARGET_REL_PATHS {
            let path = root.join(rel);
            match fs::read_to_string(&path) {
                Ok(actual) => {
                    if normalize_lf(&actual) != expected {
                        mismatches.push(format!(
                            "{rel}: 생성물과 다르다 (`cargo xtask gen-policy-ts`를 실행하세요)"
                        ));
                    }
                }
                Err(e) => mismatches.push(format!("{rel}: 읽기 실패 ({e})")),
            }
        }
        if mismatches.is_empty() {
            Ok(())
        } else {
            Err(mismatches.join("\n"))
        }
    } else {
        for rel in TARGET_REL_PATHS {
            let path = root.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("{} 폴더 생성 실패: {e}", parent.display()))?;
            }
            fs::write(&path, expected.as_bytes()).map_err(|e| format!("{rel} 쓰기 실패: {e}"))?;
        }
        Ok(())
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let check_only = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => {
            eprintln!("사용법: cargo xtask gen-policy-ts [--check]");
            return ExitCode::from(2);
        }
    };
    let root = match workspace_root() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("gen-policy-ts: {e}");
            return ExitCode::from(1);
        }
    };
    match run_in_root(&root, check_only) {
        Ok(()) => {
            if check_only {
                println!("gen-policy-ts --check: OK (2개 파일 일치)");
            } else {
                println!("gen-policy-ts: 2개 파일을 갱신했습니다.");
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("gen-policy-ts 실패:\n{msg}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[path = "gen_policy_ts_tests.rs"]
mod tests;
