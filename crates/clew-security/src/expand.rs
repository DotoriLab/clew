//! 변수 대입 지도(8개 · 4,096바이트 한도, 이름 수 무제한), 이름 흐름(`FlowItem`) 및 단어 확장.
//! `cd` · `pushd` · `popd` 및 `pwd`/`mktemp` 해석은 `expand_cd.rs`, 변수 꾸밈은 `expand_mod.rs`가 맡는다.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use clew_contracts::{Policy, Shell};

use crate::expand_cd::resolved_val_might_be_secret;
pub(crate) use crate::expand_cd::strip_colon_prefix_from_word;
use crate::expand_mod::normalize_var_name;
pub(crate) use crate::expand_word::{append_lit_piece, push_dyn_piece};
use crate::path_norm::{has_windows_drive, normalize_lexical_path};
use crate::Context;

pub(crate) const MAX_VAR_VALUES: usize = 8;
pub(crate) const DYN_PLACEHOLDER: char = '\x01';

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResolvedVal {
    Static(String),
    Pieces(Vec<ExpandedPiece>),
    Dynamic,
}

/// 비밀 이름 흐름("이름이 흐르는 길")에서 전달되는 항목 1개.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowItem {
    pub val: ResolvedVal,
    pub ps_emit: bool,
    pub file_info: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VarSlot {
    pub values: Vec<ResolvedVal>,
    pub overflowed: bool,
    pub flow_items: Vec<FlowItem>,
    pub flow_has_dynamic: bool,
    pub concat_steps: u8,
    pub values_from_glob: bool,
    pub values_transformed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpandedWord {
    pub pieces: Vec<ExpandedPiece>,
    pub has_unquoted_glob: bool,
    pub starts_with_unquoted_tilde: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExpandedPiece {
    Lit(String),
    Dynamic,
}

impl ExpandedWord {
    pub fn as_static(&self) -> Option<String> {
        let mut out = String::new();
        for p in &self.pieces {
            match p {
                ExpandedPiece::Lit(s) => out.push_str(s),
                ExpandedPiece::Dynamic => return None,
            }
        }
        Some(out)
    }

    pub fn has_dynamic(&self) -> bool {
        self.pieces
            .iter()
            .any(|p| matches!(p, ExpandedPiece::Dynamic))
    }

    pub fn to_secret_probe_string(&self) -> Option<String> {
        let has_lit = self
            .pieces
            .iter()
            .any(|p| matches!(p, ExpandedPiece::Lit(s) if !s.is_empty()));
        if !has_lit {
            return None;
        }
        let mut out = String::new();
        for p in &self.pieces {
            match p {
                ExpandedPiece::Lit(s) => out.push_str(s),
                ExpandedPiece::Dynamic => out.push(DYN_PLACEHOLDER),
            }
        }
        Some(out)
    }

    pub fn into_resolved_val(self, max_value_bytes: usize) -> ResolvedVal {
        if let Some(s) = self.as_static() {
            return if s.len() <= max_value_bytes {
                ResolvedVal::Static(s)
            } else {
                ResolvedVal::Dynamic
            };
        }
        if self
            .pieces
            .iter()
            .any(|p| matches!(p, ExpandedPiece::Lit(s) if !s.is_empty()))
        {
            let lit_len: usize = self
                .pieces
                .iter()
                .map(|p| match p {
                    ExpandedPiece::Lit(s) => s.len(),
                    ExpandedPiece::Dynamic => 1,
                })
                .sum();
            if lit_len <= max_value_bytes {
                return ResolvedVal::Pieces(self.pieces);
            }
        }
        ResolvedVal::Dynamic
    }
}

pub(crate) type DirStackEntry = (Option<String>, Option<String>, bool);

#[derive(Debug, Clone)]
pub(crate) struct ExpandState {
    pub shell: Shell,
    pub cwd: Option<String>,
    pub last_known_cwd: Option<String>,
    pub initial_cwd: Option<String>,
    pub cwd_lost: bool,
    pub workspace: Option<String>,
    pub home: Option<String>,
    pub temp: Option<String>,
    pub workspace_has_drive: bool,
    pub dir_stack: Vec<DirStackEntry>,
    pub(crate) exact_vars: Rc<BTreeMap<String, Rc<VarSlot>>>,
    pub(crate) ci_vars: Rc<BTreeMap<String, Rc<VarSlot>>>,
    pub renamed_secrets: Rc<BTreeSet<String>>,
    pub(crate) active_pipe_flow: Vec<FlowItem>,
}

impl ExpandState {
    pub fn from_context(ctx: &Context<'_>) -> Self {
        let workspace_raw = ctx.workspace.or(ctx.cwd);
        let ws_has_drive = match workspace_raw {
            Some(ws) => has_windows_drive(ws) || ctx.shell == Shell::ClewSh,
            None => {
                ctx.shell == Shell::ClewSh
                    || ctx.home.is_some_and(has_windows_drive)
                    || ctx.temp.is_some_and(has_windows_drive)
            }
        };
        let cwd = ctx.cwd.map(|p| normalize_lexical_path(p, ws_has_drive));
        let workspace = workspace_raw.map(|p| normalize_lexical_path(p, ws_has_drive));
        let home = ctx.home.map(|p| normalize_lexical_path(p, ws_has_drive));
        let temp = ctx.temp.map(|p| normalize_lexical_path(p, ws_has_drive));
        Self {
            shell: ctx.shell,
            initial_cwd: cwd.clone(),
            last_known_cwd: cwd.clone(),
            cwd,
            cwd_lost: false,
            workspace,
            home,
            temp,
            workspace_has_drive: ws_has_drive,
            dir_stack: Vec::new(),
            exact_vars: Rc::new(BTreeMap::new()),
            ci_vars: Rc::new(BTreeMap::new()),
            renamed_secrets: Rc::new(BTreeSet::new()),
            active_pipe_flow: Vec::new(),
        }
    }

    pub(crate) fn get_exact_var_mut(&mut self, key: &str) -> Option<&mut VarSlot> {
        Rc::make_mut(&mut self.exact_vars)
            .get_mut(key)
            .map(Rc::make_mut)
    }

    pub(crate) fn get_ci_var_mut(&mut self, low_key: &str) -> Option<&mut VarSlot> {
        Rc::make_mut(&mut self.ci_vars)
            .get_mut(low_key)
            .map(Rc::make_mut)
    }

    pub fn set_var_single_static(
        &mut self,
        name: &str,
        case_insensitive: bool,
        val: &str,
        append_only: bool,
        policy: Option<&Policy>,
    ) {
        let norm_name = normalize_var_name(name, case_insensitive);
        let is_ps = self.shell == Shell::PowerShell;
        if !case_insensitive && !append_only {
            if let Some(cur_rc) = self.exact_vars.get(norm_name) {
                if !cur_rc.overflowed && !cur_rc.flow_has_dynamic {
                    if let [ResolvedVal::Static(ref cur)] = cur_rc.values.as_slice() {
                        if cur == val {
                            return;
                        }
                    }
                    let existing = self.get_exact_var_mut(norm_name).unwrap();
                    let rv = ResolvedVal::Static(val.to_string());
                    existing.values.clear();
                    existing.values.push(rv.clone());
                    existing.flow_items.clear();
                    existing.flow_items.push(FlowItem {
                        val: rv,
                        ps_emit: is_ps,
                        file_info: false,
                    });
                    existing.concat_steps = 0;
                    existing.values_from_glob = false;
                    existing.values_transformed = false;
                    return;
                }
            }
        }
        let rv = ResolvedVal::Static(val.to_string());
        self.set_var_with_flow(
            norm_name,
            case_insensitive,
            vec![rv.clone()],
            vec![FlowItem {
                val: rv,
                ps_emit: is_ps,
                file_info: false,
            }],
            (false, append_only),
            policy,
        );
    }

    pub fn set_var(
        &mut self,
        name: &str,
        case_insensitive: bool,
        new_vals: Vec<ResolvedVal>,
        append_only: bool,
        policy: Option<&Policy>,
    ) {
        let is_ps = self.shell == Shell::PowerShell;
        let has_dyn = new_vals.iter().any(|v| matches!(v, ResolvedVal::Dynamic));
        let flow: Vec<FlowItem> = new_vals
            .iter()
            .filter(|v| !matches!(v, ResolvedVal::Dynamic))
            .map(|v| FlowItem {
                val: v.clone(),
                ps_emit: is_ps,
                file_info: false,
            })
            .collect();
        self.set_var_with_flow(
            name,
            case_insensitive,
            new_vals,
            flow,
            (has_dyn, append_only),
            policy,
        );
    }

    pub fn set_var_with_flow(
        &mut self,
        name: &str,
        case_insensitive: bool,
        new_vals: Vec<ResolvedVal>,
        new_flow: Vec<FlowItem>,
        flags: (bool, bool),
        policy: Option<&Policy>,
    ) {
        let (flow_has_dyn, append_only) = flags;
        let norm = normalize_var_name(name, case_insensitive);
        if self.shell == Shell::PowerShell && norm.eq_ignore_ascii_case("null") {
            return;
        }
        let fb_owned = policy
            .and_then(|_| self.cwd.as_deref().or(self.last_known_cwd.as_deref()))
            .map(str::to_string);
        let slot: &mut VarSlot = if case_insensitive {
            Rc::make_mut(
                Rc::make_mut(&mut self.ci_vars)
                    .entry(norm.to_ascii_lowercase())
                    .or_default(),
            )
        } else {
            let map = Rc::make_mut(&mut self.exact_vars);
            if map.contains_key(norm) {
                Rc::make_mut(map.get_mut(norm).unwrap())
            } else {
                Rc::make_mut(map.entry(norm.to_string()).or_default())
            }
        };

        if !append_only {
            if !slot.overflowed
                && slot.values == new_vals
                && slot.flow_items == new_flow
                && slot.flow_has_dynamic == flow_has_dyn
            {
                return;
            }
            slot.values.clear();
            slot.overflowed = false;
            slot.flow_items.clear();
            slot.flow_has_dynamic = flow_has_dyn;
            slot.concat_steps = 0;
            slot.values_from_glob = false;
            slot.values_transformed = false;
        } else {
            slot.flow_has_dynamic |= flow_has_dyn;
        }

        for val in new_vals {
            if slot.values.contains(&val) {
                continue;
            }
            if !slot.overflowed && slot.values.len() < MAX_VAR_VALUES {
                slot.values.push(val);
            } else {
                slot.overflowed = true;
                if let Some(pol) = policy {
                    let fb = fb_owned.as_deref();
                    slot.values
                        .retain(|v| resolved_val_might_be_secret(pol, v, fb));
                    if slot.values.len() < MAX_VAR_VALUES
                        && resolved_val_might_be_secret(pol, &val, fb)
                        && !slot.values.contains(&val)
                    {
                        slot.values.push(val);
                    }
                }
            }
        }

        for fi in new_flow {
            if matches!(fi.val, ResolvedVal::Dynamic) || slot.flow_items.contains(&fi) {
                continue;
            }
            if slot.flow_items.len() < MAX_VAR_VALUES {
                slot.flow_items.push(fi);
            } else if let Some(pol) = policy {
                let fb = fb_owned.as_deref();
                slot.flow_items
                    .retain(|cur| resolved_val_might_be_secret(pol, &cur.val, fb));
                if slot.flow_items.len() < MAX_VAR_VALUES
                    && resolved_val_might_be_secret(pol, &fi.val, fb)
                    && !slot.flow_items.contains(&fi)
                {
                    slot.flow_items.push(fi);
                }
            }
        }
    }

    pub fn lookup_var(&self, name: &str, case_insensitive: bool) -> Option<VarSlot> {
        let norm = normalize_var_name(name, case_insensitive);
        if self.shell == Shell::PowerShell && norm.eq_ignore_ascii_case("null") {
            return Some(VarSlot {
                values: vec![ResolvedVal::Static(String::new())],
                ..VarSlot::default()
            });
        }
        if case_insensitive {
            if !self.ci_vars.is_empty() {
                let low = norm.to_ascii_lowercase();
                if let Some(slot) = self.ci_vars.get(&low) {
                    return Some((**slot).clone());
                }
            }
            for (k, v) in self.exact_vars.iter() {
                if k.eq_ignore_ascii_case(norm) {
                    return Some((**v).clone());
                }
            }
        } else if !self.exact_vars.is_empty() {
            if let Some(slot) = self.exact_vars.get(norm) {
                return Some((**slot).clone());
            }
        }
        self.lookup_builtin_env(norm, case_insensitive)
    }

    fn lookup_builtin_env(&self, name: &str, case_insensitive: bool) -> Option<VarSlot> {
        if name.len() > 11 {
            return None;
        }
        let eq = |target: &str| {
            if case_insensitive {
                name.eq_ignore_ascii_case(target)
            } else {
                name == target
            }
        };
        let val = if eq("HOME") || eq("USERPROFILE") {
            self.home.clone()?
        } else if eq("TEMP") || eq("TMP") || eq("TMPDIR") {
            self.temp.clone()?
        } else if eq("PWD") {
            if self.cwd_lost {
                return Some(VarSlot {
                    values: vec![ResolvedVal::Dynamic],
                    flow_has_dynamic: true,
                    ..VarSlot::default()
                });
            }
            self.cwd.clone()?
        } else {
            return None;
        };
        let rv = ResolvedVal::Static(val);
        Some(VarSlot {
            values: vec![rv.clone()],
            flow_items: vec![FlowItem {
                val: rv,
                ps_emit: false,
                file_info: false,
            }],
            ..VarSlot::default()
        })
    }
}
