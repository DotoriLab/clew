//! 삭제 대상 경로 9종 분류 (`DynamicWide`, `Dynamic`, `Root`, `Home`, `WorkdirSelf`, `Temp`, `Inside`, `Shallow`, `Outside`).

use clew_contracts::{Shell, TargetClass};

use crate::expand::{ExpandState, ExpandedPiece, ExpandedWord};
use crate::path_norm::{
    collapse_slashes, is_absolute_path, is_direct_child, is_root_path, is_strict_ancestor,
    is_strict_descendant, join_and_normalize, normalize_lexical_path, path_depth, paths_eq,
    paths_eq_raw, split_root_and_segments,
};
use crate::syntax::Word;

#[derive(Clone, Copy, PartialEq, Eq)]
enum GlobKind {
    None,
    All,
    Narrow,
}

pub(crate) fn classify_pipe_target() -> TargetClass {
    TargetClass::Dynamic
}

pub(crate) fn classify_target_word(
    word: &Word,
    state: &ExpandState,
    shell: Shell,
    max_value_bytes: usize,
) -> Vec<TargetClass> {
    let allow_bracket_glob = !word.from_argv && shell != Shell::Cmd;
    state
        .expand_word(word, max_value_bytes, false)
        .iter()
        .map(|ew| classify_expanded_target(ew, state, shell, allow_bracket_glob))
        .collect()
}

fn classify_expanded_target(
    ew: &ExpandedWord,
    state: &ExpandState,
    shell: Shell,
    allow_bracket_glob: bool,
) -> TargetClass {
    if ew.has_dynamic() {
        return if is_dynamic_wide_pieces(&ew.pieces, state, ew.starts_with_unquoted_tilde, shell) {
            TargetClass::DynamicWide
        } else {
            TargetClass::Dynamic
        };
    }

    let raw = ew.as_static().unwrap_or_default();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return TargetClass::Inside;
    }

    let allow_tilde = ew.starts_with_unquoted_tilde || shell == Shell::PowerShell;
    let tilde_expanded = if allow_tilde {
        state.expand_tilde(trimmed)
    } else {
        trimmed.to_string()
    };

    let slash_raw = tilde_expanded.replace('\\', "/");
    let pre_norm = normalize_lexical_path(&slash_raw, state.workspace_has_drive);
    let is_abs = is_absolute_path(&pre_norm);

    if !is_abs {
        if allow_tilde
            && (trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\"))
        {
            return classify_unexpanded_tilde(&slash_raw);
        }
        if state.cwd_lost {
            return if is_wide_relative(&slash_raw, &pre_norm) {
                TargetClass::DynamicWide
            } else {
                TargetClass::Dynamic
            };
        }
        if state.cwd.is_none() {
            return if is_wide_relative(&slash_raw, &pre_norm) || pre_norm.starts_with("..") {
                TargetClass::WorkdirSelf
            } else {
                TargetClass::Inside
            };
        }
    }

    let full_abs = if is_abs {
        pre_norm
    } else {
        let base = state.cwd.as_deref().unwrap_or(".");
        join_and_normalize(base, &slash_raw, state.workspace_has_drive)
    };

    let treat_glob = ew.has_unquoted_glob
        || (matches!(shell, Shell::Cmd | Shell::PowerShell) && slash_raw.contains(['*', '?']));
    let (base_abs, glob_kind) = if treat_glob {
        split_glob_parent(&full_abs, state.workspace_has_drive, allow_bracket_glob)
    } else {
        (full_abs, GlobKind::None)
    };

    classify_resolved_abs(&base_abs, glob_kind, state)
}

fn classify_resolved_abs(base_abs: &str, glob: GlobKind, state: &ExpandState) -> TargetClass {
    if is_root_path(base_abs) && matches!(glob, GlobKind::None | GlobKind::All) {
        return TargetClass::Root;
    }
    if let Some(ref home) = state.home {
        if paths_eq(base_abs, home) && matches!(glob, GlobKind::None | GlobKind::All) {
            return TargetClass::Home;
        }
    }
    if let Some(ref ws) = state.workspace {
        if paths_eq(base_abs, ws) && matches!(glob, GlobKind::None | GlobKind::All) {
            return TargetClass::WorkdirSelf;
        }
        if is_strict_ancestor(base_abs, ws) {
            return TargetClass::WorkdirSelf;
        }
    }
    if is_under_temp(base_abs, glob, state.temp.as_deref()) {
        return TargetClass::Temp;
    }
    if let Some(ref ws) = state.workspace {
        if !workspace_disallows_inside(ws, state.home.as_deref()) {
            let under_ws = is_strict_descendant(base_abs, ws)
                || (paths_eq(base_abs, ws) && glob == GlobKind::Narrow);
            if under_ws {
                return TargetClass::Inside;
            }
        }
    }
    if is_temp_self_or_all(base_abs, glob, state.temp.as_deref()) {
        return TargetClass::Shallow;
    }
    if let Some(ref home) = state.home {
        if is_direct_child(base_abs, home) || (paths_eq(base_abs, home) && glob == GlobKind::Narrow)
        {
            return TargetClass::Shallow;
        }
    }
    if path_depth(base_abs) <= 2 {
        return TargetClass::Shallow;
    }
    TargetClass::Outside
}

fn is_dynamic_wide_pieces(
    pieces: &[ExpandedPiece],
    state: &ExpandState,
    starts_tilde: bool,
    shell: Shell,
) -> bool {
    let Some(first) = pieces.first() else {
        return false;
    };
    match first {
        ExpandedPiece::Dynamic => {
            if pieces.len() == 2 {
                if let ExpandedPiece::Lit(tail) = &pieces[1] {
                    let norm_tail = collapse_slashes(&tail.replace('\\', "/"));
                    return matches!(norm_tail.as_str(), "/" | "/*" | "/." | "/*/");
                }
            }
            false
        }
        ExpandedPiece::Lit(head) => {
            if !matches!(pieces.get(1), Some(ExpandedPiece::Dynamic)) {
                return false;
            }
            let allow_tilde = starts_tilde || shell == Shell::PowerShell;
            let h_tilde = if allow_tilde {
                state.expand_tilde(head)
            } else {
                head.clone()
            };
            let h = collapse_slashes(&h_tilde.replace('\\', "/"));
            if h == "/"
                || matches!(h.as_bytes(), [b, b':', b'/'] if b.is_ascii_alphabetic())
                || matches!(h.as_bytes(), [b, b':'] if b.is_ascii_alphabetic())
                || (state.workspace_has_drive
                    && matches!(h.as_bytes(), [b'/', b, b'/'] if b.is_ascii_alphabetic()))
                || (allow_tilde && h == "~/")
            {
                return true;
            }
            if let Some(ref home) = state.home {
                let home_slash = format!("{}/", home.trim_end_matches('/'));
                if paths_eq_raw(&h, &home_slash) {
                    return true;
                }
            }
            false
        }
    }
}

fn is_wide_relative(slash_raw: &str, pre_norm: &str) -> bool {
    let clean = collapse_slashes(slash_raw.trim_end_matches('/'));
    matches!(
        clean.as_str(),
        "" | "." | ".." | "*" | "./*" | ".*" | "./.*" | "../*"
    ) || pre_norm == "."
        || pre_norm == ".."
}

fn classify_unexpanded_tilde(slash_raw: &str) -> TargetClass {
    let clean = collapse_slashes(slash_raw.trim_end_matches('/'));
    if matches!(clean.as_str(), "~" | "~/*" | "~/.*") {
        return TargetClass::Home;
    }
    let after = clean.strip_prefix("~/").unwrap_or("");
    if after.split('/').filter(|s| !s.is_empty()).count() <= 1 {
        TargetClass::Shallow
    } else {
        TargetClass::Outside
    }
}

fn split_glob_parent(
    full_abs: &str,
    allow_msys: bool,
    allow_bracket_glob: bool,
) -> (String, GlobKind) {
    let (prefix, segs) = split_root_and_segments(full_abs);
    let is_glob_seg = |s: &&str| {
        if allow_bracket_glob {
            s.contains(['*', '?', '['])
        } else {
            s.contains(['*', '?'])
        }
    };
    if let Some(glob_idx) = segs.iter().position(is_glob_seg) {
        let leaf_glob = segs[glob_idx];
        let parent_segs = &segs[..glob_idx];
        let parent = if parent_segs.is_empty() {
            prefix.to_string()
        } else {
            normalize_lexical_path(&format!("{prefix}{}", parent_segs.join("/")), allow_msys)
        };
        let kind = if glob_idx + 1 == segs.len() && matches!(leaf_glob, "*" | ".*" | "*.*") {
            GlobKind::All
        } else {
            GlobKind::Narrow
        };
        (parent, kind)
    } else {
        (full_abs.to_string(), GlobKind::None)
    }
}

fn is_under_temp(base_abs: &str, glob: GlobKind, ctx_temp: Option<&str>) -> bool {
    let check_one = |t: &str| {
        is_strict_descendant(base_abs, t) || (paths_eq(base_abs, t) && glob == GlobKind::Narrow)
    };
    ctx_temp.is_some_and(check_one) || (base_abs.starts_with('/') && check_one("/tmp"))
}

fn is_temp_self_or_all(base_abs: &str, glob: GlobKind, ctx_temp: Option<&str>) -> bool {
    if !matches!(glob, GlobKind::None | GlobKind::All) {
        return false;
    }
    ctx_temp.is_some_and(|t| paths_eq(base_abs, t))
        || (base_abs.starts_with('/') && paths_eq(base_abs, "/tmp"))
}

fn workspace_disallows_inside(ws: &str, home: Option<&str>) -> bool {
    is_root_path(ws) || home.is_some_and(|h| paths_eq(ws, h) || is_strict_ancestor(ws, h))
}
