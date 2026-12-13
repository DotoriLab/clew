// clew v1.3.3 · 실타래 도감
(() => {
  "use strict";

  const root = document.documentElement;
  const byId = id => document.getElementById(id);
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const language = byId("lang");
  const primaryNav = byId("primary-nav");
  const images = document.querySelectorAll("img[data-en]");
  const en = () => root.lang === "en";
  const toast = byId("toast");
  let clearToast;

  function setLanguage(lang) {
    root.lang = lang;
    document.title = en() ? "clew v1.3.3 · One thread for three agents | DotoriLab" : "clew v1.3.3 · 실타래 | DotoriLab";
    if (primaryNav) primaryNav.setAttribute("aria-label", en() ? "Primary navigation" : "주요 탐색");
    images.forEach(img => {
      img.dataset.ko ??= img.alt;
      img.alt = img.dataset[lang];
    });
    toast.textContent = "";
  }

  try {
    if (localStorage.getItem("clew-lang") === "en") setLanguage("en");
  } catch { /* 저장소가 막힌 환경에서는 현재 페이지에서만 전환한다. */ }
  language.hidden = false;
  language.addEventListener("click", () => {
    setLanguage(en() ? "ko" : "en");
    layout();
    try { localStorage.setItem("clew-lang", root.lang); } catch { /* 선택 사항 */ }
  });

  const modes = byId("modes");
  modes.hidden = false;
  modes.addEventListener("click", event => {
    const button = event.target.closest("button");
    if (!button) return;
    button.setAttribute("aria-pressed", String(button.getAttribute("aria-pressed") !== "true"));
    const selected = [...modes.querySelectorAll('[aria-pressed="true"]')];
    byId("mode-cmd").textContent = ["clew mode core", ...selected.map(item => "+" + item.textContent)].join(" ");
  });

  async function copyCommand(id) {
    const code = byId(id);
    if (!code?.textContent.trim()) return;
    try {
      await navigator.clipboard.writeText(code.textContent.trim());
      toast.textContent = en() ? "Command copied." : "명령을 복사했습니다.";
    } catch {
      const selection = window.getSelection();
      selection?.selectAllChildren(code);
      toast.textContent = en() ? "Copy the selected command manually." : "선택한 명령을 직접 복사하세요.";
    }
    clearTimeout(clearToast);
    clearToast = setTimeout(() => { toast.textContent = ""; }, 3000);
  }
  document.querySelectorAll("[data-copy]").forEach(button => {
    button.hidden = false;
    button.addEventListener("click", () => copyCommand(button.dataset.copy));
  });

  const strip = document.querySelector(".strip");
  const tabs = [...strip.querySelectorAll("[data-scene]")];
  const frames = document.querySelector(".frames");
  const slides = [...frames.querySelectorAll("figure")];
  const play = byId("play");
  let current = 0;
  let timer = null;

  function show(index) {
    current = (index + slides.length) % slides.length;
    slides.forEach((slide, i) => {
      slide.hidden = i !== current;
      tabs[i].setAttribute("aria-pressed", String(i === current));
    });
  }

  function setPlaying(enabled) {
    clearInterval(timer);
    timer = enabled && !motion.matches && !document.hidden
      ? setInterval(() => show(current + 1), 6000) : null;
    play.querySelector(".start").hidden = timer !== null;
    play.querySelector(".stop").hidden = timer === null;
    frames.setAttribute("aria-live", timer === null ? "polite" : "off");
    play.hidden = motion.matches;
  }

  function select(index) {
    setPlaying(false);
    show(index);
  }

  strip.hidden = false;
  setPlaying(false);
  tabs.forEach((tab, i) => tab.addEventListener("click", () => select(i)));
  strip.addEventListener("keydown", event => {
    const i = tabs.indexOf(event.target);
    if (i < 0 || event.altKey || event.metaKey || event.ctrlKey) return;
    const keys = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 };
    if (!Object.hasOwn(keys, event.key)) return;
    event.preventDefault();
    select(keys[event.key]);
    tabs[current].focus();
  });
  play.addEventListener("click", () => setPlaying(timer === null));
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) setPlaying(false);
  });
  if ("IntersectionObserver" in window) {
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) setPlaying(false);
    });
    observer.observe(frames);
  }

  const plates = [...document.querySelectorAll("main section")];
  document.addEventListener("keydown", event => {
    if (event.defaultPrevented || event.repeat || event.isComposing || event.ctrlKey || event.metaKey ||
        event.altKey || event.shiftKey || event.target.closest("input, textarea, select, button, a, [contenteditable]")) return;
    const key = event.key.toLowerCase();
    if (key === "l") language.click();
    if (key === "c" && !window.getSelection()?.toString()) copyCommand("install-cmd");
    if (key === "j" || key === "k") {
      const active = plates.filter(section => section.getBoundingClientRect().top <= 40).length - 1;
      const index = Math.max(0, Math.min(plates.length - 1, active + (key === "j" ? 1 : -1)));
      plates[index].scrollIntoView();
    }
    if (/^[1-3]$/.test(key)) {
      select(Number(key) - 1);
      strip.scrollIntoView({ block: "nearest" });
    }
  });

  // 금실은 글을 가리지 않도록 본문의 왼쪽 여백에만 그린다.
  const atlas = document.querySelector(".atlas");
  const threadSvg = byId("thread");
  const path = threadSvg.querySelector("path");
  let length = 0;
  let frame = 0;

  function draw() {
    frame = 0;
    const bounds = atlas.getBoundingClientRect();
    const progress = motion.matches ? 1 : Math.max(0, Math.min(1,
      (innerHeight * .75 - bounds.top) / Math.max(1, bounds.height)));
    path.style.strokeDashoffset = String(length * (1 - progress));
  }

  function layout() {
    let y = 0;
    let d = "M10 0";
    for (const plate of atlas.querySelectorAll(".plate")) {
      const next = plate.offsetTop + plate.offsetHeight;
      const span = next - y;
      d += ` C-9 ${y + span / 3} 29 ${next - span / 3} 10 ${next}`;
      y = next;
    }
    const height = Math.max(1, Math.ceil(y));
    threadSvg.setAttribute("height", String(height));
    threadSvg.setAttribute("viewBox", `0 0 20 ${height}`);
    path.setAttribute("d", d);
    length = path.getTotalLength();
    path.style.strokeDasharray = String(length);
    draw();
  }

  addEventListener("scroll", () => {
    if (!frame && !motion.matches) frame = requestAnimationFrame(draw);
  }, { passive: true });
  motion.addEventListener("change", () => {
    setPlaying(false);
    draw();
  });
  if ("ResizeObserver" in window) new ResizeObserver(layout).observe(atlas);
  else addEventListener("resize", layout);
  document.fonts?.ready.then(layout);
  layout();
})();
