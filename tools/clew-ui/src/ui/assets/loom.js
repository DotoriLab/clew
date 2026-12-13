// 방향 1: 따뜻한 종이·잉크 실타래 계층 도면 (순수 HTML/CSS/SVG, WebGL2 없음).
"use strict";

const ClewLoom = (() => {
  // SVG 표준 네임스페이스 URI (외부 네트워크 요청이 아니며 로컬 DOM 생성 전용).
  const SVG_NS = ["http:", "//www.w3.org/2000/svg"].join("");
  const AGENT_META = [
    { key: "Claude", label: "Claude", accent: "var(--terracotta)", file: "CLAUDE.md" },
    { key: "Codex", label: "Codex", accent: "var(--cobalt)", file: "AGENTS.md" },
    { key: "Antigravity", label: "Antigravity", accent: "var(--plum)", file: "GEMINI.md" },
    { key: "Shared", label: "공유 · 외부", accent: "var(--sage)", file: "로컬 팩 · 외부 번들" },
  ];

  let hostEl = null;
  let observer = null;

  function drawThreads() {
    if (!hostEl || hostEl.offsetParent === null) return;
    const svg = hostEl.querySelector("svg.loom-threads");
    const core = hostEl.querySelector(".loom-core");
    const mids = [...hostEl.querySelectorAll(".loom-mid-chip")];
    const cards = [...hostEl.querySelectorAll(".loom-agent")];
    if (!svg || !core || mids.length < 3 || cards.length < 4) return;

    const sr = hostEl.getBoundingClientRect();
    if (sr.width < 10 || sr.height < 10) return;
    svg.setAttribute("viewBox", `0 0 ${sr.width} ${sr.height}`);
    svg.replaceChildren();

    const cx = (r) => r.left - sr.left + r.width / 2;
    const topY = (r) => r.top - sr.top;
    const botY = (r) => r.bottom - sr.top;
    const isDark = document.documentElement.dataset.theme === "dark";

    const mkPath = (d, stroke, width, extra = {}) => {
      const p = document.createElementNS(SVG_NS, "path");
      p.setAttribute("d", d);
      p.setAttribute("fill", "none");
      p.setAttribute("stroke", stroke);
      p.setAttribute("stroke-width", String(width));
      p.setAttribute("stroke-linecap", "round");
      for (const [k, v] of Object.entries(extra)) p.setAttribute(k, String(v));
      return p;
    };

    const mkKnot = (x, y, fill, ring) => {
      const g = document.createElementNS(SVG_NS, "g");
      const outer = document.createElementNS(SVG_NS, "circle");
      outer.setAttribute("cx", String(x));
      outer.setAttribute("cy", String(y));
      outer.setAttribute("r", "4.4");
      outer.setAttribute("fill", fill);
      outer.setAttribute("stroke", ring);
      outer.setAttribute("stroke-width", "1.4");
      const inner = document.createElementNS(SVG_NS, "circle");
      inner.setAttribute("cx", String(x - 1));
      inner.setAttribute("cy", String(y - 1));
      inner.setAttribute("r", "1.5");
      inner.setAttribute("fill", "#FFF7E8");
      inner.setAttribute("opacity", "0.85");
      g.append(outer, inner);
      return g;
    };

    const addYarn = (x1, y1, x2, y2, primary) => {
      const my = (y1 + y2) / 2;
      const d = `M${x1},${y1} C${x1},${my} ${x2},${my} ${x2},${y2}`;
      const dShadow = `M${x1},${y1 + 1.8} C${x1},${my + 1.8} ${x2},${my + 1.8} ${x2},${y2 + 1.8}`;
      const shadowCol = isDark ? "rgba(0,0,0,0.42)" : "rgba(62,42,22,0.16)";
      const baseCol = primary
        ? (isDark ? "#D49B46" : "#D69E49")
        : (isDark ? "#8A7A65" : "#CDBB9E");
      const twistDark = primary
        ? (isDark ? "#9E5632" : "#B45C36")
        : (isDark ? "#5C5145" : "#A68C6B");
      const twistLight = primary
        ? "#FFF1D0"
        : (isDark ? "#D2C4AE" : "#FAF2E2");

      svg.append(
        mkPath(dShadow, shadowCol, primary ? 6.2 : 5.2),
        mkPath(d, baseCol, primary ? 5.0 : 4.2),
        mkPath(d, twistDark, primary ? 3.8 : 3.1, {
          "stroke-dasharray": "5 6",
          "stroke-dashoffset": "2",
          opacity: "0.88",
        }),
        mkPath(d, twistLight, primary ? 2.1 : 1.7, {
          "stroke-dasharray": "3 8",
          "stroke-dashoffset": "6",
          opacity: "0.85",
        }),
        mkKnot(x2, y2, baseCol, twistDark),
      );
    };

    const cr = core.getBoundingClientRect();
    const mr = mids.map((m) => m.getBoundingClientRect());
    const ar = cards.map((c) => c.getBoundingClientRect());

    mr.forEach((m, i) => {
      addYarn(cx(cr), botY(cr), cx(m), topY(m), i === 1);
    });
    [[0, 0], [1, 1], [1, 2], [2, 3]].forEach(([mi, ci]) => {
      addYarn(cx(mr[mi]), botY(mr[mi]), cx(ar[ci]), topY(ar[ci]), false);
    });
  }

  function render(container, report, callbacks) {
    hostEl = container;
    const items = report.items || [];
    const costs = report.token_costs || [];
    const activeModes = report.active_modes && report.active_modes.length ? report.active_modes : ["all"];
    const poolCount = report.pool_skill_count || 0;

    const totalTok = costs.reduce((s, c) => s + (c.total_tokens || 0), 0);
    const maxTok = Math.max(1, ...costs.map((c) => c.total_tokens || 0));
    const costOf = (agent) => costs.find((c) => c.agent === agent) || { file_tokens: 0, skill_tokens: 0, total_tokens: 0 };

    const enabledHooks = items.filter((i) => i.category === "Hook" && i.enabled).length;
    const externalCount = items.filter((i) => i.external && i.enabled).length;
    const enabledSkills = items.filter((i) => i.category === "Skill" && i.enabled).length;

    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "loom-threads");
    svg.setAttribute("aria-hidden", "true");

    // L0 Core Card
    const mascotImg = el("img", { src: "mascot.jpg", alt: "clew 마스코트", width: "56", height: "56" });
    const coreCard = el("button", { type: "button", class: "loom-core" },
      el("div", { class: "loom-mascot-ring" }, mascotImg),
      el("div", { class: "loom-core-info" },
        el("div", { class: "loom-eyebrow" }, "L0 · SINGLE SOURCE OF TRUTH"),
        el("h3", {}, "clew 코어 규칙 · 공용 스킬 풀"),
        el("p", {}, `규칙 1곳 수정 → 3대 에이전트 자동 동기화 · 활성 모드: ${activeModes.join(", ")}`)),
      el("div", { class: "loom-core-meter" },
        el("div", { class: "loom-meter-top" },
          el("strong", {}, `${totalTok.toLocaleString()} tok`),
          el("span", {}, `${activeModes[0]}`)),
        el("div", { class: "loom-meter-sub" },
          poolCount > 0 ? `공용 스킬 풀 ${poolCount}개 · 활성 항목 ${items.filter((i) => i.enabled).length}개` : `활성 항목 ${items.filter((i) => i.enabled).length} / ${items.length}개`)),
    );
    coreCard.addEventListener("click", () => callbacks.onInspectCore(coreCard));

    // L1-L2 Mid Chips
    const mkMid = (dotColor, label, stat, filter) => {
      const dot = el("i");
      dot.style.background = dotColor;
      const btn = el("button", { type: "button", class: "loom-mid-chip" }, dot, label, el("code", {}, stat));
      btn.addEventListener("click", () => callbacks.onOpenList(filter));
      return btn;
    };
    const midRow = el("div", { class: "loom-mid-row" },
      mkMid("var(--sage)", "공용 스킬 풀", poolCount > 0 ? `${poolCount}개 · 활성 ${enabledSkills}` : `스킬 ${enabledSkills}`, { agent: "All", category: "Skill" }),
      mkMid("var(--terracotta)", "보안 · 가드 훅", `${enabledHooks} 활성`, { agent: "All", category: "Hook" }),
      mkMid("var(--cobalt)", "외부 번들 · MCP", `${externalCount} 활성`, { agent: "All", category: "McpServer" }),
    );

    // L3 Agent Cards
    const agentsGrid = el("div", { class: "loom-agents" });
    for (const meta of AGENT_META) {
      const agentItems = items.filter((i) => i.agent === meta.key);
      const c = costOf(meta.key);
      const pct = meta.key === "Shared" ? 14 : Math.max(12, Math.round((c.total_tokens / maxTok) * 100));

      const pills = el("div", { class: "loom-pills" });
      const addPill = (label, cat) => {
        const n = agentItems.filter((i) => i.category === cat && i.enabled).length;
        if (n === 0 && meta.key === "Shared" && cat === "Hook") return;
        pills.append(el("span", { class: "loom-pill" }, label, el("b", {}, String(n))));
      };
      if (meta.key === "Shared") {
        const localPacks = agentItems.filter((i) => i.category === "Skill" && !i.external && i.enabled).length;
        const extBundles = items.filter((i) => i.external && i.enabled).length;
        const extras = agentItems.filter((i) => i.category === "ClewExtra" && i.enabled).length;
        pills.append(
          el("span", { class: "loom-pill" }, "선택 기능", el("b", {}, String(extras))),
          el("span", { class: "loom-pill" }, "로컬 팩", el("b", {}, String(localPacks))),
          el("span", { class: "loom-pill" }, "외부 번들", el("b", {}, String(extBundles))),
        );
      } else {
        addPill("스킬", "Skill");
        if (meta.key !== "Antigravity") addPill("훅", "Hook");
        addPill("MCP", "McpServer");
        if (meta.key === "Antigravity") addPill("플러그인", "Plugin");
      }

      const barFill = el("div");
      barFill.style.width = `${pct}%`;

      const card = el("button", { type: "button", class: "loom-agent" },
        el("div", { class: "loom-agent-top" },
          el("span", { class: "loom-agent-name" }, el("i", { class: "loom-agent-dot" }), meta.label),
          el("span", { class: "loom-agent-tok" }, `${c.total_tokens.toLocaleString()} tok`)),
        el("div", { class: "loom-agent-bar" }, barFill),
        el("div", { class: "loom-agent-sub" },
          meta.key === "Shared"
            ? meta.file
            : `${meta.file} ${c.file_tokens.toLocaleString()} + 스킬 ${c.skill_tokens.toLocaleString()} tok`),
        pills,
      );
      card.style.setProperty("--accent", meta.accent);
      card.addEventListener("click", () => callbacks.onOpenList({ agent: meta.key, category: "All" }));
      agentsGrid.append(card);
    }

    container.replaceChildren(
      svg,
      el("div", { class: "loom-core-wrap" }, coreCard),
      midRow,
      agentsGrid,
    );

    if (!observer && typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(() => requestAnimationFrame(drawThreads));
      observer.observe(container);
    }
    requestAnimationFrame(drawThreads);
  }

  return { render, redraw: drawThreads };
})();
