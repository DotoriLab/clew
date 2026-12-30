//! 파일 시스템을 읽지 않는 순수 글자 기반 경로 정규화와 상하위 경로 비교.

use std::borrow::Cow;

use crate::expand_mod::strip_colon_prefix_from_word;
use crate::syntax::{Arg, Word};

pub(crate) fn has_windows_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [b, b':', ..] if b.is_ascii_alphabetic())
}

/// `clew-sh` 전처리기(`preprocess_command`)와 동일하게 드라이브(`C:\`)·UNC(`\\server\share`) 경로 시작을 판별한다.
pub(crate) fn is_clewsh_win_path_start(bytes: &[u8], pos: usize, in_dq: bool) -> bool {
    if pos + 2 < bytes.len()
        && bytes[pos].is_ascii_alphabetic()
        && bytes[pos + 1] == b':'
        && matches!(bytes[pos + 2], b'\\' | b'/')
    {
        return true;
    }
    if pos + 4 >= bytes.len() || bytes[pos] != b'\\' || bytes[pos + 1] != b'\\' {
        return false;
    }
    if !bytes[pos + 2].is_ascii_alphanumeric() {
        return false;
    }
    let mut k = pos + 2;
    while k < bytes.len()
        && (bytes[k].is_ascii_alphanumeric() || matches!(bytes[k], b'.' | b'-' | b'_'))
    {
        k += 1;
    }
    if k == pos + 2 || k >= bytes.len() || bytes[k] != b'\\' {
        return false;
    }
    let after_sep = if in_dq && bytes.get(k + 1) == Some(&b'\\') {
        k + 2
    } else {
        k + 1
    };
    bytes.get(after_sep).is_some_and(|&ch| {
        !matches!(
            ch,
            b'\\'
                | b'/'
                | b'"'
                | b'\''
                | b' '
                | b'\t'
                | b'\n'
                | b'\r'
                | b';'
                | b'|'
                | b'&'
                | b'>'
                | b'<'
                | b'('
                | b')'
        )
    })
}

pub(crate) fn unquoted_prefix_has_win_path(bytes: &[u8], start: usize, end: usize) -> bool {
    is_clewsh_win_path_start(bytes, start, false)
        || (start..end).any(|idx| {
            matches!(bytes[idx], b'=' | b',') && is_clewsh_win_path_start(bytes, idx + 1, false)
        })
}

pub(crate) fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/') || has_windows_drive(path)
}

/// 경로의 `\` → `/`, MSYS `/d/x` 변환(작업 폴더가 드라이브 경로일 때만), `.`과 `..`을 글자로 정리한다.
pub(crate) fn normalize_lexical_path(raw: &str, allow_msys_drive: bool) -> String {
    let mut s = raw.replace('\\', "/");
    if allow_msys_drive {
        let bytes = s.as_bytes();
        if bytes.len() >= 2
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && (bytes.len() == 2 || bytes[2] == b'/')
        {
            let drive = (bytes[1] as char).to_ascii_uppercase();
            let rest = if bytes.len() > 2 { &s[2..] } else { "/" };
            s = format!("{drive}:{rest}");
        }
    }

    let (prefix, rest) = if matches!(s.as_bytes(), [b, b':', ..] if b.is_ascii_alphabetic()) {
        let drive = (s.as_bytes()[0] as char).to_ascii_uppercase();
        let after = s[2..].trim_start_matches('/');
        (Some(format!("{drive}:/")), after)
    } else if let Some(after_unc) = s.strip_prefix("//") {
        let mut iter = after_unc.splitn(3, '/');
        let srv = iter.next().unwrap_or("");
        let share = iter.next().unwrap_or("");
        if !srv.is_empty() && !share.is_empty() {
            let tail = iter.next().unwrap_or("");
            (Some(format!("//{srv}/{share}/")), tail)
        } else {
            (Some("/".to_string()), s.trim_start_matches('/'))
        }
    } else if s.starts_with('/') {
        (Some("/".to_string()), s.trim_start_matches('/'))
    } else {
        (None, s.as_str())
    };

    let is_abs = prefix.is_some();
    let mut stack: Vec<&str> = Vec::new();
    for seg in rest.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if is_abs || stack.last().is_some_and(|&last| last != "..") {
                stack.pop();
            } else {
                stack.push("..");
            }
        } else {
            stack.push(seg);
        }
    }

    if let Some(pref) = prefix {
        if stack.is_empty() {
            pref
        } else {
            format!("{pref}{}", stack.join("/"))
        }
    } else if stack.is_empty() {
        ".".to_string()
    } else {
        stack.join("/")
    }
}

pub(crate) fn join_and_normalize(base: &str, rel: &str, allow_msys_drive: bool) -> String {
    let norm_rel = normalize_lexical_path(rel, allow_msys_drive);
    if is_absolute_path(&norm_rel) {
        return norm_rel;
    }
    let joined = format!("{}/{rel}", base.trim_end_matches('/'));
    normalize_lexical_path(&joined, allow_msys_drive)
}

pub(crate) fn is_root_path(p: &str) -> bool {
    if p == "/" {
        return true;
    }
    if matches!(p.as_bytes(), [b, b':', b'/'] if b.is_ascii_alphabetic())
        || matches!(p.as_bytes(), [b, b':'] if b.is_ascii_alphabetic())
    {
        return true;
    }
    let (_, segs) = split_root_and_segments(p);
    segs.is_empty() && (p.starts_with('/') || has_windows_drive(p))
}

pub(crate) fn path_depth(p: &str) -> usize {
    let (_, segs) = split_root_and_segments(p);
    segs.len()
}

pub(crate) fn split_root_and_segments(p: &str) -> (&str, Vec<&str>) {
    let (pref, rest) = if matches!(p.as_bytes(), [b, b':', b'/', ..] if b.is_ascii_alphabetic()) {
        (&p[..3], &p[3..])
    } else if matches!(p.as_bytes(), [b, b':'] if b.is_ascii_alphabetic()) {
        (p, "")
    } else if let Some(after_unc) = p.strip_prefix("//") {
        let mut slash_count = 0;
        let mut cut = p.len();
        for (idx, ch) in after_unc.char_indices() {
            if ch == '/' {
                slash_count += 1;
                if slash_count == 2 {
                    cut = 2 + idx + 1;
                    break;
                }
            }
        }
        (&p[..cut], p.get(cut..).unwrap_or(""))
    } else if let Some(r) = p.strip_prefix('/') {
        ("/", r)
    } else {
        ("", p)
    };
    let segs = rest.split('/').filter(|s| !s.is_empty()).collect();
    (pref, segs)
}

pub(crate) fn uses_ci_compare(a: &str, b: &str) -> bool {
    has_windows_drive(a) || has_windows_drive(b) || a.starts_with("//") || b.starts_with("//")
}

pub(crate) fn paths_eq_raw(a: &str, b: &str) -> bool {
    if uses_ci_compare(a, b) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

pub(crate) fn paths_eq(a: &str, b: &str) -> bool {
    let (pa, sa) = split_root_and_segments(a);
    let (pb, sb) = split_root_and_segments(b);
    let ci = uses_ci_compare(a, b);
    if !str_eq(pa.trim_end_matches('/'), pb.trim_end_matches('/'), ci) || sa.len() != sb.len() {
        return false;
    }
    sa.iter().zip(sb.iter()).all(|(x, y)| str_eq(x, y, ci))
}

pub(crate) fn is_strict_ancestor(anc: &str, desc: &str) -> bool {
    let (pa, sa) = split_root_and_segments(anc);
    let (pd, sd) = split_root_and_segments(desc);
    let ci = uses_ci_compare(anc, desc);
    if !str_eq(pa.trim_end_matches('/'), pd.trim_end_matches('/'), ci) || sa.len() >= sd.len() {
        return false;
    }
    sa.iter().zip(sd.iter()).all(|(x, y)| str_eq(x, y, ci))
}

pub(crate) fn is_strict_descendant(desc: &str, anc: &str) -> bool {
    is_strict_ancestor(anc, desc)
}

pub(crate) fn is_direct_child(child: &str, parent: &str) -> bool {
    let (pc, sc) = split_root_and_segments(child);
    let (pp, sp) = split_root_and_segments(parent);
    let ci = uses_ci_compare(child, parent);
    str_eq(pc.trim_end_matches('/'), pp.trim_end_matches('/'), ci)
        && sc.len() == sp.len() + 1
        && sp.iter().zip(sc.iter()).all(|(x, y)| str_eq(x, y, ci))
}

pub(crate) fn collapse_slashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for ch in s.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            prev_slash = false;
            out.push(ch);
        }
    }
    out
}

fn str_eq(a: &str, b: &str, ci: bool) -> bool {
    if ci {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

pub(crate) fn fast_join_dir(base: &str, rel_norm: &str, allow_msys: bool) -> String {
    if !rel_norm.is_empty()
        && rel_norm != "."
        && rel_norm != ".."
        && !rel_norm.contains(['/', '\\', ':'])
    {
        let trimmed = base.trim_end_matches('/');
        let mut out = String::with_capacity(trimmed.len() + 1 + rel_norm.len());
        out.push_str(trimmed);
        out.push('/');
        out.push_str(rel_norm);
        out
    } else {
        join_and_normalize(base, rel_norm, allow_msys)
    }
}

pub(crate) fn clamp_tail_path(path: &str, max_bytes: usize) -> String {
    let keep = max_bytes / 2;
    let start = path.len().saturating_sub(keep);
    let aligned = path[start..]
        .find('/')
        .map_or(path.len(), |rel| start + rel);
    path[aligned..].to_string()
}

pub(crate) fn extract_cd_target_word<'a>(verb: &str, args: &'a [Arg]) -> Option<Cow<'a, Word>> {
    let is_ps_verb = matches!(verb, "set-location" | "sl" | "push-location");
    let (mut k, mut in_opts) = (0usize, true);
    while k < args.len() {
        let Some(w) = args[k].words.first() else {
            k += 1;
            continue;
        };
        let surf = w.surface_cow();
        if in_opts && surf == "--" && !is_ps_verb {
            in_opts = false;
            k += 1;
            continue;
        }
        if in_opts && is_ps_verb && surf.starts_with('-') && surf != "-" {
            let body = &surf[1..];
            if let Some((opt_name, _)) = body.split_once(':') {
                let low = opt_name.to_ascii_lowercase();
                if low == "lp" || "path".starts_with(&low) || "literalpath".starts_with(&low) {
                    return strip_colon_prefix_from_word(w).map(Cow::Owned);
                }
                k += 1;
                continue;
            }
            let low = body.to_ascii_lowercase();
            if low == "lp"
                || (low.len() >= 2 && ("path".starts_with(&low) || "literalpath".starts_with(&low)))
            {
                return args
                    .get(k + 1)
                    .and_then(|a| a.words.first())
                    .map(Cow::Borrowed);
            }
            k += 1;
            continue;
        }
        if in_opts
            && !is_ps_verb
            && (surf.eq_ignore_ascii_case("/d") || (surf.starts_with('-') && surf != "-"))
        {
            k += 1;
            continue;
        }
        return Some(Cow::Borrowed(w));
    }
    None
}
