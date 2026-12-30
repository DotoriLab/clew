//! 0-토큰 브라우저 DOM 물리 결함 검사 JS 정본 (`clew/core/ui_probe_js.py` 바이트 일치).

pub const UI_PROBE_JS: &str = r#"(() => {
  const defects = [];
  const docOverflow = document.documentElement.scrollWidth - window.innerWidth;
  if (docOverflow > 2) {
    defects.push({ kind: "horizontal_overflow", detail: `scrollWidth exceeds viewport by ${docOverflow}px` });
  }
  const visibleEls = Array.from(document.querySelectorAll("button, a, h1, h2, h3, strong, span, p, li, svg"));
  for (const el of visibleEls) {
    const style = getComputedStyle(el);
    if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") continue;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;
    if (el.tagName === "BUTTON") {
      const text = (el.innerText || "").trim();
      if (text.length > 0 && text.length <= 6 && rect.height > parseFloat(style.fontSize) * 2.4) {
        defects.push({ kind: "wrapped_short_button", text, w: Math.round(rect.width), h: Math.round(rect.height) });
      }
    }
    const fontSize = parseFloat(style.fontSize || "14");
    if ((el.innerText || "").trim().length > 0 && fontSize > 0 && fontSize < 10.5) {
      defects.push({ kind: "tiny_font", tag: el.tagName, fontSize: Number(fontSize.toFixed(1)) });
    }
    if (el.scrollWidth - el.clientWidth > 4 && style.overflowX === "hidden" && style.textOverflow !== "ellipsis") {
      defects.push({ kind: "clipped_text", tag: el.tagName, text: (el.innerText || "").trim().slice(0, 40) });
    }
  }
  return { ok: defects.length === 0, count: defects.length, defects: defects.slice(0, 25) };
})()"#;
