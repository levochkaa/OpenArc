// OpenArcPageTools.js
// Page tools on the Mac, on every engine: Reader, the page summary card, the video viewer, highlights and dark
// mode for sites. The app evaluates this file before each call, so it installs itself once per document; the
// app reads state back by polling `__openArcMacTools.poll()`, as zapping does. Reader runs after Readability.js.
(function () {
  "use strict";
  if (window.__openArcMacTools && window.__openArcMacTools.version === 1) return;
  const tools = (window.__openArcMacTools = { version: 1 });
  const state = { summaryRequested: false, readerClosed: false, videoClosed: false, settings: null };

  const element = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = text;
    return node;
  };
  const host = (id) => {
    let root = document.getElementById(id);
    if (root) return root.shadowRoot;
    root = document.createElement("openarc-tools");
    root.id = id;
    root.style.cssText = "all: initial; position: fixed; inset: 0; z-index: 2147483647;";
    (document.body || document.documentElement).appendChild(root);
    return root.attachShadow({ mode: "open" });
  };
  /// Styles through CSSOM, which a page's Content Security Policy leaves alone, unlike a <style> element.
  const adopt = (root, css) => {
    try {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(css);
      root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
      return sheet;
    } catch (e) {
      const style = document.createElement("style");
      style.textContent = css;
      (root.head || root.documentElement || root).appendChild(style);
      return style;
    }
  };
  const unadopt = (root, sheet) => {
    if (!sheet) return;
    if (sheet instanceof Node) sheet.remove();
    else root.adoptedStyleSheets = root.adoptedStyleSheets.filter((item) => item !== sheet);
  };
  const remove = (id) => {
    const root = document.getElementById(id);
    if (root) root.remove();
  };

  // MARK: Reader

  const themes = {
    light: { bg: "#ffffff", text: "#1d1d1f", muted: "#86868b", link: "#0066cc", card: "#f2f2f4" },
    sepia: { bg: "#f8f1e3", text: "#4f321c", muted: "#9a7f63", link: "#a0522d", card: "#efe4cf" },
    gray: { bg: "#4a4a4d", text: "#ececee", muted: "#b0b0b5", link: "#8ac4ff", card: "#58585c" },
    dark: { bg: "#121212", text: "#e3e3e6", muted: "#8e8e93", link: "#5ea8ff", card: "#1f1f22" },
  };
  const fonts = {
    "San Francisco": "-apple-system, system-ui, sans-serif",
    "New York": "ui-serif, 'New York', Georgia, serif",
    Athelas: "Athelas, Georgia, serif",
    Charter: "Charter, Georgia, serif",
    Georgia: "Georgia, serif",
    Iowan: "'Iowan Old Style', Georgia, serif",
    Palatino: "Palatino, 'Palatino Linotype', serif",
    Seravek: "Seravek, -apple-system, sans-serif",
    "Times New Roman": "'Times New Roman', Times, serif",
  };

  const readerCSS = (s) => {
    const theme = themes[s.theme] || themes.light;
    return `
    :host { all: initial; }
    .oa-page { position: fixed; inset: 0; overflow-y: auto; background: ${theme.bg}; color: ${theme.text};
      font-family: ${fonts[s.font] || fonts["San Francisco"]}; font-size: ${s.size}px; line-height: 1.6;
      -webkit-font-smoothing: antialiased; animation: in 0.18s ease-out; }
    @keyframes in { from { opacity: 0; transform: translateY(6px); } to { opacity: 1; transform: none; } }
    .oa-column { max-width: 680px; margin: 0 auto; padding: 72px 32px 96px; }
    .oa-site { font: 600 12px/1.3 -apple-system, system-ui, sans-serif; letter-spacing: 0.04em;
      text-transform: uppercase; color: ${theme.muted}; margin: 0 0 14px; }
    h1.title { font-size: 1.85em; line-height: 1.18; margin: 0 0 14px; font-weight: 700; }
    .oa-byline { color: ${theme.muted}; font-size: 0.8em; margin: 0 0 28px; }
    .oa-summary { background: ${theme.card}; border-radius: 14px; padding: 16px 18px; margin: 0 0 32px;
      font-family: -apple-system, system-ui, sans-serif; font-size: 15px; line-height: 1.5; }
    .oa-summary button { all: unset; cursor: pointer; display: flex; align-items: center; gap: 8px;
      font-weight: 600; color: ${theme.text}; }
    .oa-summary .oa-label { font-weight: 600; display: flex; align-items: center; gap: 8px; margin-bottom: 8px; }
    .oa-summary .oa-text { white-space: pre-wrap; }
    .oa-summary .oa-error { color: ${theme.muted}; }
    .oa-shimmer { height: 10px; border-radius: 5px; margin: 8px 0; background: linear-gradient(90deg,
      ${theme.muted}33, ${theme.muted}66, ${theme.muted}33); background-size: 200% 100%;
      animation: shimmer 1.2s linear infinite; }
    @keyframes shimmer { from { background-position: 200% 0; } to { background-position: -200% 0; } }
    .oa-content p, .oa-content ul, .oa-content ol, .oa-content blockquote, .oa-content pre, .oa-content table, .oa-content figure {
      margin: 0 0 1.1em; }
    .oa-content h1, .oa-content h2, .oa-content h3, .oa-content h4 { line-height: 1.25; margin: 1.6em 0 0.6em; }
    .oa-content a { color: ${theme.link}; text-decoration: none; }
    .oa-content a:hover { text-decoration: underline; }
    .oa-content img, .oa-content video, .oa-content svg, .oa-content picture { max-width: 100%; height: auto;
      border-radius: 10px; }
    .oa-content figure { margin-left: 0; margin-right: 0; }
    .oa-content figcaption { color: ${theme.muted}; font-size: 0.8em; margin-top: 6px; }
    .oa-content blockquote { border-left: 3px solid ${theme.muted}66; margin-left: 0; padding-left: 1em;
      color: ${theme.muted}; }
    .oa-content pre, .oa-content code { font-family: ui-monospace, Menlo, monospace; font-size: 0.85em; }
    .oa-content pre { background: ${theme.card}; padding: 12px 14px; border-radius: 10px; overflow-x: auto; }
    .oa-content table { border-collapse: collapse; width: 100%; font-size: 0.9em; }
    .oa-content td, .oa-content th { border-bottom: 1px solid ${theme.muted}44; padding: 6px 8px; text-align: left; }
    .oa-content mark.openarc-highlight { background: #ffe16a; color: inherit; border-radius: 3px; }
    .oa-bar { position: fixed; top: 14px; right: 18px; display: flex; gap: 8px; z-index: 2; }
    .oa-bar button { all: unset; cursor: pointer; width: 34px; height: 34px; border-radius: 17px;
      display: grid; place-items: center; background: ${theme.card}; color: ${theme.text};
      font: 600 14px -apple-system, system-ui, sans-serif; box-shadow: 0 1px 3px #0002; }
    .oa-bar button:hover { filter: brightness(0.95); }
    .oa-panel { position: fixed; top: 56px; right: 18px; width: 232px; background: ${theme.card};
      color: ${theme.text}; border-radius: 14px; padding: 12px; box-shadow: 0 10px 30px #0003;
      font: 13px -apple-system, system-ui, sans-serif; z-index: 3; }
    .oa-panel[hidden] { display: none; }
    .oa-themes { display: flex; justify-content: space-between; margin-bottom: 10px; }
    .oa-swatch { all: unset; cursor: pointer; width: 40px; height: 40px; border-radius: 20px;
      box-shadow: inset 0 0 0 1px #8884; display: grid; place-items: center; font-weight: 700; }
    .oa-swatch.oa-on { box-shadow: inset 0 0 0 2px #0a84ff; }
    .oa-sizes { display: flex; gap: 8px; margin-bottom: 10px; }
    .oa-sizes button { all: unset; cursor: pointer; flex: 1; text-align: center; padding: 6px 0;
      border-radius: 8px; background: ${theme.bg}; font-weight: 600; }
    .oa-font { all: unset; cursor: pointer; display: flex; justify-content: space-between; width: 100%;
      box-sizing: border-box; padding: 5px 8px; border-radius: 7px; }
    .oa-font:hover { background: ${theme.bg}; }
    .oa-font.oa-on::after { content: "✓"; }
    `;
  };

  /// A sparkle, built node by node: pages with Trusted Types refuse markup in strings.
  const sparkle = () => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("width", "14");
    svg.setAttribute("height", "14");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("fill", "currentColor");
    const path = document.createElementNS(ns, "path");
    path.setAttribute("d", "M12 2l2.2 6.6L21 11l-6.8 2.4L12 20l-2.2-6.6L3 11l6.8-2.4z");
    svg.appendChild(path);
    return svg;
  };
  /// Readability hands back the article as nodes, not markup.
  const parseArticle = () =>
    new Readability(document.cloneNode(true), { charThreshold: 300, serializer: (node) => node }).parse();

  let readerArticle = null;

  tools.readerAvailable = function () {
    try {
      if (typeof isProbablyReaderable === "function" && !isProbablyReaderable(document)) return false;
      return true;
    } catch (e) {
      return true;
    }
  };

  tools.openReader = function (settings) {
    if (typeof Readability !== "function") return "unavailable";
    if (!readerArticle) {
      try {
        readerArticle = parseArticle();
      } catch (e) {
        readerArticle = null;
      }
    }
    if (!readerArticle || !readerArticle.content) return "unreadable";
    state.settings = settings;
    state.readerClosed = false;
    renderReader();
    document.documentElement.style.setProperty("overflow", "hidden", "important");
    return "opened";
  };

  function renderReader() {
    const s = state.settings;
    const shadow = host("openarc-reader");
    shadow.replaceChildren();
    shadow.adoptedStyleSheets = [];
    state.readerSheet = adopt(shadow, readerCSS(s));
    const page = element("div", "oa-page");
    const column = element("div", "oa-column");
    column.appendChild(element("div", "oa-site", readerArticle.siteName || location.hostname.replace(/^www\./, "")));
    column.appendChild(element("h1", "oa-title", readerArticle.title || document.title));
    if (readerArticle.byline) column.appendChild(element("div", "oa-byline", readerArticle.byline));
    if (s.canSummarize) column.appendChild(summaryBox(s));
    const content = element("div", "oa-content");
    content.appendChild(document.importNode(readerArticle.content, true));
    for (const link of content.querySelectorAll("a[href]")) link.target = "_top";
    column.appendChild(content);
    page.appendChild(column);
    shadow.appendChild(page);

    const bar = element("div", "oa-bar");
    const appearance = element("button", null, "Aa");
    appearance.title = s.labels.appearance;
    const close = element("button", null, "✕");
    close.title = s.labels.close;
    close.onclick = () => {
      state.readerClosed = true;
      tools.closeReader();
    };
    bar.append(appearance, close);
    shadow.appendChild(bar);

    const panel = element("div", "oa-panel");
    panel.hidden = true;
    const themeRow = element("div", "oa-themes");
    for (const [name, theme] of Object.entries(themes)) {
      const swatch = element("button", "oa-swatch" + (name === s.theme ? " oa-on" : ""), "Aa");
      swatch.style.background = theme.bg;
      swatch.style.color = theme.text;
      swatch.title = s.labels.themes[name];
      swatch.dataset.theme = name;
      swatch.onclick = () => update({ theme: name });
      themeRow.appendChild(swatch);
    }
    const sizes = element("div", "oa-sizes");
    const smaller = element("button", null, "A−");
    smaller.onclick = () => update({ size: Math.max(14, s.size - 2) });
    const larger = element("button", null, "A+");
    larger.onclick = () => update({ size: Math.min(32, s.size + 2) });
    sizes.append(smaller, larger);
    panel.append(themeRow, sizes);
    for (const name of Object.keys(fonts)) {
      const row = element("button", "oa-font" + (name === s.font ? " oa-on" : ""), name);
      row.style.fontFamily = fonts[name];
      row.dataset.font = name;
      row.onclick = () => update({ font: name });
      panel.appendChild(row);
    }
    shadow.appendChild(panel);
    appearance.onclick = () => (panel.hidden = !panel.hidden);
    page.onclick = () => (panel.hidden = true);
  }

  /// A theme, font or size takes effect in place: the article is not built again, so the page under it never
  /// shows through and the place in the text stays.
  function update(change) {
    const s = state.settings;
    Object.assign(s, change);
    state.settingsChanged = true;
    const shadow = document.getElementById("openarc-reader")?.shadowRoot;
    if (!shadow) return;
    const sheet = adopt(shadow, readerCSS(s));
    unadopt(shadow, state.readerSheet);
    state.readerSheet = sheet;
    for (const swatch of shadow.querySelectorAll(".oa-swatch")) {
      swatch.classList.toggle("oa-on", swatch.dataset.theme === s.theme);
    }
    for (const row of shadow.querySelectorAll(".oa-font")) {
      row.classList.toggle("oa-on", row.dataset.font === s.font);
    }
  }

  function summaryBox(s) {
    const box = element("div", "oa-summary");
    box.id = "oa-summary-box";
    if (s.summary) {
      fillSummary(box, s.summary, s.labels);
    } else {
      const button = element("button");
      button.appendChild(sparkle());
      button.appendChild(element("span", null, s.labels.summarize));
      button.onclick = () => {
        state.summaryRequested = true;
        fillSummary(box, { text: "", finished: false }, s.labels);
      };
      box.appendChild(button);
    }
    return box;
  }

  function fillSummary(box, summary, labels) {
    box.replaceChildren();
    const label = element("div", "oa-label");
    label.appendChild(sparkle());
    label.appendChild(element("span", null, labels.summary));
    box.appendChild(label);
    if (summary.error) {
      box.appendChild(element("div", "oa-error", summary.error));
    } else if (!summary.text) {
      for (const width of ["100%", "92%", "60%"]) {
        const line = element("div", "oa-shimmer");
        line.style.width = width;
        box.appendChild(line);
      }
    } else {
      box.appendChild(element("div", "oa-text", summary.text));
    }
  }

  tools.setSummary = function (summary) {
    if (state.settings) state.settings.summary = summary;
    for (const id of ["openarc-reader", "openarc-summary"]) {
      const box = document.getElementById(id)?.shadowRoot?.getElementById("oa-summary-box");
      if (box) fillSummary(box, summary, (state.settings || state.cardSettings).labels);
    }
    return "ok";
  };

  tools.closeReader = function () {
    remove("openarc-reader");
    document.documentElement.style.removeProperty("overflow");
    return "closed";
  };

  tools.readerText = function () {
    try {
      if (!readerArticle && typeof Readability === "function") {
        readerArticle = parseArticle();
      }
    } catch (e) {}
    const shown = (readerArticle && readerArticle.textContent) || (document.body && document.body.innerText) || "";
    // A page behind a paywall often still carries the whole article for search engines: in its
    // structured data or in a hidden article body. That text wins when it is clearly longer.
    const text = [structuredArticleBody(), hiddenArticleBody()].reduce(
      (best, candidate) => (candidate && candidate.length > best.length * 1.3 ? candidate : best),
      shown
    );
    return JSON.stringify({ title: (readerArticle && readerArticle.title) || document.title, text: text });
  };

  /// The `articleBody` of the page's JSON-LD, as news sites publish it.
  function structuredArticleBody() {
    let best = "";
    const visit = (value) => {
      if (!value || typeof value !== "object") return;
      if (Array.isArray(value)) return value.forEach(visit);
      if (typeof value.articleBody === "string" && value.articleBody.length > best.length) best = value.articleBody;
      for (const key of ["@graph", "mainEntity", "hasPart"]) visit(value[key]);
    };
    for (const script of document.querySelectorAll('script[type="application/ld+json"]')) {
      try {
        visit(JSON.parse(script.textContent));
      } catch (e) {}
    }
    return best.trim();
  }

  /// The text of the page's article body, including what a paywall hides.
  function hiddenArticleBody() {
    let best = "";
    for (const node of document.querySelectorAll('[itemprop="articleBody"]')) {
      const copy = node.cloneNode(true);
      copy.querySelectorAll("script, style, noscript, template").forEach((child) => child.remove());
      const text = (copy.textContent || "").replace(/\s+/g, " ").trim();
      if (text.length > best.length) best = text;
    }
    return best;
  }

  // MARK: Summary card, for pages without an article

  tools.showSummaryCard = function (settings) {
    state.cardSettings = settings;
    const theme = settings.dark ? themes.dark : themes.light;
    const shadow = host("openarc-summary");
    const root = document.getElementById("openarc-summary");
    root.style.cssText = "all: initial; position: fixed; top: 16px; right: 16px; z-index: 2147483647;";
    shadow.replaceChildren();
    shadow.adoptedStyleSheets = [];
    adopt(shadow, `
      .oa-card { width: 340px; max-height: 60vh; overflow-y: auto; box-sizing: border-box; background: ${theme.bg};
        color: ${theme.text}; border-radius: 16px; padding: 14px 16px 16px; box-shadow: 0 12px 40px #0004,
        0 0 0 1px #8883; font: 14px/1.5 -apple-system, system-ui, sans-serif; animation: in 0.18s ease-out; }
      @keyframes in { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
      .oa-head { display: flex; justify-content: space-between; align-items: center; }
      .oa-close { all: unset; cursor: pointer; color: ${theme.muted}; font-size: 13px; }
      .oa-summary .oa-label { font-weight: 600; display: flex; align-items: center; gap: 8px; margin-bottom: 8px; }
      .oa-summary .oa-text { white-space: pre-wrap; }
      .oa-summary .oa-error { color: ${theme.muted}; }
      .oa-shimmer { height: 10px; border-radius: 5px; margin: 8px 0; background: linear-gradient(90deg,
        ${theme.muted}33, ${theme.muted}66, ${theme.muted}33); background-size: 200% 100%;
        animation: shimmer 1.2s linear infinite; }
      @keyframes shimmer { from { background-position: 200% 0; } to { background-position: -200% 0; } }
    `);
    const card = element("div", "oa-card");
    const box = element("div", "oa-summary");
    box.id = "oa-summary-box";
    const close = element("button", "oa-close", "✕");
    close.title = settings.labels.close;
    close.onclick = () => remove("openarc-summary");
    const head = element("div", "oa-head");
    head.append(box, close);
    card.appendChild(head);
    shadow.appendChild(card);
    fillSummary(box, { text: "", finished: false }, settings.labels);
    return "shown";
  };

  // MARK: Video viewer

  let videoPlace = null;

  function mainVideo() {
    const videos = [...document.querySelectorAll("video")].filter((video) => {
      const box = video.getBoundingClientRect();
      return box.width > 80 && box.height > 60;
    });
    videos.sort((a, b) => {
      const playing = (v) => (!v.paused && !v.ended ? 1 : 0);
      const area = (v) => v.getBoundingClientRect().width * v.getBoundingClientRect().height;
      return playing(b) - playing(a) || area(b) - area(a);
    });
    return videos[0] || null;
  }

  tools.hasVideo = function () {
    return mainVideo() ? "yes" : "no";
  };

  tools.openVideoViewer = function (labels) {
    if (videoPlace) return "opened";
    const video = mainVideo();
    if (!video) return "novideo";
    const wasPlaying = !video.paused;
    const placeholder = document.createComment("openarc-video");
    video.parentNode.insertBefore(placeholder, video);
    videoPlace = {
      video,
      placeholder,
      controls: video.controls,
      style: video.getAttribute("style"),
    };
    const stage = document.createElement("openarc-video-viewer");
    stage.id = "openarc-video";
    stage.style.cssText =
      "all: initial; position: fixed; inset: 0; z-index: 2147483647; background: #000; display: flex;" +
      "align-items: center; justify-content: center;";
    video.setAttribute(
      "style",
      "all: initial; width: 100% !important; height: 100% !important; object-fit: contain; background: #000;"
    );
    video.controls = true;
    stage.appendChild(video);
    const close = document.createElement("button");
    close.textContent = "✕";
    close.title = labels.close;
    close.style.cssText =
      "all: initial; position: fixed; top: 16px; right: 16px; width: 32px; height: 32px; border-radius: 16px;" +
      "background: #ffffff26; color: #fff; font: 600 14px -apple-system, system-ui; text-align: center;" +
      "line-height: 32px; cursor: pointer; z-index: 2147483647; backdrop-filter: blur(12px);";
    close.onclick = () => {
      state.videoClosed = true;
      tools.closeVideoViewer();
    };
    stage.appendChild(close);
    (document.body || document.documentElement).appendChild(stage);
    document.documentElement.style.setProperty("overflow", "hidden", "important");
    stage._keys = (event) => {
      if (event.key === "Escape") {
        state.videoClosed = true;
        tools.closeVideoViewer();
      }
    };
    document.addEventListener("keydown", stage._keys, true);
    if (wasPlaying) video.play().catch(() => {});
    return "opened";
  };

  tools.closeVideoViewer = function () {
    if (!videoPlace) return "closed";
    const { video, placeholder, controls, style } = videoPlace;
    const wasPlaying = !video.paused;
    const stage = document.getElementById("openarc-video");
    if (stage && stage._keys) document.removeEventListener("keydown", stage._keys, true);
    if (placeholder.parentNode) placeholder.parentNode.replaceChild(video, placeholder);
    video.controls = controls;
    if (style == null) video.removeAttribute("style");
    else video.setAttribute("style", style);
    if (stage) stage.remove();
    document.documentElement.style.removeProperty("overflow");
    videoPlace = null;
    if (wasPlaying) video.play().catch(() => {});
    return "closed";
  };

  // MARK: Highlights

  let highlightSheet = null;
  const highlightStyle = () => {
    if (highlightSheet) return;
    highlightSheet = adopt(
      document,
      "mark.openarc-highlight { background: #ffe16a !important; color: inherit !important; border-radius: 3px; }"
    );
  };

  function wrapRange(range) {
    highlightStyle();
    const walker = document.createTreeWalker(range.commonAncestorContainer, NodeFilter.SHOW_TEXT);
    const nodes = [];
    if (range.commonAncestorContainer.nodeType === Node.TEXT_NODE) nodes.push(range.commonAncestorContainer);
    while (walker.nextNode()) if (range.intersectsNode(walker.currentNode)) nodes.push(walker.currentNode);
    for (const node of nodes) {
      if (node.parentElement && node.parentElement.closest("mark.openarc-highlight")) continue;
      let start = node === range.startContainer ? range.startOffset : 0;
      let end = node === range.endContainer ? range.endOffset : node.nodeValue.length;
      if (end <= start || !node.nodeValue.slice(start, end).trim()) continue;
      const piece = node.splitText(start);
      piece.splitText(end - start);
      const mark = document.createElement("mark");
      mark.className = "openarc-highlight";
      piece.parentNode.replaceChild(mark, piece);
      mark.appendChild(piece);
    }
  }

  tools.highlightSelection = function () {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return "";
    const range = selection.getRangeAt(0);
    const text = selection.toString().replace(/\s+/g, " ").trim();
    if (!text) return "";
    wrapRange(range);
    selection.removeAllRanges();
    return JSON.stringify({ text: text.slice(0, 2000), title: document.title });
  };

  /// Finds each saved text in the page again and marks it; text that is gone stays unmarked.
  tools.applyHighlights = function (texts) {
    if (!document.body) return 0;
    let found = 0;
    for (const text of texts) {
      if (!text) continue;
      const whole = document.body.innerText;
      if (whole.indexOf(text.slice(0, 40)) === -1) continue;
      const range = findRange(text);
      if (range) {
        wrapRange(range);
        found += 1;
      }
    }
    return found;
  };

  function findRange(text) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
      acceptNode: (node) =>
        node.parentElement && /^(SCRIPT|STYLE|NOSCRIPT)$/.test(node.parentElement.tagName)
          ? NodeFilter.FILTER_REJECT
          : NodeFilter.FILTER_ACCEPT,
    });
    const nodes = [];
    let joined = "";
    while (walker.nextNode()) {
      nodes.push({ node: walker.currentNode, start: joined.length });
      joined += walker.currentNode.nodeValue;
    }
    const squash = (value) => value.replace(/\s+/g, " ");
    // Positions in the text with runs of spaces squashed, mapped back to the joined text.
    const map = [];
    let squashed = "";
    for (let index = 0; index < joined.length; index++) {
      const character = /\s/.test(joined[index]) ? " " : joined[index];
      if (character === " " && squashed.endsWith(" ")) continue;
      squashed += character;
      map.push(index);
    }
    const at = squashed.indexOf(squash(text));
    if (at === -1) return null;
    const from = map[at];
    const to = map[at + squash(text).length - 1] + 1;
    const locate = (offset) => {
      for (let index = nodes.length - 1; index >= 0; index--) {
        if (nodes[index].start <= offset) return { node: nodes[index].node, offset: offset - nodes[index].start };
      }
      return null;
    };
    const start = locate(from);
    const end = locate(to);
    if (!start || !end) return null;
    const range = document.createRange();
    range.setStart(start.node, Math.min(start.offset, start.node.nodeValue.length));
    range.setEnd(end.node, Math.min(end.offset, end.node.nodeValue.length));
    return range;
  }

  // MARK: Dark mode for sites

  /// Turns a light page dark by inverting its lightness and turning pictures back, unless it is dark already.
  let darkSheet = null;
  tools.setDarkMode = function (on) {
    if (!on) {
      unadopt(document, darkSheet);
      darkSheet = null;
      return "off";
    }
    if (darkSheet) return "on";
    const background = () => {
      for (const node of [document.body, document.documentElement]) {
        if (!node) continue;
        const color = getComputedStyle(node).backgroundColor;
        const match = color.match(/rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)/);
        if (match && (match[4] === undefined || Number(match[4]) > 0.1)) {
          return (0.2126 * match[1] + 0.7152 * match[2] + 0.0722 * match[3]) / 255;
        }
      }
      return 1;
    };
    if (document.body && background() < 0.35) return "dark-already";
    darkSheet = adopt(
      document,
      "html { filter: invert(0.92) hue-rotate(180deg) !important; background: #fff !important; }" +
        "img, picture, video, canvas, iframe, embed, object, svg image, [style*='background-image']," +
        " openarc-tools, openarc-video-viewer { filter: invert(1) hue-rotate(180deg) !important; }"
    );
    return "on";
  };

  // MARK: Polling

  tools.poll = function () {
    const answer = {
      reader: !!document.getElementById("openarc-reader"),
      video: !!videoPlace,
      summaryRequested: state.summaryRequested,
      readerClosed: state.readerClosed,
      videoClosed: state.videoClosed,
      settings: state.settingsChanged && state.settings
        ? { theme: state.settings.theme, font: state.settings.font, size: state.settings.size }
        : null,
    };
    state.summaryRequested = false;
    state.readerClosed = false;
    state.videoClosed = false;
    state.settingsChanged = false;
    return JSON.stringify(answer);
  };
})();
