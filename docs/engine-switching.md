# Switching engines while the app runs

Settings ▸ General ▸ Engine (Chrome, WebKit, Ladybird — whichever the bundle carries) moves open pages to the chosen engine without a relaunch when the running process supports it:

- WebKit is the system framework and loads into any process.
- Ladybird starts inside a process launched on the Chrome engine or WebKit. `BrowserLoadLadybirdEngine` (`Sources/Browser/LadybirdEngine/BrowserLadybirdEngineMain.mm`) loads its framework and calls `OpenArcLadybirdEngineStart` (`Ladybird/engine/openarc/engine_main.mm`), which creates Ladybird's application without running its own loop. Ladybird shares the host run loop: a run loop observer processes its event queue on each turn, and Ladybird never stops the loop. At exit, the app keeps the Ladybird application instead of destroying it—static destructors run after its event queue is gone, and destroying it there crashed. Its helper processes exit when their connections close.
- The Chrome engine loads only at launch (a full Chromium instance with its own allocator and process setup). Switching to it after launching on WebKit or Ladybird offers a relaunch.

| Launched on | Switches without a relaunch to | Needs a relaunch |
| --- | --- | --- |
| Chrome engine | WebKit, Ladybird, back to the Chrome engine | nothing |
| WebKit | Ladybird, back to WebKit | the Chrome engine |
| Ladybird | WebKit, back to Ladybird | the Chrome engine |

An engine whose framework needs a newer macOS than the Mac's counts as missing: `BrowserEngineChoice.frameworkBinaryPath` and `ladybirdFrameworkBinaryPath` read the version from the binary's build version load command (`core_macho_minimum_system_version`) and return nil, so the pop-up, the launch and the loaders leave it out, as for a bundle without it. Ladybird needs macOS 14.4; the Chrome engine and WebKit run on the app's macOS 13. The GPUI shell checks the same way (`platform::can_load`). `OPENARC_SYSTEM_VERSION=13.0` makes both behave as on that macOS ([BrowserSystemVersion](../Sources/Browser/BrowserSystemVersion.swift)).

`--openarc-engine=` sets the launch engine for one launch; `cef` (the Chromium engine in earlier versions) maps to `chrome`.

## Shape

- `BrowserActivePageEngine()` returns the engine for new pages (initially the launch engine). `BrowserActivatePageEngine()` changes it, loads Ladybird first if needed, and posts `BrowserEngineChoice.activeEngineDidChangeNotification`. `BrowserUsesWebKitEngine()` and `BrowserUsesLadybirdEngine()` track the active engine; `BrowserUsesChromium()` reports whether the Chrome engine loaded at launch and guards every Chromium call.
- The pop-up writes the same keys as the old engine toggles (`BrowserEngineChoice.setPreferredEngine`: `BrowserChromiumEngine` for Chrome, plus the `BrowserWebKitEngine` and `BrowserLadybirdEngine` flags), then calls `BrowserEngineChoice.applyPreferredEngine()`; if it returns false, Settings offers a relaunch. At launch, `migrateStoredChromiumEngine` converts a missing or `cef` `BrowserChromiumEngine` value to `chrome`.
- The GPUI shell's pop-up writes the same keys, then calls `engine::apply_preferred_engine`; when it returns false, the shell offers the relaunch ([gpui-shell.md](gpui-shell.md)).
- Each `BrowserTabController` moves every page drawn by another engine to the new engine at its displayed address (`moveTabsToActiveEngine`), using the same `switchTabWithID:toEngine:` path as site rules. A tab without a page gets one on the new engine when it wakes. Pages reload: scroll position, typed form input, and back/forward history stay with the old page.
- Peek cards and small windows require the Chrome engine as the active engine; on WebKit and Ladybird their links open as tabs. Developer Tools and downloads use their page's engine.

## The GPUI shell

On macOS the [GPUI shell](gpui-shell.md) uses Chrome's loop only when the Chrome engine is the launch's engine: the
last `--openarc-engine=`, else Settings, in a bundle that includes it. A WebKit or Ladybird launch, and a bundle
without Chrome, use GPUI's own loop and load no Chromium; pages there switch between WebKit and Ladybird without a
restart, and the Chrome engine takes a relaunch. A launch on Chrome's loop switches to WebKit or Ladybird and back
without restarting, Chromium staying loaded until the next launch. On Windows and Linux the shell uses Chrome's loop
whenever the bundle includes it. Both loops open installed web apps directly at their start URL.

On macOS, restarting for an engine change drops the previous engine arguments. Legacy `cef` means Chrome (`EngineKind::from_key`). Windows and Linux migrate the
old preference and profile folder (`launch::migrate_from_cef`).

| Shell launched on | Switches without a relaunch to | Needs a relaunch |
| --- | --- | --- |
| Chrome engine | WebKit, Ladybird, back to the Chrome engine | — |
| GPUI's own loop (no Chrome engine; on the Mac also a WebKit or Ladybird launch) | WebKit and Ladybird, either way | the Chrome engine |

- `PageEngines` (`Desktop/openarc-shell/src/engine/switching.rs`) is the one `PageEngine` the windows hold. Each page
  belongs to the engine that made it, and every call about a page goes to that engine; new pages open on the active
  engine. WebKit's page ids carry bit 40 when WebKit is not the launch engine, Ladybird's bit 41 (set by its layer), so
  ids stay apart and below 2^53. Every engine reports into the windows' one event channel.
- `engine::apply_preferred_engine(cx) -> bool` reads the keys above, starts the engine where needed and moves every
  browser window's tabs to it: each page on another engine closes and opens anew at the tab's address, shown or in the
  background as before (`BrowserWindow::move_pages_to_active_engine`). False means only a relaunch can, and nothing
  moved. At launch, `--openarc-engine=webkit|ladybird` or the setting picks the active engine before the first window.
- WebKit starts with `WebKitEngine::start` (`engine/webkit.rs`), which sets `openarc_webkit`'s event sink, the page
  alerts' words and the blocker's content rules. Ladybird pages are `BrowserChromePage`s, so the Chrome
  engine's layer (`Desktop/openarc-chrome/shim`) makes and drives them as it drives Chrome's: `oa_ladybird_start` loads
  `OpenArc Ladybird.framework` and calls `OpenArcLadybirdEngineStart`, as `BrowserLoadLadybirdEngine` does, with its
  profile in `Ladybird-<suffix>` beside Chromium's data. Ladybird's permission prompts and downloads carry tags of
  their own there. On WebKit the layer gets its own event sink (`openarc_chrome::set_events`).
- Peek cards and small windows open only while the Chrome engine is the active one; on WebKit and Ladybird their links
  open as tabs, as the Mac app's do: a link sent to a small window (from another app, a link rule, a bookmark's menu,
  the small window launcher's address) becomes a shown tab at the end of the front window's list, and New Small Window
  still shows its launcher first. A Shift- or Option-Command-click on a Ladybird page is Ladybird's own new window,
  which becomes a tab in both interfaces. Extensions stay the Chromium engine's, which keeps running with no page on
  it; the built-in blocker blocks on WebKit pages too, with the same lists compiled into WebKit content rules
  (`openarc-shell.<list>.<version>.<digest>` in WebKit's store). Developer Tools, find, zoom, downloads, sign-ins,
  page tools and the agent socket's page commands go to the engine of the page they are about. A private window's
  WebKit pages share one store that keeps nothing while the app runs, as the Mac app's do.
- The shell's WebKit pages (`Desktop/openarc-webkit`) are set up as the Mac app's `BrowserWebKitPage`: Safari's
  user agent, each profile's own store (`WKWebsiteDataStore(forIdentifier:)`, the same identifier as the Mac app's for
  the same data folder: `…/CEF-<suffix>/Default` for the window's own profile, `engine::webkit::window_profile_folder`), find with match counts, page zoom, scripts and DevTools methods for the agent socket and page
  tools (`Runtime.evaluate`, screenshots, history, cookies, input as AppKit events), downloads into the download
  folder, the shell's permission prompt for the camera, the microphone and location (prompts carry bit 40, downloads
  `0x4000_0000`), Boosts and userscripts as documents start, popups that keep `window.opener`, page alerts, file
  pickers, media reports and controls, Picture in Picture, printing, View Source (the source text at the
  `view-source:` address), Web Inspector docked in the page, and the app's `openarc://` pages (the core's internal
  pages, as `BrowserWebKitInternalPages` serves them). Beyond the Mac app's WebKit tabs they report the link under the
  pointer and ask the shell's prompt for the camera, the microphone and location (the Mac app's leave the camera and
  the microphone to WebKit's own prompt and refuse location). They lack, as the Mac app's WebKit tabs do: site
  notifications, saved sign-ins (fill and save), a sign-in sheet for HTTP authentication, and Chromium's history
  database. They run the profile's extensions as the Mac app's do ([extensions-webkit.md](extensions-webkit.md#mac-webkit-pages)):
  Chromium's enabled ones and the Firefox add-ons View ▸ Add Add-on to WebKit Pages installs, with no toolbar buttons
  or pop-ups. Picture in Picture needs WebKit's `_setAllowsPictureInPictureMediaPlayback:`, which WKWebView on the
  Mac leaves off; both interfaces turn it on, so View ▸ Open Picture in Picture and leaving a tab with a playing video
  float it.
- Ladybird's pages lack what Ladybird
  lacks in the Mac app too ([ladybird-engine.md](ladybird-engine.md#not-on-ladybird)), such as extensions. They run
  the site's Boost and the userscripts once loaded, show the app's `openarc://` pages, and take Capture Full Page as
  the Mac app's Ladybird tabs do. The built-in blocker blocks on them through Ladybird's own blocker, which gets the
  lists turned on and the sites where nothing blocks at Ladybird's start and after each change
  (`engine::ladybird::content_blocker_changed`); their downloads go to the download folder, and a web sign-in opens
  in a tab whose page hands the callback over ([ladybird-engine.md](ladybird-engine.md)).
- On Linux and Windows the shell starts Ladybird the same way, beside the Chrome engine or the system's web view, at
  launch or at the switch, but as a process of its own (`openarc-ladybird`, `engine/ladybird_host.rs`) whose X11 or
  Win32 child windows sit in the pages' holders ([ladybird-engine.md](ladybird-engine.md#linux),
  [Windows](ladybird-engine.md#windows)); Settings ▸ General ▸ Engine offers it where the build carries the host
  (`ladybird/` beside the shell) and, on Linux, a display runs. Its pages are tagged and routed as the Mac's (bit 41 on
  pages, prompts and dialogs, `0x8000_0000` on downloads), and they get the window's shortcuts, which `PageEngines`
  keeps for every engine that starts later.
- Site rules pick the engine per site as the Mac app's `engineForURLString` does, for every engine
  (`engine/site_engines.rs`, through the core's `CorePageEnginePolicy`): the person's rule in
  `browser.settings.siteEngines` ("webkit" or "chromium"), else WebKit for streaming sites and sites whose protected
  video failed while `browser.settings.opensStreamingSitesInWebKit` is on; "chromium" is the engine pages open on
  otherwise, Ladybird too while it is active, and while WebKit is active every page is WebKit's.
  `PageEngines::create_tab_page` opens a tab's page on its site's engine. A page that goes to a WebKit site moves its
  tab there; an address the app loads (`PageEngine::load`) moves it either way, a link the page follows only to
  WebKit. A tab moving from a Chromium engine to WebKit takes its site's cookies along first, waiting 3 s at most,
  as the Mac app's `switchTabWithID:toEngine:` does: the profile's cookies on the registrable domains the core's
  `engine_cookies::transfer_domains` picks from the page and its history (`PageEngines::copy_cookies_to_webkit`). The
  Chrome engine gives them through DevTools (`Page.getNavigationHistory`, `Network.getAllCookies`). View ▸ Open Page
  in WebKit (or in Chromium) keeps the other
  engine for the shown site, and the streaming settings move open tabs when they change.
- The control file's `engine <key>` writes the setting and switches, `engines` lists each tab's engine
  (`ui/window/control.rs`).

### Windows and Linux: the system's web view

On Windows and Linux the WebKit engine's place is the system's web view (`Desktop/openarc-webview`, which has the
calls of `Desktop/openarc-webkit`, so `engine/webkit.rs` drives both): WebView2, Edge's runtime, on Windows, and
WebKitGTK 4.1 on Linux. Settings ▸ General ▸ Engine shows it as Edge WebView2 or WebKitGTK where it is installed
(`EngineSetup::beside_program`: the Chrome engine is a folder beside the program there); it keeps the `webkit` key in
the settings, the site rules and the control file. It starts beside the Chrome engine at launch or at the switch, in
the same process and on its UI thread, and switches live both ways: tabs move to it at their address, a tab moving
from a Chromium engine carries its site's cookies, a private window's pages keep no data (WebView2's InPrivate
profile, WebKitGTK's ephemeral context), and every other profile keeps a store of its own (WebView2 profiles in
`<data>/WebView2`, WebKitGTK data in `<data>/WebKitGTK/Profiles`). In a bundle without the Chrome engine the program
runs it alone, on GPUI's own loop (`launch::run_on_webkit`), with Ladybird beside it: on Linux GTK opens the X server
before anything else can take a Wayland compositor, and GLib's context runs every 8 ms
(`engine::webkit::pump_on_gpui_loop`); on Windows the pages load there but do not show yet.

- **Windows:** each page is a WebView2 controller in a host window of the layer's inside the shell's page holder, which
  follows the holder's size. The loader is linked statically (`WebView2LoaderStatic.lib` from `webview2-com-sys`), so
  the shell starts without the runtime. Chrome's message loop runs it, or GPUI's own without Chromium. Find is
  WebView2's own (`ICoreWebView2Find`, which counts matches and the selected one); DevTools methods go to the page as they are
  (`CallDevToolsProtocolMethod`), which also gives the agent socket real input, screenshots and cookies; downloads
  go to the folder Settings chose (`DownloadStarting`), with no bubble of WebView2's; permission prompts, dialogs and
  the context menu are the shell's (`PermissionRequested`, `ScriptDialogOpening`, `ContextMenuRequested`, whose
  request stays open so Copy Image, Save Image and Inspect run WebView2's own items); the blocker filters each request
  (`WebResourceRequested`, the core's blocker by resource type) and hides with its script; `openarc://` is a custom
  scheme the shell answers; element fullscreen takes the window as the Chromium engines' does; `window.print()` and
  File › Print show WebView2's print preview. The window's shortcuts reach the shell before the page: a page's
  keys go to WebView2's process, where GPUI's message hook (which sees the Chrome engine's pages' keys) never sees
  them, so the window keeps its shortcuts for WebView2's pages as for Linux's pages (`reserve_key`), which the layer
  answers from `AcceleratorKeyPressed`; the modifiers held are read from the keyboard too (`GetAsyncKeyState`), since
  those keys never change the shell's thread's key state. WebView2 shows a
  `view-source:` address's source itself but reports the page's own address, so the layer hands the shell the
  `view-source:` address it was sent to while that page shows.
- **Linux:** each page is a `WebKitWebView` in a GTK 3 pop-up window reparented into the page holder (GTK 4 cannot
  put a window into a foreign X11 window, and Chrome's process loads GTK 3). WebKitGTK is loaded with `dlopen`
  (`shim/openarc_webview_gtk.c` resolves each call), so the shell starts without it; the build host needs
  `libwebkit2gtk-4.1-dev` for its headers, and without them the shell builds without the engine. Chromium's UI loop
  on Linux is GLib's (`MessagePumpGlib`), which runs WebKitGTK's sources; until it runs, and on a loop that is not
  GLib's, a helper thread polls GLib's context and wakes the loop through an eventfd the launch engine's loop watches
  (`engine::webkit::attach_loop`). A pump of the layer's beside a running `MessagePumpGlib` upset its iterations and
  held pages' loads for a minute, so the layer stops once it sees the loop holding the context. The blocker's lists
  are WebKit content rules, compiled into WebKitGTK's filter store as on the Mac; find is WebKit's find controller
  (the layer counts the selected match, which WebKitGTK does not report); a page clicked takes the X input focus
  itself, as no window manager focuses a window inside another app's; the window's shortcuts reach the shell before
  the page (`reserve_key`). On an X server without DRI3 (Xvfb, a remote display) pages draw without WebKit's DMA-BUF
  renderer, which would show them blank there. Chromium's fork handler in its browser process gives every child a
  new stack canary, also the children GLib forks to start WebKit's processes, which then aborted ("stack smashing
  detected") before running the new program and left pages unloaded; the layer's own fork handler gives such a
  child the parent's canary back. A page a page opens is a view related to its opener (it keeps `window.opener`),
  and WebKitGTK runs it with its opener's user content manager whatever manager it is made with: the layer keeps
  each page's scripts and lists itself and fills the shared manager with all of them, each page's main-frame
  scripts guarded to its address and its messages marked with the page. The shell makes page holders on an X
  connection of its own, so the server may take the layer's request to put a page into its holder before the one
  that makes the holder: the page then waits out of sight and tries again, rather than showing at the screen's
  corner. Print and `window.print()` show GTK's print dialog without waiting for it (WebKit's own dialog is modal
  and would hold the shell's loop until it closed); `view-source:` shows the page's source text the layer reads. WebKit opens the Web
  Inspector attached inside the page when it opens before the layer's call to detach it takes (the inspector's page
  loads in a process of its own), so the layer takes WebKit's request to attach it and detaches it into its window.
  The app's `openarc://` pages show on both web views as on the Mac's WebKit pages, their text naming the web view.

What the system's web view lacks or does otherwise there, and why:

- Extensions: WebView2 pages run the profile's Chromium extensions, added to the page's WebView2 profile from their
  folders as its first page starts (those allowed in private browsing in a private window's), without toolbar
  buttons or pop-ups, as the Mac's WebKit pages run them; WebKitGTK runs none. The extensions of the profile's
  library for these pages (`WebKit Extensions` in the Chrome engine's profile folder); `windows_check.py` puts the
  smoke test extension there and its content script answers from a WebView2 page (`webview-extension`). The shell's
  extension buttons and pages stay Chromium's.
- Boosts and userscripts run in frames too, as on the Mac's WebKit pages: the scripts for a frame's address, guarded
  to that frame, are added as its navigation starts (WebKitGTK's navigation policy decision for the frame; WebView2's
  `FrameCreated`, then the frame's `NavigationStarting` and `ContentLoading`, which runs them with `ExecuteScript`).
  On WebView2 a script is added asynchronously, so a document that starts before WebView2 has it misses it; the
  scripts also run as its content starts loading.
- The task manager cannot name a renderer: neither gives a page's renderer process. WebView2's certificate chain
  comes from DevTools' security domain (`Security.visibleSecurityStateChanged`, each time the page's visible
  security state changes); the network domain's `getCertificate` gives WebView2 no chain.
- Picture in Picture: WebKitGTK has none, so the layer shows the page itself in a small window above the others
  (480×270 at the screen's bottom right, titled Picture in Picture), a style making its playing video fill it; the
  command again, the window's close button or showing the tab brings it back. WebView2's is the page's own
  `requestPictureInPicture`, called through DevTools' `Runtime.evaluate` with a user gesture, which it needs, and
  shown in the runtime's own floating window. A video in Picture in Picture counts as media that can resume, wherever
  it stopped, so the tab keeps its state; and media never put in the page (`new Audio()`) stays reported while
  paused, as its mini player needs.
- Save Page As writes MHTML for the complete page (both web views' only whole-page form), HTML for the page alone.
- Site notifications are refused, saved sign-ins are not filled or offered, and HTTP sign-in prompts are the web
  view's own, as on the Mac's WebKit pages.
- Developer Tools (WebView2's DevTools, WebKit's Web Inspector detached into a window of its own) dock beside the
  page as Chrome's do (`openarc_native::devtools` finds their window by its title), and the same command closes
  them; WebView2 has no call to close them, so the layer closes the DevTools window it finds by title. The Web
  Inspector's window keeps GTK's own title bar.
- The agent socket is served on every platform (gpui-parity.md, **Agents, importing and downloads on Windows and
  Linux**); the control file's `page-devtools` also sends the agent's DevTools methods to a page (`linux_check.py`
  and `windows_check.py` check them so).
- Linux runs on X11 (XWayland under Wayland), as the rest of the shell.

On macOS, the engine that loads a page handles phishing and malware warnings in both AppKit and GPUI. A site
rule or manual engine change reloads the page without carrying over the previous engine's verdict. Chromium
uses [Safe Browsing](chrome-engine.md#safe-browsing). WebKit uses its own fraudulent website warnings. This
build of Ladybird has no equivalent warning.

## Limits

- Each engine keeps its own cookies and storage (Chromium's profile, WebKit's data store, Ladybird's profile), so sites may ask to sign in again after a switch.
- When started alongside another engine, Ladybird keeps some helpers after its last page closes (a spare WebContent, the Compositor and RequestServer processes—about 200 MB together in one check); they exit when the app quits.
- The first switch to Ladybird blocks the main thread while its framework loads.
