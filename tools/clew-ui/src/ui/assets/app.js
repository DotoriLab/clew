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
let lastView = null;
let selectedMode = null;
let reviewCache = new Map();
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

function runReadonlyAction(type, fields = {}, statusText = "처리 중...") {
  if (cliBusy) return;
  cliBusy = true;
  cliBusyText = statusText;
  syncBusyControls();
  send(type, fields);
}

function requestMutationPreview(action) {
  if (cliBusy) return;
  send("Preview", { action });
}

function syncBusyControls() {
  $("btn-evolve-auto").disabled = cliBusy;
  $("btn-packs-check").disabled = cliBusy;
  $("btn-mode-all").disabled = cliBusy;
  $("btn-packs-check").textContent = cliBusy && cliBusyText.includes("번들") ? "점검 중..." : "packs check";
  $("btn-evolve-auto").textContent = cliBusy && cliBusyText.includes("분석") ? "AI 분석 중..." : "AI 심화 분석";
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
  requestMutationPreview({ kind: "ApplyMode", mode: arg });
}

function formatTokShort(n) {
  if (!n || n <= 0) return "";
  return n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n);
}

function selectMode(modeName) {
  selectedMode = selectedMode === modeName ? null : modeName;
  if (currentView !== "cockpit") setView("cockpit");
  renderModes();
  if (lastView) renderView(lastView);
}

function renderModeBanner() {
  const banner = $("mode-banner");
  if (!selectedMode) {
    banner.hidden = true;
    return;
  }
  const activeSet = new Set(report.active_modes || []);
  const isAll = activeSet.has("all");
  const isOn = isAll || activeSet.has(selectedMode);
  const info = (report.mode_infos || []).find((m) => m.name === selectedMode);
  const count = info ? info.skill_count : 0;
  const tok = info ? info.estimated_tokens : 0;
  const tokText = tok > 0 ? `약 ${tok.toLocaleString()} tok` : "0 tok";

  const toggleBtn = el("button", {
    type: "button",
    class: `btn${isOn ? "" : " primary"} evo-btn`,
  }, selectedMode === "core"
    ? (isOn && !isAll && activeSet.size === 1 ? "현재 기본 모드" : "core 기본 모드로 복귀")
    : (isOn ? `${selectedMode} 끄기` : `${selectedMode} 켜기 (+${formatTokShort(tok) || count})`));
  toggleBtn.disabled = cliBusy || (selectedMode === "core" && isOn && !isAll && activeSet.size === 1);
  toggleBtn.addEventListener("click", () => handleModeClick(selectedMode));

  const closeBtn = el("button", { type: "button", class: "btn" }, "전체 보기");
  closeBtn.addEventListener("click", () => selectMode(selectedMode));

  banner.replaceChildren(
    el("div", { class: "mode-banner-info" },
      el("strong", {}, `${selectedMode} 모드`),
      el("span", {}, `${count}개 스킬 · ${tokText}`),
      el("span", { class: isOn ? "mode-state-on" : "mode-state-off" }, isOn ? "· 현재 켜짐" : "· 현재 꺼짐 (공용 풀 대기)")),
    el("div", { class: "mode-banner-actions" }, toggleBtn, closeBtn),
  );
  banner.hidden = false;
}

function renderModes() {
  const active = report.active_modes && report.active_modes.length ? report.active_modes : ["all"];
  const activeSet = new Set(active);
  const infos = report.mode_infos && report.mode_infos.length
    ? report.mode_infos
    : (report.available_modes || []).map((name) => ({ name, skill_count: 0, estimated_tokens: 0, skills: [] }));

  const isAll = activeSet.has("all");
  $("mode-summary").textContent = isAll ? "모드 · 전체" : `모드 · ${active.join("+")}`;
  $("pool-stat").textContent = report.pool_skill_count > 0 ? `공용 풀 ${report.pool_skill_count}개` : "풀 미수집";
  $("btn-mode-all").textContent = isAll ? "core" : "all";
  $("btn-mode-all").title = isAll ? "core 경량 모드로 전환" : "공용 풀 전체 적재";

  $("mode-grid").replaceChildren(
    ...infos.map((info) => {
      const isOn = isAll || activeSet.has(info.name);
      const isBrowsing = selectedMode === info.name;
      const tokStr = formatTokShort(info.estimated_tokens);
      const suffix = tokStr ? (isOn ? tokStr : `+${tokStr}`) : `${info.skill_count}`;
      const cls = `mode-cell${isOn ? " on" : ""}${isBrowsing ? " browsing" : ""}`;
      const btn = el("button", {
        type: "button",
        class: cls,
        "aria-pressed": String(isBrowsing),
        title: `${info.name} (${info.skill_count}개 스킬 · 약 ${info.estimated_tokens.toLocaleString()} tok) — 클릭하여 목록 보기`,
      }, el("b", {}, info.name), el("span", {}, suffix));
      btn.disabled = cliBusy;
      btn.addEventListener("click", () => selectMode(info.name));
      return btn;
    }),
  );
  renderModeBanner();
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
      el("strong", {}, `${avgTok.toLocaleString()} tok`, el("small", {}, "/턴 · 1세션 평균")),
      el("span", {}, `3대 합계 ${totalTok.toLocaleString()} tok · 스킬 ${totalSkillTok.toLocaleString()} tok`)),
    el("div", { class: "tok-rows" }, ...rows),
  );
}

const VERDICT_META = {
  approve: { label: "승인 권장", cls: "v-approve" },
  compress: { label: "압축 후 승인 권장", cls: "v-compress" },
  reject: { label: "거절 권장", cls: "v-reject" },
};

function renderReviewBox(p, rev) {
  const meta = VERDICT_META[rev.verdict] || VERDICT_META.reject;
  const tokNote = rev.compressed_text && rev.compressed_tokens > 0
    ? `${rev.token_cost} → ${rev.compressed_tokens} tok`
    : `${rev.token_cost} tok`;

  const applyBtns = [];
  if (rev.compressed_text) {
    const compBtn = el("button", {
      type: "button",
      class: `btn${rev.verdict === "compress" ? " primary" : ""} evo-btn`,
    }, `판정 적용: 압축본 승인 (~${rev.compressed_tokens} tok)`);
    compBtn.disabled = cliBusy;
    compBtn.addEventListener("click", () => requestMutationPreview({
      kind: "ApplyCompressedProposal",
      id: p.id,
      text: rev.compressed_text,
    }));
    applyBtns.push(compBtn);
  }
  if (rev.verdict === "approve") {
    const okBtn = el("button", { type: "button", class: "btn primary evo-btn" }, "판정 적용: 원문 승인");
    okBtn.disabled = cliBusy;
    okBtn.addEventListener("click", () => requestMutationPreview({ kind: "ApproveProposal", id: p.id }));
    applyBtns.push(okBtn);
  } else if (rev.verdict === "reject") {
    const rejBtn = el("button", { type: "button", class: "btn danger evo-btn" }, "판정 적용: 거절");
    rejBtn.disabled = cliBusy;
    rejBtn.addEventListener("click", () => requestMutationPreview({ kind: "RejectProposal", id: p.id }));
    applyBtns.push(rejBtn);
  }

  const children = [
    el("div", { class: "evo-rev-head" },
      el("strong", { class: meta.cls }, `제3자 AI 판정 · ${meta.label}`),
      el("span", {}, `${rev.backend || "AI"} · ${tokNote}`)),
  ];
  if (rev.overlap) children.push(el("p", {}, el("b", {}, "중복: "), rev.overlap));
  if (rev.risk) children.push(el("p", {}, el("b", {}, "부작용: "), rev.risk));
  if (rev.reason) children.push(el("p", {}, el("b", {}, "권고: "), rev.reason));
  if (rev.compressed_text) {
    children.push(el("code", { class: "evo-rev-comp" }, rev.compressed_text));
  }
  if (applyBtns.length > 0) {
    children.push(el("div", { class: "evo-actions" }, ...applyBtns));
  }
  return el("div", { class: "evo-review" }, ...children);
}

function buildProposalCard(p, isSnoozed) {
  const kindLabel = PROPOSAL_KINDS[p.kind] || p.kind;
  const snoozeNote = p.snoozed_until ? ` · 보류(~${p.snoozed_until.slice(0, 10)})` : "";
  const approveBtn = el("button", { type: "button", class: "btn primary evo-btn" }, "승인");
  const laterBtn = el("button", { type: "button", class: "btn evo-btn" }, isSnoozed ? "7일 연장" : "7일 보류");
  const rejectBtn = el("button", { type: "button", class: "btn danger evo-btn" }, "거절");
  const reviewBtn = el("button", { type: "button", class: "btn evo-btn" }, reviewCache.has(p.id) ? "재리뷰" : "AI 리뷰");
  approveBtn.disabled = cliBusy;
  laterBtn.disabled = cliBusy;
  rejectBtn.disabled = cliBusy;
  reviewBtn.disabled = cliBusy;
  approveBtn.addEventListener("click", () => requestMutationPreview({ kind: "ApproveProposal", id: p.id }));
  laterBtn.addEventListener("click", () => requestMutationPreview({ kind: "SnoozeProposal", id: p.id, days: 7 }));
  rejectBtn.addEventListener("click", () => requestMutationPreview({ kind: "RejectProposal", id: p.id }));
  reviewBtn.addEventListener("click", () => requestMutationPreview({ kind: "ReviewProposal", id: p.id }));

  const rev = reviewCache.get(p.id);
  const parts = [
    el("div", { class: "evo-head" },
      el("span", { class: "evo-kind" }, kindLabel),
      el("span", { class: "evo-agent" }, p.agent),
      el("span", { class: "evo-date" }, `${(p.created || "").slice(0, 10)}${snoozeNote}`)),
    el("h3", { class: "evo-summary" }, p.summary || p.id),
    renderDiffPreview(p.preview),
    el("div", { class: "evo-actions" }, approveBtn, laterBtn, rejectBtn, reviewBtn),
  ];
  if (rev) parts.push(renderReviewBox(p, rev));
  return el("article", { class: `evo-item${isSnoozed ? " snoozed" : ""}` }, ...parts);
}

function renderEvolutionInbox() {
  const props = report.pending_proposals || [];
  const today = new Date().toISOString().slice(0, 10);
  const activeProps = props.filter((p) => !p.snoozed_until || p.snoozed_until.slice(0, 10) <= today);
  const snoozedProps = props.filter((p) => p.snoozed_until && p.snoozed_until.slice(0, 10) > today);

  $("head-evolve-btn").textContent = `진화 ${activeProps.length}`;
  $("head-evolve-btn").classList.toggle("alert", activeProps.length > 0);

  const host = $("evo-inbox");
  const children = [];
  if (activeProps.length === 0) {
    children.push(
      el("div", { class: "evo-empty" },
        el("strong", {}, snoozedProps.length > 0 ? "처리할 대기 제안 없음" : "대기 중인 제안 없음"),
        el("p", {}, snoozedProps.length > 0
          ? `보류 중인 제안 ${snoozedProps.length}건이 아래에 접혀 있습니다.`
          : "오른쪽 [AI 심화 분석]으로 최근 14일 신호와 현재 규칙을 에이전트가 교차 분석해 중복 없는 개선 후보를 추출합니다.")),
    );
  } else {
    children.push(...activeProps.map((p) => buildProposalCard(p, false)));
  }

  if (snoozedProps.length > 0) {
    children.push(
      el("details", { class: "evo-snoozed" },
        el("summary", {}, `보류 중인 제안 ${snoozedProps.length}건 보기`),
        ...snoozedProps.map((p) => buildProposalCard(p, true))),
    );
  }
  host.replaceChildren(...children);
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
  lastView = view;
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

  let shown = new Set(view.visible);
  if (selectedMode) {
    const info = (report.mode_infos || []).find((m) => m.name === selectedMode);
    const skillSet = new Set(info ? info.skills || [] : []);
    const q = ($("search").value || "").trim().toLowerCase();
    shown = new Set(
      report.items
        .filter((it) => it.category === "Skill" && skillSet.has(it.name)
          && (view.agent === "All" || it.agent === view.agent || it.agent === "Shared")
          && (!q || it.name.toLowerCase().includes(q) || (it.summary || "").toLowerCase().includes(q)))
        .map((it) => it.id),
    );
  }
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
  $("shown").textContent = selectedMode
    ? `${selectedMode}: ${shownCount}개`
    : `${shownCount} / ${counts ? counts.total : report.items.length}`;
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
      const [ok, text] = message.notice;
      const upgradeAct = ok && typeof text === "string" && text.includes("업데이트 ") && text.includes("개 (")
        ? { label: "업데이트 미리보기", onClick: () => requestMutationPreview({ kind: "UpgradePacks" }) }
        : null;
      toast(ok, text, upgradeAct);
    }
  },
  View: (message) => renderView(message.view),
  Preview(message) {
    openConfirm(message);
  },
  Applying() {
    setRunning(true);
    cliBusy = true;
    syncBusyControls();
  },
  ReviewResult(message) {
    $("confirm").close();
    setRunning(false);
    cliBusy = false;
    cliBusyText = "";
    syncBusyControls();
    if (message.ok && message.review && message.review.id) {
      reviewCache.set(message.review.id, message.review);
      renderEvolutionInbox();
    } else {
      toast(false, message.error || "AI 리뷰 실패");
    }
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
$("btn-evolve-auto").addEventListener("click", () => requestMutationPreview({ kind: "EvolveAuto" }));
$("btn-packs-check").addEventListener("click", () => runReadonlyAction("CheckPacks", {}, "외부 번들 원격 점검 중..."));
$("btn-mode-all").addEventListener("click", () => {
  const isAll = (report.active_modes || []).includes("all");
  handleModeClick(isAll ? "core" : "all");
});
$("head-evolve-btn").addEventListener("click", () => {
  const wasCockpit = currentView === "cockpit";
  setView("cockpit");
  const sec = document.querySelector(".evo-section");
  if (sec) {
    sec.classList.remove("flash");
    void sec.offsetWidth;
    sec.classList.add("flash");
    sec.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }
  const pendingN = report.pending_count || (report.pending_proposals || []).length;
  if (wasCockpit && pendingN === 0) {
    requestMutationPreview({ kind: "EvolveAuto" });
  }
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
