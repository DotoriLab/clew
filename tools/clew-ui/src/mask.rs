//! 비밀값 마스킹 경계: 설정에서 읽은 문자열은 여기를 거쳐야 화면 문자열이 된다.
//! 비밀 · 개인정보 패턴 판정은 자체 접두어 표를 두지 않고 `clew-security` 정본 엔진을 호출한다 (R2-N-07).

use clew_contracts::ValueKind;
use serde_json::Value;

const MASK: &str = "***";
const SCRIPT_EXTENSIONS: [&str; 9] = [
    ".py", ".js", ".mjs", ".cjs", ".ps1", ".sh", ".cmd", ".bat", ".exe",
];

fn is_secret_hit(s: &str) -> bool {
    !s.is_empty()
        && clew_security::scan_secrets(s, &[]).iter().any(|hit| {
            matches!(
                hit.kind,
                ValueKind::Token
                    | ValueKind::PrivateKey
                    | ValueKind::SecretAssign
                    | ValueKind::Email
                    | ValueKind::HomePath
                    | ValueKind::UncPath
            )
        })
}

fn looks_long_opaque_token(part: &str) -> bool {
    part.len() >= 32
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-+".contains(c))
        && part.chars().any(|c| c.is_ascii_digit())
}

fn word_has_secret(word: &str) -> bool {
    is_secret_hit(word)
        || looks_long_opaque_token(word)
        || word
            .split(|c: char| "=:\"'`(),;<>[]{}/?&@".contains(c))
            .any(|part| is_secret_hit(part) || looks_long_opaque_token(part))
}

fn mask_line(line: &str) -> String {
    let mut after_auth = false;
    let mut words: Vec<&str> = line
        .split_whitespace()
        .map(|word| {
            let hide = after_auth || word_has_secret(word);
            let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            after_auth = bare.eq_ignore_ascii_case("bearer") || bare.eq_ignore_ascii_case("basic");
            if hide {
                MASK
            } else {
                word
            }
        })
        .collect();

    let mut joined = words.join(" ");
    if !is_secret_hit(&joined) {
        return joined;
    }

    // 공백을 사이에 둔 대입(`api_key = "..."`) · 다중 단어 개인키 헤더(`-----BEGIN ... KEY-----`) 처리.
    for win in [2usize, 3, 4, 5, 6] {
        if words.len() < win {
            continue;
        }
        for start in 0..=(words.len() - win) {
            let slice = words[start..start + win].join(" ");
            if is_secret_hit(&slice) {
                if win <= 3 {
                    words[start + win - 1] = MASK;
                } else {
                    for slot in &mut words[start..start + win] {
                        *slot = MASK;
                    }
                }
            }
        }
        joined = words.join(" ");
        if !is_secret_hit(&joined) {
            return joined;
        }
    }

    MASK.to_string()
}

pub fn text(input: &str) -> String {
    if input.contains('\n') {
        input
            .split('\n')
            .map(|l| mask_line(l.trim_end_matches('\r')))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        mask_line(input)
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// 훅 command에서 프로그램 이름과 스크립트 파일 이름만 남긴다.
pub fn command_label(command: &str) -> String {
    let kept: Vec<&str> = command
        .split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        // 앞에 붙은 KEY=값을 버린 뒤에 순번을 매겨야 프로그램 이름이 첫 칸이 된다.
        .filter(|token| !token.is_empty() && !token.contains('=') && !token.contains("://"))
        .map(base_name)
        .enumerate()
        .filter(|(index, name)| {
            let lower = name.to_ascii_lowercase();
            *index == 0 || SCRIPT_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
        })
        .map(|(_, name)| name)
        .collect();
    text(&kept.join(" "))
}

/// 실행 파일 이름만. 인자가 `command`에 섞여 있어도 버린다.
fn program(command: &str) -> String {
    let first = base_name(command)
        .split_whitespace()
        .next()
        .unwrap_or_default();
    if first.contains('=') {
        MASK.into()
    } else {
        text(first)
    }
}

/// `scheme://host`만. 경로 · 쿼리 · userinfo에 토큰이 들어갈 수 있다.
fn origin_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return MASK.into();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    format!("{scheme}://{host}")
}

fn masked_keys(server: &Value, field: &str) -> Option<String> {
    let map = server.get(field)?.as_object()?;
    let pairs: Vec<String> = map.keys().map(|key| format!("{key}={MASK}")).collect();
    (!pairs.is_empty()).then(|| format!("{field}: {}", pairs.join(", ")))
}

/// MCP 서버 정의 → (요약, 상세). 값은 하나도 옮기지 않는다.
pub fn mcp(server: &Value) -> (String, String) {
    let string = |field| server.get(field).and_then(Value::as_str);
    let summary = if let Some(command) = string("command") {
        format!("stdio · {}", program(command))
    } else if let Some(url) = ["url", "serverUrl", "httpUrl"].into_iter().find_map(string) {
        format!("remote · {}", origin_of(url))
    } else {
        "실행 정보 없음".into()
    };
    let args = server
        .get("args")
        .and_then(Value::as_array)
        .filter(|args| !args.is_empty())
        .map(|args| format!("args: {MASK} ({}개)", args.len()));
    let detail: Vec<String> = args
        .into_iter()
        .chain(
            ["env", "headers", "http_headers"]
                .into_iter()
                .filter_map(|field| masked_keys(server, field)),
        )
        .collect();
    (summary, detail.join("\n"))
}
