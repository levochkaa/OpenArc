# Plugins, userscripts and themes

Three ways to change OpenArc without rebuilding it, all files in one config folder a person can keep in a dotfiles
repository:

| What | Where | Applies |
| --- | --- | --- |
| Userscripts | `<config>/scripts/<name>.user.js` | to the next page, on every engine |
| Themes | `<config>/themes/<name>.json`, picked by `"theme"` in `<config>/config.json` | at once |
| Plugins | `<config>/plugins/<name>/plugin.json` and a JavaScript main | after the person approves each |

The logic every shell needs (reading and checking files, permissions, the plugin channel, the sandbox) is in the
Rust core; the Mac app draws and wires it in AppKit. The GPUI shell calls the same core (see
[GPUI integration](#gpui-integration)).

## The config folder

`core_config_directory` (`Core/openarc-core/src/config_folder.rs`) decides it:

- `OPENARC_CONFIG_DIR` when set.
- macOS and Linux: `$XDG_CONFIG_HOME/openarc`, else `~/.config/openarc`.
- Windows: `%APPDATA%\OpenArc\config`.
- A copy started with `--runtime-suffix=NAME` uses `openarc-NAME` (`config-NAME` on Windows), so checks never touch
  the person's files. `script/cef_smoke_test.py` deletes the copy's folder afterwards.

What OpenArc makes from these files lives beside the engine's profiles, never in the config folder:
`Application Support/OpenArc/Userscripts[-suffix]/extension` and `Application Support/OpenArc/Plugins[-suffix]/`
(`plugins.json` with what is on and approved, each plugin's `storage.json`).

Swift: `BrowserConfigFolder` and `BrowserFolderWatcher` (FSEvents, file-level, on the main queue).

## Userscripts

A file with a Violentmonkey-style header, then JavaScript:

```js
// ==UserScript==
// @name        Hide promos
// @match       https://*.example.com/*
// @exclude-match https://example.com/admin/*
// @include     http://legacy.test/*
// @run-at      document-start
// @inject-into content
// @noframes
// ==/UserScript==
document.documentElement.dataset.promos = "hidden";
```

- Keys: `@name`, `@namespace`, `@version`, `@description`, `@match` and `@exclude-match` (match patterns: `<all_urls>`
  or `scheme://host/path`, scheme `*`, `http`, `https` or `file`, host `*`, `*.domain` or a name with an optional
  port), `@include` and `@exclude` (globs over the whole address, `*` and `?`), `@run-at` (`document-start`,
  `document-end`, `document-idle`), `@inject-into` (`page` and `auto` run in the page's world, `content` in an
  isolated one), `@noframes`. Descriptive keys (`@author`, `@icon`, `@homepageURL`, …) are accepted.
- Not available, each with a warning: `GM_*` APIs (`@grant` other than `none`), `@require` and `@resource` (import the
  code instead), regular expressions in `@include`/`@exclude`, and any unknown key.
- A script runs where a `@match` or an `@include` takes the address, unless an `@exclude-match` or `@exclude` does.
  The same rules run in Rust (`RunRules::runs_on`) and in pages (`GUARD_FUNCTION`), so `openarc scripts test` and
  the browser agree.

### How they run

`Core/openarc-userscripts` (shared by the core and the `openarc` tool) reads the header and makes the files;
`Core/openarc-core/src/userscripts.rs` exports `core_userscripts_read_folder`.

- **Chromium pages (CEF):** one Manifest V3 extension with content scripts only, `manifest.json` and
  `scripts/<slug>.js`, whose version follows a generation counter. `BrowserUserScripts` writes it in place (its path,
  and so its id, never changes) and loads it into the Chromium profile of every open window with
  `OpenArcLoadUnpackedExtension`, a new export of the CEF fork
  (`Chromium/chromium_src/cef/libcef/browser/chrome/extensions/chrome_extension_util.cc`). The load is marked as
  DevTools makes one (`set_installed_via_cdp`), so it needs no Developer Mode and the profile forgets it at the next
  start, when OpenArc loads the current scripts again. Incognito profiles never get it. OpenArc's extension lists
  leave it out by id (`BrowserUserScripts.chromiumExtensionID`).
- **WebKit pages:** the same code as `WKUserScript`s, at document start or end as the header asks, in the page's
  world or `WKContentWorld.world(name: "OpenArcUserScripts")`; `document-idle` waits for `load`.
- Each script's code is wrapped in a guard that checks the address with the script's rules, so a broader engine match
  (`<all_urls>` for `@include` globs) never runs it where it shouldn't.
- **Chrome engine pages:** the engine runs no extension of OpenArc's, so its pages ask
  `BrowserPageScripts.userScriptsProvider` as each document starts, with the Boosts (`DocumentStartScripts`), and run
  each script's `document_start_source`, which waits for its `@run-at` itself. They run in the page's world, whatever
  `@inject-into` asks.
- **Ladybird pages:** Ladybird has no way to run a script as a document starts, so the tab runs each script's
  `loaded_source` once the page has loaded: at most once per document, in the main frame, in the page's world.
  `document-start` scripts therefore run late there.
- Private windows run no userscripts on any engine.

### `openarc scripts`

- `scripts new <file> [--match <pattern>]...` writes a script to start from.
- `scripts test <file> [--url <address>]` opens the address (by default the first `@match` with its wildcards filled
  in) in a background tab, runs the code once and prints what it logged and threw; the tab closes again.
- `scripts install <file> [--name <name>]` bundles TypeScript and files with `import` through esbuild
  (`OPENARC_ESBUILD`, `PATH`, Homebrew, or a `node_modules/.bin` above the script) into one IIFE, keeps the header,
  and saves `<config>/scripts/<slug>.user.js`. Plain JavaScript is wrapped in a scope of its own without esbuild.
- `scripts list` and `scripts uninstall <name>`, with how loading went in each profile.

## Themes

```json
{
  "dark": { "sidebarRowText": "#ECEFF4", "rowSelected": "rgba(136,192,208,0.3)" },
  "light": { "primaryText": "#2E3440" },
  "type": { "family": "Avenir Next", "scale": 1.05, "rowSize": 14 },
  "metrics": { "rowHeight": 30, "rowSpacing": 2, "rowRadius": 6, "sidebarWidth": 240 },
  "layout": { "hide": ["navigationButtons", "profile"], "addressField": "toolbar" },
  "icons": { "plus": "plus.circle" }
}
```

| Block | Keys | Ranges |
| --- | --- | --- |
| `dark`, `light` | any colour role of `BrowserChromeColors` (`core_chrome_theme_roles`, 106 of them) | `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb()`, `rgba()` |
| `type` | `family` (a font family; the system font when macOS lacks it), `scale`, `rowSize` | scale 0.85–1.3, rowSize 10–20 |
| `metrics` | `rowHeight`, `rowSpacing`, `rowRadius`, `sidebarWidth` | 24–56, 0–12, 0–24, 160–400 |
| `layout` | `hide`: `navigationButtons`, `profile`, `spaces`, `library`; `addressField`: `sidebar` or `toolbar` | |
| `icons` | SF Symbol name → SF Symbol name | |

- `core_chrome_theme_parse` checks every value; a bad one is skipped and listed in `problems`, the rest applies. Only
  a file that isn't a JSON object fails.
- `BrowserChromeThemes` watches the config folder; `BrowserChromeTheme.current` holds the active theme. The roles of
  `BrowserChromeColors` are dynamic colours that read it, the sizes of `BrowserChromeLayout` are computed from it, and
  `BrowserChromeTheme.font` and `.symbol` give fonts and icons. A change posts `BrowserChromeTheme.didChange`; the
  sidebar lays out and redraws, re-resolving layer colours.
- `sidebarWidth` and `addressField` apply once, when the theme becomes active; the person can change them after.
- A Space's own theme still colours its sidebar and row titles: a theme's row text shows where no Space theme sets one.
- Picked in Settings › General › Theme, with `openarc themes use <name>|default`, or by editing `config.json`
  (`core_config_with_theme` keeps the file's other keys). Plugins offer themes as `plugin:<plugin>/<id>`.

## Plugins

```
<config>/plugins/example/
  plugin.json     the manifest: what it adds, what it may do
  main.js         its code, run by openarc-plugin-host
  themes/*.json   themes it offers
```

### The manifest

```json
{
  "manifest": 1, "name": "example", "title": "Example", "version": "1.0.0", "main": "main.js",
  "permissions": { "tabs": "write", "storage": true, "secrets": true, "network": ["api.github.com"],
                   "state": { "events": ["tabs", "navigation"], "intents": ["open", "group", "move"] } },
  "contributes": {
    "commands": [{ "name": "hello", "title": "Say Hello", "icon": "hand.wave", "view": "list" }],
    "toolbar": [{ "id": "hello", "title": "Hello", "icon": "sparkles", "command": "hello" }],
    "menus": { "tab": [{ "command": "hello" }] },
    "settings": [{ "key": "greeting", "title": "Greeting", "type": "text", "default": "Hi" }],
    "themes": [{ "id": "dusk", "title": "Dusk", "file": "themes/dusk.json" }],
    "hooks": ["tab.opening", "link.opening"]
  }
}
```

`core_plugin_read_manifest` refuses a manifest that breaks a rule, naming it: the folder must match `name`, `main` is a
`.js` file inside the folder, permissions and contributions are the ones below, toolbar buttons and tab menu items
name the plugin's own commands, a secret setting needs `secrets`, state events need `tabs` and intents `tabs: write`,
hooks need `tabs`, and commands, hooks and events need a main. `approval_key` hashes the main's name, permissions and
contributions: changing any of them asks the person again; changing the version or the code does not.

### Permissions

| Key | Allows |
| --- | --- |
| `tabs` | `read`: `tabs.list` (ids, titles, addresses); `write`: also `tabs.open` (1–10 http(s) addresses) |
| `state.events` | `tabs` (the tab list after each change), `navigation` (each tab's new address) |
| `state.intents` | `open`, `group` (a Today folder), `move` (within the tab's section) |
| `storage` | a private key-value store, 2 MB |
| `secrets` | Keychain items of its own (a copy with a runtime suffix keeps its own), and secret settings |
| `network` | `net.fetch` to these hosts (`*.domain` included); a redirect off them is refused |

`core_plugin_check_request` holds every request to these before the browser does anything; `ui.toast`,
`ui.refresh` and `settings.get` are always allowed. The consent panel lists `core_plugin_consent_lines`, most reach
first.

### The SDK

`Core/openarc-plugin-host/src/prelude.js` is what every main gets:

```js
definePlugin({
  commands: {
    async hello() {
      const count = ((await openarc.storage.get("count")) || 0) + 1;
      await openarc.storage.set("count", count);
      await openarc.ui.toast(`${await openarc.settings.get("greeting")} (${count})`);
      return { count };
    },
  },
  views: {
    async list() {
      const tabs = await openarc.tabs.list();
      return h("List", { title: "Tabs" }, tabs.map((tab) =>
        h("Item", { title: tab.title, subtitle: tab.url, icon: "globe" },
          h("ActionPanel", null,
            h("Action", { title: "Open", url: tab.url }),
            h("Action", { title: "Refresh", onAction: () => openarc.ui.refresh("list") })))));
    },
  },
  decide: { "tab.opening": ({ url }) => (url.includes("ads.") ? { cancel: true } : null) },
});
openarc.on("navigation", ({ tabId, url }) => console.log(tabId, url));
```

- `openarc.tabs` (`list`, `open`, `group`, `move`), `storage`, `secrets`, `settings.get`, `net.fetch` (answers
  `{status, ok, headers, text(), json()}`), `ui.toast`, `ui.refresh`, `on(topic, listener)`.
- `h(type, props, ...children)` builds views; it is also JSX's factory (`--jsx-factory=h`). Nodes: `List`, `Section`,
  `Item`, `Detail` (`markdown`), `Form`, `TextField`, `Toggle`, `ActionPanel`, `Action` (`url`, `copy`, or
  `onAction`), `Text`. Function props become handler ids; the browser sends the id back and asks for the view again.
  `core_plugin_read_view` checks a tree (types, props, at most 2000 nodes and 16 levels) before it is drawn.
- `setTimeout`, `setInterval`, `console`. QuickJS has no `URL`, `fetch`, file or process API; bundle what a main
  needs.
- A decide hook answers `{cancel: true}`, `{url}` (http or https) or nothing; each plugin with the hook is asked in
  order, at most 250 ms each, and the first decision wins (`core_plugin_decision`).

### The host and its sandbox

`openarc-plugin-host --main <file> --memory-mb N` (`Core/openarc-plugin-host`) runs one main in QuickJS (rquickjs):
memory capped, a job longer than 5 s interrupted, lines over 8 MB dropped. The app ships it in
`Contents/Resources/bin` (`script/rust_core.sh plugin-host`, the "Stage Plugin Host" phase; `sign_release_app.sh`
signs it for releases).

`PluginSandbox` (`Core/openarc-core/src/plugins.rs`) turns a launch request into the argv that confines the host:

- `SeatbeltSandbox` (macOS): `/usr/bin/sandbox-exec` with `SEATBELT_PROFILE`, deny by default, paths as `-D`
  parameters. The host reads the system's libraries, its own binary and the plugin's folder; no other files, no
  network, no programs.
- `UnsupportedSandbox` (Linux, Windows): refuses with the reason rather than start the host unconfined.

`core_plugin_launch_command(platform, request)` picks one.

### The channel

Descriptor 3 is a Unix socket pair, newline-delimited JSON both ways (`BrowserPluginHost`):

| Direction | Line |
| --- | --- |
| host → browser | `{"ready": true, "commands", "views", "decide"}` once the main ran |
| host → browser | `{"id", "method", "params"}`: a request, answered `{"id", "result"}` or `{"id", "error"}` |
| host → browser | `{"log", "level"}` |
| browser → host | `{"call", "command", "context"}`, `{"call", "view", "handler"?, "args"?, "context"}`, `{"call", "decide", "event"}`, answered `{"reply", "result"}` or `{"reply", "error"}` |
| browser → host | `{"event": "tabs" \| "navigation", "data"}` for subscribed topics |

Answers to the browser's calls are matched on the reading thread, so a decide hook can be waited for on the main
thread without needing it; requests and logs go to the main thread.

### In the Mac app

`BrowserPlugins` reads the folder, keeps `plugins.json`, starts and stops hosts, answers requests and lists what
plugins add:

- Command bar rows (`commandSuggestions`, run through `BrowserCommandBarModel`), toolbar buttons beside the pinned
  extensions (`BrowserSiteControlsNSView`; a toolbar without that place gets one at its end), tab menu items
  (`BrowserNativeSidebarNSView.tabMenu`), Settings › Plugins (a switch per plugin and its settings), themes
  (`BrowserChromeThemes`).
- Views in `BrowserPluginViewPanel`, toasts in `BrowserPluginToast` (`NativeUI/BrowserPluginViews.swift`).
- `tab.opening` runs in `BrowserChromeModel.createTab` (`decideTabOpening`), `link.opening` for links from other apps
  in `BrowserApplicationController.openAboutLink`.
- `openarc plugins list|enable|disable|run`; `enable` shows the consent panel and waits for the person.

## Checks

- Rust: `script/rust_core.sh test` (the userscripts crate, `config_folder`, `userscripts`, `chrome_theme`, `plugins`,
  the CLI's `customize`).
- Swift: `BrowserUserScriptsTests`, `BrowserChromeThemeTests`.
- Live: `script/cef_smoke_test.sh <app> [--engine webkit|chrome|ladybird] --only userscripts --only theme --only plugins`; the
  userscripts check also bundles a TypeScript fixture when esbuild is found. Fixtures:
  `script/cef_smoke_test/fixtures/userscript/` and `script/cef_smoke_test/fixtures/plugins/example/`.

## GPUI integration

The GPUI shell (`Desktop/openarc-shell`, [gpui-shell.md](gpui-shell.md)) links the core as a Rust crate, so it calls
these modules directly instead of through UniFFI. Nothing in the core depends on AppKit. What the shell needs to do:

1. **Config folder.** `config_folder::config_directory(CoreConfigEnvironment { platform, home, xdg_config_home,
   app_data, override_directory, runtime_suffix })`, and a file watcher of its own (`notify` or GPUI's).
2. **Userscripts.** `userscripts::read_folder(files, generation)` gives the scripts and the extension's files; write
   them to the profile's sibling folder and load it with the same CEF export the Mac app uses
   (`OpenArcLoadUnpackedExtension`, `OpenArcCopyUnpackedExtensionStatusJSON`, `OpenArcRemoveExtension`), which
   `Desktop/openarc-cef`'s shim can declare as it declares CEF's C API. On Windows and Linux the CEF fork needs the
   same override built for those targets. A WebKit-less shell ignores `webkit_source`.
3. **Themes.** `chrome_theme::parse` and `config_theme_name`/`config_with_theme`; map each role in
   `chrome_theme::COLOR_ROLES` onto `ui/theme` (the names are the AppKit interface's; a role the shell doesn't draw
   can be skipped), the metrics onto its sidebar row height, spacing, radius and width, `type` onto its fonts,
   `layout.hide` onto its sidebar parts and `icons` onto its icon lookup. The values are already checked.
4. **Plugins.**
   - Read manifests with `plugins::read_manifest`, keep the same `plugins.json` (enabled, approved key, values) so a
     person's approvals carry between shells, and show `plugins::consent_lines` in a consent dialog.
   - Start the host with `plugins::sandbox(platform).command(&request)`; on Linux and Windows this refuses until a
     sandbox implements `PluginSandbox` there (bubblewrap/seccomp, AppContainer). Pass a socket as descriptor 3 (on
     Windows the host needs a named-pipe or handle variant of `CHANNEL_FD`).
   - Answer each request after `plugins::check_request`; the methods are the table above.
   - Render `plugins::read_view` trees with GPUI elements: `List`/`Section`/`Item` as a list with action buttons,
     `Detail` as Markdown, `Form`/`TextField`/`Toggle` as inputs, and send handler ids back as `view` calls.
   - Add commands to the command bar, toolbar items next to its page controls, tab menu items to its sidebar menu, and
     ask decide hooks where it opens tabs (`plugins::decision` reads the answer).

The shell does this in `Desktop/openarc-shell/src/plugins.rs` on the Mac: the registry, the consent panel, the host
and its channel, the requests above, `openarc plugins` and Settings' switches and settings. What plugins add:

- Views in a utility panel per plugin and view over the front browser window (`ui/plugin_view.rs`, as
  `BrowserPluginViewPanel`), drawn with the shell's controls; an action opens its address, copies its text or sends
  its handler id with the form's values and draws the tree the plugin answers. Toasts over the window's bottom for
  three seconds (`ui/window/plugins.rs`).
- Command bar rows: the commands are local actions handed to `command_bar_assemble`, as the Mac app's model hands
  them, so a command whose title starts with the typed text comes first. Toolbar buttons after the pinned extensions
  at the address row's end, tab menu items after Share, each command getting the tab.
- `tab.opening`: `Session::open_tab` asks the hook (`set_tab_opening_hook`) for every tab an address opens; a page
  the engine opened itself is not asked, as in the Mac app. `link.opening` has nothing to ask yet: the shell takes no
  links from other apps.
- Plugin themes join the folder's (`plugin:<plugin>/<id>`) in Settings and `openarc themes`; their colors apply, as
  the folder's themes' do.

## Not covered yet

- Plugins on Linux and Windows: the core has no sandbox there, so `PluginSandbox` refuses and every plugin stays off
  with that reason, in both shells. Userscripts in Ladybird frames and before a Ladybird page has loaded.
- Plugin pages (web views of the plugin's own files) and sidecar programs; JSX needs a bundler, as for userscripts.
