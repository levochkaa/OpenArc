// The parity check's page input over the engine's DevTools port (docs/gpui-parity.md): input the page takes as its
// own, with modifier keys, without the pointer or the window coming forward.
//
//   node cdp.mjs PORT URL_PART click X Y [shift|cmd|alt|ctrl]
//   node cdp.mjs PORT URL_PART timed-click X Y [shift|cmd|alt|ctrl]
//   node cdp.mjs PORT URL_PART wheel X Y DY
//   node cdp.mjs PORT URL_PART origin
//   node cdp.mjs PORT URL_PART scale
//
// Clicks at X, Y (CSS pixels of the page) in the page whose address contains URL_PART, or turns the wheel there by DY
// pixels (down for a positive DY); `origin` prints when the page's document started (`performance.timeOrigin`), which a
// reload changes. A page's Developer Tools are a page too (URL_PART `devtools_app`).
const [port, urlPart, command, x, y, modifier = ""] = process.argv.slice(2);
const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const target = targets.find((t) => t.type === "page" && t.url.includes(urlPart));
if (!target) {
  console.error(`no page with ${urlPart}`);
  process.exit(1);
}
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve) => socket.addEventListener("open", resolve));
let id = 0;
const pending = new Map();
socket.addEventListener("message", (message) => {
  const data = JSON.parse(message.data);
  pending.get(data.id)?.(data);
});
// A click that closes its own page (the tools' close button) gets no answer.
socket.addEventListener("close", () => {
  for (const answer of pending.values()) answer({ error: { message: "the page closed before it answered" } });
});
const send = (method, params, stamp) =>
  new Promise((resolve) => {
    id += 1;
    pending.set(id, resolve);
    const message = JSON.stringify({ id, method, params });
    // On macOS hrtime uses the same uptime clock as the display timestamps in frames.swift.
    if (stamp) stamp[params.type] = Number(process.hrtime.bigint()) / 1e6;
    socket.send(message);
  });
const modifiers = { alt: 1, ctrl: 2, cmd: 4, shift: 8 }[modifier] ?? 0;
if (command === "click" || command === "timed-click") {
  const point = { x: Number(x), y: Number(y), button: "left", clickCount: 1, modifiers };
  const stamp = command === "timed-click" ? {} : null;
  if (!stamp) console.log((performance.timeOrigin + performance.now()).toFixed(3));
  for (const type of ["mousePressed", "mouseReleased"]) {
    const reply = await send("Input.dispatchMouseEvent", { type, ...point }, stamp);
    if (stamp && reply.error) throw new Error(reply.error.message);
  }
  if (stamp) console.log(JSON.stringify(stamp));
}
if (command === "wheel") {
  const point = { x: Number(x), y: Number(y) };
  console.log((performance.timeOrigin + performance.now()).toFixed(3));
  // In steps, as a trackpad turns it.
  for (let step = 0; step < 6; step += 1) {
    await send("Input.dispatchMouseEvent", { type: "mouseWheel", ...point, deltaX: 0, deltaY: Number(modifier) / 6 });
  }
}
if (command === "origin" || command === "scale") {
  const expression = command === "scale" ? "window.devicePixelRatio" : "performance.timeOrigin";
  const answer = await send("Runtime.evaluate", { expression, returnByValue: true });
  console.log(answer.result?.result?.value ?? "");
}
socket.close();
