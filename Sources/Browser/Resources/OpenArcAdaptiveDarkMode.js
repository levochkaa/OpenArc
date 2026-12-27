// OpenArcAdaptiveDarkMode.js
// Adaptive Dark Mode for engines that do not darken pages themselves: WebKit and Ladybird. (Chromium darkens a
// page in Blink's painter, see docs/page-tools.md.) The script turns a light page dark by changing its colors one
// by one, not by inverting the picture:
//
// - A page that declares a dark theme (`color-scheme: light dark`, in CSS or a meta tag), opts out with
//   `light only`, or looks dark already stays as it is. An element that declares either keeps its own colors.
//   A picture, video or sound opened as its own document stays too.
// - Each color moves in OKLCH by its role and keeps its hue: light backgrounds turn dark, dark text and icons turn
//   light, borders swap, gradients follow their backgrounds. The functions are monotonic and leave their own
//   results alone, so a page dark in places keeps those places, and a second pass changes nothing.
// - The page's style rules are copied with their colors moved, in the same order and with the same selectors, so
//   `:hover`, media queries and layers keep working. Colors in custom properties move where they are used, through
//   relative colors. Colors the copies cannot reach (inline styles, sheets from another origin that cannot be
//   read, presentation attributes, the browser's defaults) are found by reading each element's computed colors
//   and fixed on the element. Text gets at least WCAG's 4.5:1 contrast with what is behind it.
// - Pictures stay as they are, except small images that a histogram shows to be a dark glyph on transparency or a
//   black-and-white logo, which are inverted. A background picture that repeats as tiles is never inverted, as in
//   WebKit's own mode. Neutral SVG paint turns light. Blend modes, which go wrong on a
//   dark page, turn off; masked icons color like text. Canvas and video are not touched.
// - All of it is for the screen: a printed page keeps its own colors.
// - The page's `theme-color` turns dark with its background, so a browser's chrome that takes it matches.
//
// `__openArcAdaptiveDarkMode.set(true|false)` turns it on or off and answers "on", "off", "supports-dark",
// "light-only", "dark-already" or "media-document". On WebKit, `boot(configuration)` runs it from the start of each document,
// and each frame posts "ready" to the `openArcAdaptiveDarkMode` handler as it starts, "shown" once the page shows in its
// final colors, dark or its own, and "settled" once a change has reached every element, so the app can read the page's
// colors again. Until "shown" a light page is an empty dark one: its own colors never draw.
(function () {
  "use strict";
  const VERSION = 3;
  if (window.__openArcAdaptiveDarkMode && window.__openArcAdaptiveDarkMode.version === VERSION) return;
  const api = (window.__openArcAdaptiveDarkMode = { version: VERSION });

  // MARK: Color

  const clamp = (value, low, high) => Math.min(high, Math.max(low, value));
  const toLinear = (c) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));
  const toGamma = (c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);

  /// sRGB channels 0…255 to OKLCH: [lightness 0…1, chroma, hue in radians].
  function oklch(color) {
    const r = toLinear(color.r / 255);
    const g = toLinear(color.g / 255);
    const b = toLinear(color.b / 255);
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    return [L, Math.hypot(A, B), Math.atan2(B, A)];
  }

  /// OKLCH to sRGB, lowering chroma until the color fits.
  function fromOklch(L, C, h, alpha) {
    for (let step = 0; step < 30; step++) {
      const A = C * Math.cos(h);
      const B = C * Math.sin(h);
      const l = Math.pow(L + 0.3963377774 * A + 0.2158037573 * B, 3);
      const m = Math.pow(L - 0.1055613458 * A - 0.0638541728 * B, 3);
      const s = Math.pow(L - 0.0894841775 * A - 1.291485548 * B, 3);
      const linear = [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
      ];
      if (C < 0.0005 || linear.every((v) => v >= -0.001 && v <= 1.001)) {
        const [r, g, b] = linear.map((v) => Math.round(toGamma(clamp(v, 0, 1)) * 255));
        return { r, g, b, a: alpha };
      }
      C *= 0.88;
    }
    return fromOklch(L, 0, h, alpha);
  }

  /// WCAG's relative luminance.
  const luminance = (c) => 0.2126 * toLinear(c.r / 255) + 0.7152 * toLinear(c.g / 255) + 0.0722 * toLinear(c.b / 255);
  const contrast = (a, b) => {
    const x = luminance(a);
    const y = luminance(b);
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  /// `top` drawn over the opaque `bottom`.
  const over = (top, bottom) => ({
    r: top.r * top.a + bottom.r * (1 - top.a),
    g: top.g * top.a + bottom.g * (1 - top.a),
    b: top.b * top.a + bottom.b * (1 - top.a),
    a: 1,
  });
  const serialize = (c) =>
    c.a >= 1 ? `rgb(${c.r}, ${c.g}, ${c.b})` : `rgba(${c.r}, ${c.g}, ${c.b}, ${Math.round(c.a * 1000) / 1000})`;

  // Each role's lightness curve. White becomes the dark canvas (about #1e1e1e), black text becomes #eee, and each
  // curve leaves its own results alone: a background already dark, or text already light, keeps its color.
  const curves = {
    background: { js: (L) => Math.min(L, 0.235 + (1 - L) * 0.4), css: "min(l, 0.235 + (1 - l) * 0.4)" },
    text: { js: (L) => Math.max(L, 0.95 - L * 0.35), css: "max(l, 0.95 - l * 0.35)" },
    border: { js: (L) => clamp(1.15 - L * 0.9, 0.25, 0.7), css: "clamp(0.25, 1.15 - l * 0.9, 0.7)" },
  };
  /// The dark canvas pages without a background of their own sit on.
  const CANVAS = { r: 30, g: 30, b: 30, a: 1 };
  const WHITE = { r: 255, g: 255, b: 255, a: 1 };
  const NEUTRAL_CHROMA = 0.06;

  /// The color for `role`: "background", "text", "border", or "paint" (SVG fill and stroke, which change only
  /// when neutral, so charts keep their series).
  function transform(color, role) {
    if (!color || color.a === 0) return color;
    const [L, C, h] = oklch(color);
    if (role === "paint") {
      if (C > NEUTRAL_CHROMA) return color;
      role = "text";
    }
    const target = curves[role].js(L);
    if (Math.abs(target - L) < 0.004) return color;
    // A background that darkens loses some chroma, so light tints do not turn into loud dark colors.
    const chroma = role === "background" && target < L ? C * (0.6 + 0.4 * (target / Math.max(L, 0.001))) : C;
    return fromOklch(target, chroma, h, color.a);
  }

  /// Text with at least `ratio` against `background`: lighter if it can get there, else darker, else whichever
  /// came closest.
  function withContrast(color, background, ratio) {
    if (contrast(color, background) >= ratio) return color;
    const [L, C, h] = oklch(color);
    let best = color;
    let bestRatio = contrast(color, background);
    for (const direction of [1, -1]) {
      for (let step = 1; step <= 20; step++) {
        const next = clamp(L + direction * step * 0.05, 0, 1);
        const candidate = fromOklch(next, C, h, color.a);
        const value = contrast(candidate, background);
        if (value > bestRatio) {
          best = candidate;
          bestRatio = value;
        }
        if (value >= ratio) return candidate;
        if (next === 0 || next === 1) break;
      }
    }
    return best;
  }

  const SYSTEM_COLORS = new Set(
    (
      "canvas canvastext linktext visitedtext activetext buttonface buttontext buttonborder field fieldtext " +
      "highlight highlighttext selecteditem selecteditemtext mark marktext graytext accentcolor accentcolortext " +
      "activeborder activecaption appworkspace background buttonhighlight buttonshadow captiontext " +
      "inactiveborder inactivecaption inactivecaptiontext infobackground infotext menu menutext scrollbar " +
      "threeddarkshadow threedface threedhighlight threedlightshadow threedshadow window windowframe windowtext"
    ).split(" ")
  );
  const KEYWORDS = /^(?:inherit|initial|unset|revert|revert-layer|currentcolor|transparent|none|auto|normal)$/i;
  const colorCache = new Map();
  let probe = null;

  /// A CSS color as sRGB channels 0…255 and alpha 0…1; null for keywords, system colors and values that depend
  /// on the element (`var()`, `currentColor`, `light-dark()`).
  function parseColor(text) {
    if (!text) return null;
    text = text.trim();
    const match = /^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+)(%?))?\s*\)$/i.exec(text);
    if (match) {
      const alpha = match[4] === undefined ? 1 : Number(match[4]) / (match[5] ? 100 : 1);
      return { r: Number(match[1]), g: Number(match[2]), b: Number(match[3]), a: alpha };
    }
    if (colorCache.has(text)) return colorCache.get(text);
    let color = null;
    const lower = text.toLowerCase();
    if (
      !KEYWORDS.test(lower) &&
      !SYSTEM_COLORS.has(lower) &&
      !lower.startsWith("-") &&
      !/var\(|env\(|attr\(|light-dark\(|currentcolor|\bfrom\b/.test(lower) &&
      CSS.supports("color", text)
    ) {
      try {
        if (!probe) {
          const canvas = document.createElement("canvas");
          canvas.width = 1;
          canvas.height = 1;
          probe = canvas.getContext("2d", { willReadFrequently: true });
        }
        probe.clearRect(0, 0, 1, 1);
        probe.fillStyle = "#000";
        probe.fillStyle = text;
        probe.fillRect(0, 0, 1, 1);
        const data = probe.getImageData(0, 0, 1, 1).data;
        color = { r: data[0], g: data[1], b: data[2], a: data[3] / 255 };
      } catch (e) {
        color = null;
      }
    }
    if (colorCache.size > 4000) colorCache.clear();
    colorCache.set(text, color);
    return color;
  }

  let relativeColors = null;
  const supportsRelativeColors = () => {
    if (relativeColors === null) {
      try {
        relativeColors = CSS.supports("color", "oklch(from red min(l, 0.5) c h / alpha)");
      } catch (e) {
        relativeColors = false;
      }
    }
    return relativeColors;
  };

  const COLOR_TOKEN =
    /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix)\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)|\b[a-z][a-z-]*\b/gi;
  const PROTECTED = /\b(?:url|light-dark|var|env|attr)\((?:[^()"']|"[^"]*"|'[^']*'|\((?:[^()]|\([^()]*\))*\))*\)/gi;

  /// A declared value with every literal color moved for `role`. `url()`s resolve against `base`, as the copy
  /// lives in another sheet; `var()` stays.
  function transformValue(value, role, base) {
    if (KEYWORDS.test(value.trim())) return value;
    const kept = [];
    const masked = value.replace(PROTECTED, (token) => {
      kept.push(token);
      return `\u0001${kept.length - 1}\u0001`;
    });
    const moved = masked.replace(COLOR_TOKEN, (token) => {
      if (role === "none") return token;
      const color = parseColor(token);
      return color && color.a > 0 ? serialize(transform(color, role)) : token;
    });
    return moved.replace(/\u0001(\d+)\u0001/g, (_, index) => {
      const token = kept[Number(index)];
      return base && /^url\(/i.test(token) ? absoluteURL(token, base) : token;
    });
  }

  function absoluteURL(token, base) {
    const inner = token.slice(4, -1).trim().replace(/^(["'])(.*)\1$/, "$2");
    if (/^(data|blob|about):|^#/i.test(inner)) return token;
    try {
      return `url("${new URL(inner, base).href.replace(/"/g, "%22")}")`;
    } catch (e) {
      return token;
    }
  }

  /// A color property's value moved for `role`: literal colors in place; a value with `var()` through a relative
  /// color, as the variable's color is known only where it is used.
  function transformColorValue(value, role) {
    if (/\bvar\(/i.test(value) && !/light-dark\(/i.test(value)) {
      if (!supportsRelativeColors()) return value;
      const curve = curves[role === "paint" ? "text" : role].css;
      return `oklch(from ${value.trim()} ${curve} c h / alpha)`;
    }
    return transformValue(value, role, null);
  }

  // MARK: Copies of the page's rules

  const COLOR_PROPERTIES = {
    color: "text",
    "background-color": "background",
    "background-image": "image",
    "border-top-color": "border",
    "border-right-color": "border",
    "border-bottom-color": "border",
    "border-left-color": "border",
    "border-block-start-color": "border",
    "border-block-end-color": "border",
    "border-inline-start-color": "border",
    "border-inline-end-color": "border",
    "outline-color": "border",
    "column-rule-color": "border",
    "text-decoration-color": "text",
    "text-emphasis-color": "text",
    "caret-color": "text",
    "-webkit-text-fill-color": "text",
    "-webkit-text-stroke-color": "text",
    fill: "paint",
    stroke: "paint",
    "mix-blend-mode": "blend",
  };

  const hasMask = (style) =>
    ["mask-image", "-webkit-mask-image", "mask", "-webkit-mask", "-webkit-mask-box-image"].some((name) => {
      const value = style.getPropertyValue(name);
      return value && value !== "none" && value !== "initial";
    });

  /// The copy of one rule's declarations, or "" when it sets no color.
  function copyDeclarations(style, base, everything) {
    let text = "";
    const masked = hasMask(style);
    const clipsText = /\btext\b/.test(style.getPropertyValue("background-clip") + style.getPropertyValue("-webkit-background-clip"));
    for (let index = 0; index < style.length; index++) {
      const name = style[index];
      let role = COLOR_PROPERTIES[name];
      if (!role && !everything) continue;
      const raw = style.getPropertyValue(name);
      if (!raw) continue;
      let value = raw;
      if (role === "blend") {
        value = "normal";
      } else if (role === "image") {
        value = /gradient\(/i.test(raw) ? transformValue(raw, clipsText ? "text" : "background", base) : transformValue(raw, "none", base);
      } else if (role) {
        if (role === "background" && masked) role = "text";
        value = transformColorValue(raw, role);
      } else if (/url\(/i.test(raw)) {
        value = transformValue(raw, "none", base);
      }
      const priority = style.getPropertyPriority(name);
      text += `${name}: ${value}${priority ? " !important" : ""}; `;
    }
    return text;
  }

  const prelude = (rule) => {
    const type = rule.constructor && rule.constructor.name;
    if (type === "CSSMediaRule") return `@media ${rule.media.mediaText}`;
    if (type === "CSSSupportsRule") return `@supports ${rule.conditionText}`;
    if (type === "CSSLayerBlockRule") return `@layer ${rule.name}`;
    const text = rule.cssText;
    const brace = text.indexOf("{");
    return brace === -1 ? null : text.slice(0, brace).trim();
  };

  /// Copies a list of rules: style rules with their colors moved, in grouping rules with the same conditions.
  /// Keyframes that animate a color are copied whole, as a later `@keyframes` replaces the page's; while an
  /// `@scope` wraps the copies they go to `outside`, as `@scope` cannot hold them.
  function copyRules(rules, base, outside) {
    let text = "";
    for (const rule of rules) {
      let inner = "";
      const type = rule.constructor && rule.constructor.name;
      if (rule.selectorText !== undefined && rule.style) {
        const declarations = copyDeclarations(rule.style, base, false);
        const nested = rule.cssRules && rule.cssRules.length ? copyRules(rule.cssRules, base, outside) : "";
        if (declarations || nested) inner = `${rule.selectorText} { ${declarations}${nested} }\n`;
      } else if (type === "CSSNestedDeclarations") {
        inner = copyDeclarations(rule.style, base, false);
      } else if (type === "CSSImportRule" || rule.type === 3) {
        let sheet = null;
        try {
          sheet = rule.styleSheet;
        } catch (e) {}
        const rules = sheet && readRules(sheet);
        if (rules) {
          const media = rule.media && rule.media.mediaText;
          const copied = copyRules(rules, sheet.href || base, outside);
          inner = media ? `@media ${media} { ${copied} }\n` : copied;
        }
      } else if (type === "CSSKeyframesRule" || rule.type === 7) {
        let frames = "";
        let colored = false;
        for (const frame of rule.cssRules) {
          for (let index = 0; index < frame.style.length && !colored; index++) {
            colored = !!COLOR_PROPERTIES[frame.style[index]];
          }
          frames += `${frame.keyText} { ${copyDeclarations(frame.style, base, true)}}\n`;
        }
        if (colored) {
          const copy = `@keyframes ${CSS.escape(rule.name)} { ${frames} }\n`;
          if (state.scoped) outside.push(copy);
          else inner = copy;
        }
      } else if (rule.cssRules && type !== "CSSFontFeatureValuesRule") {
        const head = prelude(rule);
        const copied = copyRules(rule.cssRules, base, outside);
        if (head && copied) inner = `${head} { ${copied} }\n`;
      }
      text += inner;
    }
    return text;
  }

  /// The sheet's rules; a sheet from another origin is read from its text once fetched, or null until then.
  const fetchedRules = new Map();
  const fetching = new Set();
  function readRules(sheet) {
    try {
      return sheet.cssRules;
    } catch (e) {
      const href = sheet.href;
      if (!href) return null;
      if (!fetchedRules.has(href)) {
        fetchedRules.set(href, null);
        fetching.add(href);
        fetch(href, { mode: "cors", credentials: "omit" })
          .then((response) => (response.ok ? response.text() : Promise.reject()))
          .then((css) => {
            let copy;
            try {
              copy = new CSSStyleSheet({ baseURL: href });
            } catch (e) {
              copy = new CSSStyleSheet();
            }
            copy.replaceSync(css.replace(/@import[^;]*;/gi, ""));
            fetchedRules.set(href, copy.cssRules);
            scheduleRules();
          })
          .catch(() => {})
          .finally(() => {
            fetching.delete(href);
            lift();
          });
      }
      return fetchedRules.get(href);
    }
  }

  // MARK: Sheets of our own

  /// A style sheet in `root` (the document or a shadow root), adopted when the engine can, else a <style>. It
  /// applies to the screen only, so printing shows the page's own colors.
  function makeSheet(root, css) {
    try {
      const sheet = new CSSStyleSheet({ media: "screen" });
      sheet.replaceSync(css);
      root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
      return {
        sheet,
        root,
        set(text) {
          sheet.replaceSync(text);
        },
        attach() {
          if (!root.adoptedStyleSheets.includes(sheet)) root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
        },
        remove() {
          root.adoptedStyleSheets = root.adoptedStyleSheets.filter((item) => item !== sheet);
        },
      };
    } catch (e) {
      const style = document.createElement("style");
      style.media = "screen";
      style.textContent = css;
      const parent = root === document ? document.head || document.documentElement : root;
      parent.appendChild(style);
      return {
        get sheet() {
          return style.sheet;
        },
        root,
        set(text) {
          style.textContent = text;
        },
        attach() {
          if (!style.isConnected) (root === document ? document.head || document.documentElement : root).appendChild(style);
        },
        remove() {
          style.remove();
        },
      };
    }
  }

  const BASE_CSS = ":root { color-scheme: dark !important; }";
  /// Over a page whose own light colors would draw before their dark copies are ready: an empty dark page. A frame
  /// shows the page around it instead.
  const VEIL_CSS =
    (window === window.top ? ":root { background: rgb(30, 30, 30) !important; } " : "") +
    "body { opacity: 0 !important; transition: none !important; }";
  /// The longest the veil stays after the last style sheet came, and waits for the elements once all are copied,
  /// in milliseconds.
  const VEIL_LIMIT = 3000;
  const VEIL_ELEMENTS_LIMIT = 250;
  const FIX_CSS =
    "[data-oa-adm-img] { filter: invert(0.88) hue-rotate(180deg) !important; }\n" +
    "[data-oa-adm-blend] { mix-blend-mode: normal !important; }\n";

  const state = {
    wanted: false,
    verdict: "off",
    base: null,
    veil: null,
    veilTimer: 0,
    veilLimit: 0,
    fixes: null,
    /// Each root's copy of its rules, by root.
    copies: new Map(),
    observers: [],
    /// Links whose sheet has loaded or failed.
    sheetsDone: new WeakSet(),
    fixClasses: new Map(),
    fixedElements: new Set(),
    ruleCounts: "",
    timer: 0,
    /// Cancels the next copy of the rules, while one waits.
    rulesPending: null,
    /// When the rules were last copied, and how long it took.
    rulesBuilt: -Infinity,
    rulesCost: 0,
    elementsPending: 0,
    queue: [],
    head: 0,
    queued: new WeakSet(),
    scoped: false,
    checkedLoad: false,
    picturesPending: 0,
    /// Each theme-color meta changed: the page's own value and the one written in its place.
    themeColors: new Map(),
    /// "settled" went out since the last change.
    notified: true,
  };

  function post(message) {
    try {
      window.webkit.messageHandlers.openArcAdaptiveDarkMode.postMessage(message);
    } catch (e) {}
  }

  const ownSheets = () => [state.base, state.veil, state.fixes, ...state.copies.values()].filter(Boolean);

  /// Runs `body` with the page as it is without this script's styles.
  function withoutOwnStyles(body) {
    const sheets = ownSheets()
      .map((own) => own.sheet)
      .filter(Boolean);
    sheets.forEach((sheet) => (sheet.disabled = true));
    try {
      return body();
    } finally {
      sheets.forEach((sheet) => (sheet.disabled = false));
    }
  }

  // MARK: Deciding

  /// The color schemes the page declares: its meta tag, and `color-scheme` on the root and the body.
  function declaredSchemes() {
    const tokens = new Set();
    for (const meta of document.querySelectorAll('meta[name="color-scheme" i]')) {
      (meta.content || "").toLowerCase().split(/[\s,]+/).forEach((token) => token && tokens.add(token));
    }
    withoutOwnStyles(() => {
      for (const node of [document.documentElement, document.body]) {
        if (!node) continue;
        (getComputedStyle(node).colorScheme || "").toLowerCase().split(/\s+/).forEach((token) => token && tokens.add(token));
      }
    });
    return tokens;
  }

  const SKIPPED_TAGS = /^(?:IMG|VIDEO|CANVAS|PICTURE|IFRAME|EMBED|OBJECT|SVG|OPENARC-TOOLS|OPENARC-VIDEO-VIEWER)$/i;

  /// Whether the page shows mostly dark backgrounds: the root's, and what is behind a grid of points.
  function looksDark() {
    return withoutOwnStyles(() => {
      const background = (node) => parseColor(getComputedStyle(node).backgroundColor);
      let root = null;
      for (const node of [document.body, document.documentElement]) {
        const color = node && background(node);
        if (color && color.a > 0.5) {
          root = color;
          break;
        }
      }
      const samples = [];
      if (document.body && innerWidth > 0 && innerHeight > 0) {
        for (let y = 1; y <= 4; y++) {
          for (let x = 1; x <= 4; x++) {
            const px = (innerWidth * x) / 5;
            const py = (innerHeight * y) / 5;
            // The stack at the point, top first. A stretched link's pseudo-element answers for a whole card, so
            // only elements whose own box holds the point count.
            let found = null;
            let first = true;
            const stack = document.elementsFromPoint ? document.elementsFromPoint(px, py) : [document.elementFromPoint(px, py)];
            for (const node of stack) {
              if (!node) continue;
              const box = node.getBoundingClientRect();
              if (px < box.left || px > box.right || py < box.top || py > box.bottom) continue;
              if (SKIPPED_TAGS.test(node.tagName) || (first && coveredByPicture(node, px, py))) {
                found = "picture";
                break;
              }
              first = false;
              const color = background(node);
              if (color && color.a > 0.5) {
                found = color;
                break;
              }
            }
            if (found !== "picture") samples.push(found || root || WHITE);
          }
        }
      }
      // The page's own background counts as much as a quarter of the points.
      for (let index = 0; index < 4 || !samples.length; index++) samples.push(root || WHITE);
      const lightness = samples.reduce((sum, color) => sum + oklch(color)[0], 0) / samples.length;
      return lightness < 0.5;
    });
  }

  /// Whether a picture inside the hit element covers the point: pictures that take no pointer events are not
  /// hit, and the element's own background lies under them.
  function coveredByPicture(node, x, y) {
    if (!node || node.nodeType !== 1) return false;
    const pictures = node.querySelectorAll("img, picture, video, canvas, svg, iframe");
    for (let index = 0; index < pictures.length && index < 40; index++) {
      const box = pictures[index].getBoundingClientRect();
      if (x >= box.left && x <= box.right && y >= box.top && y <= box.bottom) return true;
    }
    return false;
  }

  /// "media-document", "supports-dark", "light-only", "dark-already" or "on".
  function decide() {
    // A picture or a video opened by itself: the engine draws it on its own backdrop.
    const type = (document.contentType || "").toLowerCase();
    if (/^(?:image|video|audio)\//.test(type) && type !== "image/svg+xml") return "media-document";
    const schemes = declaredSchemes();
    if (schemes.has("dark")) return "supports-dark";
    if (schemes.has("only") && schemes.has("light")) return "light-only";
    if (document.body && looksDark()) return "dark-already";
    return "on";
  }

  // MARK: Turning on and off

  api.set = function (on) {
    state.wanted = !!on;
    if (!on) {
      stop();
      state.verdict = "off";
      return state.verdict;
    }
    if (state.verdict === "on") return "on";
    if (!document.body) {
      start();
      return "on";
    }
    state.verdict = decide();
    if (state.verdict === "on") {
      start();
      apply();
    } else {
      stop();
    }
    return state.verdict;
  };

  api.state = () => state.verdict;
  /// No element, rule or picture waits to be fixed.
  api.isSettled = () =>
    !state.elementsPending && !state.rulesPending && state.head >= state.queue.length && !state.picturesPending;

  /// From the start of a document (WebKit): `configuration` is {enabled, dark, excludedHosts}; the site is the
  /// top frame's.
  api.boot = function (configuration) {
    const host = topHost();
    const on =
      !!configuration.enabled && !!configuration.dark && !!host && !(configuration.excludedHosts || []).includes(host);
    post("ready");
    // Kept by the engine as it was left, a document comes back without starting again.
    window.addEventListener("pageshow", (event) => event.persisted && post("shown"));
    if (!on) return post("shown");
    if (document.body) {
      api.set(true);
    } else {
      state.wanted = true;
      start();
    }
  };

  function topHost() {
    let origin = location.origin;
    try {
      const ancestors = location.ancestorOrigins;
      if (ancestors && ancestors.length) origin = ancestors[ancestors.length - 1];
    } catch (e) {}
    try {
      const host = new URL(origin).hostname.toLowerCase();
      return host.startsWith("www.") ? host.slice(4) : host;
    } catch (e) {
      return null;
    }
  }

  /// The dark color scheme first, so the canvas is dark before the page draws; the rest once there is a body.
  function start() {
    if (!state.base) state.base = makeSheet(document, BASE_CSS);
    state.verdict = "on";
    if (document.body) return;
    state.veil = makeSheet(document, VEIL_CSS);
    // A sheet's rules can apply a moment before its event, and the copies start with the event.
    for (const type of ["load", "error"]) document.addEventListener(type, sheetArrived, true);
    const observer = new MutationObserver(() => {
      if (!document.body) return;
      observer.disconnect();
      settle();
    });
    observer.observe(document, { childList: true, subtree: true });
    state.observers.push(observer);
    document.addEventListener("DOMContentLoaded", settle, { once: true });
  }

  /// Shows the page once its colors are dark: its sheets are copied and its elements fixed, or have had long enough.
  function lift(force) {
    if (!state.veil) return;
    if (!force) {
      if (!state.fixes || state.rulesPending || waitsForSheets()) return;
      if (state.head < state.queue.length) {
        if (!state.veilTimer) state.veilTimer = setTimeout(() => lift(true), VEIL_ELEMENTS_LIMIT);
        return;
      }
    }
    clearTimeout(state.veilTimer);
    clearTimeout(state.veilLimit);
    state.veilTimer = 0;
    state.veilLimit = 0;
    // Its sheets are here now: a page that turned out to have a dark theme shows as itself from the start.
    const verdict = decide();
    if (verdict !== "on") {
      stop();
      state.verdict = verdict;
      post("shown");
      return;
    }
    state.veil.remove();
    state.veil = null;
    post("shown");
  }

  function limitVeil() {
    clearTimeout(state.veilLimit);
    state.veilLimit = state.veil ? setTimeout(() => lift(true), VEIL_LIMIT) : 0;
  }

  function sheetArrived(event) {
    if (!event.target || event.target.nodeName !== "LINK") return;
    state.sheetsDone.add(event.target);
    if (state.veilLimit) limitVeil();
    if (event.type === "error") lift();
  }

  /// Whether a sheet the engine holds the first drawing for has not arrived, or its copy is still being fetched.
  function waitsForSheets() {
    for (const link of document.querySelectorAll('head link[rel~="stylesheet" i][href]')) {
      if (link.disabled || /\balternate\b/i.test(link.rel) || state.sheetsDone.has(link)) continue;
      if ((link.media && !matchMedia(link.media).matches) || (link.type && !/^text\/css\b/i.test(link.type))) continue;
      return true;
    }
    return fetching.size > 0;
  }

  /// Decides once there is a body, and again when the page has loaded and drawn its content.
  function settle() {
    if (!state.wanted || state.fixes) return;
    state.verdict = decide();
    if (state.verdict !== "on") {
      stop();
      post("shown");
      return;
    }
    limitVeil();
    apply();
  }

  function recheckAfterLoad() {
    if (state.checkedLoad || !state.wanted || state.verdict !== "on") return;
    state.checkedLoad = true;
    const verdict = decide();
    if (verdict !== "on") {
      stop();
      state.verdict = verdict;
    }
  }

  function apply() {
    if (!state.base) state.base = makeSheet(document, BASE_CSS);
    if (!state.fixes) state.fixes = makeSheet(document, FIX_CSS);
    state.base.attach();
    state.fixes.attach();
    buildRules();
    observe(document);
    state.notified = false;
    for (const meta of document.querySelectorAll('meta[name="theme-color" i]')) adaptThemeColor(meta);
    enqueue(document.documentElement);
    if (document.readyState === "complete") setTimeout(recheckAfterLoad, 300);
    else window.addEventListener("load", () => setTimeout(recheckAfterLoad, 300), { once: true });
    if (!state.timer) state.timer = setInterval(watch, 1000);
  }

  function stop() {
    const wasOn = !!state.fixes;
    state.observers.forEach((observer) => observer.disconnect());
    state.observers = [];
    clearInterval(state.timer);
    clearTimeout(state.elementsPending);
    if (state.rulesPending) state.rulesPending();
    state.timer = 0;
    state.elementsPending = 0;
    clearTimeout(state.veilTimer);
    clearTimeout(state.veilLimit);
    state.veilTimer = 0;
    state.veilLimit = 0;
    for (const type of ["load", "error"]) document.removeEventListener(type, sheetArrived, true);
    ownSheets().forEach((own) => own.remove());
    for (const own of state.copies.values()) own.remove();
    state.base = null;
    state.veil = null;
    state.fixes = null;
    state.copies = new Map();
    state.fixClasses = new Map();
    state.ruleCounts = "";
    state.queue = [];
    state.head = 0;
    state.queued = new WeakSet();
    state.scoped = false;
    state.checkedLoad = false;
    for (const element of state.fixedElements) {
      element.removeAttribute("data-oa-adm");
      element.removeAttribute("data-oa-adm-img");
      element.removeAttribute("data-oa-adm-blend");
      element.removeAttribute("data-oa-adm-own");
    }
    state.fixedElements = new Set();
    for (const [meta, colors] of state.themeColors) {
      if (meta.getAttribute("content") === colors.written) meta.setAttribute("content", colors.original);
    }
    state.themeColors = new Map();
    if (wasOn) post("settled");
  }

  /// The browser's chrome takes `theme-color`: it turns dark as the page's background does. A value the page sets
  /// later is adapted again; turning off puts back the page's own unless the page changed it meanwhile.
  function adaptThemeColor(meta) {
    if (!/^theme-color$/i.test(meta.getAttribute("name") || "")) return;
    const content = meta.getAttribute("content") || "";
    const known = state.themeColors.get(meta);
    if (known && known.written === content) return;
    const color = parseColor(content.trim());
    if (!color) return;
    const written = serialize(transform(color, "background"));
    state.themeColors.set(meta, { original: content, written });
    if (written !== content) meta.setAttribute("content", written);
  }

  // MARK: Rules

  /// The open shadow roots found so far, which get copies of their own sheets.
  const roots = () => [...state.copies.keys()];

  function sheetsOf(root) {
    const sheets = [];
    const add = (sheet) => {
      if (sheet && !ownSheets().some((own) => own.sheet === sheet)) sheets.push(sheet);
    };
    for (const sheet of root.styleSheets || []) add(sheet);
    for (const sheet of root.adoptedStyleSheets || []) add(sheet);
    return sheets;
  }

  /// Copies every root's rules again.
  function buildRules() {
    if (!state.copies.has(document)) state.copies.set(document, null);
    const counts = [];
    for (const root of roots()) {
      const outside = [];
      let text = "";
      for (const sheet of sheetsOf(root)) {
        if (sheet.disabled) continue;
        const rules = readRules(sheet);
        counts.push(rules ? rules.length : -1);
        if (!rules) continue;
        const media = sheet.media && sheet.media.mediaText;
        const copied = copyRules(rules, sheet.href || document.baseURI, outside);
        text += media && media !== "all" ? `@media ${media} { ${copied} }\n` : copied;
      }
      // An element with its own scheme (`light dark`, `light only`) keeps the page's colors.
      if (root === document && state.scoped && typeof CSSScopeRule !== "undefined") {
        text = `@scope (:root) to ([data-oa-adm-own]) { ${text} }\n`;
      }
      text = outside.join("") + text;
      let own = state.copies.get(root);
      if (!own) {
        own = makeSheet(root, text);
        state.copies.set(root, own);
      } else {
        own.set(text);
        own.attach();
      }
    }
    state.ruleCounts = counts.join(",");
  }

  /// Copies the rules again before the next frame draws the page's own light colors. Copies that take long, or
  /// come one after another, are spaced out, so a page adding sheets stays responsive.
  function scheduleRules() {
    if (state.rulesPending || !state.fixes) return;
    let frame = 0;
    let timer = 0;
    const cancel = () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
      state.rulesPending = null;
    };
    const run = () => {
      cancel();
      if (!state.fixes) return;
      const started = performance.now();
      buildRules();
      state.rulesBuilt = performance.now();
      state.rulesCost = state.rulesBuilt - started;
      enqueue(document.documentElement);
    };
    const wait = Math.min(state.rulesCost * 8, 120) - (performance.now() - state.rulesBuilt);
    if (wait <= 0) frame = requestAnimationFrame(run);
    // A page out of sight draws no frames.
    timer = setTimeout(run, wait <= 0 ? 120 : wait);
    state.rulesPending = cancel;
  }

  /// Sheets that frameworks fill through CSSOM, and pages that replace `adoptedStyleSheets`, change without a
  /// mutation: a cheap count each second catches them.
  function watch() {
    if (!state.fixes || document.hidden) return;
    for (const own of [state.base, state.fixes, ...state.copies.values()]) own && own.attach();
    const counts = [];
    for (const root of roots()) {
      for (const sheet of sheetsOf(root)) {
        if (sheet.disabled) continue;
        let rules = null;
        try {
          rules = sheet.cssRules;
        } catch (e) {
          rules = fetchedRules.get(sheet.href);
        }
        counts.push(rules ? rules.length : -1);
      }
    }
    if (counts.join(",") !== state.ruleCounts) scheduleRules();
  }

  // MARK: Elements

  function observe(root) {
    const observer = new MutationObserver((records) => {
      let sheets = false;
      for (const record of records) {
        if (record.type === "attributes") {
          if (record.target.nodeType === 1 && !/^data-oa-adm/.test(record.attributeName)) enqueue(record.target, 1);
          continue;
        }
        const target = record.target;
        if (target.nodeName === "STYLE" || (target.parentNode && target.parentNode.nodeName === "STYLE")) sheets = true;
        for (const node of record.addedNodes) {
          if (node.nodeType === 1) {
            if (node.nodeName === "STYLE" || (node.nodeName === "LINK" && /stylesheet/i.test(node.rel))) sheets = true;
            enqueue(node);
          } else if (node.nodeType === 3 && node.parentElement) {
            enqueue(node.parentElement, 0);
          }
        }
        for (const node of record.removedNodes) {
          if (node.nodeName === "STYLE" || node.nodeName === "LINK") sheets = true;
        }
      }
      if (sheets) scheduleRules();
    });
    observer.observe(root, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: [
        "style",
        "class",
        "src",
        "srcset",
        "fill",
        "stroke",
        "bgcolor",
        "color",
        "media",
        "disabled",
        "content",
      ],
    });
    state.observers.push(observer);
    if (root === document) {
      document.addEventListener(
        "load",
        (event) => {
          const target = event.target;
          if (!state.fixes || !target || target.nodeType !== 1) return;
          if (target.nodeName === "LINK") scheduleRules();
          else if (target.nodeName === "IMG") checkImage(target);
        },
        true
      );
    }
  }

  /// Queues an element and, unless `depth` says otherwise, everything inside it, shadow roots included.
  function enqueue(element, depth) {
    if (!element || state.queued.has(element)) return;
    state.queued.add(element);
    state.queue.push([element, depth === undefined ? Infinity : depth]);
    if (!state.elementsPending) {
      state.elementsPending = setTimeout(drain, 0);
    }
  }

  /// Fixes queued elements in slices of a few milliseconds, so a large page stays responsive.
  function drain() {
    state.elementsPending = 0;
    if (!state.fixes) return;
    const deadline = performance.now() + 12;
    const backgrounds = new Map();
    while (state.head < state.queue.length && performance.now() < deadline) {
      const [element, depth] = state.queue[state.head++];
      state.queued.delete(element);
      walk(element, depth, backgrounds, deadline);
    }
    if (state.head < state.queue.length) {
      state.elementsPending = setTimeout(drain, 16);
    } else {
      state.queue = [];
      state.head = 0;
      lift();
      // Under the veil the page's sheets are still to come, and another pass with them.
      if (!state.notified && !state.veil) {
        state.notified = true;
        post("settled");
      }
    }
  }

  function walk(start, depth, backgrounds, deadline) {
    const stack = [[start, depth]];
    while (stack.length) {
      const [element, left] = stack.pop();
      if (!element.isConnected) continue;
      if (/^OPENARC-(?:TOOLS|VIDEO-VIEWER)$/.test(element.nodeName)) continue;
      const own = fix(element, backgrounds);
      if (own || left <= 0) continue;
      if (element.shadowRoot && !state.copies.has(element.shadowRoot)) adoptShadowRoot(element.shadowRoot);
      const children = element.shadowRoot ? [...element.children, ...element.shadowRoot.children] : element.children;
      for (let index = children.length - 1; index >= 0; index--) stack.push([children[index], left - 1]);
      // Past the slice, the rest waits for the next one.
      if (performance.now() > deadline && stack.length) {
        for (const [rest, restDepth] of stack) {
          if (!state.queued.has(rest)) {
            state.queued.add(rest);
            state.queue.push([rest, restDepth]);
          }
        }
        return;
      }
    }
  }

  function adoptShadowRoot(root) {
    state.copies.set(root, null);
    try {
      if (state.fixes && state.fixes.sheet && !state.fixes.sheet.ownerNode) {
        root.adoptedStyleSheets = [...root.adoptedStyleSheets, state.fixes.sheet];
      }
    } catch (e) {}
    observe(root);
    scheduleRules();
  }

  const textOf = (element) => {
    for (const node of element.childNodes) {
      if (node.nodeType === 3 && node.nodeValue.trim()) return true;
    }
    return false;
  };

  /// The opaque color behind an element after this script's changes; null over a picture.
  function backdrop(element, backgrounds) {
    if (!element || element.nodeType !== 1) return CANVAS;
    if (backgrounds.has(element)) return backgrounds.get(element);
    const style = getComputedStyle(element);
    let result;
    if (/url\(/i.test(style.backgroundImage)) {
      result = null;
    } else {
      const parent = element.parentElement || (element.parentNode && element.parentNode.host) || null;
      const below = parent ? backdrop(parent, backgrounds) : CANVAS;
      const color = parseColor(style.backgroundColor);
      result = !color || color.a === 0 ? below : below === null ? (color.a > 0.9 ? color : null) : over(color, below);
    }
    backgrounds.set(element, result);
    return result;
  }

  const SHAPES = /^(?:path|circle|rect|ellipse|line|polyline|polygon|text|tspan|use)$/i;

  /// Corrects what the copied rules did not reach. Answers true when the element keeps its own colors.
  function fix(element, backgrounds) {
    if (element.nodeName === "META") {
      adaptThemeColor(element);
      return false;
    }
    if (element.hasAttribute("data-oa-adm-own")) return true;
    // The element is read as the page and the copies style it, without this pass's earlier fix.
    if (element.hasAttribute("data-oa-adm")) element.removeAttribute("data-oa-adm");
    const style = getComputedStyle(element);
    if (element !== document.documentElement) {
      const scheme = (style.colorScheme || "").toLowerCase();
      if ((/\bdark\b/.test(scheme) && scheme !== "dark") || (/\bonly\b/.test(scheme) && /\blight\b/.test(scheme))) {
        mark(element, "data-oa-adm-own", "");
        if (!state.scoped) {
          state.scoped = true;
          scheduleRules();
        }
        return true;
      }
    }
    const tag = element.nodeName;
    if (style.mixBlendMode && style.mixBlendMode !== "normal" && !element.hasAttribute("data-oa-adm-blend")) {
      mark(element, "data-oa-adm-blend", "");
    }
    if (tag === "IMG") {
      checkImage(element);
      return false;
    }
    if (/^(?:VIDEO|CANVAS|IFRAME|EMBED|OBJECT)$/.test(tag)) return false;
    const isSVG = element instanceof SVGElement;
    const changes = [];
    if (!isSVG || tag === "svg" || tag === "foreignObject") {
      const background = parseColor(style.backgroundColor);
      if (background && background.a > 0) {
        const masked =
          (style.maskImage && style.maskImage !== "none") || (style.webkitMaskImage && style.webkitMaskImage !== "none");
        const moved = transform(background, masked ? "text" : "background");
        if (moved !== background) changes.push(`background-color: ${serialize(moved)} !important`);
      }
      // A filled border image can be the page background even with zero border widths.
      // Read the computed gradient so custom properties in its stops have resolved.
      const source = style.borderImageSource;
      if (/^(?:repeating-)?(?:linear|radial|conic)-gradient\(/i.test(source) && /\bfill\b/.test(style.borderImageSlice)) {
        const moved = transformValue(source, "background", null);
        if (moved !== source) changes.push(`border-image-source: ${moved} !important`);
      }
      for (const side of ["Top", "Right", "Bottom", "Left"]) {
        if (!(parseFloat(style[`border${side}Width`]) > 0)) continue;
        const border = parseColor(style[`border${side}Color`]);
        if (border && border.a > 0 && oklch(border)[0] > 0.72) {
          changes.push(`border-${side.toLowerCase()}-color: ${serialize(transform(border, "border"))} !important`);
        }
      }
      if (/url\(/i.test(style.backgroundImage) && !element.textContent.trim()) checkBackgroundImage(element, style);
    }
    if (isSVG && SHAPES.test(tag)) {
      for (const property of ["fill", "stroke"]) {
        const paint = parseColor(style[property]);
        const moved = paint && transform(paint, "paint");
        if (moved && moved !== paint) changes.push(`${property}: ${serialize(moved)} !important`);
      }
    }
    if (changes.length) setFix(element, changes);
    backgrounds.delete(element);
    if (!isSVG && textOf(element)) {
      const color = parseColor(style.color);
      const behind = color && color.a > 0 ? backdrop(element, backgrounds) : null;
      if (behind) {
        const size = parseFloat(style.fontSize) || 16;
        const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
        const moved = withContrast(transform(color, "text"), behind, large ? 3 : 4.5);
        if (Math.abs(moved.r - color.r) + Math.abs(moved.g - color.g) + Math.abs(moved.b - color.b) > 6) {
          changes.push(`color: ${serialize(moved)} !important`);
          setFix(element, changes);
        }
      }
    }
    return false;
  }

  /// Gives the element the class of fixes `changes` names, adding its rule the first time.
  function setFix(element, changes) {
    const key = changes.join("; ");
    let name = state.fixClasses.get(key);
    if (!name) {
      name = String(state.fixClasses.size + 1);
      state.fixClasses.set(key, name);
      try {
        state.fixes.sheet.insertRule(`[data-oa-adm="${name}"] { ${key}; }`, state.fixes.sheet.cssRules.length);
      } catch (e) {}
    }
    mark(element, "data-oa-adm", name);
  }

  function mark(element, attribute, value) {
    element.setAttribute(attribute, value);
    state.fixedElements.add(element);
  }

  // MARK: Pictures

  const verdicts = new Map();
  /// Each picture's size in CSS pixels, by URL, once it has been read.
  const pictureSizes = new Map();
  const PICTURE_LIMIT = 360 * 360;

  function checkImage(image) {
    const url = image.currentSrc || image.src;
    if (!url || !image.complete || !image.naturalWidth) return;
    const box = image.getBoundingClientRect();
    const width = box.width || image.naturalWidth;
    const height = box.height || image.naturalHeight;
    if (width * height > PICTURE_LIMIT || width < 6 || height < 6) return;
    state.picturesPending++;
    verdict(url, image).then((invert) => {
      state.picturesPending--;
      if (!state.fixes || !image.isConnected || (image.currentSrc || image.src) !== url) return;
      if (invert) mark(image, "data-oa-adm-img", "");
      else image.removeAttribute("data-oa-adm-img");
    });
  }

  function checkBackgroundImage(element, style) {
    const box = element.getBoundingClientRect();
    if (box.width * box.height > 96 * 96 || box.width < 6 || box.height < 6) return;
    const match = /url\((["']?)(.*?)\1\)/i.exec(style.backgroundImage);
    if (!match || /,\s*url\(/i.test(style.backgroundImage)) return;
    let url;
    try {
      url = new URL(match[2], document.baseURI).href;
    } catch (e) {
      return;
    }
    state.picturesPending++;
    verdict(url, null).then((invert) => {
      state.picturesPending--;
      if (state.fixes && invert && element.isConnected && !tiles(element, url)) mark(element, "data-oa-adm-img", "");
    });
  }

  /// Whether the element's background picture repeats as tiles across its box. WebKit's own mode never inverts
  /// tiles: they are patterns and textures, not glyphs.
  function tiles(element, url) {
    const size = pictureSizes.get(url);
    const style = getComputedStyle(element);
    if (!size || style.backgroundSize.includes(",")) return false;
    const box = element.getBoundingClientRect();
    const width = box.width - (parseFloat(style.borderLeftWidth) || 0) - (parseFloat(style.borderRightWidth) || 0);
    const height = box.height - (parseFloat(style.borderTopWidth) || 0) - (parseFloat(style.borderBottomWidth) || 0);
    const parts = style.backgroundSize.trim().split(/\s+/);
    if (parts[0] === "cover" || parts[0] === "contain") return false;
    const length = (part, whole) =>
      !part || part === "auto" ? null : part.endsWith("%") ? (parseFloat(part) / 100) * whole : parseFloat(part);
    let tileWidth = length(parts[0], width);
    let tileHeight = length(parts[1], height);
    if (tileWidth === null && tileHeight === null) {
      tileWidth = size.width;
      tileHeight = size.height;
    } else if (tileWidth === null) {
      tileWidth = (tileHeight * size.width) / size.height;
    } else if (tileHeight === null) {
      tileHeight = (tileWidth * size.height) / size.width;
    }
    const repeat = style.backgroundRepeat.trim().split(/\s+/);
    const repeatX = repeat[0] === "repeat-y" ? "no-repeat" : repeat[0] === "repeat-x" ? "repeat" : repeat[0];
    const repeatY =
      repeat[0] === "repeat-x" ? "no-repeat" : repeat[0] === "repeat-y" ? "repeat" : repeat[1] || repeat[0];
    return (
      (repeatX !== "no-repeat" && tileWidth > 0 && tileWidth < width - 1) ||
      (repeatY !== "no-repeat" && tileHeight > 0 && tileHeight < height - 1)
    );
  }

  /// Whether a picture is a glyph or a logo that would vanish on a dark page: read from its pixels, through the
  /// page's own element when it can be read, else a copy loaded with CORS. Pictures that cannot be read stay.
  function verdict(url, element) {
    if (verdicts.has(url)) return verdicts.get(url);
    const read = (source) => {
      const width = source.naturalWidth || source.width;
      const height = source.naturalHeight || source.height;
      if (width && height) pictureSizes.set(url, { width, height });
      try {
        return classify(source);
      } catch (e) {
        return undefined;
      }
    };
    const promise = new Promise((resolve) => {
      const first = element ? read(element) : undefined;
      if (first !== undefined) return resolve(first);
      const copy = new Image();
      copy.crossOrigin = "anonymous";
      copy.decoding = "async";
      copy.onload = () => resolve(read(copy) || false);
      copy.onerror = () => resolve(false);
      copy.src = url;
    });
    verdicts.set(url, promise);
    return promise;
  }

  /// A histogram of the picture at 40 pixels: a mostly dark glyph on transparency with little color, or a small
  /// black-and-white picture on white with few colors, gets inverted. Throws when the picture cannot be read.
  function classify(source) {
    const width = source.naturalWidth || source.width;
    const height = source.naturalHeight || source.height;
    if (!width || !height) return false;
    const scale = Math.min(1, 40 / Math.max(width, height));
    const w = Math.max(1, Math.round(width * scale));
    const h = Math.max(1, Math.round(height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    context.drawImage(source, 0, 0, w, h);
    const data = context.getImageData(0, 0, w, h).data;
    let transparent = 0;
    let dark = 0;
    let light = 0;
    let colorful = 0;
    const buckets = new Set();
    const total = w * h;
    for (let index = 0; index < data.length; index += 4) {
      if (data[index + 3] < 32) {
        transparent++;
        continue;
      }
      const r = data[index];
      const g = data[index + 1];
      const b = data[index + 2];
      const lightness = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
      if (Math.max(r, g, b) - Math.min(r, g, b) > 48) colorful++;
      if (lightness < 0.4) dark++;
      else if (lightness > 0.8) light++;
      buckets.add(((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5));
    }
    const opaque = total - transparent;
    if (opaque < total * 0.02) return false;
    // On transparency the inversion keeps hues, so a dark wordmark with a colored mark still reads.
    if (transparent / total > 0.15) return dark / opaque > 0.5 && colorful / opaque < 0.35;
    return colorful / opaque < 0.12 && light / opaque > 0.55 && dark / opaque > 0.06 && buckets.size <= 24;
  }
})()
