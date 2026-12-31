# Ladybird engine

OpenArc can run every page on [Ladybird](https://ladybird.org), an independent engine with its own HTML, CSS and
JavaScript, with no Chromium loaded. Settings ▸ General ▸ Engine ▸ Ladybird turns it on. It is stored as a flag of its
own (`BrowserLadybirdEngine`), as WebKit's is ([webkit-engine.md](webkit-engine.md)), and choosing one clears the
other; picking Chrome again clears both and returns to the Chrome engine ([chrome-engine.md](chrome-engine.md)). The
pop-up offers Ladybird only when the bundle includes it. Open pages switch to Ladybird immediately without a relaunch:
Ladybird starts inside a Chrome-engine or WebKit process ([engine-switching.md](engine-switching.md)).
`--openarc-engine=ladybird` (or `chrome`, `webkit`) overrides the setting for one launch. Without the framework,
selecting Ladybird falls back to the Chrome engine, or to WebKit if the bundle has no Chrome engine.

## Why

- A third engine that shares no code with Chromium or WebKit: pages show how they work on a browser built from the
  specifications, and OpenArc's windows, Spaces, tabs, notes and Easels stay the same around them.
- Ladybird runs every page in sandboxed helper processes of its own (WebContent, RequestServer, ImageDecoder and the
  rest), so a crash takes down one page, as on Chromium.

## Shape

- **One bundle, several engines.** The app bundle carries `OpenArc Ladybird.framework` alongside the Chrome engine;
  the `ladybird` release edition omits the Chrome engine ([releasing.md](releasing.md#editions)). The app never links
  the framework: the GPUI shell, which `main()` (`Sources/Browser/BrowserMain.mm`) loads, reads the launch engine
  (`launch.rs`). For Ladybird it runs on its own loop without Chromium, and its Mac layer `dlopen`s the framework and
  calls `OpenArcLadybirdEngineStart` (`Desktop/openarc-chrome/shim/openarc_chrome_mac.mm`). SIGINT and SIGTERM stay
  the host's: Ladybird takes them as it starts, so the layer puts the host's actions back (`HostSignalActions`).
  Chrome's framework does not load.
- **The framework.** `Versions/A/OpenArc Ladybird` is OpenArc's layer linked with Ladybird's libraries;
  `Versions/A/Libraries` holds those libraries and the vcpkg ones they load (Skia, ICU, HarfBuzz, curl, FFmpeg …);
  `Versions/A/Helpers` holds Ladybird's helper processes (WebContent, RequestServer, Compositor, ImageDecoder,
  MediaServer, AudioServer, CameraServer, ScreenCaptureServer, VideoDecoderServer, WebRTCClient, SystemProbe and
  ProcessReaper, whose
  executables Ladybird names `ladybird-render`, `ladybird-net`, `ladybird-gpu` and so on), which find
  `Versions/A/Resources` (fonts, themes, Ladybird's own pages) beside them. Each helper runs with the hardened runtime
  and the entitlements Ladybird signs it with (`Resources/Entitlements/<executable>.entitlements`: the JIT for
  WebContent, the camera for CameraServer), with library validation off, as the helpers load Ladybird's libraries from the framework.
- **The contract** is `Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h`, which `Ladybird/engine/apply.sh`
  copies into the Ladybird tree with `BrowserChromeEngine.h`. A Ladybird page is a `BrowserChromePage`, so
  `BrowserTabController` keeps it in `TabRecord.peerPage` and shows, navigates, finds, mutes, captures, prints and
  moves it between windows, and takes its popups, keys, link status, downloads and crashes, through the code Chrome
  engine pages already use. `BrowserUsesLadybirdEngine()` marks what differs; `BrowserUsesChromium()` is 0, so no
  call into Chromium runs.
- **The layer** (`Ladybird/engine/openarc` and `Ladybird/engine/appkit`, built as the CMake target
  `openarc_ladybird`). It takes the place of Ladybird's Hub process, which runs the browser for Ladybird's own Qt UI:
  OpenArc's process runs `WebView::Application` and a `ViewImplementation` for each page itself, so Ladybird's Qt UI
  and its Hub stay out of the build.
  - `engine_main.mm`: Ladybird's `WebView::Application` without windows of its own. Its event loop is AppKit's run
    loop (`EventLoopImplementationMacOS`), so `[NSApp run]` drives both; `OpenArcLadybirdApplication` is NSApp, which
    hands Ladybird's application-defined events to its event queue and keeps Cocoa's own quit, so OpenArc's app
    delegate decides. The profile lives in `~/Library/Application Support/OpenArc/Ladybird` (`Ladybird-<suffix>` for
    an isolated runtime), apart from Chromium's and WebKit's. The process neither takes URLs from another Ladybird
    process nor hands them over.
    On macOS, the page that starts a download determines the folder in Settings ▸ Downloads. The engine calls the
    `setDownloadDirectoryResolver:` resolver once per transfer, while older engines use `setDownloadDirectory:`.
    A missing folder falls back to the system Downloads directory, and the browser chooses an unused filename
    without prompting. Downloads remain in their original profile after the tab closes, and private downloads
    never enter a regular profile’s history.
  - `appkit/`: the web view of Ladybird's former AppKit port, which Ladybird dropped for Qt; the layer carries it,
    ported to Ladybird's current API. `LadybirdWebView` takes input, IME, drag and drop, select menus, colour and
    file pickers and JavaScript dialogs, shows the frames the Compositor presents in IOSurfaces, and builds the
    context menu from what Ladybird reports was clicked (page, link, image, media).
  - `ladybird_page.mm`: `OpenArcLadybirdPage`, a container view around `LadybirdWebView`. Ladybird's link status, `window.close()` and its requests to move or resize
    the window go to the tab controller instead of Ladybird's own window. A page's `window.open` becomes an OpenArc
    tab with its opener intact (`initAsChild`), as on the Chrome engine.
  - **Scripts.** `evaluate:` and the agent CLI's `Runtime.evaluate` run as Ladybird's console input, which a page's
    Content Security Policy does not block. An expression runs inside a wrapper that keeps its value, or its promise's
    result, in the page as JSON, read back until it settles; statements do not parse there and run as they are, with
    the completion value the console reports. `Page.captureScreenshot` and the tab's picture copy the frame the view
    shows (`--full` asks WebContent for the whole page). The agent CLI's clicks, keys and text arrive as AppKit
    events in `LadybirdWebView` (`BrowserPeerPageInput`; in the GPUI shell the Chrome engine's layer, `PeerInput` in
    `openarc_chrome_mac.mm`), and its snapshots and selectors come from the page's DOM
    ([agent-access.md](agent-access.md)). A page in a covered window is hidden and hits nothing, so one that takes
    pointer input counts as shown for 5 seconds: only an agent clicks into a covered window.
  - **Boosts and userscripts.** Ladybird has no way to run a script as a document starts, so once a page has loaded
    the tab runs the site's Boost and the userscripts' `loaded_source` (`runLoadedUserScriptsInPage`; the GPUI shell's
    `engine::ladybird_scripts_after_load`), each at most once per document and wrapped as an expression, which the
    page takes at once. Private windows run neither. A Boost changed while its page is open restyles or reloads it,
    as on the other engines.
  - **Capture Full Page** asks the page for its whole content as Ladybird draws it (`captureBeyondViewport`): Ladybird
    reports no layout metrics.
  - **`openarc://` addresses.** Settings opens Ladybird's own page (`about:settings`) and shows under `openarc://`.
    The Easel's and the note's empty pages, the credits and a short "Not Available in Ladybird" page for extensions,
    history and bookmarks (OpenArc keeps those itself; Ladybird's own pages for them belong to its Qt UI) come from
    the app (`BrowserWebKitInternalPages.ladybirdPageHTML`; in the GPUI shell `engine::ladybird::scheme_page`, from the
    core's `internal_page`). The passwords page opens Settings ▸ Passwords, where OpenArc keeps saved sign-ins. A
    shared page's Add to OpenArc button goes to the app.
  - **Sign-ins.** The layer watches a page's password fields with a script of its own: the app learns a page has a
    sign-in form, offers to save what a sent form held (on submit, or when a page with typed fields navigates away), and
    fills a saved sign-in into the fields, as on the Chrome engine. The fields are read once more as the page leaves,
    so a password typed right before Return is kept whole; a page that no longer answers offers nothing.
  - **Site permissions.** Ladybird asks its UI before a site gets the camera, location, the microphone or notifications
    (`on_request_permission`); the layer shows OpenArc's site permission prompt, and the answer holds for the site
    until quit (`navigator.permissions.query` reports it). Ladybird keeps no decision of its own: an Allow is a
    one-time grant and a Deny cancels the request. After an Allow the app asks macOS once, as on the other engines;
    an allowed location reads Core Location. Ladybird answers a location request
    only for a visible document, so a page loaded in a covered window waits until it shows.
  - **Passkeys.** Ladybird keeps a site's passkeys in the keychain and confirms each use with macOS's own prompt
    (Touch ID or the Mac's password). The web view asks in a sheet which passkey to sign in with, and tells the user
    when a site has none. Passkeys offered beside a form field the user types in are not shown; the site's own
    passkey button asks instead. Security keys and phones are not offered: their prompts stay unset, so Ladybird
    neither looks for USB keys nor turns on Bluetooth.
  - **Built-in blocker.** Ladybird blocks with its own content blocker (Brave's `adblock` engine in each WebContent
    process), which no request filter of the app sees. The app hands it the text of each list turned on and the
    sites where nothing blocks (`setContentBlockerLists:disabledSites:`; the core's `sites_without_blocking`), at
    start and whenever the settings, a site's allowance in the site control center or a list's download change; the
    layer writes the lists into Ladybird's own EasyList, EasyPrivacy and EasyList Cookie lists in its profile and
    turns them on, so Ladybird's settings page shows them, and keeps Ladybird's own list updates off. A site where
    the blocker stays out covers its subdomains. A site allowed only some lists still blocks with all of them, as
    Ladybird keeps one set of lists for every page; the site control center's Ads and Trackers row allows every list.
  - **Web sign-in.** Ladybird shows no small window, so a web sign-in opens the provider's page in a tab. The page's
    end at `openarc-auth://callback?…` goes to the app before Ladybird would ask macOS for the scheme's app (which
    could be another OpenArc), also when the provider sends the person straight back with no click in the page
    (`on_hand_over_url`), and closes the tab; closing the tab ends the sign-in.
  - **Forms.** A form that fails validation shows its message in a popover below the invalid field.
  - **Pointer lock.** When a page locks the pointer (`requestPointerLock()`), the web view hides the cursor and holds
    it where it was, detached from the mouse, and the page hears how far the mouse moves. Escape, another window or
    app taking the keyboard, or the page leaving its window ends the lock.
  - **Scrollbars** follow macOS's "Show scroll bars" setting: classic scrollbars stay shown, overlay ones fade.
  - **Notifications.** Ladybird's notification manager decides what a site's `new Notification(…)` shows; the layer's
    backend shows it as a macOS notification from OpenArc, with the site under the title, as a banner even while
    OpenArc is in front, and takes down the one a tag replaces. The page gets `show`, `click` and `close`; clicking
    it brings the page's window forward.
  - **Accessibility.** VoiceOver and other assistive apps read the page from the accessibility tree LibWeb builds
    (asked for again when it is older than two seconds, and at each load while VoiceOver runs): links, buttons,
    headings, images, form controls and the text between them, in document order, as children of the web view.
    Pressing a link, button or check box clicks it in the page.
    On macOS, LibWeb reports each element's viewport bounds in CSS pixels. The web view applies page zoom and
    converts the result to screen coordinates. Text uses its parent's bounds. To check hit testing, open a page with
    a header link and a separate action. Verify the accessibility frame for each link against its visible bounds.
    Press the action through accessibility and check that only its destination opens.
  - **Dialogs and full screen.** A page in full screen hides the address, so it leaves full screen before it shows a
    dialog or asks for a permission, as in Ladybird's own interface. The Mac's window follows once the dialog's sheet
    is gone. A dialog or a file or colour picker goes away with the page that asked.
  - **New tabs.** A link opened with a middle click, the platform's modifier or the page's menu becomes an OpenArc tab
    (`open_navigation_in_new_tab`).
  - **Ladybird's settings** change as JSON (`Settings::apply_changes`): the blocker's lists and sites, permissions that
    always ask, and "restore previous session".
  - **Links to `openarc://`** on a page (the passwords page's Open Settings) open in the page's tab, as the app's own
    navigations do, rather than going to macOS, which would hand them to the default OpenArc.
  - **Print.** Ladybird has no printing of its own; File › Print and a page's `window.print()` print the whole page
    as Ladybird draws it.
  - **Developer Tools.** Ladybird speaks Firefox's DevTools protocol. The Developer Tools commands start Ladybird's
    DevTools server and say where to connect from Firefox's `about:debugging`. A DevTools connection watches its
    socket for reading and for writing at once, and macOS gives both watchers one `CFSocket` with the first one's
    callback, so the layer's event loop gives the second a duplicate of the descriptor
    (`EventLoopImplementationMacOS.mm`). Without that Firefox connected and got no answer.
- **Ladybird's code.** The layer pins Ladybird to `Ladybird/engine/LADYBIRD_COMMIT`, the commit of its release
  2026.53.0 (alpha). `patches/series` lists OpenArc's changes to Ladybird itself:
  - `openarc-subdirectory.patch` builds the layer in place of Ladybird's Qt UI: no Qt, and no Ladybird tests, which
    run that UI;
  - `window-print.patch` lets `window.print()` reach the UI: Ladybird fires `beforeprint` and `afterprint` but
    offers nothing to print in between;
  - `hand-over-url.patch` gives the view `on_hand_over_url`, which sees an address outside the web before Ladybird's
    external URL policy, which drops one asked for without a recent click;
  - `content-blocking-subdomains.patch` makes a site where the content blocker stays out cover its subdomains, as
    OpenArc's allowed sites do, for the requests of a page's process and those the browser process sends for it (its
    frames, workers and downloads);
  - `openarc-linux.patch` takes the first one's Qt and tests out on every platform, not only macOS;
  - `openarc-windows.patch` leaves Qt out of vcpkg's ports on Windows, where Ladybird's manifest asks for it
    whatever the build (its build failed there, and the host needs none);
  - `windows-root-trust.patch` lets RequestServer on Windows trust a server whose root the system's store lacks yet:
    Windows keeps only the roots something has asked for and fetches the others as it builds a chain, so the copy of
    the stores RequestServer trusts missed them and such sites failed (Amazon Root CA 1, GTS Root R1 on a fresh
    laptop). When OpenSSL finds no trusted root, Windows builds the chain from the server's certificates
    (`CertGetCertificateChain`, SSL policy); if it trusts it, its root joins the connection's store and OpenSSL
    verifies the chain again (`system_trust_windows.rs` in RequestServer's Rust service);
  - `drop-from-other-apps.patch` hands the view a drop the page ended canceled: text and links dragged from another
    app never reach the drag data store (only files do), so Ladybird cancels their drop and the view never heard of
    it; the hosts put the text into the field under it or open the link.
  - `macos-accessibility-bounds.patch` adds viewport coordinates to the inspection tree the Mac view uses for VoiceOver.
  - `download-source.patch` keeps the originating profile's download folder and progress callback with the response,
    including responses from a service worker. The download history stores neither.
  - `webrtc-media-servers.patch` makes calls through a media server work, as conference sites run them. Media the
    server announces in its offer gets a transceiver of its own with its kind, direction and streams before
    `setRemoteDescription()` resolves, not when the first packet arrives; a sender of the page's own is never taken
    for it; and an answer always takes the active DTLS role, which a server with ICE lite waits for.

  The layer's event loop keeps a notifier alive until its activation returns, as Ladybird's own loops do: a request
  or a helper that lets its notifier go from that activation crashed the process otherwise.

  A new Ladybird release is handed to an agent thread automatically ([ladybird-updates.md](ladybird-updates.md)),
  which follows the `engine-update` skill's Ladybird part (`.claude/skills/engine-update/ladybird.md`): set
  `LADYBIRD_COMMIT`, run `fetch` and `build`, and port `appkit/` and `openarc/` to what changed in `LibWebView`;
  Ladybird's Hub (`Services/Hub`) shows what a view and the application must do, and its Qt UI (`UI/Qt`) how the
  macOS parts work.

## Building

The Mac's framework builds on the Mac, so `script/ladybird_engine.sh` builds there, at low priority, in
`~/ladybird-engine` (`OPENARC_LADYBIRD_ROOT`). Linux's process builds on the Linux build host (**Linux** below).

| Step | Command | Notes |
| --- | --- | --- |
| Get the source | `./script/ladybird_engine.sh fetch` | Clones Ladybird and checks out `LADYBIRD_COMMIT`. |
| Build | `./script/ladybird_engine.sh build` | Applies the layer (`apply.sh`), builds vcpkg's ports the first time (about an hour), then the layer and Ladybird's helpers. Incremental. `OPENARC_LADYBIRD_JOBS` caps the jobs (half the cores by default). |
| Package | `./script/ladybird_engine.sh package` | Puts `OpenArc Ladybird.framework` together in `~/ladybird-engine/dist`: the layer, helpers, libraries, resources and licenses, with their load paths set for the framework, signed ad hoc. |
| Copy | `./script/ladybird_engine.sh pull` | Copies it to `ThirdParty/ladybird-engine/export` of the primary checkout; universal when the x86_64 package below is of the same commit and layer. |

Ladybird's build sets macOS 14.4 as its minimum (`CMAKE_OSX_DEPLOYMENT_TARGET` in its `CMakeLists.txt`), above the app's 13.0. The app reads it from the framework's binary and leaves Ladybird out on older systems ([engine-switching.md](engine-switching.md)); the `ladybird` edition requires it ([releasing.md](releasing.md#editions)).

Both architectures compile for a common processor (`LADYBIRD_BASELINE_CPU_TARGET=ON`: Apple's M1, x86-64-v2 on Intel).
Ladybird's Release preset alone compiles for the Mac that builds, and an older one stops at an instruction it lacks;
`package` refuses such a build.

`all` runs every step. Then `./build.sh build` stages the framework (`script/stage_engines.sh`; it also goes into
a bundle without Chromium, `OPENARC_STAGE_CHROMIUM=0`; `OPENARC_STAGE_LADYBIRD_ENGINE=0` leaves it out) and signs its
libraries, helpers and the framework with the app's identity; `script/sign_release_app.sh` signs them for release.
`script/smoke_test.sh <app> --engine ladybird` checks a build on Ladybird ([smoke-test.md](smoke-test.md)).

A Release build is universal ([releasing.md](releasing.md#architectures)), so the framework is too. With
`OPENARC_LADYBIRD_ARCH=x86_64`, `fetch`, `build` and `package` make the Intel one in their own tree,
`~/ladybird-engine/ladybird-x86_64` (a worktree of the arm64 clone) and `~/ladybird-engine/dist-x86_64`. The build runs
Ladybird's build script with an x86_64 Python (`arch -x86_64 /usr/bin/python3`), so it picks vcpkg's `x64-osx-dynamic`
triplet, with `CMAKE_OSX_ARCHITECTURES=x86_64` and an x86_64 `python3` first in `PATH` for Meson, which takes the
machine from its Python; the code generators it builds and runs are x86_64 and run under Rosetta. vcpkg's ports build
from source for the new triplet the first time. Each build records a hash of `Ladybird/engine` (`.openarc-layer`);
`pull` merges the two packages with `script/universal_merge.py` when commit and hash match (else it exports arm64 and
says why; `OPENARC_LADYBIRD_ARCHS=universal` makes that an error, `=arm64` skips the merge) and signs the result ad
hoc.

If the two `Resources/ladybird/LICENSES.txt.br` files differ, `pull` needs the `brotli` command on the Mac
(`brew install brotli`). The Rust targets can use different crates. The merger keeps the original compressed file
that contains every line of the other in order, including repeated lines. It stops if either list is empty or
neither covers the other. Run `python3 script/test_universal_merge.py` to check this with temporary bundles.

```sh
OPENARC_LADYBIRD_ARCH=x86_64 ./script/ladybird_engine.sh fetch
OPENARC_LADYBIRD_ARCH=x86_64 ./script/ladybird_engine.sh build
OPENARC_LADYBIRD_ARCH=x86_64 ./script/ladybird_engine.sh package
./script/ladybird_engine.sh pull
```

On Apple silicon, run the Intel slice of a signed Release build with
`script/smoke_test.sh <app> --engine ladybird --arch x86_64`. The first WebContent process can take longer
to start than the agent socket. Under Rosetta, AudioServer loads the system code signing requirement parser before applying Seatbelt. Otherwise the
first audio device initialization can block while Rosetta attaches the translated code signature. The helpers
keep their sandbox profiles.

Ladybird's own switches pass through with a `--ladybird-` prefix: `--ladybird-devtools=6000` starts its DevTools
server on that port, `--ladybird-debug-process=WebContent` waits for a debugger.

## Data

Ladybird keeps cookies, storage and caches separately from Chromium and the system web view. Its single
persistent store belongs to the Default profile. Named profiles cannot open in this engine. Private windows
use Ladybird's private sessions.

Since 2026.52.0 Ladybird deletes the previous run's session cookies at launch unless its own setting "restore previous
session" is on. OpenArc brings its tabs back at launch, so both hosts turn that setting on in
`create_platform_event_loop`, the only hook between the settings being read and the cookies being opened.

Settings → Profiles → Clear Browsing Data asks to restart. The new process consumes a one-use marker
in the selected runtime directory and locks Ladybird's file system store before loading the engine.
It clears cookies, HSTS, local storage, IndexedDB, service workers, origin files and HTTP caches.
Downloads, history, permissions, filter lists and other profiles stay intact. When updating Ladybird,
check the supported LibWebView schema versions in `Core/openarc-core/src/ladybird_store.rs` and run
`script/gpui_shell/linux_ladybird_clear_check.sh` against the packaged host.

## Not on Ladybird

- Many sites still break or look wrong: Ladybird is in alpha, and this is its release 2026.53.0.
- Extensions (OpenArc does not expose Ladybird's extension manager), Peek cards and small windows (they open as tabs,
  a web sign-in's too), translation, site settings, battery saver throttling and tracing.
- The built-in blocker's allowances for single lists on a site: Ladybird blocks there with every list unless they
  cover all the lists turned on.
- Protected video (no EME/FairPlay) and picture in picture. Sites whose rule sends them to WebKit still open in
  WebKit tabs.
- Passkeys on security keys and phones, and passkeys kept by iCloud Keychain or another browser: Ladybird uses only
  the passkeys it keeps itself.
- Screen sharing on Windows and on X11: Ladybird has `getDisplayMedia` since 2026.53.0 and asks its UI for the screen
  or window there, for which OpenArc shows no picker, so the page is refused. On the Mac it opens macOS's own picker
  and on Wayland the desktop portal's.
- Calls through some media servers. Ladybird ignores `sendEncodings`, so it sends one layer where a site asks for
  simulcast, and a server that waits for the layers passes no video on. Its WebRTC library accepts only SHA-256
  certificate fingerprints: a server that offers another hash (mediasoup's demo offers SHA-512) never connects.
- Suggestions under a text field with a `<datalist>`: Ladybird sends them since 2026.52.0, through the select menu's
  request. A menu would take the keyboard from the field, so both hosts turn them down.
- Sites that ask for a name and password through the browser (HTTP authentication): Ladybird can ask since 2026.52.0
  (`on_request_authentication`), OpenArc shows no dialog for it yet, and such a page answers 401.
- [Safe Browsing](chrome-engine.md#safe-browsing). The Chrome engine's key does not add phishing or malware
  warnings to Ladybird.
- Notification actions.
- Developer Tools docked beside the page; Ladybird's open in Firefox.
- A page's certificate chain in the site info.
- The Mac accessibility tree omits heading levels, tables, and live regions. Positions can lag behind scrolling
  until the next tree refresh.
- A page in a window covered by others is not drawn (Ladybird skips occluded pages, as Chromium does), so a capture
  of it gives no picture until the window shows.

## Linux

The GPUI shell on Linux ([gpui-shell.md](gpui-shell.md)) runs Ladybird beside the Chrome engine or CEF, as the Mac's
does, and switches to it and back live ([engine-switching.md](engine-switching.md#the-gpui-shell)). Ladybird runs in a
process of its own there, `openarc-ladybird`, which takes the place of Ladybird's Hub as the Mac's layer does in the
app's process: the shell runs Chromium's message loop, and Ladybird's application and views run on Ladybird's own
loop in the host, with its helpers (WebContent, RequestServer, Compositor …) as its children.

- **Wayland**. The shell starts the host with `--openarc-offscreen` and checks the
  `offscreen` capability in its ready message. The host skips Xlib. On each frame request
  it sends a JSON header with the request ID. When the page changed, the header includes
  width and height and exactly width × height × 4 bytes of BGRA follow the newline.
  The reader limits the frame size and consumes those bytes before reading the next line.
  GPUI routes page input to the host over the same socket.
- **The host** (`Ladybird/engine/linux`, the CMake target `openarc_ladybird_host`, built in place of the Mac's
  framework by `linux/host.cmake`): `host_main.cpp` runs `WebView::Application` and a view per page (`PageView`, the
  Mac's `WebViewBridge` for Linux), `x11_surface.cpp` makes each page's X11 window as a child of the shell's page
  holder, shows the frames the Compositor presents from memory there (`--force-cpu-painting`, `XPutImage`) and reads
  the window's pointer, wheel, key and focus events into Ladybird's input events (`host_keys.cpp`). Xlib stays in its
  own file, as its macros clash with Ladybird's names.
- **The protocol.** The shell starts the host with one end of a socket as descriptor 3 (`--openarc-fd=3`, the profile
  with `--openarc-data=`, Ladybird's switches with their `--ladybird-` prefix dropped) and speaks one JSON object a
  line each way (`Desktop/openarc-shell/src/engine/ladybird_host.rs`, `LadybirdHostEngine`): commands to make,
  load, size, show, focus and close pages, find, zoom, mute, run console input, take pictures, answer permission
  prompts and dialogs, cancel downloads, set the download folder and the blocker's lists, keep the window's
  shortcuts; events for addresses, titles, icons, loading, link status, opened pages, focus, crashes, permission
  prompts, dialogs, downloads, fullscreen, find results, sound, kept shortcuts, the clipboard and a web sign-in's
  callback. A thread writes, another reads; the main thread handles what it read. The host ends when the shell's end
  closes, and Ladybird's helpers with it.
- **Closing a page on Linux.** `close_requested` is the page's `window.close()`: the shell answers with `close`. The
  host answers every `close` with `closed` after `XSync`, and says `confirms_close` in its ready message. Only then
  may the shell destroy the page's holder: the child inside belongs to another X connection, and a `BadWindow` ends
  the host. With an older host the holders stay until its process ends.
- **What the pages do**, as the Mac's Ladybird pages: the app's `openarc://` pages (Ladybird's settings under
  `openarc://settings`, the core's internal pages from the shell, which hands the HTML over), the site's Boost and the
  userscripts once loaded, scripts and the agent socket's `Runtime.evaluate` as console input (the same wrapper and
  polling), `Page.captureScreenshot` from the frame or, with `captureBeyondViewport`, the whole page, the agent's
  clicks, keys and text as events of the page's window, find with match counts, zoom, mute, downloads into the chosen
  folder, the shell's permission prompt (an Allow holds for the site until quit) and dialogs, kept sign-ins found,
  offered and filled by the same script, the built-in blocker through Ladybird's ContentBlocking with OpenArc's lists,
  a web sign-in's callback (`on_hand_over_url`), element fullscreen (Escape leaves it), the shell's crash page when
  WebContent goes, and private windows on Ladybird's private sessions. The window's shortcuts reach the shell from a
  page (`reserve`, as CEF keeps them).
- **What the shell shows for them**, where the Mac's web view shows its own: a select element's list in the shell's
  menu at the element (`ui/window/page_select.rs`), the page's context menu in the shell's menu (`page_menu.rs`, from
  what Ladybird reports was under the pointer; its copy, cut, paste, Select All, saving a link or a picture, Copy
  Image and Inspect go back to the page), a file input's files from the system's file dialog in a desktop session (the
  desktop portal's), else a path typed into the shell's prompt, a colour input's colour as `#rrggbb` in the shell's prompt, and the page's
  JavaScript dialogs. Print and `window.print()` make a PDF of the whole page as Ladybird draws it in the download
  folder and open it in the system's viewer, which prints it (not while a check drives the shell through
  `OPENARC_SHELL_CONTROL`: the PDF only lands in the folder). A site's notifications are the shell's system
  notifications, the site under the title. Developer Tools start Ladybird's DevTools server and open Firefox on the
  page where it is installed, else say where to connect from Firefox's `about:debugging`, as on the Mac. The page
  reads and writes the shell's clipboard.
- **Input**: the input method in `$XMODIFIERS` (ibus, fcitx) types into pages through XIM, a composition going in
  when it is committed (its marked text shows in the input method's own window); files dragged from other windows
  drop on pages (XDND), and a drop the page leaves alone opens what was dropped.
- **Not on Linux yet**, beyond **Not on Ladybird**: GPU presentation: frames come from memory
  (`--force-cpu-painting`). Showing them from the GPU would need a Vulkan swapchain on each page's window importing the
  Compositor's dmabufs, as Ladybird's Qt UI does, which the Linux build host, with no GPU, cannot check.

| Step | Command | Notes |
| --- | --- | --- |
| Everything | `./script/ladybird_linux.sh all` | `fetch`, `image`, `build`, `package` on the Linux build host. |
| Get the source | `./script/ladybird_linux.sh fetch` | `~/ladybird-linux/ladybird` at `LADYBIRD_COMMIT`, a shallow fetch. |
| Container | `./script/ladybird_linux.sh image` | Ubuntu 22.04 with clang 22, gcc 14 and CMake 3.30+ (`script/ladybird_linux/Dockerfile`): the host's are too old, and its glibc stays the one the result runs on. |
| Build | `./script/ladybird_linux.sh build` | Applies the layer and patches (`apply.sh`), builds vcpkg's ports with gcc 14 the first time (about an hour), then Ladybird and the host with clang 22 (gcc 14 leaves LibWeb's consteval constructors out). `OPENARC_LADYBIRD_LINUX_JOBS` caps the jobs (8). |
| Package | `./script/ladybird_linux.sh package` | `~/ladybird-linux/dist`: `bin/openarc-ladybird`, `libexec/` (helpers), `lib/` (Ladybird's, vcpkg's and gcc 14's C++ libraries, found through `$ORIGIN` run paths), `share/Lagom`, `share/licenses`. |

The Linux build sets `LADYBIRD_BASELINE_CPU_TARGET=ON` for C++ and Rust (x86-64-v2). Run `build` before
`package` on older build trees. Reconfiguring in place lets Ninja rebuild objects that used the build host's
instruction set. A host-specific build can start normally and still crash WebContent on the first page on another CPU.

`script/gpui_shell.sh linux-build` copies the package to `ladybird/` beside the shell, where Settings ▸ General ▸
Engine finds it (`OPENARC_LADYBIRD_HOST` names another host). The tree takes about 15 GB on the host.

## Windows

The GPUI shell on Windows runs Ladybird as Linux's does: a process of its own beside the Chrome engine or CEF,
switched to live, offered by Settings ▸ General ▸ Engine where the build carries it (`ladybird\` beside the
program). The host is Linux's (`Ladybird/engine/linux/host_main.cpp`, the same commands and events) with a Win32 side
(`Ladybird/engine/windows`) in place of X11's:

- **Pages** are child windows of the shell's page holder, a window of the shell's process. They live on a thread of
  the host's own that only pumps their messages, as a child window of another process shares its input queue with
  the shell's window and a host busy in Ladybird's loop must never keep the shell waiting; the thread hands its events
  to Ladybird's loop through a queue and a loopback socket the loop watches. Frames come from memory
  (`--force-cpu-painting`) and are drawn with `SetDIBitsToDevice` into layered windows: the shell's window draws with
  DirectComposition and has no redirection surface, where a child window's GDI drawing would not show (a layered child
  window needs the host's manifest, `openarc-ladybird.manifest`, to declare Windows 10). A page window fills its holder
  and follows the sizes the holder gives it. The host is per-monitor DPI aware and draws pages at the screen's scale.
- **Input**: the pointer, wheel, keys and focus of the page's window. A wheel's whole notches scroll in steps of the
  system's lines a notch (40 pixels a line); a touchpad's fractions of a notch, both ways (`WM_MOUSEHWHEEL` too),
  scroll as far in pixels, continuously, as Ladybird's precise wheel input. Each key goes in as the X keysym and evdev
  keycode X would report, so `host_keys.cpp` maps keys for both (`windows/keysyms.h` holds the keysyms it names); a
  key and the characters `TranslateMessage` makes of it go in as one key event, and AltGr's text as text. An input
  method's composition shows in the page as its marked text (IMM32's `WM_IME_COMPOSITION`, handed to Ladybird's
  input-method calls as its Qt UI does); the input method shows only its candidates, beside the text field's caret.
  The pages' thread has a hidden top-level window, as Windows gives a thread its input method only with one: before it a
  Chinese keyboard typed plain letters. The keyboard's language is a thread's own, so the pages and the shell keep one
  between them (`page_language` here, `PAGE_LANGUAGE` in `Desktop/openarc-native/src/windows.rs`): Windows counts the
  next language of Win+Space from the shell's window, and without it never came past the first.
  What other apps drag over a page comes through OLE (`RegisterDragDrop`): files, a link (a browser's
  `CFSTR_INETURLW`, or text that is one web address) and plain text. Dropped text the page leaves alone goes into the
  text field under the drop; a link dropped elsewhere opens in the tab. Alt+F4 in a page closes the shell's window.
- **The channel** is a TCP connection on the loopback interface, as Windows hands a process no socket at a descriptor
  number: the shell listens, starts the host with `--openarc-port=` and `--openarc-token=`, and takes the connection
  that first sends the token (`ladybird_host.rs`'s `Channel`).
- A file input shows the system's file dialog.

Ladybird builds on Windows only natively, with clang-cl and vcpkg's ports built at configure time;
its build instructions call that build experimental. `script/ladybird_windows.sh` builds it on the Windows machine
(`ssh win`) in `C:\lb`:

| Step | Command | Notes |
| --- | --- | --- |
| Toolchain | `./script/ladybird_windows.sh toolchain` | Visual Studio 2022 Build Tools (MSVC, Windows 11 SDK), LLVM 20.1.8 (the clang-cl Ladybird's CI uses), Python 3.13, rustup, and CMake 3.31, Ninja and MinGit in `C:\lb\tools`; each download's SHA-256 checked. About 7 GB. |
| Get the source | `./script/ladybird_windows.sh fetch` | `C:\lb\src` at `LADYBIRD_COMMIT`. |
| Build | `./script/ladybird_windows.sh build` | The Linux build host applies the layer and patches through `/mnt/c` (`apply.sh`); then vcpkg's ports the first time (about half an hour), Ladybird and the host, detached from the ssh session (`build.log`). Release without debug information. |
| Package | `./script/ladybird_windows.sh package` | `C:\lb\dist`: `bin\` (`openarc-ladybird.exe`, the helpers `ladybird-render.exe` …, every DLL), `share\Lagom`, `share\licenses`. |

`script/gpui_shell.sh windows-build` copies the package to `ladybird\` beside the shell. The tree takes about 9 GB
once vcpkg's build trees and Rust's intermediate files are gone.

The package is x64 only. Windows on ARM ships without Ladybird: Ladybird has no arm64 Windows build, and this one
would cross-compile vcpkg's ports and Ladybird's code generators for arm64 on the x64 laptop. The arm64 layout has
no `ladybird\`, so Settings offers no Ladybird there.

Not on Windows, beyond **Not on Ladybird** and Linux's GPU presentation: Ladybird's renderer sandbox
(`RendererSandboxUnimplemented.cpp`: WebContent runs with the user's rights), a camera backend and the audio device
list (FIXMEs in CameraServer and AudioServer), and a page's own `drop` handler seeing the text or link dragged from
another app: LibWeb's drag data takes only files from outside the page, so the host puts dropped text in for the page.

## First launch

Ladybird looks through the Downloads folder for unfinished downloads when it starts. An app the user never let into
Downloads waits there for macOS's prompt before its first window; OpenArc itself already has the permission. Isolated
test copies with their own bundle id see the prompt once, as long as they are signed with the same identity.
