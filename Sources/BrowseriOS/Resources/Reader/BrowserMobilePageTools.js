// BrowserMobilePageTools.js
// Reader Mode and page translation. Runs in the app's own content world,
// after Readability.js, so the page's scripts never see these functions.
(function () {
  "use strict";
  if (window.__openArcPageTools) return;
  const tools = (window.__openArcPageTools = {});
  const post = (message) => {
    try {
      window.webkit.messageHandlers.openArcPageTools.postMessage(message);
    } catch (e) {}
  };

  // MARK: Reader

  const readerCSS = `
    :root { color-scheme: light dark; --bg: #fff; --text: #000; --muted: #8e8e93; --link: #007aff;
      --button: #f2f2f7; --rule: rgba(0,0,0,0.12); }
    @media (prefers-color-scheme: dark) {
      :root { --bg: #000; --text: #fff; --muted: #8e8e93; --link: #0a84ff; --button: #1c1c1e;
        --rule: rgba(255,255,255,0.16); }
    }
    html { background: var(--bg); -webkit-text-size-adjust: var(--oa-text-size, 100%); }
    body { margin: 0; background: var(--bg); color: var(--text);
      font: 19px/1.5 -apple-system, system-ui, sans-serif; overflow-wrap: break-word; }
    .oa-reader { padding: 33px 28px 48px; max-width: 680px; margin: 0 auto; }
    .oa-normal { display: block; width: 100%; height: 43px; border: 0; border-radius: 10px;
      background: var(--button); color: var(--text); font: 19px -apple-system, system-ui, sans-serif;
      margin: 0 0 42px; -webkit-tap-highlight-color: transparent; }
    .oa-normal:active { opacity: 0.6; }
    .oa-title { font: 700 28px/1.2 -apple-system, system-ui, sans-serif; margin: 0 0 18px; }
    .oa-byline { font: 600 13px/1.3 -apple-system, system-ui, sans-serif; color: var(--muted);
      text-transform: uppercase; letter-spacing: 0.02em; margin: 0 0 20px; }
    .oa-content p, .oa-content ul, .oa-content ol, .oa-content blockquote, .oa-content pre,
    .oa-content table, .oa-content figure { margin: 0 0 18px; }
    .oa-content h1, .oa-content h2, .oa-content h3, .oa-content h4 { line-height: 1.25; margin: 28px 0 12px; }
    .oa-content h1 { font-size: 26px; } .oa-content h2 { font-size: 23px; } .oa-content h3 { font-size: 20px; }
    .oa-content a { color: var(--link); }
    .oa-content img, .oa-content video, .oa-content svg { max-width: 100%; height: auto; border-radius: 8px; }
    .oa-content figure { margin-left: 0; margin-right: 0; }
    .oa-content figcaption { font-size: 15px; color: var(--muted); margin-top: 6px; }
    .oa-content blockquote { border-left: 3px solid var(--rule); margin-left: 0; padding-left: 16px; }
    .oa-content pre { overflow-x: auto; font-size: 15px; }
    .oa-content table { display: block; overflow-x: auto; border-collapse: collapse; font-size: 16px; }
    .oa-content td, .oa-content th { border: 1px solid var(--rule); padding: 4px 8px; }
    .oa-content hr { border: 0; border-top: 1px solid var(--rule); }
  `;
  let readerSheet = null;
  let saved = null;

  tools.isReaderable = function () {
    try {
      // Lower than Readability's defaults: mobile sites split articles into
      // short paragraphs and folded sections.
      return typeof isProbablyReaderable === "function" &&
        isProbablyReaderable(document, { minContentLength: 100, minScore: 12 });
    } catch (e) {
      return false;
    }
  };

  tools.isReading = function () {
    return saved !== null;
  };

  tools.enterReader = function (normalPageTitle, host, textSize) {
    if (saved) return true;
    let article = null;
    try {
      article = new Readability(document.cloneNode(true)).parse();
    } catch (e) {}
    if (!article || !article.content) return false;
    const html = document.createElement("html");
    if (article.lang) html.setAttribute("lang", article.lang);
    if (article.dir) html.setAttribute("dir", article.dir);
    const head = document.createElement("head");
    const viewport = document.createElement("meta");
    viewport.name = "viewport";
    viewport.content = "width=device-width, initial-scale=1";
    head.appendChild(viewport);
    const title = document.createElement("title");
    title.textContent = document.title;
    head.appendChild(title);
    const body = document.createElement("body");
    const main = document.createElement("article");
    main.className = "oa-reader";
    const button = document.createElement("button");
    button.className = "oa-normal";
    button.textContent = normalPageTitle;
    button.addEventListener("click", () => {
      tools.exitReader();
      post({ reader: false });
    });
    main.appendChild(button);
    const heading = document.createElement("h1");
    heading.className = "oa-title";
    heading.textContent = article.title || document.title;
    main.appendChild(heading);
    const byline = [article.byline || article.siteName, host].filter(Boolean).join(" • ");
    if (byline) {
      const line = document.createElement("div");
      line.className = "oa-byline";
      line.textContent = byline;
      main.appendChild(line);
    }
    const content = document.createElement("div");
    content.className = "oa-content";
    content.innerHTML = article.content;
    main.appendChild(content);
    body.appendChild(main);
    html.appendChild(head);
    html.appendChild(body);
    if (!readerSheet) {
      readerSheet = new CSSStyleSheet();
      readerSheet.replaceSync(readerCSS);
    }
    saved = { root: document.documentElement, sheets: [...document.adoptedStyleSheets], y: window.scrollY };
    html.style.setProperty("--oa-text-size", textSize || "100%");
    // An extension that darkens pages does so again here, with rules only an element's own style wins over.
    for (const [element, style] of [[html, { background: "var(--bg)", "color-scheme": "light dark" }],
      [body, { background: "var(--bg)", color: "var(--text)" }]])
      for (const name in style) element.style.setProperty(name, style[name], "important");
    document.replaceChild(html, document.documentElement);
    document.adoptedStyleSheets = [readerSheet];
    window.scrollTo(0, 0);
    return true;
  };

  tools.exitReader = function () {
    if (!saved) return;
    const state = saved;
    saved = null;
    document.replaceChild(state.root, document.documentElement);
    document.adoptedStyleSheets = state.sheets;
    window.scrollTo(0, state.y);
  };

  // MARK: Translation

  const skipped = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "CODE", "PRE", "TEXTAREA", "KBD", "SAMP", "SVG", "MATH"]);
  let textNodes = [];
  let originals = [];

  function isTranslatable(node) {
    for (let element = node.parentElement; element; element = element.parentElement) {
      if (skipped.has(element.tagName.toUpperCase())) return false;
      if (element.getAttribute("translate") === "no" || element.classList.contains("notranslate")) return false;
      if (element.isContentEditable) return false;
    }
    return /\p{L}/u.test(node.nodeValue);
  }

  /// The page's text, one string per text node, without its outer whitespace.
  tools.collectText = function () {
    tools.restoreText();
    textNodes = [];
    originals = [];
    const root = document.body || document.documentElement;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const texts = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!isTranslatable(node)) continue;
      textNodes.push(node);
      originals.push(node.nodeValue);
      texts.push(node.nodeValue.trim());
    }
    return { texts: texts, lang: document.documentElement.lang || "", title: document.title };
  };

  /// Puts translations in place, keeping each node's outer whitespace.
  tools.applyText = function (start, texts) {
    for (let index = 0; index < texts.length; index++) {
      const node = textNodes[start + index];
      const original = originals[start + index];
      if (!node || original === undefined || texts[index] == null) continue;
      const lead = original.match(/^\s*/)[0];
      const trail = original.match(/\s*$/)[0];
      node.nodeValue = lead + texts[index] + trail;
    }
  };

  tools.restoreText = function () {
    for (let index = 0; index < textNodes.length; index++) {
      if (textNodes[index]) textNodes[index].nodeValue = originals[index];
    }
    textNodes = [];
    originals = [];
  };

  // MARK: Top color

  // The status bar above the page takes the color of a header the page
  // pins to its top edge, which may differ from its theme-color.

  let probe = null;

  /// [r, g, b, alpha] of a CSS color, or null for one that shows nothing.
  function visibleRGBA(value) {
    if (!value || value === "transparent") return null;
    const match = value.match(/^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/);
    if (match) {
      let alpha = match[4] === undefined ? 1 : parseFloat(match[4]);
      if (match[4] && match[4].endsWith("%")) alpha /= 100;
      return alpha > 0 ? [+match[1], +match[2], +match[3]].map(Math.round).concat(alpha) : null;
    }
    // color(), oklch() and the like: let a canvas turn them into sRGB.
    try {
      probe = probe || document.createElement("canvas").getContext("2d", { willReadFrequently: true });
      probe.clearRect(0, 0, 1, 1);
      probe.fillStyle = value;
      probe.fillRect(0, 0, 1, 1);
      const data = probe.getImageData(0, 0, 1, 1).data;
      return data[3] > 0 ? [data[0], data[1], data[2], data[3] / 255] : null;
    } catch (e) {
      return null;
    }
  }

  function isPinned(element) {
    for (let node = element; node && node !== document.body && node !== document.documentElement;
      node = node.parentElement) {
      const position = getComputedStyle(node).position;
      if (position === "fixed" || position === "sticky") return node.getBoundingClientRect().top <= 1;
    }
    return false;
  }

  /// A pinned header's color without its transparency: WebKit's own rule for
  /// the color it extends over the area above the page. A nearly opaque color
  /// turns solid, a fainter one is laid over the page's background.
  function solidRGB(color) {
    const alpha = color[3];
    if (alpha >= 0.75) return color.slice(0, 3);
    for (const element of [document.body, document.documentElement]) {
      const page = element && visibleRGBA(getComputedStyle(element).backgroundColor);
      if (page && page[3] >= 0.99) {
        return [0, 1, 2].map((index) => Math.round(color[index] * alpha + page[index] * (1 - alpha)));
      }
    }
    return null;
  }

  /// A pinned layer lower than this is no header but a line over one: a site's own loading bar, which comes and goes.
  const THINNEST_HEADER = 10;

  /// The color right under the status bar when the first layer with a color
  /// across the page's top edge belongs to a fixed or sticky element.
  function topColor() {
    const width = window.innerWidth;
    if (!width || !document.elementsFromPoint) return null;
    for (const element of document.elementsFromPoint(width / 2, 1)) {
      if (element === document.body || element === document.documentElement) return null;
      const color = visibleRGBA(getComputedStyle(element).backgroundColor);
      if (!color) continue;
      const rect = element.getBoundingClientRect();
      // A logo or button covers only part of the edge.
      if (rect.left > width * 0.05 || rect.right < width * 0.95 || rect.height < THINNEST_HEADER) continue;
      const pinned = isPinned(element);
      if (color[3] < 0.99) {
        // A layer dimming the whole page leaves the header under it to decide.
        if (!pinned || rect.height >= window.innerHeight * 0.9) continue;
        const solid = solidRGB(color);
        if (solid) return solid;
        continue;
      }
      return pinned ? color.slice(0, 3) : null;
    }
    return null;
  }

  /// The color of the element held at the page's bottom edge across its width, or null. A header that sticks to the top
  /// is not held there, though it passes the edge as the page scrolls.
  function pinnedBottom() {
    const width = window.innerWidth;
    if (!width || !document.elementsFromPoint) return null;
    for (const element of document.elementsFromPoint(width / 2, window.innerHeight - 2)) {
      if (element === document.body || element === document.documentElement) return null;
      const color = visibleRGBA(getComputedStyle(element).backgroundColor);
      if (!color) continue;
      const rect = element.getBoundingClientRect();
      if (rect.left > width * 0.05 || rect.right < width * 0.95) continue;
      for (let node = element; node && node !== document.body; node = node.parentElement) {
        const style = getComputedStyle(node);
        if (style.position === "fixed" || style.position === "sticky" && style.bottom !== "auto") return color;
      }
      return null;
    }
    return null;
  }

  // The bar at the bottom turns light or dark with the section of the page under it, which may differ from the page's
  // own background. A photo there does not count: the section it lies in does.

  /// How far above the viewport's bottom edge the bar's middle is. WebKit's viewport ends where the bar begins, and
  /// nothing past its edge can be asked for.
  tools.barMiddle = 2;

  /// Anything lower than this is a button or a row and not a section.
  const LOWEST_SECTION = 120;
  const PICTURES = ["IMG", "VIDEO", "CANVAS", "svg"];

  /// What the engine paints under a page that gives itself no background.
  tools.canvasColor = () => {
    let scheme = getComputedStyle(document.documentElement).colorScheme || "normal";
    // The page's meta element counts where its styles name no scheme, and is not in the computed style.
    if (scheme === "normal") scheme = document.querySelector('meta[name="color-scheme" i]')?.content.toLowerCase() || "";
    const isDark = /\bdark\b/.test(scheme)
      && (!/\blight\b/.test(scheme) || matchMedia("(prefers-color-scheme: dark)").matches);
    return isDark ? [18, 18, 18] : [255, 255, 255];
  };

  /// The color of the section at a height of the viewport, with what dims it. Null until the page has loaded, where
  /// nothing has a color yet. At the page's lower edge, `atEdge`, what ends there counts however low, and the page's own
  /// background does not: null.
  function sectionColor(y, atEdge = false) {
    const width = window.innerWidth;
    const layers = [];
    const dimmed = (color) => layers.reduceRight(
      (under, over) => under.map((value, index) => Math.round(over[index] * over[3] + value * (1 - over[3]))),
      color,
    );
    let picture = 0;
    for (const element of document.elementsFromPoint(width / 2, y)) {
      const rect = element.getBoundingClientRect();
      const area = rect.width * rect.height;
      if (PICTURES.includes(element.tagName)) {
        picture = Math.max(picture, area);
        continue;
      }
      const isPage = element === document.body || element === document.documentElement;
      if (isPage && atEdge) return null;
      if (!isPage) {
        if (rect.left > width * 0.1 || rect.right < width * 0.9) continue;
        // The color a site shows until its photo loads.
        if (picture > area * 0.6) continue;
      }
      const color = visibleRGBA(getComputedStyle(element).backgroundColor);
      const isLow = rect.height < LOWEST_SECTION && !(atEdge && rect.bottom <= window.innerHeight + 1);
      if (!color || !isPage && isLow && !isHeldAtBottom(element, rect)) continue;
      if (color[3] < 0.99) {
        layers.push(color);
        continue;
      }
      return dimmed(color.slice(0, 3));
    }
    return !atEdge && document.readyState === "complete" ? dimmed(tools.canvasColor()) : null;
  }

  /// A site's own bar at the viewport's lower edge. A button in a sheet held there stands above the edge and is no section.
  function isHeldAtBottom(element, rect) {
    if (rect.bottom < window.innerHeight - 1) return false;
    for (let node = element; node && node !== document.body; node = node.parentElement) {
      if (["fixed", "sticky"].includes(getComputedStyle(node).position)) return true;
    }
    return false;
  }

  /// The section under the bar. A narrow gap between two cards does not turn it.
  function bottomColor() {
    if (!window.innerWidth || !document.elementsFromPoint) return null;
    const middle = window.innerHeight - tools.barMiddle;
    const [low, center, high] = [0, 20, 40].map((up) => sectionColor(middle - up));
    return String(low) === String(high) ? low : String(center) === String(high) ? center : low;
  }

  // Some sites scroll a part of themselves and end where the bar begins. Their own background shows under the bar then,
  // which may be another color than what stands right over it.

  function endsAtBar() {
    // None where a page without a doctype scrolls its body by itself.
    const root = document.scrollingElement ?? document.documentElement;
    return Boolean(root && window.innerWidth && document.elementsFromPoint) && root.scrollHeight <= window.innerHeight + 1;
  }

  /// Whether a frame ends the page there. Its document is its own, so only a picture of the page tells its color.
  function endsInFrame() {
    if (!endsAtBar()) return false;
    const width = window.innerWidth;
    for (const element of document.elementsFromPoint(width / 2, window.innerHeight - 2)) {
      const rect = element.getBoundingClientRect();
      if (rect.left > width * 0.1 || rect.right < width * 0.9) continue;
      if (element.tagName === "IFRAME") return true;
      if (visibleRGBA(getComputedStyle(element).backgroundColor)) return false;
    }
    return false;
  }

  let lastTop;
  let lastSection;
  let lastFrame;
  let lastBottom;
  let frame = 0;
  let settle = 0;
  /// When the page was last looked at.
  let lookTime = -Infinity;
  /// A look reads the layout and the styles of what lies at the page's edges. One in every frame of a scroll makes
  /// frames late.
  const LOOK_INTERVAL = 100;

  function sendColors() {
    frame = 0;
    lookTime = performance.now();
    sendBottomColor();
    const bottom = pinnedBottom();
    // Before the color, which takes the place of the one read from a frame.
    const inFrame = !bottom && endsInFrame();
    if (inFrame !== lastFrame) post({ endsInFrame: inFrame });
    lastFrame = inFrame;
    const edge = bottom ? solidRGB(bottom) : endsAtBar() ? sectionColor(window.innerHeight - 2, true) : null;
    const bottomKey = `${bottom !== null} ${edge}`;
    // WebKit colors the area under the bar by itself once it knows that something is held there; Chromium does not.
    if (bottomKey !== lastBottom) post({ hasPinnedBottom: bottom !== null });
    if (bottomKey !== lastBottom) post({ edgeColor: edge });
    lastBottom = bottomKey;
    const color = topColor();
    const key = color ? color.join(",") : "";
    if (key === lastTop) return;
    lastTop = key;
    post({ topColor: color });
  }

  function sendBottomColor() {
    const color = bottomColor();
    // Until its styles are in, a page loaded again has no color of its own; the one it had holds.
    if (!color && document.readyState !== "complete") return;
    const key = color ? color.join(",") : "";
    if (key === lastSection) return;
    lastSection = key;
    post({ bottomColor: color });
  }

  /// Ten times a second, and again once a scroll or a header's animation settles.
  function scheduleColors() {
    if (!frame && performance.now() - lookTime >= LOOK_INTERVAL) frame = requestAnimationFrame(sendColors);
    clearTimeout(settle);
    settle = setTimeout(sendColors, 250);
  }

  /// The app has forgotten what the page told it, or its colors are others now.
  function startOver() {
    lastTop = undefined;
    lastSection = undefined;
    lastBottom = undefined;
    lookTime = -Infinity;
    scheduleColors();
  }

  /// Adaptive Dark Mode changed the page's colors.
  tools.refreshTopColor = startOver;

  window.addEventListener("scroll", scheduleColors, { passive: true });
  // A page may scroll a part of itself, and turn dark or show another part after a tap.
  document.addEventListener("scroll", scheduleColors, { passive: true, capture: true });
  // What a tap or Back opens over the page, such as a picture's viewer, may slide in later and without a word.
  const scheduleAfterChange = () => { for (const delay of [50, 500, 1200]) setTimeout(scheduleColors, delay); };
  document.addEventListener("click", scheduleAfterChange, { passive: true, capture: true });
  window.addEventListener("popstate", scheduleAfterChange);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", scheduleColors);
  window.addEventListener("resize", scheduleColors);
  window.addEventListener("load", scheduleColors);
  document.addEventListener("transitionend", scheduleColors, true);
  document.addEventListener("animationend", scheduleColors, true);
  // A page restored from the back-forward cache starts over in the app.
  window.addEventListener("pageshow", () => {
    lastFrame = undefined;
    startOver();
  });
  scheduleColors();
  // Stylesheets and scripts that arrive after the document can still pin a header.
  setTimeout(scheduleColors, 1000);
})();
