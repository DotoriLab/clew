// Flat Native Desktop Workbench 컨트롤러 (무카드 · 1px 실선 분할 · 원스크린 제어).
"use strict";

let report = {
  items: [],
  warnings: [],
  token_costs: [],
  pending_count: 0,
  pending_proposals: [],
  active_modes: ["all"],
  available_modes: [
    "core", "ui", "motion", "brand", "hwpx", "office", "ponytail", "egm",
    "qa", "obsidian", "research", "security", "backend", "mobile", "infra", "hw",
  ],
  mode_infos: [],
  pool_skill_count: 0,
};
let counts = null;
let filter = { agent: "All", category: "All", search: "", only_disabled: false };
let currentOrigin = "All";
let visible = null;
let rowMap = new Map();
let loomDirty = true;
let selectedId = null;
let corePanelOpen = false;
let cliBusy = false;
let cliBusyText = "";
let currentView = "cockpit";
let lastFocusEl = null;

const AGENT_COLORS = {
  Claude: "var(--terracotta)",
  Codex: "var(--cobalt)",
  Antigravity: "var(--plum)",
  Shared: "var(--sage)",
};

const itemOf = (id) => report.items.find((item) => item.id === id);

function updatePanelLayout() {
  const open = corePanelOpen || Boolean(selectedId && itemOf(selectedId));
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  // 기본 1240×800 창에서 좌측 테이블이 압착되지 않도록 1520px 미만은 항상 슬라이드 오버레이로 연다.
  const overlay = open && (vw < 1520 || vh < 680);
  document.body.classList.toggle("panel-open", open);
  document.body.classList.toggle("panel-overlay", overlay);
  $("scrim").hidden = !overlay;
  $("view-cockpit").inert = overlay;
  $("view-loom").inert = overlay;
}

function setView(view) {
  currentView = view === "loom" ? "loom" : "cockpit";
  $("view-cockpit").hidden = currentView !== "cockpit";
  $("view-loom").hidden = currentView !== "loom";
  for (const btn of document.querySelectorAll("[data-view]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.view === currentView));
  }
  if (currentView === "loom") {
    if (loomDirty) {
      ClewLoom.render($("loom-stage"), report, loomCallbacks);
      loomDirty = false;
    } else {
      ClewLoom.redraw();
    }
  }
}

function setFilter(change) {
  filter = { ...filter, search: $("search").value, ...change };
  send("SetFilter", filter);
}

function openFilteredList(nextFilter) {
  closePanel();
  setView("cockpit");
  if (currentOrigin !== "All") {
    send("ToggleOrigin", { origin: currentOrigin });
  }
  setFilter({ agent: "All", category: "All", only_disabled: false, ...nextFilter });
}

function openExtras() {
  $("search").value = "";
  setView("cockpit");
  send("OpenExtras");
}

function closePanel() {
  if (!selectedId && !corePanelOpen) return;
  selectedId = null;
  corePanelOpen = false;
  for (const r of $("list").children) r.classList.remove("selected");
  renderRail(null, openExtras, closePanel);
  updatePanelLayout();
  if (lastFocusEl && document.contains(lastFocusEl) && !lastFocusEl.closest("[hidden]")) {
    lastFocusEl.focus();
  }
}

function openCoreArchitecture(triggerEl) {
  if (triggerEl) lastFocusEl = triggerEl;
  selectedId = null;
  corePanelOpen = true;
  renderCoreArchitecture(
    report.items,
    (nextFilter) => openFilteredList(nextFilter),
    () => {},
    closePanel,
  );
  updatePanelLayout();
}

function select(id, triggerEl) {
  if (triggerEl) lastFocusEl = triggerEl;
  corePanelOpen = false;
  selectedId = id && itemOf(id) ? id : null;
  for (const r of $("list").children) r.classList.toggle("selected", r.dataset.id === selectedId);
  renderRail(itemOf(selectedId), openExtras, closePanel);
  updatePanelLayout();
}

function runCliAction(type, fields = {}, statusText = "처리 중...") {
  if (cliBusy) return;
  cliBusy = true;
  cliBusyText = statusText;
  syncBusyControls();
  send(type, fields);
}

function syncBusyControls() {
  $("btn-evolve-auto").disabled = cliBusy;
  $("btn-packs-check").disabled = cliBusy;
  $("btn-mode-all").disabled = cliBusy;
  $("btn-packs-check").textContent = cliBusy && cliBusyText.includes("번들") ? "점검 중..." : "packs check";
  $("btn-evolve-auto").textContent = cliBusy && cliBusyText.includes("신호") ? "분석 중..." : "14일 신호 분석";
  if (cliBusy && cliBusyText) {
    $("mode-summary").textContent = cliBusyText;
  }
  for (const b of document.querySelectorAll(".mode-cell, .evo-btn, .evo-scan-btn")) {
    b.disabled = cliBusy;
  }
}

function handleModeClick(modeName) {
  const active = new Set(report.active_modes || []);
  let arg = modeName;
  if (modeName === "core" || modeName === "all") {
    arg = modeName;
  } else if (active.has("all") || active.has(modeName)) {
    arg = `-${modeName}`;
  } else {
    arg = `+${modeName}`;
  }
  runCliAction("ApplyMode", { mode: arg }, `모드 전환 중 (${arg})...`);
}

function formatTokShort(n) {
  if (!n || n <= 0) return "";
  return n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n);
}

function renderModes() {
  const active = report.active_modes && report.active_modes.length ? report.active_modes : ["all"];
  const activeSet = new Set(active);
  const infos = report.mode_infos && report.mode_infos.length
    ? report.mode_infos
    : (report.available_modes || []).map((name) => ({ name, skill_count: 0, estimated_tokens: 0 }));

  const isAll = activeSet.has("all");
  $("mode-summary").textContent = isAll ? "모드 · 전체" : `모드 · ${active.join("+")}`;
  $("pool-stat").textContent = report.pool_skill_count > 0 ? `공용 풀 ${report.pool_skill_count}개` : "풀 미수집";
  $("btn-mode-all").textContent = isAll ? "core" : "all";
  $("btn-mode-all").title = isAll ? "core 경량 모드로 전환" : "공용 풀 전체 적재";

  $("mode-grid").replaceChildren(
    ...infos.map((info) => {
      const isOn = isAll || activeSet.has(info.name);
      const tokStr = formatTokShort(info.estimated_tokens);
      const suffix = tokStr ? (isOn ? tokStr : `+${tokStr}`) : `${info.skill_count}`;
      const btn = el("button", {
        type: "button",
        class: `mode-cell${isOn ? " on" : ""}`,
        "aria-pressed": String(isOn),
        title: `${info.name} (${info.skill_count}개 스킬 · 약 ${info.estimated_tokens.toLocaleString()} tok)`,
      }, el("b", {}, info.name), el("span", {}, suffix));
      btn.disabled = cliBusy;
      btn.addEventListener("click", () => handleModeClick(info.name));
      return btn;
    }),
  );
}

function renderTokenBreakdown() {
  const costs = report.token_costs || [];
  const totalTok = costs.reduce((s, c) => s + (c.total_tokens || 0), 0);
  const totalSkillTok = costs.reduce((s, c) => s + (c.skill_tokens || 0), 0);
  const activeAgents = costs.filter((c) => (c.total_tokens || 0) > 0).length || 1;
  const avgTok = Math.round(totalTok / activeAgents);
  const maxTok = Math.max(1, ...costs.map((c) => c.total_tokens || 0));

  $("head-tokens").textContent = `1세션 평균 ${avgTok.toLocaleString()} tok/턴`;
  $("head-tokens").title = `3대 에이전트 합계 ${totalTok.toLocaleString()} tok (스킬 ${totalSkillTok.toLocaleString()} tok)`;

  const rows = costs.map((c) => {
    const color = AGENT_COLORS[c.agent] || "var(--ink)";
    const filePct = Math.round(((c.file_tokens || 0) / maxTok) * 100);
    const skillPct = Math.round(((c.skill_tokens || 0) / maxTok) * 100);
    const dot = el("i", { class: "dot-i" });
    dot.style.background = color;
    const fBar = el("div", { class: "stack-file" });
    fBar.style.width = `${filePct}%`;
    fBar.style.background = color;
    const sBar = el("div", { class: "stack-skill" });
    sBar.style.width = `${skillPct}%`;
    sBar.style.background = color;

    return el("div", { class: "bar-row" },
      el("div", { class: "bar-meta" },
        el("b", {}, dot, AGENTS[c.agent] || c.agent),
        el("code", {}, `${c.total_tokens.toLocaleString()} (규칙 ${c.file_tokens.toLocaleString()} + 스킬 ${c.skill_tokens.toLocaleString()})`)),
      el("div", { class: "stack-track" }, fBar, sBar));
  });

  $("tok-breakdown").replaceChildren(
    el("div", { class: "tok-total-line" },
      el("strong", {}, `평균 ${avgTok.toLocaleString()} tok`),
      el("span", {}, `3대 합계 ${totalTok.toLocaleString()} · 스킬 ${totalSkillTok.toLocaleString()}`)),
    el("div", { class: "tok-rows" }, ...rows),
  );
}

function renderEvolutionInbox() {
  const props = report.pending_proposals || [];
  const pendingN = report.pending_count || props.length;
  $("head-evolve-btn").textContent = `진화 ${pendingN}`;
  $("head-evolve-btn").classList.toggle("alert", pendingN > 0);

  const host = $("evo-inbox");
  if (props.length === 0) {
    host.replaceChildren(
      el("div", { class: "evo-empty" },
        el("strong", {}, "대기 중인 제안 없음"),
        el("p", {}, "오른쪽 [14일 신호 분석]으로 최근 로컬 신호에서 새 규칙 후보를 추출할 수 있습니다.")),
    );
    return;
  }

  host.replaceChildren(
    ...props.map((p) => {
      const kindLabel = PROPOSAL_KINDS[p.kind] || p.kind;
      const snoozeNote = p.snoozed_until ? ` · 보류(~${p.snoozed_until.slice(0, 10)})` : "";
      const approveBtn = el("button", { type: "button", class: "btn primary evo-btn" }, "승인");
      const laterBtn = el("button", { type: "button", class: "btn evo-btn" }, "7일 보류");
      const rejectBtn = el("button", { type: "button", class: "btn danger evo-btn" }, "거절");
      approveBtn.disabled = cliBusy;
      laterBtn.disabled = cliBusy;
      rejectBtn.disabled = cliBusy;
      approveBtn.addEventListener("click", () => runCliAction("ApproveProposal", { id: p.id }, "제안 승인 중..."));
      laterBtn.addEventListener("click", () => runCliAction("SnoozeProposal", { id: p.id, days: 7 }, "제안 보류 중..."));
      rejectBtn.addEventListener("click", () => runCliAction("RejectProposal", { id: p.id }, "제안 거절 중..."));

      return el("article", { class: "evo-item" },
        el("div", { class: "evo-head" },
          el("span", { class: "evo-kind" }, kindLabel),
          el("span", { class: "evo-agent" }, p.agent),
          el("span", { class: "evo-date" }, `${(p.created || "").slice(0, 10)}${snoozeNote}`)),
        el("h3", { class: "evo-summary" }, p.summary || p.id),
        renderDiffPreview(p.preview),
        el("div", { class: "evo-actions" }, approveBtn, laterBtn, rejectBtn));
    }),
  );
}

const loomCallbacks = {
  onInspectCore: (triggerEl) => openCoreArchitecture(triggerEl),
  onOpenList: (nextFilter) => openFilteredList(nextFilter),
};

function row(item) {
  const desc = describeItem(item);
  const tokLabel = item.tokens > 0 ? `${item.tokens.toLocaleString()} tok` : ORIGINS[item.origin];
  const pick = el("button", { type: "button", class: "pick" },
    el("span", { class: "title" },
      el("strong", {}, item.name),
      el("small", {}, desc),
      el("span", { class: "meta-inline" }, `${AGENTS[item.agent]} · ${tokLabel}`)),
    el("span", { class: "meta-col" }, AGENTS[item.agent]),
    el("span", { class: "meta-col r" }, tokLabel));
  pick.addEventListener("click", () => select(item.id, pick));

  const state = el("div", { class: item.enabled ? "status on" : "status" },
    el("span", { class: "state-text" }, stateLabel(item.enabled)));
  if (item.toggleable) {
    const toggle = el("button", {
      type: "button", class: "switch", role: "switch",
      "aria-checked": String(item.enabled), "aria-label": `${item.name} ${stateLabel(item.enabled)}`,
    });
    toggle.addEventListener("click", () => {
      send("PreviewToggle", { id: item.id });
    });
    state.append(toggle);
  } else {
    state.append(el("span", { class: "lock", title: lockedReason(item) }, "잠김"));
  }
  const node = el("li", { class: item.id === selectedId ? "selected" : "" }, pick, state);
  node.dataset.id = item.id;
  return node;
}

function rebuildRows() {
  const frag = document.createDocumentFragment();
  rowMap = new Map();
  for (const item of report.items) {
    const node = row(item);
    rowMap.set(item.id, node);
    frag.append(node);
  }
  $("list").replaceChildren(frag);
}

function renderView(view) {
  filter = {
    agent: view.agent, category: view.category,
    search: view.search, only_disabled: view.only_disabled,
  };
  currentOrigin = view.origin || "All";
  $("origin-select").value = currentOrigin;
  $("category-select").value = view.category;
  for (const button of $("agents").children) {
    button.setAttribute("aria-pressed", String(button.dataset.value === view.agent));
  }
  $("only-disabled").checked = view.only_disabled;

  const shown = new Set(view.visible);
  if (selectedId && !shown.has(selectedId)) {
    selectedId = null;
    renderRail(null, openExtras, closePanel);
    updatePanelLayout();
  }
  let shownCount = 0;
  for (const [id, node] of rowMap) {
    const hide = !shown.has(id);
    if (node.hidden !== hide) node.hidden = hide;
    if (!hide) shownCount += 1;
  }
  $("list").scrollTop = 0;
  $("list").classList.toggle("empty", shownCount === 0);
  $("shown").textContent = `${shownCount} / ${counts ? counts.total : report.items.length}`;
}

function renderCounts() {
  const catSel = $("category-select");
  for (const opt of catSel.options) {
    const label = CATEGORIES[opt.value] || opt.value;
    const n = counts.categories[opt.value] ?? 0;
    opt.textContent = opt.value === "All" ? `분류: 전체 (${n})` : `${label} (${n})`;
  }
  const origSel = $("origin-select");
  origSel.options[0].textContent = `출처: 전체`;
  origSel.options[1].textContent = `clew 관리 (${counts.managed})`;
  origSel.options[2].textContent = `사용자 추가 (${counts.user})`;

  $("warning-button").textContent = `경고 ${counts.warnings}`;
  $("warning-button").classList.toggle("alert", counts.warnings > 0);
  const lines = report.warnings.map((w) => el("p", {}, w.message, el("code", {}, w.source_path)));
  $("warnings").replaceChildren(...(lines.length ? lines : [el("p", {}, "경고가 없습니다.")]));
}

const handlers = {
  Report(message) {
    const first = counts === null;
    ({ report, counts } = message);
    if (message.notice || first) {
      cliBusy = false;
      cliBusyText = "";
    }
    loomDirty = true;
    renderCounts();
    renderModes();
    renderTokenBreakdown();
    renderEvolutionInbox();
    if (currentView === "loom") {
      ClewLoom.render($("loom-stage"), report, loomCallbacks);
      loomDirty = false;
    }
    if (first) $("search").value = message.view.search;
    const top = $("list").scrollTop;
    rebuildRows();
    renderView(message.view);
    $("list").scrollTop = top;
    if (selectedId) select(selectedId);
    syncBusyControls();
    if (message.notice) {
      $("confirm").close();
      toast(...message.notice);
    }
  },
  View: (message) => renderView(message.view),
  Preview(message) {
    const item = itemOf(message.id);
    if (item) openConfirm(item, message.preview);
  },
  Applying() {
    setRunning(true);
    cliBusy = true;
    syncBusyControls();
  },
  Cancelled() {},
  Error(message) {
    cliBusy = false;
    cliBusyText = "";
    syncBusyControls();
    $("confirm").close();
    toast(false, message.message);
  },
};

window.clewReceive = (base64) => {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const message = JSON.parse(new TextDecoder().decode(bytes));
  handlers[message.type]?.(message);
};

function readTheme() {
  try {
    return localStorage.getItem("theme-v2") === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

function setTheme(theme) {
  document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem("theme-v2", theme);
  } catch {}
  $("theme-toggle").textContent = theme === "dark" ? "종이" : "밤";
  $("theme-toggle").setAttribute("aria-label", theme === "dark" ? "종이(밝은) 테마로 전환" : "밤(어두운) 테마로 전환");
  if (currentView === "loom") ClewLoom.redraw();
}

for (const [value, label] of Object.entries(CATEGORIES)) {
  const opt = el("option", { value }, label);
  $("category-select").append(opt);
}
for (const [value, label] of Object.entries(AGENTS)) {
  const tab = el("button", { type: "button" }, label);
  tab.dataset.value = value;
  tab.addEventListener("click", () => setFilter({ agent: value }));
  $("agents").append(tab);
}
$("category-select").addEventListener("change", (e) => setFilter({ category: e.target.value }));
$("origin-select").addEventListener("change", (e) => {
  const next = e.target.value;
  if (next === currentOrigin) return;
  if (next === "All" && currentOrigin !== "All") {
    send("ToggleOrigin", { origin: currentOrigin });
  } else if (next !== "All") {
    send("ToggleOrigin", { origin: next });
  }
});
$("theme-toggle").addEventListener("click", () => {
  setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
});
for (const button of document.querySelectorAll("[data-view]")) {
  button.addEventListener("click", () => setView(button.dataset.view));
}

$("brand-home").addEventListener("click", () => setView("cockpit"));
$("search").addEventListener("input", () => {
  if (currentView !== "cockpit") setView("cockpit");
  setFilter({});
});
$("only-disabled").addEventListener("change", (event) => setFilter({ only_disabled: event.target.checked }));
$("refresh").addEventListener("click", () => {
  $("toast").hidden = true;
  send("Scan");
});
$("btn-evolve-auto").addEventListener("click", () => runCliAction("EvolveAuto", {}, "14일 신호 분석 중..."));
$("btn-packs-check").addEventListener("click", () => runCliAction("CheckPacks", {}, "외부 번들 원격 점검 중..."));
$("btn-mode-all").addEventListener("click", () => {
  const isAll = (report.active_modes || []).includes("all");
  handleModeClick(isAll ? "core" : "all");
});
$("head-evolve-btn").addEventListener("click", () => {
  setView("cockpit");
  $("evo-inbox").scrollIntoView({ behavior: "smooth", block: "nearest" });
});
$("warning-button").addEventListener("click", () => {
  const open = $("warnings").hidden;
  $("warnings").hidden = !open;
  $("warning-button").setAttribute("aria-expanded", String(open));
  if (open) $("warnings").focus();
});
$("scrim").addEventListener("click", closePanel);

let resizeRaf = 0;
window.addEventListener("resize", () => {
  if (resizeRaf) return;
  resizeRaf = requestAnimationFrame(() => {
    resizeRaf = 0;
    updatePanelLayout();
  });
});
document.addEventListener("keydown", (event) => {
  if (event.ctrlKey && event.key.toLowerCase() === "k" && !$("confirm").open) {
    event.preventDefault();
    setView("cockpit");
    $("search").focus();
  } else if (event.key === "Escape" && !$("confirm").open) {
    if (selectedId || corePanelOpen) {
      event.preventDefault();
      closePanel();
    } else if (!$("warnings").hidden) {
      event.preventDefault();
      $("warnings").hidden = true;
      $("warning-button").setAttribute("aria-expanded", "false");
    }
  }
});

setTheme(readTheme());
setView("cockpit");
send("Scan");
