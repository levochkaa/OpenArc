// The plugin SDK every main gets: `openarc`, `definePlugin`, `h` for views (JSX's factory too), timers and the
// console. Each call is a request on the channel; the browser holds it to the plugin's manifest.
(() => {
  "use strict";
  const send = (message) => __host_send(JSON.stringify(message));
  const pending = new Map();
  let nextRequest = 1;
  const request = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextRequest++;
      pending.set(id, { resolve, reject });
      send({ id, method, params });
    });

  const show = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return String(value) + (value.stack ? "\n" + value.stack : "");
    try { return JSON.stringify(value); } catch (error) { return String(value); }
  };
  const logger = (level) => (...values) => send({ log: values.map(show).join(" "), level });
  globalThis.console = { log: logger("log"), info: logger("info"), warn: logger("warn"), error: logger("error"), debug: logger("debug") };

  // Each timer: what it runs and, for an interval, its period.
  const timers = new Map();
  let nextTimer = 1;
  const arm = (callback, ms, args, repeat) => {
    const id = nextTimer++;
    const delay = Math.max(repeat ? 1 : 0, Number(ms) || 0);
    timers.set(id, { run: () => callback(...args), repeat: repeat ? delay : 0 });
    __host_timer(id, delay);
    return id;
  };
  globalThis.setTimeout = (callback, ms = 0, ...args) => arm(callback, ms, args, false);
  globalThis.setInterval = (callback, ms = 0, ...args) => arm(callback, ms, args, true);
  globalThis.clearTimeout = (id) => { timers.delete(id); __host_clear(id); };
  globalThis.clearInterval = globalThis.clearTimeout;

  const plugin = { commands: {}, views: {}, decide: {}, events: {} };
  globalThis.definePlugin = (definition = {}) => {
    Object.assign(plugin.commands, definition.commands || {});
    Object.assign(plugin.views, definition.views || {});
    Object.assign(plugin.decide, definition.decide || {});
  };

  // Views: plain objects, `{type, props, children}`. Function props become handler ids the browser sends back.
  globalThis.Fragment = (props) => props.children;
  globalThis.h = (type, props, ...children) => {
    const flat = children.flat(Infinity);
    if (typeof type === "function") return type({ ...(props || {}), children: flat });
    return { type, props: props || {}, children: flat };
  };
  let handlers = new Map();
  let nextHandler = 1;
  const serialize = (node) => {
    if (Array.isArray(node)) return node.map(serialize).flat();
    if (node === null || node === undefined || node === false || node === true) return null;
    if (typeof node !== "object") return String(node);
    const props = {};
    for (const [key, value] of Object.entries(node.props || {})) {
      if (key === "children" || key === "key") continue;
      if (typeof value === "function") {
        const id = "h" + nextHandler++;
        handlers.set(id, value);
        props.handler = id;
      } else {
        props[key] = value;
      }
    }
    const children = (node.children || []).map(serialize).flat().filter((child) => child !== null);
    return { type: node.type, props, children };
  };

  globalThis.openarc = {
    tabs: {
      list: () => request("tabs.list"),
      open: (urls) => request("tabs.open", { urls: [].concat(urls) }),
      group: (tabs, options = {}) => request("tabs.group", { tabs, ...options }),
      move: (tabs, options = {}) => request("tabs.move", { tabs, ...options }),
    },
    storage: {
      get: (key) => request("storage.get", { key }).then((answer) => answer.value),
      set: (key, value) => request("storage.set", { key, value }),
      delete: (key) => request("storage.delete", { key }),
    },
    secrets: {
      get: (key) => request("secrets.get", { key }).then((answer) => answer.value),
      set: (key, value) => request("secrets.set", { key, value: String(value) }),
      delete: (key) => request("secrets.delete", { key }),
    },
    settings: { get: (key) => request("settings.get", { key }).then((answer) => answer.value) },
    net: {
      fetch: (url, init = {}) =>
        request("net.fetch", { url: String(url), method: init.method || "GET", headers: init.headers || {}, body: init.body ?? null })
          .then((answer) => ({
            status: answer.status,
            ok: answer.status >= 200 && answer.status < 300,
            headers: answer.headers,
            text: async () => answer.body,
            json: async () => JSON.parse(answer.body),
          })),
    },
    ui: {
      toast: (text) => request("ui.toast", { text: String(text) }),
      refresh: (view) => request("ui.refresh", { view }),
    },
    on: (topic, listener) => {
      (plugin.events[topic] = plugin.events[topic] || []).push(listener);
      return request("state.subscribe", { topics: Object.keys(plugin.events) });
    },
  };

  globalThis.__openarc_timer = (id) => {
    const timer = timers.get(id);
    if (!timer) return;
    if (timer.repeat) __host_timer(id, timer.repeat); else timers.delete(id);
    try { timer.run(); } catch (error) { console.error(error); }
  };

  const answer = async (message) => {
    if (message.command !== undefined) {
      const command = plugin.commands[message.command];
      if (!command) throw new Error(`the plugin has no command ${message.command}`);
      return await command(message.context || {});
    }
    if (message.view !== undefined) {
      if (message.handler) {
        const handler = handlers.get(message.handler);
        if (handler) await handler(message.args);
      }
      const view = plugin.views[message.view];
      if (!view) throw new Error(`the plugin has no view ${message.view}`);
      handlers = new Map();
      return serialize(await view(message.context || {}));
    }
    if (message.decide !== undefined) {
      const decide = plugin.decide[message.decide];
      return decide ? await decide(message.event || {}) : null;
    }
    throw new Error("the browser asked for something this host doesn't know");
  };

  globalThis.__openarc_receive = (line) => {
    let message;
    try { message = JSON.parse(line); } catch (error) { return; }
    if (message.id !== undefined && pending.has(message.id)) {
      const waiting = pending.get(message.id);
      pending.delete(message.id);
      if (message.error !== undefined) waiting.reject(new Error(message.error));
      else waiting.resolve(message.result);
      return;
    }
    if (message.call !== undefined) {
      answer(message).then(
        (result) => send({ reply: message.call, result: result === undefined ? null : result }),
        (error) => send({ reply: message.call, error: String(error) + (error && error.stack ? "\n" + error.stack : "") }),
      );
      return;
    }
    if (message.event !== undefined) {
      for (const listener of plugin.events[message.event] || []) {
        try { listener(message.data); } catch (error) { console.error(error); }
      }
    }
  };

  globalThis.__openarc_ready = () => send({
    ready: true,
    commands: Object.keys(plugin.commands),
    views: Object.keys(plugin.views),
    decide: Object.keys(plugin.decide),
  });
})();
