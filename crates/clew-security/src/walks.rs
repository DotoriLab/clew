//! 외부 통째 폴더 읽기(`WalkRequest`) 활성화 판단과 `glob_samples.walk` 기반 필터링.

use std::borrow::Cow;

use clew_contracts::{ArgRole, Policy, ReaderKind, Shell};

use crate::dotnet::reader_reads_content;
use crate::expand::ExpandState;
use crate::keywords_ps::peel_ps_assignments;
use crate::matcher::{
    is_grep_family, is_ps_dir_listing, is_rg_glob_opt, normalize_program_name_cow, opt_list_matches,
};
use crate::pipe_secret::peel_pipe_stage_args;
use crate::secret_name::include_hits_walk_samples;
use crate::secret_read::{find_reader, EffectiveReader};
use crate::secret_tar::resolve_walk_dir;
use crate::syntax::{Arg, Segment, Word};
use crate::wrap::EvalOut;
use crate::WalkRequest;

pub(crate) struct PsPipeWalk {
    pub dirs: Vec<String>,
    pub recursive: bool,
    pub name_only: bool,
    pub filters: Vec<String>,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
}

pub(crate) struct FindPipeWalk {
    pub dirs: Vec<String>,
    pub recursive: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

pub(crate) fn is_reader_walk_active(
    verb: &str,
    eff: &EffectiveReader<'_>,
    seen_flags: &[String],
    opt_role_words: &[(Word, ArgRole, String)],
    ci: bool,
) -> bool {
    if eff.kind != Some(ReaderKind::Search) && !matches!(verb, "diff" | "sdiff" | "git" | "find") {
        return false;
    }
    if matches!(verb, "diff" | "sdiff")
        && seen_flags
            .iter()
            .any(|f| matches!(f.as_str(), "-q" | "--brief"))
    {
        return false;
    }
    if verb == "rg" {
        return seen_flags.iter().any(|f| {
            matches!(f.as_str(), "-u" | "-." | "--hidden") || f.starts_with("--no-ignore")
        });
    }
    if verb == "git" && eff.sub_name.as_deref() == Some("grep") {
        return seen_flags
            .iter()
            .any(|f| matches!(f.as_str(), "--no-index" | "--untracked"));
    }
    if verb == "git" && matches!(eff.sub_name.as_deref(), Some("diff" | "difftool")) {
        return seen_flags.iter().any(|f| f == "--no-index");
    }
    if !eff.recursive_if.is_empty() {
        let std_rec = seen_flags
            .iter()
            .any(|f| opt_list_matches(eff.recursive_if, f, ci));
        let grep_dir_rec = is_grep_family(verb)
            && opt_role_words.iter().any(|(w, _, name)| {
                matches!(name.as_str(), "-d" | "--directories") && w.surface_text() == "recurse"
            });
        return std_rec || grep_dir_rec;
    }
    eff.rest == Some(ArgRole::DirRead)
}

pub(crate) struct ReaderWalkCtx<'a, 'p> {
    pub verb: &'a str,
    pub eff: &'a EffectiveReader<'p>,
    pub seen_flags: &'a [String],
    pub opt_role_words: &'a [(Word, ArgRole, String)],
    pub positionals: &'a [&'a Arg],
    pub use_first: bool,
    pub ci: bool,
}

pub(crate) fn emit_reader_walks<'p>(
    policy: &'p Policy,
    wctx: &ReaderWalkCtx<'_, 'p>,
    state: &ExpandState,
    out: &mut EvalOut<'p>,
) {
    let ReaderWalkCtx {
        verb,
        eff,
        seen_flags,
        opt_role_words,
        positionals,
        use_first,
        ci,
    } = *wctx;
    if !is_reader_walk_active(verb, eff, seen_flags, opt_role_words, ci) {
        return;
    }

    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for (ow, _, opt_name) in opt_role_words {
        let val = ow.surface_text();
        let trimmed = val.trim_matches(['\'', '"']);
        if is_rg_glob_opt(verb, opt_name) {
            if let Some(neg) = trimmed.strip_prefix('!') {
                exclude.push(neg.to_string());
            } else {
                include.push(trimmed.to_string());
            }
        } else if opt_name == "--include" {
            include.push(trimmed.to_string());
        } else if matches!(opt_name.as_str(), "--exclude" | "-x") {
            exclude.push(trimmed.to_string());
        }
    }

    let skip_first = use_first && eff.first == Some(ArgRole::Pattern);
    let dir_args = if skip_first && !positionals.is_empty() {
        &positionals[1..]
    } else {
        positionals
    };

    if dir_args.is_empty() {
        if (eff.kind == Some(ReaderKind::Search)
            || (verb == "git" && eff.sub_name.as_deref() == Some("grep")))
            && include_hits_walk_samples(policy, &include)
        {
            if let Some(resolved) = resolve_walk_dir(state, ".") {
                out.push_walk(WalkRequest {
                    dir: resolved,
                    recursive: true,
                    include,
                    exclude,
                });
            }
        }
        return;
    }

    for pos_arg in dir_args {
        for w in &pos_arg.words {
            for ew in state.expand_word(w, policy.safety.limits.max_value_bytes, false) {
                let Some(raw_d) = ew.as_static() else {
                    continue;
                };
                if eff.kind == Some(ReaderKind::Search) {
                    let (d_part, lf) = match raw_d.rfind(['/', '\\']) {
                        Some(p) => (&raw_d[..p], &raw_d[p + 1..]),
                        None => ("", raw_d.as_str()),
                    };
                    let is_leaf_glob = if w.from_argv {
                        lf.contains(['*', '?'])
                    } else {
                        lf.contains(['*', '?', '['])
                    };
                    let (target_d, mut inc) = if is_leaf_glob {
                        (
                            if d_part.is_empty() { "." } else { d_part },
                            vec![lf.to_string()],
                        )
                    } else {
                        (raw_d.as_str(), Vec::new())
                    };
                    inc.extend(include.iter().cloned());
                    if include_hits_walk_samples(policy, &inc) {
                        if let Some(resolved) = resolve_walk_dir(state, target_d) {
                            out.push_walk(WalkRequest {
                                dir: resolved,
                                recursive: true,
                                include: inc,
                                exclude: exclude.clone(),
                            });
                        }
                    }
                } else if include_hits_walk_samples(policy, &include) {
                    if let Some(resolved) = resolve_walk_dir(state, &raw_d) {
                        out.push_walk(WalkRequest {
                            dir: resolved,
                            recursive: true,
                            include: include.clone(),
                            exclude: exclude.clone(),
                        });
                    }
                }
            }
        }
    }
}

pub(crate) fn emit_find_exec_walks(
    policy: &Policy,
    args: &[Arg],
    state: &ExpandState,
    out: &mut EvalOut<'_>,
) {
    let Some(exec_pos) = args.iter().position(|a| {
        a.words
            .first()
            .is_some_and(|w| matches!(w.surface_cow().as_ref(), "-exec" | "-execdir"))
    }) else {
        return;
    };
    let Some(exec_w) = args.get(exec_pos + 1).and_then(|a| a.words.first()) else {
        return;
    };
    let exec_surf = exec_w.surface_cow();
    let exec_verb = normalize_program_name_cow(&exec_surf);
    if !find_reader(policy, &exec_verb, Shell::Posix).is_some_and(reader_reads_content) {
        return;
    }
    let flat: Vec<String> = args[..exec_pos]
        .iter()
        .filter_map(|a| a.words.first().map(Word::surface_text))
        .collect();
    if let Some(fw) = parse_find_terms(&flat) {
        if !include_hits_walk_samples(policy, &fw.include) {
            return;
        }
        for d in fw.dirs {
            if let Some(resolved) = resolve_walk_dir(state, &d) {
                out.push_walk(WalkRequest {
                    dir: resolved,
                    recursive: fw.recursive,
                    include: fw.include.clone(),
                    exclude: fw.exclude.clone(),
                });
            }
        }
    }
}

pub(crate) fn parse_find_terms(terms: &[String]) -> Option<FindPipeWalk> {
    let (mut k, mut rec, mut neg) = (0usize, true, false);
    let (mut dirs, mut inc, mut exc) = (Vec::new(), Vec::new(), Vec::new());

    while k < terms.len() && matches!(terms[k].as_str(), "-H" | "-L" | "-P") {
        k += 1;
    }
    while k < terms.len() && !terms[k].starts_with('-') && !matches!(terms[k].as_str(), "!" | "(") {
        dirs.push(terms[k].clone());
        k += 1;
    }
    if dirs.is_empty() {
        dirs.push(".".to_string());
    }
    while k < terms.len() {
        let t = terms[k].as_str();
        if matches!(t, "!" | "-not") {
            neg = !neg;
            k += 1;
        } else if matches!(t, "-name" | "-iname") {
            if let Some(pat) = terms.get(k + 1) {
                let pruned = terms.get(k + 2).map(String::as_str) == Some("-prune");
                let pruned_out = pruned
                    && terms
                        .get(k + 3)
                        .is_some_and(|s| matches!(s.as_str(), "-o" | "-or"));
                if neg || pruned_out {
                    exc.push(pat.clone());
                } else if !pruned {
                    inc.push(pat.clone());
                }
            }
            neg = false;
            k += 2;
        } else if t == "-maxdepth" {
            if terms.get(k + 1).map(String::as_str) == Some("0") {
                return None;
            }
            if terms.get(k + 1).map(String::as_str) == Some("1") {
                rec = false;
            }
            neg = false;
            k += 2;
        } else {
            neg = false;
            k += 1;
        }
    }
    Some(FindPipeWalk {
        dirs,
        recursive: rec,
        include: inc,
        exclude: exc,
    })
}

pub(crate) fn skip_ps_assign_args(args: &[Arg], shell: Shell) -> &[Arg] {
    if shell == Shell::PowerShell {
        if let Some((_, rem)) = peel_ps_assignments(args) {
            return rem;
        }
    }
    args
}

pub(crate) fn parse_ps_emit_dir_walk(
    seg: &Segment,
    shell: Shell,
    state: &ExpandState,
    policy: &Policy,
) -> Option<PsPipeWalk> {
    if shell != Shell::PowerShell {
        return None;
    }
    let eff_args = peel_pipe_stage_args(policy, &seg.args, shell, state);
    let first_w = eff_args.first()?.words.first()?;
    let fs: Cow<'_, str> = match first_w.as_single_lit() {
        Some(s) => Cow::Borrowed(s),
        None => Cow::Owned(first_w.surface_text()),
    };
    let verb = normalize_program_name_cow(&fs);
    if !is_ps_dir_listing(&verb) {
        return None;
    }
    let mut out = PsPipeWalk {
        dirs: Vec::new(),
        recursive: false,
        name_only: false,
        filters: Vec::new(),
        includes: Vec::new(),
        excludes: Vec::new(),
    };
    let rest = &eff_args[1..];
    let mut k = 0usize;

    while k < rest.len() {
        let Some(w) = rest[k].words.first() else {
            k += 1;
            continue;
        };
        let surf: Cow<'_, str> = match w.as_single_lit() {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(w.surface_text()),
        };
        if let Some(opt_body) = surf.strip_prefix('-').filter(|s| !s.is_empty()) {
            let (name, colon_val) = match opt_body.split_once(':') {
                Some((n, v)) => (n.to_ascii_lowercase(), Some(v.to_string())),
                None => (opt_body.to_ascii_lowercase(), None),
            };
            if name.len() >= 3 && "directory".starts_with(&name) {
                return None;
            }
            if "recurse".starts_with(&name) {
                if !colon_val
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case("$false"))
                {
                    out.recursive = true;
                }
                k += 1;
                continue;
            }
            if "name".starts_with(&name) {
                if !colon_val
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case("$false"))
                {
                    out.name_only = true;
                }
                k += 1;
                continue;
            }
            let val_arg = if let Some(cv) = colon_val {
                Some(vec![Word::literal(cv, false)])
            } else if matches!(name.as_str(), "lp")
                || (name.len() >= 2
                    && ["path", "literalpath", "filter"]
                        .iter()
                        .any(|f| f.starts_with(&name)))
                || (name.len() >= 3 && ["include", "exclude"].iter().any(|f| f.starts_with(&name)))
            {
                let words = rest.get(k + 1).map(|a| a.words.to_vec());
                k += 1;
                words
            } else {
                None
            };
            if let Some(val_words) = val_arg {
                for vw in &val_words {
                    let vs = expand_first_static(vw, state, policy);
                    if name == "lp" || "path".starts_with(&name) || "literalpath".starts_with(&name)
                    {
                        push_ps_path_or_glob(&vs, &mut out.dirs, &mut out.filters);
                    } else if "filter".starts_with(&name) {
                        out.filters.push(vs);
                    } else if "include".starts_with(&name) {
                        out.includes.push(vs);
                    } else if "exclude".starts_with(&name) {
                        out.excludes.push(vs);
                    }
                }
            }
            k += 1;
            continue;
        }
        for elem_w in &rest[k].words {
            let vs = expand_first_static(elem_w, state, policy);
            push_ps_path_or_glob(&vs, &mut out.dirs, &mut out.filters);
        }
        k += 1;
    }
    if out.dirs.is_empty() {
        out.dirs.push(".".to_string());
    }
    Some(out)
}

fn push_ps_path_or_glob(s: &str, dirs: &mut Vec<String>, filters: &mut Vec<String>) {
    if s.contains(['*', '?', '[']) {
        let (d, lf) = match s.rfind(['/', '\\']) {
            Some(p) => (&s[..p], &s[p + 1..]),
            None => ("", s),
        };
        dirs.push(if d.is_empty() { "." } else { d }.to_string());
        if !lf.is_empty() {
            filters.push(lf.to_string());
        }
    } else if !s.is_empty() {
        dirs.push(s.to_string());
    }
}

fn expand_first_static(word: &Word, state: &ExpandState, policy: &Policy) -> String {
    if let Some(lit) = word.as_single_lit() {
        return lit.to_string();
    }
    state
        .expand_word(word, policy.safety.limits.max_value_bytes, false)
        .into_iter()
        .next()
        .and_then(|ew| ew.as_static())
        .unwrap_or_else(|| word.surface_text())
}

pub(crate) fn parse_find_pipe_walk(
    policy: &Policy,
    seg: &Segment,
    shell: Shell,
    state: &ExpandState,
) -> Option<FindPipeWalk> {
    let eff = peel_pipe_stage_args(policy, &seg.args, shell, state);
    let first_w = eff.first()?.words.first()?;
    let fs: Cow<'_, str> = match first_w.as_single_lit() {
        Some(s) => Cow::Borrowed(s),
        None => Cow::Owned(first_w.surface_text()),
    };
    if normalize_program_name_cow(&fs) != "find" {
        return None;
    }
    let flat: Vec<String> = eff[1..]
        .iter()
        .filter_map(|a| a.words.first().map(Word::surface_text))
        .collect();
    parse_find_terms(&flat)
}
