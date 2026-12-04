// The smoke test's plugin. It counts how often hello ran, greets with its setting, lists tabs in a view and
// stops tabs whose address asks for it.
definePlugin({
  commands: {
    async hello() {
      const count = ((await openarc.storage.get("count")) || 0) + 1;
      await openarc.storage.set("count", count);
      const greeting = await openarc.settings.get("greeting");
      await openarc.ui.toast(`${greeting} (${count})`);
      return { greeting, count };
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
  },
});

let seen = 0;
openarc.on("tabs", () => { seen += 1; });
