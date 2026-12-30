//! 내장 정책(`policy()`)의 프로그램 이름 단일 `O(1)` 해시 색인.

use std::collections::HashMap;
use std::sync::OnceLock;

use clew_contracts::{Policy, PrefixSpec, ReaderKind, ReaderSpec, Shell, WrapperSpec};

use crate::matcher::shell_matches;

#[derive(Default)]
struct VerbEntry {
    readers: Vec<usize>,
    prefixes: Vec<usize>,
    wrappers: Vec<usize>,
    programs: Vec<&'static str>,
}

struct PolicyIndex {
    verbs: HashMap<String, VerbEntry>,
    verb_first_mask: u128,
    alpha_digit_secret_hit: [bool; 26],
}

fn can_match_single_alpha_plus_digits(pat_raw: &str, ch: u8) -> bool {
    let low = pat_raw.trim_matches(['/', '\\']).to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    let mut saw_alpha = false;
    let mut first_alpha = 0u8;
    let mut in_class = false;
    for &b in low.as_bytes() {
        if in_class {
            if b == b']' {
                in_class = false;
            }
            continue;
        }
        match b {
            b'[' => return true,
            b'*' | b'?' => continue,
            b'0'..=b'9' => continue,
            b'a'..=b'z' => {
                if saw_alpha {
                    return false;
                }
                saw_alpha = true;
                first_alpha = b;
            }
            _ => return false,
        }
    }
    !saw_alpha || first_alpha == ch
}

static EMBEDDED_INDEX: OnceLock<PolicyIndex> = OnceLock::new();

fn embedded_index() -> &'static PolicyIndex {
    EMBEDDED_INDEX.get_or_init(|| {
        let pol = crate::policy();
        let mut verbs: HashMap<String, VerbEntry> = HashMap::new();
        for (idx, r) in pol.secrets.readers.iter().enumerate() {
            for name in &r.names {
                verbs
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .readers
                    .push(idx);
            }
        }
        for (idx, p) in pol.safety.prefixes.iter().enumerate() {
            for name in &p.names {
                verbs
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .prefixes
                    .push(idx);
            }
        }
        for (idx, w) in pol.safety.wrappers.iter().enumerate() {
            for name in &w.names {
                verbs
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .wrappers
                    .push(idx);
            }
        }
        for (prog_id, spec) in &pol.safety.programs {
            for name in &spec.names {
                verbs
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .programs
                    .push(prog_id.as_str());
            }
        }
        let mut verb_first_mask = 0u128;
        for k in verbs.keys() {
            if let Some(&b) = k.as_bytes().first() {
                if b < 128 {
                    verb_first_mask |= 1u128 << b;
                }
            }
        }
        let mut alpha_digit_secret_hit = [false; 26];
        let sec = &pol.secrets;
        for (i, slot) in alpha_digit_secret_hit.iter_mut().enumerate() {
            let c = b'a' + (i as u8);
            let leaf_iter = sec
                .names
                .exact
                .iter()
                .chain(sec.names.prefix.iter())
                .chain(sec.names.suffix.iter())
                .chain(sec.names.backup_contains.iter())
                .chain(sec.in_dir.iter().map(|r| &r.name))
                .map(String::as_str)
                .chain(
                    sec.paths
                        .tail
                        .iter()
                        .chain(sec.paths.inside.iter())
                        .chain(sec.paths.dirs.iter())
                        .filter_map(|p| p.rsplit(['/', '\\']).next()),
                );
            *slot = leaf_iter
                .into_iter()
                .any(|p| can_match_single_alpha_plus_digits(p, c));
        }
        PolicyIndex {
            verbs,
            verb_first_mask,
            alpha_digit_secret_hit,
        }
    })
}

#[inline]
fn is_embedded(policy: &Policy) -> bool {
    std::ptr::eq(policy, crate::policy())
}

pub(crate) struct VerbLookup<'p> {
    pub wrappers: &'p [usize],
    pub has_program: bool,
    pub reader: Option<&'p ReaderSpec>,
}

pub(crate) fn lookup_verb_indexed<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<VerbLookup<'p>> {
    if !is_embedded(policy) {
        return None;
    }
    let Some(entry) = embedded_index().verbs.get(verb) else {
        return Some(VerbLookup {
            wrappers: &[],
            has_program: false,
            reader: None,
        });
    };
    let reader = entry
        .readers
        .iter()
        .map(|&i| &policy.secrets.readers[i])
        .find(|r| shell_matches(&r.shell, shell));
    let has_program = entry.programs.iter().any(|&id| {
        policy
            .safety
            .programs
            .get(id)
            .is_some_and(|spec| shell_matches(&spec.shell, shell))
    });
    Some(VerbLookup {
        wrappers: entry.wrappers.as_slice(),
        has_program,
        reader,
    })
}

pub(crate) fn find_reader_indexed<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p ReaderSpec> {
    if is_embedded(policy) {
        let entry = embedded_index().verbs.get(verb)?;
        return entry
            .readers
            .iter()
            .map(|&i| &policy.secrets.readers[i])
            .find(|r| shell_matches(&r.shell, shell));
    }
    policy.secrets.readers.iter().find(|r| {
        shell_matches(&r.shell, shell) && r.names.iter().any(|n| n.eq_ignore_ascii_case(verb))
    })
}

pub(crate) fn find_reader_secondary_indexed<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p ReaderSpec> {
    if is_embedded(policy) {
        let entry = embedded_index().verbs.get(verb)?;
        return entry
            .readers
            .iter()
            .map(|&i| &policy.secrets.readers[i])
            .find(|r| {
                !r.first_only && r.kind != Some(ReaderKind::Emit) && shell_matches(&r.shell, shell)
            });
    }
    policy.secrets.readers.iter().find(|r| {
        !r.first_only
            && r.kind != Some(ReaderKind::Emit)
            && shell_matches(&r.shell, shell)
            && r.names.iter().any(|n| n.eq_ignore_ascii_case(verb))
    })
}

pub(crate) fn find_prefix_indexed<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Option<&'p PrefixSpec> {
    if is_embedded(policy) {
        let entry = embedded_index().verbs.get(verb)?;
        return entry
            .prefixes
            .iter()
            .map(|&i| &policy.safety.prefixes[i])
            .find(|p| shell_matches(&p.shell, shell));
    }
    policy.safety.prefixes.iter().find(|p| {
        shell_matches(&p.shell, shell) && p.names.iter().any(|n| n.eq_ignore_ascii_case(verb))
    })
}

pub(crate) fn find_wrappers_indexed<'p>(policy: &'p Policy, verb: &str) -> Vec<&'p WrapperSpec> {
    if is_embedded(policy) {
        let Some(entry) = embedded_index().verbs.get(verb) else {
            return Vec::new();
        };
        if entry.wrappers.is_empty() {
            return Vec::new();
        }
        return entry
            .wrappers
            .iter()
            .map(|&i| &policy.safety.wrappers[i])
            .collect();
    }
    policy
        .safety
        .wrappers
        .iter()
        .filter(|w| w.names.iter().any(|n| n.eq_ignore_ascii_case(verb)))
        .collect()
}

pub(crate) fn is_any_indexed_verb(policy: &Policy, verb: &str) -> bool {
    if !is_embedded(policy) {
        return true;
    }
    let Some(&b0) = verb.as_bytes().first() else {
        return false;
    };
    let idx = embedded_index();
    b0 < 128 && (idx.verb_first_mask & (1u128 << b0)) != 0 && idx.verbs.contains_key(verb)
}

pub(crate) fn fast_reject_alpha_digits_secret(
    policy: &Policy,
    raw: &str,
    cwd: Option<&str>,
) -> bool {
    if !is_embedded(policy) || raw.len() < 2 {
        return false;
    }
    let bytes = raw.as_bytes();
    if !bytes[0].is_ascii_alphabetic() || !bytes[1..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let li = (bytes[0].to_ascii_lowercase() - b'a') as usize;
    if embedded_index().alpha_digit_secret_hit[li] {
        return false;
    }
    if let Some(base) = cwd {
        if policy.secrets.paths.inside.iter().any(|ins| {
            let last_seg = ins.rsplit(['/', '\\']).next().unwrap_or(ins);
            crate::matcher::contains_ci(base, last_seg)
        }) {
            return false;
        }
    }
    true
}

pub(crate) fn matching_program_ids<'p>(
    policy: &'p Policy,
    verb: &str,
    shell: Shell,
) -> Vec<&'p str> {
    if is_embedded(policy) {
        let Some(entry) = embedded_index().verbs.get(verb) else {
            return Vec::new();
        };
        if entry.programs.is_empty() {
            return Vec::new();
        }
        return entry
            .programs
            .iter()
            .copied()
            .filter(|&id| {
                policy
                    .safety
                    .programs
                    .get(id)
                    .is_some_and(|spec| shell_matches(&spec.shell, shell))
            })
            .collect();
    }
    policy
        .safety
        .programs
        .iter()
        .filter_map(|(id, spec)| {
            (shell_matches(&spec.shell, shell)
                && spec.names.iter().any(|n| n.eq_ignore_ascii_case(verb)))
            .then_some(id.as_str())
        })
        .collect()
}
