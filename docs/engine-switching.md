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

## Limits

- Each engine keeps its own cookies and storage (Chromium's profile, WebKit's data store, Ladybird's profile), so sites may ask to sign in again after a switch.
- When started alongside another engine, Ladybird keeps some helpers after its last page closes (a spare WebContent, the Compositor and RequestServer processes—about 200 MB together in one check); they exit when the app quits.
- The first switch to Ladybird blocks the main thread while its framework loads.
