//! 단어(`Word`) 확장, 변수 후보 곱셈(8개 · 4,096바이트 한도) 및 조각 이어 붙이기 보조.

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, ExpandedPiece, ExpandedWord, ResolvedVal, MAX_VAR_VALUES};
use crate::expand_cd::resolve_known_subst;
use crate::expand_mod::{apply_posix_param_mod, effective_word_parts};
use crate::pipe_emit::eval_node_names;
use crate::posix_word_split::{expand_posix_tilde_in_word, resolved_val_has_glob_meta};
use crate::syntax::{Word, WordPart};

impl ExpandState {
    pub fn expand_word(
        &self,
        word: &Word,
        max_value_bytes: usize,
        for_secret: bool,
    ) -> Vec<ExpandedWord> {
        self.expand_word_inner(None, word, max_value_bytes, for_secret, 0)
            .0
    }

    pub fn expand_word_secret(&self, policy: &Policy, word: &Word) -> Vec<ExpandedWord> {
        self.expand_word_secret_with_meta(policy, word, 0).0
    }

    pub fn expand_word_secret_with_meta(
        &self,
        policy: &Policy,
        word: &Word,
        depth: usize,
    ) -> (Vec<ExpandedWord>, bool) {
        self.expand_word_inner(
            Some(policy),
            word,
            policy.safety.limits.max_value_bytes,
            true,
            depth,
        )
    }

    fn expand_word_inner(
        &self,
        policy_opt: Option<&Policy>,
        word: &Word,
        max_value_bytes: usize,
        for_secret: bool,
        depth: usize,
    ) -> (Vec<ExpandedWord>, bool) {
        let is_posix = matches!(self.shell, Shell::Posix | Shell::ClewSh);
        let tilde_word_storage;
        let word = if is_posix
            && matches!(
                word.parts.first(),
                Some(WordPart::Literal { text, quoted: false })
                    if text.starts_with('~')
                        && text != "~"
                        && !text.starts_with("~/")
                        && !text.starts_with("~\\")
            ) {
            tilde_word_storage = expand_posix_tilde_in_word(word, self, false);
            &tilde_word_storage
        } else {
            word
        };
        let starts_tilde = matches!(
            word.parts.first(),
            Some(WordPart::Literal { text, quoted: false })
                if text == "~" || text.starts_with("~/") || text.starts_with("~\\")
        );
        let mut has_glob = word.has_unquoted_glob();
        let (eff_parts, cast_fi) = effective_word_parts(word, self.shell);
        if eff_parts.len() == word.parts.len() {
            if let Some(lit) = word.static_text() {
                return (
                    vec![ExpandedWord {
                        pieces: vec![ExpandedPiece::Lit(lit)],
                        has_unquoted_glob: has_glob,
                        starts_with_unquoted_tilde: starts_tilde,
                    }],
                    cast_fi,
                );
            }
        }

        let mut cands: Vec<(Vec<ExpandedPiece>, usize)> = vec![(Vec::new(), 0)];
        for part in eff_parts {
            match part {
                WordPart::Literal { text, .. } => {
                    for (pieces, len) in &mut cands {
                        append_lit_piece(pieces, len, text, max_value_bytes);
                    }
                }
                WordPart::CommandSubst { body, .. } => {
                    let known = resolve_known_subst(body, self);
                    if !matches!(known, ResolvedVal::Dynamic) || !for_secret {
                        cands =
                            multiply_var_candidates(cands, &[known], max_value_bytes, for_secret);
                    } else if let Some(pol) = policy_opt {
                        let mut vals: Vec<ResolvedVal> =
                            eval_node_names(pol, body, self, depth + 1)
                                .into_iter()
                                .map(|fi| fi.val)
                                .collect();
                        vals.push(ResolvedVal::Dynamic);
                        cands = multiply_var_candidates(cands, &vals, max_value_bytes, true);
                    } else {
                        for (pieces, _) in &mut cands {
                            push_dyn_piece(pieces);
                        }
                    }
                }
                WordPart::ProcSubst { body, .. } => {
                    if for_secret {
                        if let Some(pol) = policy_opt {
                            let mut vals: Vec<ResolvedVal> =
                                eval_node_names(pol, body, self, depth + 1)
                                    .into_iter()
                                    .map(|fi| fi.val)
                                    .collect();
                            vals.push(ResolvedVal::Dynamic);
                            cands = multiply_var_candidates(cands, &vals, max_value_bytes, true);
                            continue;
                        }
                    }
                    for (pieces, _) in &mut cands {
                        push_dyn_piece(pieces);
                    }
                }
                WordPart::Dynamic { expr, .. } => {
                    if for_secret {
                        if let (Some(pol), Some(body)) = (policy_opt, expr.as_deref()) {
                            let mut vals: Vec<ResolvedVal> =
                                eval_node_names(pol, body, self, depth + 1)
                                    .into_iter()
                                    .map(|fi| fi.val)
                                    .collect();
                            vals.push(ResolvedVal::Dynamic);
                            cands = multiply_var_candidates(cands, &vals, max_value_bytes, true);
                            continue;
                        }
                    }
                    for (pieces, _) in &mut cands {
                        push_dyn_piece(pieces);
                    }
                }
                WordPart::Var {
                    name,
                    case_insensitive,
                    quoted,
                } => {
                    let Some(slot) = self.lookup_var(name, *case_insensitive) else {
                        for (pieces, _) in &mut cands {
                            push_dyn_piece(pieces);
                        }
                        continue;
                    };
                    let allow_var_glob = (is_posix && !*quoted) || slot.values_from_glob;
                    if for_secret {
                        if allow_var_glob
                            && slot
                                .flow_items
                                .iter()
                                .any(|fi| resolved_val_has_glob_meta(&fi.val))
                        {
                            has_glob = true;
                        }
                        let mut vals: Vec<ResolvedVal> =
                            slot.flow_items.into_iter().map(|fi| fi.val).collect();
                        if slot.flow_has_dynamic || slot.overflowed || vals.is_empty() {
                            vals.push(ResolvedVal::Dynamic);
                        }
                        cands = multiply_var_candidates(cands, &vals, max_value_bytes, true);
                    } else {
                        if allow_var_glob && slot.values.iter().any(resolved_val_has_glob_meta) {
                            has_glob = true;
                        }
                        if slot.overflowed || slot.values.is_empty() {
                            for (pieces, _) in &mut cands {
                                push_dyn_piece(pieces);
                            }
                            continue;
                        }
                        cands =
                            multiply_var_candidates(cands, &slot.values, max_value_bytes, false);
                    }
                }
                WordPart::ParamMod {
                    name,
                    op,
                    pattern,
                    arg,
                    ..
                } => {
                    let base_vals = self.lookup_var_for_mod(name, for_secret);
                    let pat_w = pattern.as_deref().unwrap_or(arg.as_ref());
                    let pat_exp = self.expand_word(pat_w, max_value_bytes, false);
                    let pat_static = (pat_exp.len() == 1)
                        .then(|| pat_exp[0].as_static())
                        .flatten();
                    let arg_vals = self.word_to_resolved_vals(policy_opt, arg, max_value_bytes);
                    let mod_vals = apply_posix_param_mod(
                        *op,
                        &base_vals,
                        pat_static.as_deref(),
                        &arg_vals,
                        max_value_bytes,
                    );
                    cands = multiply_var_candidates(cands, &mod_vals, max_value_bytes, for_secret);
                }
            }
        }

        let words = cands
            .into_iter()
            .map(|(pieces, _)| ExpandedWord {
                pieces,
                has_unquoted_glob: has_glob,
                starts_with_unquoted_tilde: starts_tilde,
            })
            .collect();
        (words, cast_fi)
    }

    pub(crate) fn lookup_var_for_mod(&self, name: &str, for_secret: bool) -> Vec<ResolvedVal> {
        let Some(slot) = self.lookup_var(name, self.shell == Shell::ClewSh) else {
            return vec![ResolvedVal::Dynamic];
        };
        if for_secret {
            let mut v: Vec<ResolvedVal> = slot.flow_items.into_iter().map(|f| f.val).collect();
            if slot.flow_has_dynamic || slot.overflowed || v.is_empty() {
                v.push(ResolvedVal::Dynamic);
            }
            v
        } else if slot.overflowed || slot.values.is_empty() {
            vec![ResolvedVal::Dynamic]
        } else {
            slot.values
        }
    }

    pub fn word_to_resolved_vals(
        &self,
        policy_opt: Option<&Policy>,
        word: &Word,
        max_value_bytes: usize,
    ) -> Vec<ResolvedVal> {
        self.expand_word_inner(policy_opt, word, max_value_bytes, true, 0)
            .0
            .into_iter()
            .map(|ew| ew.into_resolved_val(max_value_bytes))
            .collect()
    }
}

fn multiply_var_candidates(
    mut cands: Vec<(Vec<ExpandedPiece>, usize)>,
    vals: &[ResolvedVal],
    max_value_bytes: usize,
    for_secret: bool,
) -> Vec<(Vec<ExpandedPiece>, usize)> {
    if !for_secret && cands.len().saturating_mul(vals.len()) > MAX_VAR_VALUES {
        cands.truncate(1);
        push_dyn_piece(&mut cands[0].0);
        return cands;
    }
    let cap = cands.len().saturating_mul(vals.len()).min(MAX_VAR_VALUES);
    let mut next = Vec::with_capacity(cap);
    'outer: for (pieces, len) in &cands {
        for v in vals {
            if next.len() >= MAX_VAR_VALUES {
                break 'outer;
            }
            let mut p = pieces.clone();
            let mut l = *len;
            match v {
                ResolvedVal::Static(s) => append_lit_piece(&mut p, &mut l, s, max_value_bytes),
                ResolvedVal::Pieces(pcs) => {
                    for pc in pcs {
                        match pc {
                            ExpandedPiece::Lit(s) => {
                                append_lit_piece(&mut p, &mut l, s, max_value_bytes);
                            }
                            ExpandedPiece::Dynamic => push_dyn_piece(&mut p),
                        }
                    }
                }
                ResolvedVal::Dynamic => push_dyn_piece(&mut p),
            }
            next.push((p, l));
        }
    }
    next
}

pub(crate) fn append_lit_piece(
    pieces: &mut Vec<ExpandedPiece>,
    total_len: &mut usize,
    s: &str,
    max_bytes: usize,
) {
    if *total_len + s.len() > max_bytes {
        pieces.clear();
        pieces.push(ExpandedPiece::Dynamic);
        *total_len = max_bytes + 1;
        return;
    }
    *total_len += s.len();
    if let Some(ExpandedPiece::Lit(last)) = pieces.last_mut() {
        last.push_str(s);
    } else if !s.is_empty() || pieces.is_empty() {
        pieces.push(ExpandedPiece::Lit(s.to_string()));
    }
}

pub(crate) fn push_dyn_piece(pieces: &mut Vec<ExpandedPiece>) {
    if !matches!(pieces.last(), Some(ExpandedPiece::Dynamic)) {
        pieces.push(ExpandedPiece::Dynamic);
    }
}
