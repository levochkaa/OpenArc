package com.levochkaa.openarc.engine.page

import android.content.res.AssetManager

/**
 * The page side of reader mode, translation and page colors. [read] returns a script of the iOS app by its file name;
 * the app carries them as assets, so both phones run the same text.
 *
 * Scripts report by `CHANNEL.postMessage(json)`: the engine puts an object of that name in the page's world, or in a
 * world of its own where it has one.
 */
class PageScripts(
    private val reportsColors: Boolean = true,
    /** Whether the page tells if it leaves a pinch to the browser, for an engine that does not know. */
    private val reportsPinch: Boolean = false,
    private val read: (String) -> String,
) {
    constructor(assets: AssetManager, reportsColors: Boolean = true, reportsPinch: Boolean = false) :
        this(reportsColors, reportsPinch, { name -> assets.open(name).bufferedReader().use { it.readText() } })

    /** A function that sets a main document up once it is parsed. Running it again changes nothing. */
    val document: String by lazy {
        val files = listOf("Readability.js", "Readability-readerable.js", "BrowserMobilePageTools.js")
        val tools = (if (reportsPinch) files + "BrowserMobilePinch.js" else files).map(read).joinToString("\n;\n")
        check(WEBKIT_POST in tools) { "The page tools changed how they report" }
        val parts = listOfNotNull(
            tools.replace(WEBKIT_POST, "$CHANNEL.postMessage(JSON.stringify(reported(message)))"),
            "window.__openArcPageTools.Readability = Readability;",
            TEXT_WIDTH,
            OBSERVER.takeIf { reportsColors },
        )
        "(function () {\nif (window.__openArcPageTools) return;\nlet reported = (message) => message;\n${parts.joinToString("\n;\n")}\n})"
    }

    companion object {
        const val CHANNEL = "openArcPageTools"

        /** Has a page report its colors if they changed; a page that comes back to the screen does so by itself. */
        const val REPORT_COLORS = "window.__openArcPageObserver && window.__openArcPageObserver()"
        private const val WEBKIT_POST = "window.webkit.messageHandlers.openArcPageTools.postMessage(message)"

        /** A plain text says no width, and Chromium lays it out for a desktop's: letters too small to read. */
        private const val TEXT_WIDTH = """if (/^(text\/(?!html)|application\/json)/.test(document.contentType) && document.head &&
    document.querySelector("body > pre") && !document.querySelector('meta[name="viewport"]')) {
  const meta = document.createElement("meta");
  meta.name = "viewport";
  meta.content = "width=device-width";
  document.head.append(meta);
}"""

        /** What WebKit tells the iOS app itself: the page's theme color and background, and whether it plays sound. */
        private const val OBSERVER = """(function () {
  "use strict";
  if (window.__openArcPageObserver) return;
  const post = (message) => {
    try { $CHANNEL.postMessage(JSON.stringify(message)); } catch (e) {}
  };
  let probe = null;
  /// [r, g, b] of an opaque CSS color, or null.
  function rgb(value) {
    if (!value) return null;
    try {
      probe = probe || document.createElement("canvas").getContext("2d", { willReadFrequently: true });
      probe.clearRect(0, 0, 1, 1);
      probe.fillStyle = "transparent";
      probe.fillStyle = value;
      probe.fillRect(0, 0, 1, 1);
      const data = probe.getImageData(0, 0, 1, 1).data;
      return data[3] >= 252 ? [data[0], data[1], data[2]] : null;
    } catch (e) {
      return null;
    }
  }
  /// Whether the engine darkens this page's light colors itself; computed styles still have the light ones.
  function isDarkened() {
    const root = document.documentElement;
    const scheme = getComputedStyle(root).colorScheme;
    if (!matchMedia("(prefers-color-scheme: dark)").matches || /dark|only/.test(scheme)) return false;
    const element = document.createElement("div");
    element.style.cssText = "display: none; color-scheme: light; background-color: canvas";
    root.append(element);
    const color = getComputedStyle(element).backgroundColor;
    element.remove();
    return color !== "rgb(255, 255, 255)";
  }
  /// A background as the engine darkens it: lightness turned over in Lab, near-black grays at 18.
  function darkened(color) {
    if (!color || (color[0] * 299 + color[1] * 587 + color[2] * 114) / 1000 <= 205) return color;
    const [r, g, b] = color.map((c) => (c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    const root = (t) => t > 216 / 24389 ? Math.cbrt(t) : (24389 / 27 * t + 16) / 116;
    const x = root((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505);
    const y = root(0.2126 * r + 0.7152 * g + 0.0722 * b);
    const z = root((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089);
    const lightness = Math.min(110 - (116 * y - 16), 100);
    const flipped = (lightness + 16) / 116;
    const cube = (t) => t > 6 / 29 ? t ** 3 : (116 * t - 16) * 27 / 24389;
    const [X, Y, Z] = [cube(flipped + x - y) * 0.9505, cube(flipped), cube(flipped + z - y) * 1.089];
    const dark = [
      3.2406 * X - 1.5372 * Y - 0.4986 * Z, -0.9689 * X + 1.8758 * Y + 0.0415 * Z, 0.0557 * X - 0.204 * Y + 1.057 * Z,
    ].map((c) => {
      const value = c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
      return Math.round(Math.min(Math.max(value, 0), 1) * 255);
    });
    const isGray = Math.max(...dark) - Math.min(...dark) <= 1;
    return isGray && dark[0] < 32 && dark[0] > 18 ? [18, 18, 18] : dark;
  }
  function themeColor() {
    for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
      if (meta.media && !matchMedia(meta.media).matches) continue;
      const color = rgb(meta.content);
      if (color) return color;
    }
    return null;
  }
  function background() {
    for (const element of [document.documentElement, document.body]) {
      const color = element && rgb(getComputedStyle(element).backgroundColor);
      if (color) return color;
    }
    const isDark = getComputedStyle(document.documentElement).colorScheme.includes("dark") &&
      matchMedia("(prefers-color-scheme: dark)").matches;
    return isDark ? [18, 18, 18] : [255, 255, 255];
  }
  function forbidsZoom() {
    const metas = document.querySelectorAll('meta[name="viewport"]');
    const content = metas.length ? metas[metas.length - 1].content.toLowerCase() : "";
    const rules = Object.fromEntries(content.split(/[,;]/).map(rule => rule.split("=").map(part => part.trim())));
    return ["no", "0"].includes(rules["user-scalable"]) || parseFloat(rules["maximum-scale"]) <= 1;
  }
  let last = "";
  let timer = 0;
  let wasDarkened = isDarkened();
  // The page tools read the header at the page's top and the section under the bar from the same computed styles.
  reported = (message) => {
    const name = ["topColor", "bottomColor"].find((name) => name in message);
    return name && isDarkened() ? { [name]: darkened(message[name]) } : message;
  };
  // The page lies under the bar here.
  window.__openArcPageTools.barMiddle = 44;
  function send() {
    timer = 0;
    const colors = { themeColor: themeColor(), backgroundColor: background() };
    const isDark = isDarkened();
    if (isDark) for (const name in colors) colors[name] = darkened(colors[name]);
    if (isDark !== wasDarkened) window.__openArcPageTools.refreshTopColor();
    wasDarkened = isDark;
    colors.forbidsZoom = forbidsZoom();
    const key = JSON.stringify(colors);
    if (key !== last) post(colors);
    last = key;
  }
  function schedule() {
    if (!timer) timer = setTimeout(send, 50);
  }
  window.__openArcPageObserver = schedule;
  const observer = new MutationObserver(schedule);
  // The reader swaps the document's root, so its parts are observed again.
  function observe() {
    observer.disconnect();
    observer.observe(document, { childList: true });
    const attributes = { attributes: true, attributeFilter: ["class", "style", "data-theme"] };
    observer.observe(document.documentElement, attributes);
    if (document.body) observer.observe(document.body, attributes);
    if (document.head) {
      observer.observe(document.head, { childList: true, subtree: true, attributes: true, attributeFilter: ["content"] });
    }
    schedule();
  }
  new MutationObserver(observe).observe(document, { childList: true });
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", schedule);
  window.addEventListener("load", schedule);
  document.addEventListener("visibilitychange", schedule);
  document.addEventListener("transitionend", schedule, true);
  window.addEventListener("pageshow", event => {
    // The engine kept the page as it was left; the browser takes it for the page as it came.
    if (event.persisted) {
      window.__openArcPageTools.restoreText();
      window.__openArcPageTools.exitReader();
    }
    last = "";
    schedule();
  });
  observe();
  const playing = new Set();
  function sound(event) {
    const media = event.target;
    if (!(media instanceof HTMLMediaElement)) return;
    const was = playing.size > 0;
    if (!media.paused && !media.ended && !media.muted && media.volume > 0) playing.add(media);
    else playing.delete(media);
    if (was !== playing.size > 0) post({ playing: playing.size > 0 });
  }
  for (const name of ["playing", "pause", "ended", "emptied", "volumechange"]) {
    document.addEventListener(name, sound, true);
  }
})();"""

        /**
         * Reports the declared icons as [href, rel, sizes, type] rows. SVG icons are drawn into a canvas in the page,
         * since Android cannot decode SVG; a cross-origin icon that taints the canvas stays a link.
         */
        internal fun icons(request: Int) = """(async function () {
  const links = Array.from(document.querySelectorAll(
    'link[rel~="icon"], link[rel~="apple-touch-icon"], link[rel~="apple-touch-icon-precomposed"]'));
  const rows = links.map(l => [l.href, l.rel, (l.sizes && l.sizes.value) || '', l.type || '']);
  for (const row of rows) {
    if (!(row[3].includes('svg') || /\.svg([?#]|$)/i.test(row[0]))) continue;
    try {
      const image = new Image();
      image.src = row[0];
      await image.decode();
      const canvas = document.createElement('canvas');
      canvas.width = 96;
      canvas.height = 96;
      canvas.getContext('2d').drawImage(image, 0, 0, 96, 96);
      row[0] = canvas.toDataURL('image/png');
      row[2] = '96x96';
      row[3] = 'image/png';
    } catch (error) {}
  }
  $CHANNEL.postMessage(JSON.stringify({ icons: rows, request: $request }));
})()"""

        /** Reports what [script], which promises a text, finds of the page as an app. */
        internal fun webApp(request: Int, script: String) = """(async function () {
  let webApp = null;
  try {
    webApp = await (
$script
);
  } catch (error) {}
  $CHANNEL.postMessage(JSON.stringify({ webApp: webApp || '', request: $request }));
})()"""

        /** The article's text, or all the page shows. The page itself is left alone. */
        internal fun readableText(limit: Int) = """(function () {
  let text = "";
  try {
    const reader = document.querySelector(".oa-reader .oa-content");
    text = reader ? reader.innerText : new tools.Readability(document.cloneNode(true)).parse().textContent;
  } catch (e) {}
  if (text.trim().length < 200) text = (document.body && document.body.innerText) || text;
  return text.replace(/[ \t\u00a0]+/g, " ").replace(/\s*\n\s*/g, "\n").trim().slice(0, $limit);
})()"""
    }
}
