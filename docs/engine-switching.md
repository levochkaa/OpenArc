# Switching engines while the app runs

Settings ▸ General ▸ Engine (CEF, Chrome, WebKit, Ladybird: the engines the bundle carries) moves open pages to the chosen engine without a relaunch whenever the running process supports it:

- WebKit is the system framework and loads into any process.
- Ladybird starts inside a process launched on CEF, the Chrome engine, or WebKit. `BrowserLoadLadybirdEngine` (`Sources/Browser/LadybirdEngine/BrowserLadybirdEngineMain.mm`) loads its framework and calls `OpenArcLadybirdEngineStart` (`Ladybird/engine/openarc/engine_main.mm`), which creates Ladybird's application without running its own loop. Ladybird shares the host run loop: a run loop observer processes its event queue on each turn, and Ladybird never stops the loop. At exit, the app keeps the Ladybird application instead of destroying it—static destructors run after its event queue is gone, and destroying it there crashed. Its helper processes exit when their connections close.
- CEF and the Chrome engine load only at launch, and never together: each is a full Chromium instance with its own allocator and process setup. Switching to the one this process did not launch with—or to either after launching on WebKit or Ladybird—offers a relaunch, as every engine change did before.

| Launched on | Switches without a relaunch to | Needs a relaunch |
| --- | --- | --- |
| CEF | WebKit, Ladybird, back to CEF | the Chrome engine |
| Chrome engine | WebKit, Ladybird, back to the Chrome engine | CEF |
| WebKit | Ladybird, back to WebKit | CEF, the Chrome engine |
| Ladybird | WebKit, back to Ladybird | CEF, the Chrome engine |

`--openarc-engine=` still picks the launch engine for one launch.

## Shape

- `BrowserActivePageEngine()` returns the engine new pages open on (the launch engine at first). `BrowserActivatePageEngine()` changes it, loads Ladybird first when needed, and posts `BrowserEngineChoice.activeEngineDidChangeNotification`. `BrowserUsesWebKitEngine()` and `BrowserUsesLadybirdEngine()` follow the active engine; `BrowserUsesCEF()` and `BrowserUsesChromeEngine()` report which Chromium loaded at launch and guard every call into it.
- The pop-up writes the same keys the engine toggles did (`BrowserEngineChoice.setPreferredEngine`: `BrowserChromiumEngine` for CEF or Chrome, and the `BrowserWebKitEngine` and `BrowserLadybirdEngine` flags), then `BrowserEngineChoice.applyPreferredEngine()` runs; when it returns false, Settings offers the relaunch.
- The GPUI shell's pop-up writes the same keys, then calls `engine::apply_preferred_engine`; when it returns false, the shell offers the relaunch ([gpui-shell.md](gpui-shell.md)).
- Each `BrowserTabController` moves every page drawn by another engine to the new engine at its displayed address (`moveTabsToActiveEngine`), using the same `switchTabWithID:toEngine:` path as site rules. A tab without a page gets one on the new engine when it wakes. Pages reload: scroll position, typed form input, and back/forward history stay with the old page.
- Peek cards and small windows require CEF as the active engine; on other engines they open as tabs. Developer Tools and downloads follow their page's engine.

## The GPUI shell

The GPUI shell ([gpui-shell.md](gpui-shell.md)) switches the same way on the Mac. It always launches on a Chromium
engine where the bundle carries one, the CEF or Chrome choice under a WebKit or Ladybird choice, and starts WebKit or
Ladybird beside it at launch or at the switch, so it can always go back to its Chromium without a relaunch. Only
`--openarc-engine=webkit` launches it on WebKit alone, on GPUI's own loop.

| Shell launched on | Switches without a relaunch to | Needs a relaunch |
| --- | --- | --- |
| CEF | WebKit, Ladybird, back to CEF | the Chrome engine |
| Chrome engine | WebKit, Ladybird, back to the Chrome engine | CEF |
| WebKit (`--openarc-engine=webkit`) | Ladybird, back to WebKit | CEF, the Chrome engine |

- `PageEngines` (`Desktop/openarc-shell/src/engine/switching.rs`) is the one `PageEngine` the windows hold. Each page
  belongs to the engine that made it, and every call about a page goes to that engine; new pages open on the active
  engine. WebKit's page ids carry bit 40 when WebKit is not the launch engine, Ladybird's bit 41 (set by its layer), so
  ids stay apart and below 2^53. Every engine reports into the windows' one event channel.
- `engine::apply_preferred_engine(cx) -> bool` reads the keys above, starts the engine where needed and moves every
  browser window's tabs to it: each page on another engine closes and opens anew at the tab's address, shown or in the
  background as before (`BrowserWindow::move_pages_to_active_engine`). False means only a relaunch can, and nothing
  moved. At launch, `--openarc-engine=webkit|ladybird` or the setting picks the active engine before the first window.
- WebKit starts by setting `openarc_webkit`'s event sink. Ladybird pages are `BrowserChromePage`s, so the Chrome
  engine's layer (`Desktop/openarc-chrome/shim`) makes and drives them as it drives Chrome's: `oa_ladybird_start` loads
  `OpenArc Ladybird.framework` and calls `OpenArcLadybirdEngineStart`, as `BrowserLoadLadybirdEngine` does, with its
  profile in `Ladybird-<suffix>` beside Chromium's data. Ladybird's permission prompts and downloads carry tags of
  their own there. On CEF or WebKit the layer gets its own event sink (`openarc_chrome::set_events`).
- Peek cards and small windows open only while a Chromium engine is the active one; on WebKit and Ladybird their links
  open as tabs, as the Mac app's do: a link sent to a small window (from another app, a link rule, a bookmark's menu,
  the small window launcher's address) becomes a shown tab at the end of the front window's list, and New Small Window
  still shows its launcher first. A Shift- or Option-Command-click on a Ladybird page is Ladybird's own new window,
  which becomes a tab in both interfaces. Extensions and the built-in blocker stay the Chromium engine's, which keeps
  running with no page on it. Developer Tools, find, zoom, downloads, sign-ins, page tools and the agent socket's page
  commands go to the engine of the page they are about. A private window's pages open on the launch Chromium while WebKit is active (the shell's
  WebKit pages keep no private data store).
- What the shell's WebKit pages lack: find, zoom, scripts (page tools, the agent socket's `eval`, `snapshot` and
  screenshots), Boosts' document scripts, downloads and permission prompts. Ladybird's pages lack what Ladybird
  lacks in the Mac app too ([ladybird-engine.md](ladybird-engine.md#not-on-ladybird)): the built-in blocker, which only
  Chromium's and WebKit's requests go past, and extensions. They run the site's Boost and the userscripts once loaded,
  show the app's `openarc://` pages, and take Capture Full Page as the Mac app's Ladybird tabs do.
- The shell has no site rules that pick an engine per site yet (`browser.settings.siteEngines`).
- The control file's `engine <key>` writes the setting and switches, `engines` lists each tab's engine
  (`ui/window/control.rs`).

## Limits

- Each engine keeps its own cookies and storage (Chromium's profile, WebKit's data store, Ladybird's profile), so sites may ask to sign in again after a switch.
- When started alongside another engine, Ladybird keeps some helpers after its last page closes (a spare WebContent, the Compositor and RequestServer processes—about 200 MB together in one check); they exit when the app quits.
- The first switch to Ladybird blocks the main thread while its framework loads.
