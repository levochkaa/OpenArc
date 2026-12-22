package com.levochkaa.openarc.engine.page

import android.content.res.AssetManager

/**
 * The page side of reader mode, translation and page colors. [read] returns a script of the iOS app by its file name;
 * the app carries them as assets, so both phones run the same text.
 *
 * Scripts report by `CHANNEL.postMessage(json)`: the engine puts an object of that name in the page's world, or in a
 * world of its own where it has one.
 */
class PageScripts(private val reportsColors: Boolean = true, private val read: (String) -> String) {
    constructor(assets: AssetManager, reportsColors: Boolean = true) :
        this(reportsColors, { name -> assets.open(name).bufferedReader().use { it.readText() } })

    /** A function that sets a main document up once it is parsed. Running it again changes nothing. */
    val document: String by lazy {
        val tools = listOf("Readability.js", "Readability-readerable.js", "BrowserMobilePageTools.js").map(read)
            .joinToString("\n;\n")
        check(WEBKIT_POST in tools) { "The page tools changed how they report" }
        val parts = listOfNotNull(
            tools.replace(WEBKIT_POST, "$CHANNEL.postMessage(JSON.stringify(message))"),
            "window.__openArcPageTools.Readability = Readability;",
            OBSERVER.takeIf { reportsColors },
        )
        "(function () {\nif (window.__openArcPageTools) return;\n${parts.joinToString("\n;\n")}\n})"
    }

    companion object {
        const val CHANNEL = "openArcPageTools"
        private const val WEBKIT_POST = "window.webkit.messageHandlers.openArcPageTools.postMessage(message)"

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
  let last = "";
  let timer = 0;
  function send() {
    timer = 0;
    const colors = { themeColor: themeColor(), backgroundColor: background() };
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
  document.addEventListener("transitionend", schedule, true);
  window.addEventListener("pageshow", () => { last = ""; schedule(); });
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
