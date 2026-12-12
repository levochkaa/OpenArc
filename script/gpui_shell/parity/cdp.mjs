// The parity check's page input over the engine's DevTools port (docs/gpui-parity.md): input the page takes as its
// own, with modifier keys, without the pointer or the window coming forward.
//
//   node cdp.mjs PORT URL_PART click X Y [shift|cmd|alt|ctrl]
//   node cdp.mjs PORT URL_PART wheel X Y DY
//   node cdp.mjs PORT URL_PART origin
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
const send = (method, params) =>
  new Promise((resolve) => {
    id += 1;
    pending.set(id, resolve);
    socket.send(JSON.stringify({ id, method, params }));
  });
const modifiers = { alt: 1, ctrl: 2, cmd: 4, shift: 8 }[modifier] ?? 0;
if (command === "click") {
  const point = { x: Number(x), y: Number(y), button: "left", clickCount: 1, modifiers };
  console.log((performance.timeOrigin + performance.now()).toFixed(3));
  await send("Input.dispatchMouseEvent", { type: "mousePressed", ...point });
  await send("Input.dispatchMouseEvent", { type: "mouseReleased", ...point });
}
if (command === "wheel") {
  const point = { x: Number(x), y: Number(y) };
  console.log((performance.timeOrigin + performance.now()).toFixed(3));
  // In steps, as a trackpad turns it.
  for (let step = 0; step < 6; step += 1) {
    await send("Input.dispatchMouseEvent", { type: "mouseWheel", ...point, deltaX: 0, deltaY: Number(modifier) / 6 });
  }
}
if (command === "origin") {
  const answer = await send("Runtime.evaluate", { expression: "performance.timeOrigin", returnByValue: true });
  console.log(answer.result?.result?.value ?? "");
}
socket.close();
