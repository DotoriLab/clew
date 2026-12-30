use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::conformance_norm::strip_verbatim_prefix;
use crate::conformance_sandbox::{run_git_cmd, sha256_hex, Sandbox};
use crate::conformance_tree::decode_hex_bytes;

pub fn is_proof_record_entry(key: &str, val: &Value) -> bool {
    key.len() == 16
        && key.bytes().all(is_lower_hex)
        && val
            .as_object()
            .is_some_and(|o| o.contains_key("changed_during_run") && o.contains_key("hash"))
}

pub fn normalize_v6_tokens(input: &str, compact_stamp: Option<&str>) -> String {
    let mut s = input
        .replace("file:///<HOME>", "file://<HOME>")
        .replace("file://<HOME>", "file:///<HOME>");
    s = replace_fixed_hex_after(&s, "/pending/inbox/", 16, ".json", "<INBOX_HEX>");
    s = replace_fixed_hex_after(&s, "/clew/projects/", 12, "", "<PROJECT_ID>");
    if let Some(stamp) = compact_stamp {
        let prefix = format!("{stamp}-");
        s = replace_fixed_hex_after(&s, &prefix, 6, "", "<NEW_ID>");
    }
    let mut out = String::with_capacity(s.len());
    let mut cur = 0usize;
    while let Some(rel) = s[cur..].find("/clew-pack-") {
        let p = cur + rel + "/clew-pack-".len();
        out.push_str(&s[cur..p]);
        let rest = &s[p..];
        let take = rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .count();
        if take > 0 && rest.get(..take) != Some("<STAGE>") {
            out.push_str("<STAGE>");
            cur = p + take;
        } else {
            cur = p;
        }
    }
    out.push_str(&s[cur..]);
    out
}

fn replace_fixed_hex_after(
    s: &str,
    prefix: &str,
    hex_len: usize,
    suffix: &str,
    token: &str,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cur = 0usize;
    while let Some(rel) = s[cur..].find(prefix) {
        let p = cur + rel + prefix.len();
        out.push_str(&s[cur..p]);
        let tail = &s[p..];
        if tail.len() >= hex_len + suffix.len()
            && tail.as_bytes()[..hex_len].iter().copied().all(is_lower_hex)
            && tail[hex_len..].starts_with(suffix)
            && is_hex_boundary_after(s.as_bytes(), p + hex_len)
        {
            out.push_str(token);
            out.push_str(suffix);
            cur = p + hex_len + suffix.len();
        } else {
            cur = p;
        }
    }
    out.push_str(&s[cur..]);
    out
}

pub fn expand_v6_setup_placeholders(text: &str, sandbox: &Sandbox) -> Result<String, String> {
    let mut out = expand_path_placeholder(text, "{{NATIVE_HOME_JSON:", sandbox, |resolved| {
        let json_lit = serde_json::to_string(&resolved.to_string_lossy().as_ref())
            .map_err(|e| format!("경로 JSON 직렬화 실패: {e}"))?;
        Ok(json_lit[1..json_lit.len() - 1].to_string())
    })?;
    out = expand_path_placeholder(&out, "{{FILE_URI:", sandbox, |resolved| {
        let fwd = strip_verbatim_prefix(&resolved.to_string_lossy()).replace('\\', "/");
        Ok(if fwd.starts_with('/') {
            format!("file://{fwd}")
        } else {
            format!("file:///{fwd}")
        })
    })?;
    expand_path_placeholder(&out, "{{PROOF_KEY:", sandbox, |resolved| {
        let canon = fs::canonicalize(resolved).unwrap_or_else(|_| resolved.to_path_buf());
        let raw = strip_verbatim_prefix(&canon.to_string_lossy());
        Ok(sha256_hex(raw.as_bytes())[..16].to_string())
    })
}

fn expand_path_placeholder<F>(
    input: &str,
    prefix: &str,
    sandbox: &Sandbox,
    render: F,
) -> Result<String, String>
where
    F: Fn(&Path) -> Result<String, String>,
{
    let mut out = input.to_string();
    while let Some(start) = out.find(prefix) {
        let rest = &out[start + prefix.len()..];
        let Some(end_rel) = rest.find("}}") else {
            return Err(format!("닫히지 않은 템플릿 토큰 ({prefix})"));
        };
        let resolved = sandbox.resolve_virtual_rel(Path::new(&rest[..end_rel]))?;
        let rep = render(&resolved)?;
        out.replace_range(start..start + prefix.len() + end_rel + 2, &rep);
    }
    Ok(out)
}

pub fn expand_argv_tokens(argv: &[String], home_fwd: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(argv.len());
    for raw in argv {
        let mut s = raw.replace("<HOME>", home_fwd);
        while let Some(start) = s.find("{{HEX:") {
            let rest = &s[start + "{{HEX:".len()..];
            let Some(end_hex) = rest.find("}}") else {
                return Err("닫히지 않은 {{HEX:...}} argv 토큰".to_string());
            };
            let bytes = decode_hex_bytes(&rest[..end_hex])?;
            let decoded = String::from_utf8(bytes)
                .map_err(|e| format!("{{{{HEX:...}}}} UTF-8 해석 실패: {e}"))?;
            s.replace_range(start..start + "{{HEX:".len() + end_hex + 2, &decoded);
        }
        out.push(s);
    }
    Ok(out)
}

pub fn apply_extra_commit(
    repo: &Path,
    message: &str,
    files: &BTreeMap<String, String>,
) -> Result<(), String> {
    for (rel, content) in files {
        let dst = repo.join(rel);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| format!("git 작업 트리 폴더 생성 실패: {e}"))?;
        }
        fs::write(&dst, content.as_bytes())
            .map_err(|e| format!("git 작업 트리 파일 쓰기 실패 ({}): {e}", dst.display()))?;
    }
    if !files.is_empty() {
        let mut add_args = vec!["add", "--"];
        let refs: Vec<&str> = files.keys().map(String::as_str).collect();
        add_args.extend(refs);
        run_git_cmd(repo, &add_args)?;
    }
    run_git_cmd(repo, &["commit", "--allow-empty", "-m", message])
}

fn is_lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'a'..=b'f')
}

fn is_hex_boundary_after(b: &[u8], idx: usize) -> bool {
    if idx >= b.len() {
        return true;
    }
    let next = b[idx];
    !next.is_ascii_alphanumeric() && next != b'-' && next != b'_'
}
