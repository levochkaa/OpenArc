((withLinks, maximum) => {
  const skipped = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "SVG", "CANVAS", "IFRAME", "HEAD", "SELECT"]);
  const blocks = new Set(["P", "DIV", "SECTION", "ARTICLE", "MAIN", "HEADER", "FOOTER", "ASIDE", "NAV", "FORM",
    "FIELDSET", "FIGURE", "FIGCAPTION", "BLOCKQUOTE", "PRE", "DL", "DT", "DD", "ADDRESS", "DETAILS", "SUMMARY"]);
  const clean = (text) => (text || "").replace(/\s+/g, " ").trim();
  const hidden = (e) => e.hidden || e.getAttribute("aria-hidden") === "true" ||
    (getComputedStyle(e).display !== "contents" &&
      (e.checkVisibility ? !e.checkVisibility({visibilityProperty: true, opacityProperty: true}) : !e.getClientRects().length));
  const textLength = (e) => clean(e.innerText).length;
  // The page's own content: its main landmark or article when it holds most of the text, else the body.
  const body = document.body || document.documentElement;
  const candidates = [...document.querySelectorAll("main, [role=main], article")].filter((e) => !hidden(e));
  const main = candidates.sort((a, b) => textLength(b) - textLength(a))[0];
  const root = main && textLength(main) > textLength(body) * 0.3 ? main : body;
  const lines = [];
  let line = "";
  let length = 0;
  const flush = () => {
    const text = line.replace(/\s+/g, " ").trim();
    if (text) { lines.push(text); length += text.length + 1; }
    line = "";
  };
  const push = (text) => { line += text; };
  const linkText = (a) => {
    const text = clean(a.innerText) || clean(a.getAttribute("aria-label")) || clean(a.title);
    const href = a.getAttribute("href");
    return withLinks && href && !href.startsWith("javascript:") && text ? `[${text}](${a.href})` : text;
  };
  // A menu is many links and little else: one line names it instead of listing every link.
  const isMenu = (e) => {
    if (!["NAV", "HEADER", "FOOTER", "ASIDE"].includes(e.tagName) && e.getAttribute("role") !== "navigation") {
      return false;
    }
    const links = e.querySelectorAll("a[href]").length;
    const linked = [...e.querySelectorAll("a[href]")].reduce((sum, a) => sum + clean(a.innerText).length, 0);
    return links >= 5 && linked >= textLength(e) * 0.6;
  };
  const table = (t) => {
    flush();
    for (const row of t.rows) {
      const cells = [...row.cells].map((cell) => clean(cell.innerText).replace(/\|/g, "/"));
      if (cells.some(Boolean)) { lines.push("| " + cells.join(" | ") + " |"); length += 4 * cells.length; }
      if (length >= maximum) return;
    }
  };
  const visit = (node) => {
    for (const child of node.childNodes) {
      if (length >= maximum) return;
      if (child.nodeType === 3) { push(child.textContent); continue; }
      if (child.nodeType !== 1 || skipped.has(child.tagName) || hidden(child)) continue;
      const tag = child.tagName;
      if (child !== root && isMenu(child)) {
        flush();
        const name = clean(child.getAttribute("aria-label")) || tag.toLowerCase();
        lines.push(`[${name}: ${child.querySelectorAll("a[href]").length} links hidden]`);
        continue;
      }
      if (/^H[1-6]$/.test(tag)) { flush(); push("#".repeat(Number(tag[1])) + " " + clean(child.innerText)); flush(); continue; }
      if (tag === "TABLE") { table(child); continue; }
      if (tag === "A") { push(" " + linkText(child) + " "); continue; }
      if (tag === "IMG") { const alt = clean(child.alt); if (alt) push(` [image: ${alt}] `); continue; }
      if (tag === "BR") { flush(); continue; }
      if (tag === "LI") { flush(); push("- "); visit(child); flush(); continue; }
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "BUTTON") {
        const label = clean(child.getAttribute("aria-label") || child.placeholder || (tag === "BUTTON" ? child.innerText : ""));
        if (label) push(` [${tag === "BUTTON" ? "button" : "field"}: ${label}] `);
        continue;
      }
      const block = blocks.has(tag) || /^(UL|OL)$/.test(tag);
      if (block) flush();
      visit(child);
      if (block) flush();
    }
  };
  visit(root);
  flush();
  // What part of a longer list the page shows, when it says so: "1–20 of 340".
  const scope = clean(body.innerText).match(/\b\d[\d,.]*\s*[–-]\s*\d[\d,.]*\s+(?:of|из)\s+\d[\d,.]*\b/i);
  const text = lines.join("\n");
  const cut = text.length > maximum ? text.slice(0, maximum) + "\n… the page goes on; `read --full` prints more." : text;
  return (scope ? `scope: the page shows ${scope[0]}\n` : "") + cut;
})
