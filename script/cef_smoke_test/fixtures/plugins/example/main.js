// The smoke test's plugin. It counts how often hello ran, greets with its setting, lists tabs in a view and
// stops tabs whose address asks for it.
definePlugin({
  commands: {
    async hello() {
      const count = ((await openarc.storage.get("count")) || 0) + 1;
      await openarc.storage.set("count", count);
      const greeting = await openarc.settings.get("greeting");
      await openarc.ui.toast(`${greeting} (${count})`);
      return { greeting, count, seen };
    },
    // Writes a Keychain secret, reads it back and deletes it again, so nothing stays behind.
    async secret() {
      await openarc.secrets.set("token", "smoke-secret");
      const value = await openarc.secrets.get("token");
      await openarc.secrets.delete("token");
      return { value, after: await openarc.secrets.get("token") };
    },
    // Fetches a fixture page from the allowed host, then tries a host the manifest doesn't name.
    async fetch() {
      const page = (await openarc.tabs.list()).find((tab) => tab.url.includes("127.0.0.1"));
      const answer = await openarc.net.fetch(page.url.replace(/\/[^/]*$/, "/two.html"));
      let refused = null;
      try { await openarc.net.fetch("https://example.com/"); } catch (error) { refused = String(error); }
      return { status: answer.status, title: (await answer.text()).includes("Smoke page two"), refused };
    },
    // Opens two tabs, puts them in a folder and moves the second above the first.
    async arrange() {
      const page = (await openarc.tabs.list()).find((tab) => tab.url.includes("127.0.0.1"));
      const base = page.url.replace(/\/[^/]*$/, "/two.html");
      const opened = (await openarc.tabs.open([base + "?arrange-a", base + "?arrange-b"])).tabs;
      const group = (await openarc.tabs.group(opened, { name: "Smoke" })).group;
      await openarc.tabs.move([opened[1]], { index: 0 });
      return { opened, group };
    },
    seen() {
      return { lastNavigation };
    },
    async open() {
      const tabs = await openarc.tabs.list();
      const page = tabs.find((tab) => tab.url.includes("127.0.0.1"));
      const url = page.url.replace(/\/[^/]*$/, "/two.html?from-plugin");
      return { opened: await openarc.tabs.open(url) };
    },
  },
  views: {
    async tabs() {
      const tabs = await openarc.tabs.list();
      return h("List", { title: "Open tabs" },
        tabs.map((tab) => h("Item", { title: tab.title || tab.url, subtitle: tab.url, icon: "globe" },
          h("ActionPanel", null,
            h("Action", { title: "Open again", url: tab.url }),
            h("Action", { title: "Say hello", onAction: () => openarc.ui.toast("hello from the view") })))));
    },
  },
  decide: {
    "tab.opening": (event) => (String(event.url).includes("plugin-blocked") ? { cancel: true } : null),
    // Links from other apps: one is dropped, another sent to a different address.
    "link.opening": (event) => {
      const url = String(event.url);
      if (url.includes("link-blocked")) return { cancel: true };
      if (url.includes("link-redirect")) return { url: url.replace(/two\.html\?link-redirect.*/, "find.html?link-redirected") };
      return null;
    },
  },
});

// The last page a tab went to, from navigation events.
let lastNavigation = null;
openarc.on("navigation", (event) => { lastNavigation = event.url; });

// How many tab events arrived since the plugin started.
let seen = 0;
openarc.on("tabs", () => { seen += 1; });
