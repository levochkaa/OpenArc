// OpenArc's JSON viewer: a JSON document on a site in Developer Mode shows as a tree whose objects and arrays fold,
// with Formatted and Raw above it. The app evaluates this file once the page has loaded; it does nothing on any
// other document, and sets itself up once per document. Values go in as text, never as markup.
(function () {
  if (window.__openArcJSONViewer) {
    return window.__openArcJSONViewer.shown;
  }
  const viewer = { shown: false };
  window.__openArcJSONViewer = viewer;

  const type = (document.contentType || "").toLowerCase();
  if (!/^(application|text)\/([\w.+-]+\+)?json$/.test(type) || !document.body) {
    return false;
  }
  // The engine shows the document as text in one <pre> (Chrome adds its own pretty-print control beside it).
  const pre = document.body.querySelector("pre");
  const raw = pre ? pre.textContent : document.body.textContent;
  let value;
  try {
    value = JSON.parse(raw);
  } catch (error) {
    return false;
  }
  if (value === null || typeof value !== "object") {
    return false;
  }

  const style = document.createElement("style");
  style.textContent = `
    :root { color-scheme: light dark; }
    body.openarc-json { margin: 0; font: 12px/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      background: Canvas; color: CanvasText; }
    .openarc-json-bar { position: sticky; top: 0; display: flex; gap: 4px; padding: 8px 12px;
      background: Canvas; border-bottom: 1px solid color-mix(in srgb, CanvasText 12%, transparent);
      font: 12px -apple-system, system-ui, sans-serif; }
    .openarc-json-bar button { font: inherit; padding: 3px 10px; border-radius: 6px; cursor: pointer;
      border: 1px solid color-mix(in srgb, CanvasText 18%, transparent); background: transparent; color: inherit; }
    .openarc-json-bar button[aria-pressed="true"] { background: color-mix(in srgb, CanvasText 12%, transparent); }
    .openarc-json-tree, .openarc-json-raw { padding: 10px 16px; margin: 0; white-space: pre-wrap;
      word-break: break-word; }
    .openarc-json-raw { font: inherit; }
    .openarc-json-node { padding-left: 1.5em; }
    .openarc-json-toggle { cursor: pointer; user-select: none; display: inline-block; width: 1.2em;
      margin-left: -1.2em; color: color-mix(in srgb, CanvasText 45%, transparent); }
    .openarc-json-folded > .openarc-json-node, .openarc-json-folded > .openarc-json-close { display: none; }
    .openarc-json-summary { display: none; color: color-mix(in srgb, CanvasText 45%, transparent); }
    .openarc-json-folded > .openarc-json-summary { display: inline; }
    .openarc-json-key { color: #a626a4; }
    .openarc-json-string { color: #50a14f; }
    .openarc-json-number { color: #986801; }
    .openarc-json-literal { color: #0184bc; }
    @media (prefers-color-scheme: dark) {
      .openarc-json-key { color: #c678dd; }
      .openarc-json-string { color: #98c379; }
      .openarc-json-number { color: #d19a66; }
      .openarc-json-literal { color: #56b6c2; }
    }
  `;

  function span(className, text) {
    const element = document.createElement("span");
    element.className = className;
    element.textContent = text;
    return element;
  }

  function scalar(item) {
    if (typeof item === "string") {
      return span("openarc-json-string", JSON.stringify(item));
    }
    if (typeof item === "number") {
      return span("openarc-json-number", String(item));
    }
    return span("openarc-json-literal", String(item));
  }

  // One value: a scalar, or an object or array whose members fold away under its toggle.
  function node(item, key, last) {
    const line = document.createElement("div");
    if (key !== undefined) {
      line.append(span("openarc-json-key", JSON.stringify(key)), ": ");
    }
    if (item === null || typeof item !== "object") {
      line.append(scalar(item));
      if (!last) line.append(",");
      return line;
    }
    const array = Array.isArray(item);
    const entries = array ? item.map((member, index) => [undefined, member, index]) : Object.entries(item);
    if (entries.length === 0) {
      line.append(array ? "[]" : "{}");
      if (!last) line.append(",");
      return line;
    }
    const toggle = span("openarc-json-toggle", "▾");
    toggle.setAttribute("role", "button");
    toggle.addEventListener("click", () => {
      const folded = line.classList.toggle("openarc-json-folded");
      toggle.textContent = folded ? "▸" : "▾";
    });
    line.prepend(toggle);
    line.append(array ? "[" : "{");
    const count = entries.length;
    line.append(span("openarc-json-summary", ` ${count} ${array ? (count === 1 ? "item" : "items") : count === 1 ? "key" : "keys"} ${array ? "]" : "}"}${last ? "" : ","}`));
    entries.forEach(([name, member], index) => {
      const child = node(member, array ? undefined : name, index === count - 1);
      child.classList.add("openarc-json-node");
      line.append(child);
    });
    const close = document.createElement("div");
    close.className = "openarc-json-close";
    close.textContent = (array ? "]" : "}") + (last ? "" : ",");
    line.append(close);
    return line;
  }

  const bar = document.createElement("div");
  bar.className = "openarc-json-bar";
  const formattedButton = document.createElement("button");
  formattedButton.textContent = "Formatted";
  const rawButton = document.createElement("button");
  rawButton.textContent = "Raw";
  bar.append(formattedButton, rawButton);

  const tree = document.createElement("div");
  tree.className = "openarc-json-tree";
  tree.append(node(value, undefined, true));
  const rawView = document.createElement("pre");
  rawView.className = "openarc-json-raw";
  rawView.textContent = raw;

  function show(formatted) {
    tree.hidden = !formatted;
    rawView.hidden = formatted;
    formattedButton.setAttribute("aria-pressed", String(formatted));
    rawButton.setAttribute("aria-pressed", String(!formatted));
  }
  formattedButton.addEventListener("click", () => show(true));
  rawButton.addEventListener("click", () => show(false));

  (document.head || document.documentElement).append(style);
  document.body.replaceChildren(bar, tree, rawView);
  document.body.classList.add("openarc-json");
  show(true);
  viewer.shown = true;
  return true;
})();
