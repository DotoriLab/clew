//! `cd` · `pushd` · `popd` 폴더 이동 추적, 특수 바인딩(`{}`, `$_`, `read`), `$(pwd)` · `$(mktemp -d)` 해석.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use clew_contracts::{Policy, Shell};

use crate::expand::{ExpandState, FlowItem, ResolvedVal, DYN_PLACEHOLDER, MAX_VAR_VALUES};
pub(crate) use crate::expand_mod::{
    resolve_known_subst, resolved_val_might_be_secret, strip_colon_prefix_from_word,
};
use crate::name_flow_ps::probe_to_resolved_val;
use crate::path_norm::{
    clamp_tail_path, extract_cd_target_word, fast_join_dir, is_absolute_path, join_and_normalize,
    normalize_lexical_path,
};
use crate::pipe_emit::eval_word_flow;
use crate::secret_name::might_be_secret_token;
use crate::syntax::Arg;
use crate::text_flow::ScriptText;

const MAX_DIR_STACK: usize = 16;

impl ExpandState {
    pub fn cleared_cwd(&self) -> Self {
        Self {
            shell: self.shell,
            cwd: None,
            last_known_cwd: None,
            initial_cwd: None,
            cwd_lost: true,
            workspace: None,
            home: self.home.clone(),
            temp: self.temp.clone(),
            workspace_has_drive: self.workspace_has_drive,
            dir_stack: Vec::new(),
            exact_vars: Rc::new(BTreeMap::new()),
            ci_vars: Rc::new(BTreeMap::new()),
            renamed_secrets: Rc::new(BTreeSet::new()),
            active_pipe_flow: Vec::new(),
        }
    }

    pub fn bind_positional_arg_words(
        &mut self,
        policy: &Policy,
        tail_args: &[Arg],
        outer_state: &ExpandState,
        depth: usize,
    ) {
        let max_b = policy.safety.limits.max_value_bytes;
        let mut all_exact = Vec::new();
        let mut all_flow = Vec::new();
        let mut all_dyn = false;
        for (idx, tw) in tail_args.iter().filter_map(|a| a.words.first()).enumerate() {
            let exact: Vec<ResolvedVal> = outer_state
                .expand_word(tw, max_b, false)
                .into_iter()
                .map(|ew| ew.into_resolved_val(max_b))
                .collect();
            let flow = eval_word_flow(policy, tw, outer_state, depth);
            let has_dyn = exact.iter().any(|v| !matches!(v, ResolvedVal::Static(_)));
            self.set_var_with_flow(
                &idx.to_string(),
                false,
                exact.clone(),
                flow.clone(),
                (has_dyn, false),
                Some(policy),
            );
            if idx >= 1 {
                all_exact.extend(exact);
                all_flow.extend(flow);
                all_dyn |= has_dyn;
            }
        }
        if tail_args.len() > 1 {
            self.set_var_with_flow(
                "@",
                false,
                all_exact.clone(),
                all_flow.clone(),
                (all_dyn, false),
                Some(policy),
            );
            self.set_var_with_flow(
                "*",
                false,
                all_exact,
                all_flow,
                (all_dyn, false),
                Some(policy),
            );
        }
    }

    pub fn bind_pipe_underscore(&mut self, items: &[FlowItem], policy: &Policy) {
        self.bind_pipe_underscore_with_texts(items, &[], policy);
    }

    pub fn bind_pipe_underscore_with_texts(
        &mut self,
        items: &[FlowItem],
        texts: &[ScriptText],
        policy: &Policy,
    ) {
        if texts.is_empty()
            && self.ci_vars.get("_").is_some_and(|s| {
                !s.overflowed
                    && s.values.as_slice() == [ResolvedVal::Dynamic]
                    && s.flow_items.as_slice() == items
                    && s.flow_has_dynamic
            })
        {
            return;
        }
        let mut exact_vals: Vec<ResolvedVal> = Vec::new();
        let mut flow_all: Vec<FlowItem> = items.to_vec();
        let mut any_tr = false;
        for st in texts {
            let rv = probe_to_resolved_val(&st.text);
            if matches!(rv, ResolvedVal::Dynamic) {
                continue;
            }
            any_tr |= st.transformed;
            if !st.secret_only {
                if !exact_vals.contains(&rv) {
                    exact_vals.push(rv);
                }
            } else if flow_all.len() < MAX_VAR_VALUES {
                let fi = FlowItem {
                    val: rv,
                    ps_emit: true,
                    file_info: false,
                };
                if !flow_all.contains(&fi) {
                    flow_all.push(fi);
                }
            }
        }
        if exact_vals.is_empty() {
            exact_vals.push(ResolvedVal::Dynamic);
        }
        self.set_var_with_flow("_", true, exact_vals, flow_all, (true, false), Some(policy));
        if any_tr {
            if let Some(slot) = self.get_ci_var_mut("_") {
                slot.values_transformed = true;
            }
        }
    }

    /// 명세 3.7절 "글이 흐르는 길" 6번: `read`는 줄마다 값 하나를 묶고, 8줄을 넘으면 `eval`에는 글 전체를, 이름 목록에는 비밀 이름만 남긴다.
    pub fn bind_read_text_and_flow(
        &mut self,
        var_names: &[String],
        stdin_texts: &[ScriptText],
        extra_flow: &[FlowItem],
        append_only: bool,
        policy: &Policy,
    ) {
        let max_b = policy.safety.limits.max_value_bytes;
        let max_cmd = policy.safety.limits.max_command_bytes;
        let fb = self
            .cwd
            .as_deref()
            .or(self.last_known_cwd.as_deref())
            .map(str::to_string);

        let mut prim_lines: Vec<&str> = Vec::new();
        let mut all_lines: Vec<&str> = Vec::new();
        for st in stdin_texts {
            for line in st.text.lines() {
                let clean = line.trim_end_matches('\r');
                if !clean.is_empty() {
                    if !st.secret_only {
                        prim_lines.push(clean);
                    }
                    all_lines.push(clean);
                }
            }
        }

        let exact_vals: Vec<ResolvedVal> = if prim_lines.is_empty() {
            vec![ResolvedVal::Dynamic]
        } else if prim_lines.len() <= MAX_VAR_VALUES {
            prim_lines
                .iter()
                .map(|l| {
                    if l.len() <= max_b {
                        probe_to_resolved_val(l)
                    } else {
                        ResolvedVal::Dynamic
                    }
                })
                .collect()
        } else {
            // 8줄을 넘는 본문에서 연속된 동일 단순 줄은 한 번만 남겨 1만 줄 반복의 불필요한 중복 해석을 막는다.
            let mut deduped = String::new();
            let mut prev_simple: Option<&str> = None;
            for &l in &prim_lines {
                let is_simple = !l.contains("<<")
                    && !l.contains('=')
                    && !l.contains("cd")
                    && !l.contains("pushd")
                    && !l.contains("popd");
                if is_simple && prev_simple == Some(l) {
                    continue;
                }
                prev_simple = is_simple.then_some(l);
                if !deduped.is_empty() {
                    deduped.push('\n');
                }
                deduped.push_str(l);
                if deduped.len() > max_cmd {
                    break;
                }
            }
            if deduped.len() <= max_cmd {
                vec![probe_to_resolved_val(&deduped)]
            } else {
                vec![ResolvedVal::Dynamic]
            }
        };

        let mut flow_items: Vec<FlowItem> = extra_flow.to_vec();
        let mut last_checked: Option<&str> = None;
        for &line in &all_lines {
            if all_lines.len() > MAX_VAR_VALUES {
                if flow_items.len() >= MAX_VAR_VALUES {
                    break;
                }
                if last_checked == Some(line) {
                    continue;
                }
                last_checked = Some(line);
            }
            let keep = all_lines.len() <= MAX_VAR_VALUES
                || might_be_secret_token(policy, line, fb.as_deref());
            if keep && line.len() <= max_b {
                let rv = probe_to_resolved_val(line);
                if !matches!(rv, ResolvedVal::Dynamic) {
                    let fi = FlowItem {
                        val: rv,
                        ps_emit: false,
                        file_info: false,
                    };
                    if flow_items.len() < MAX_VAR_VALUES && !flow_items.contains(&fi) {
                        flow_items.push(fi);
                    }
                }
            }
            if var_names.len() > 1 {
                for tok in line.split_whitespace() {
                    let keep_t = all_lines.len() <= MAX_VAR_VALUES
                        || might_be_secret_token(policy, tok, fb.as_deref());
                    if keep_t && tok.len() <= max_b {
                        let rv = probe_to_resolved_val(tok);
                        if !matches!(rv, ResolvedVal::Dynamic) {
                            let fi = FlowItem {
                                val: rv,
                                ps_emit: false,
                                file_info: false,
                            };
                            if flow_items.len() < MAX_VAR_VALUES && !flow_items.contains(&fi) {
                                flow_items.push(fi);
                            }
                        }
                    }
                }
            }
        }

        let ci = self.shell == Shell::ClewSh;
        for vn in var_names {
            self.set_var_with_flow(
                vn,
                ci,
                exact_vals.clone(),
                flow_items.clone(),
                (true, append_only),
                Some(policy),
            );
        }
    }

    pub fn name_cwd_fallback(&self) -> Option<&str> {
        self.cwd.as_deref().or(self.last_known_cwd.as_deref())
    }

    pub fn remember_renamed_secret(&mut self, dest_raw: &str) {
        let clean = dest_raw.trim();
        if !clean.is_empty() {
            let resolved = self.resolve_for_name_check(clean);
            let set = Rc::make_mut(&mut self.renamed_secrets);
            set.insert(clean.to_ascii_lowercase());
            set.insert(resolved.to_ascii_lowercase());
        }
    }

    pub fn merge_renamed_secrets(&mut self, other: &Self) {
        if !other.renamed_secrets.is_empty() {
            let set = Rc::make_mut(&mut self.renamed_secrets);
            set.extend(other.renamed_secrets.iter().cloned());
        }
    }

    pub fn is_renamed_secret(&self, candidate: &str) -> bool {
        if self.renamed_secrets.is_empty() {
            return false;
        }
        let clean = candidate.trim();
        self.renamed_secrets.contains(&clean.to_ascii_lowercase())
            || self
                .renamed_secrets
                .contains(&self.resolve_for_name_check(clean).to_ascii_lowercase())
    }

    fn resolve_for_name_check(&self, raw: &str) -> String {
        let expanded = self.expand_tilde(raw);
        let norm = normalize_lexical_path(&expanded, self.workspace_has_drive);
        if is_absolute_path(&norm) {
            return norm;
        }
        if let Some(base) = self.name_cwd_fallback() {
            join_and_normalize(base, &norm, self.workspace_has_drive)
        } else {
            norm
        }
    }

    pub fn expand_tilde(&self, raw: &str) -> String {
        if raw == "~" {
            if let Some(ref h) = self.home {
                return h.clone();
            }
        } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
            if let Some(ref h) = self.home {
                return format!("{}/{rest}", h.trim_end_matches('/'));
            }
        }
        raw.to_string()
    }

    fn lose_cwd(&mut self) {
        if let Some(prev) = self.cwd.take() {
            self.last_known_cwd = Some(prev);
        }
        self.cwd_lost = true;
    }

    fn append_simple_subdir(&mut self, sub: &str, max_value_bytes: usize) {
        if !self.cwd_lost {
            if let Some(mut cur) = self.cwd.take() {
                if cur.len() + 1 + sub.len() <= max_value_bytes {
                    if !cur.ends_with('/') {
                        cur.push('/');
                    }
                    cur.push_str(sub);
                    self.cwd = Some(cur);
                } else {
                    if !cur.ends_with('/') {
                        cur.push('/');
                    }
                    cur.push_str(sub);
                    self.last_known_cwd = Some(clamp_tail_path(&cur, max_value_bytes));
                    self.cwd_lost = true;
                }
            } else {
                self.cwd_lost = true;
            }
        } else if let Some(mut lk) = self.last_known_cwd.take() {
            if !lk.ends_with('/') {
                lk.push('/');
            }
            lk.push_str(sub);
            self.last_known_cwd = Some(if lk.len() <= max_value_bytes {
                lk
            } else {
                clamp_tail_path(&lk, max_value_bytes)
            });
        }
    }

    pub fn apply_cd_command(
        &mut self,
        verb: &str,
        rest_args: &[Arg],
        shell: Shell,
        max_value_bytes: usize,
    ) -> bool {
        if matches!(verb, "popd" | "pop-location") {
            let (prev_cwd, prev_last, prev_lost) = self
                .dir_stack
                .pop()
                .unwrap_or_else(|| (self.initial_cwd.clone(), self.initial_cwd.clone(), false));
            self.cwd = prev_cwd;
            self.last_known_cwd = prev_last;
            self.cwd_lost = prev_lost;
            return true;
        }
        let is_push = matches!(verb, "pushd" | "push-location");
        if !is_push && !matches!(verb, "cd" | "chdir" | "set-location" | "sl") {
            return false;
        }
        if is_push && self.dir_stack.len() < MAX_DIR_STACK {
            let saved_last = self.cwd.clone().or_else(|| self.last_known_cwd.clone());
            self.dir_stack
                .push((self.cwd.clone(), saved_last, self.cwd_lost));
        }

        let Some(word) = extract_cd_target_word(verb, rest_args) else {
            if shell == Shell::Cmd {
                return true;
            }
            if let Some(ref h) = self.home {
                self.cwd = Some(h.clone());
                self.last_known_cwd = Some(h.clone());
                self.cwd_lost = false;
            } else {
                self.lose_cwd();
            }
            return true;
        };

        if let Some(lit) = word.as_single_lit() {
            if !lit.is_empty()
                && !matches!(lit, "-" | "." | "..")
                && !lit.contains(['/', '\\', ':', '*', '?', '[', '~', DYN_PLACEHOLDER])
            {
                self.append_simple_subdir(lit, max_value_bytes);
                return true;
            }
        }

        if word.has_unquoted_glob() {
            self.lose_cwd();
            return true;
        }
        let expanded = self.expand_word(&word, max_value_bytes, false);
        let Some(raw_dir) = (expanded.len() == 1)
            .then(|| expanded[0].as_static())
            .flatten()
        else {
            self.lose_cwd();
            return true;
        };
        if raw_dir.is_empty() || raw_dir == "-" {
            self.lose_cwd();
            return true;
        }
        let is_tilde = raw_dir == "~" || raw_dir.starts_with("~/") || raw_dir.starts_with("~\\");
        if is_tilde && self.home.is_none() {
            self.lose_cwd();
            return true;
        }
        let with_tilde = if expanded[0].starts_with_unquoted_tilde || shell == Shell::PowerShell {
            self.expand_tilde(&raw_dir)
        } else {
            raw_dir
        };
        let norm = normalize_lexical_path(&with_tilde, self.workspace_has_drive);
        if is_absolute_path(&norm) {
            if norm.len() <= max_value_bytes {
                self.cwd = Some(norm.clone());
                self.last_known_cwd = Some(norm);
                self.cwd_lost = false;
            } else {
                self.cwd = None;
                self.last_known_cwd = Some(clamp_tail_path(&norm, max_value_bytes));
                self.cwd_lost = true;
            }
        } else if !self.cwd_lost {
            if let Some(ref cur) = self.cwd {
                let next = fast_join_dir(cur, &norm, self.workspace_has_drive);
                if next.len() <= max_value_bytes {
                    self.cwd = Some(next.clone());
                    self.last_known_cwd = Some(next);
                } else {
                    self.cwd = None;
                    self.last_known_cwd = Some(clamp_tail_path(&next, max_value_bytes));
                    self.cwd_lost = true;
                }
            } else {
                self.cwd_lost = true;
            }
        } else if let Some(lk) = self.last_known_cwd.take() {
            let next = fast_join_dir(&lk, &norm, self.workspace_has_drive);
            self.last_known_cwd = Some(if next.len() <= max_value_bytes {
                next
            } else {
                clamp_tail_path(&next, max_value_bytes)
            });
        }
        true
    }
}
