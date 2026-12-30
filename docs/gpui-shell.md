# GPUI shell

OpenArc's desktop interface: the same window on macOS, Windows and Linux, drawn with
[GPUI](../ThirdParty/gpui/README.md) in Rust. On the Mac the shell is a library inside the Swift app, which hands it
the process at launch (**Launch on the Mac** below) and keeps what the shell calls on the Mac: the runtime paths and
the engine choice, updates, speech recognition, authentication, Apple Intelligence, the scripting classes and App
Intents. On Windows and Linux the shell is the whole app.
The Mac app's earlier AppKit interface no longer starts for a person, and no check starts it either
([gpui-parity.md](gpui-parity.md)).

## Launch on the Mac

`main()` (`Sources/Browser/BrowserMain.mm`) hands every launch to the shell before anything else starts
(`BrowserRunGPUIShell`): it loads `Contents/Frameworks/libopenarc_desktop.dylib` and calls its
`openarc_desktop_main` with the runtime paths (`BrowserRuntimeConfiguration`). A bundle without the library, or with
one that does not load (`dlopen` or its entry point fails), logs why and exits with 1: nothing else draws the
windows. So a build fails without the library (`script/stage_engines.sh`), and `script/create_sparkle_release.sh`
and `./build.sh local-release` refuse such a bundle (`openarc_check_gpui_shell`).

No setting, argument or environment variable picks another interface. Settings ▸ General has no Interface row, and
what earlier builds read (`browser.settings.interface` in the defaults, `--openarc-ui=`, `OPENARC_UI`) counts for
nothing. `main()` only starts the shell (`BrowserMain.mm`, `BrowserRunGPUIShell`): the AppKit interface's code is
gone, and [appkit-ui.md](appkit-ui.md) says what AppKit and Swift code stays in the Mac app.

The shell reads the profile the AppKit interface wrote: the session (`BrowserSessionStoragePath`, the core's
`CoreSessionStore`), the defaults, the engine's data folder. Someone who used the AppKit interface finds the same
windows, Spaces and tabs.

On the Mac the shell launches on the Chrome engine only when that is the launch's engine: the last
`--openarc-engine=`, else the Engine setting, in a bundle that carries it (`BrowserInterfaceChoice.gpuiShellEngine`,
`BrowserEngineChoice.launchEngine`). A WebKit or Ladybird launch runs on GPUI's own loop, the shell starts that
engine itself, and no Chromium loads: none of its processes, and the main process holds nothing of
`OpenArc Framework` (the watch for a replaced bundle follows the framework only in a Chromium launch). Chromium then
still runs in two cases: the app launched on the Chrome engine and the person switched to WebKit or Ladybird while
it runs, until the next launch; and a Chrome launch whose site rule sends a page to WebKit, where both run. A
launch without Chromium opens every page on its own engine, WebKit beside Ladybird for the sites a rule sends
there; a rule for Chromium waits for a Chrome launch. Its Engine pop-up (`engines::engine_row`) writes `BrowserEngineChoice`'s keys,
then `engine::apply_preferred_engine` moves the pages where the process can; otherwise it offers a relaunch, which
drops this launch's `--openarc-engine=` and keeps the rest (`--runtime-suffix`). WebKit and
Ladybird pages sit beside the Chromium engine's in one process (`PageEngines`, `engine/switching.rs`);
[engine-switching.md](engine-switching.md) has what switches live and what each engine's pages lack in the shell.

## Shape

- **The engine owns the process.** The engine starts, runs the UI message loop and quits the process. GPUI is a
  Rust library attached to that loop (`ThirdParty/gpui/patches`): GPUI sets its application delegate and draws its
  windows on the engine's loop, and its quit asks the engine to close every page and end the loop.
  - The Chrome engine: `ChromeMain` runs the process with its own `NSApp` class
    (`OpenArcChromeApplication`). GPUI attaches in the engine's `ready` callback, keeps its platform on its delegate
    only and finishes launching at once, since the loop already runs. The shell creates blank pages through
    `Sources/Browser/ChromeEngine/BrowserChromeEngine.h` and then loads them to receive their address and title.
    Pages Chrome opens itself arrive with their contents
    (`PageEvent::Opened`) and get a tab.
  - A quit the system asks for (the Dock's Quit, logout, an AppleScript `quit`) is the `quit` Apple event, which
    AppKit turns into `-terminate:` on `NSApp`: Chrome's class then closed its windows but kept the process (and an
    automated copy's DevTools server) running. The shell
    takes that event itself (`openarc_native::on_quit_event`) and quits as ⌘Q does: the browser window in front asks
    about open tabs when Settings say so, saves the session and asks the engine to quit.
- **Windows:** the Chrome engine's message loop runs the thread (in `chrome.exe`, which loaded the shell's library,
  below); GPUI attaches to it with a `WH_GETMESSAGE` hook, so it sees each message first (its own key presses, input
  over pages) without anything from the host (`patches/0003-windows-attached-native-views.patch`). A page is the child
  window of a Chrome views widget inside a page holder (`openarc-native`), which GPUI hosts as a child window where the
  page's element is laid out. A child window covers whatever GPUI draws under it, so anything over a page is a window of
  its own: the command bar is a pop-up the browser window owns (`WindowKind::PopUp`, its owner and place set from the
  message loop; its window is clear around the panel, which draws its own 14 pt corners, DWM's fixed 8 pt rounding
  lying outside them). GPUI's corner overlay is under the page's window there, so the page holder
  itself is rounded with a window region; on Linux, with the X Shape extension (its corners unsmoothed). What the window
  itself draws over a page (bookmark folder panels, the toolbar palette, the tab switcher, the floating sidebar, the
  link pill) marks itself (`platform::over_pages::marker_rounded` with its corners' radius, so the page and not the
  page's frame shows around them), and the holder's region or shape leaves those parts out, so they show and take
  clicks over the page. A border over a page, with the page inside it (the focused Split View pane's ring), marks only
  its own width (`marker_border`, placed beside the bordered element). GPUI clips an element's children to its rectangle, never to its rounded corners, so such a
  part paints its own rounded fill and nothing square over it. A panel that shows the window's background instead
  of a fill (the floating sidebar, the chat's preview) takes its layers from `BrowserWindow::floating_panel`
  (`ui/window/floating_panel.rs`): over a background that shows through (Mica, a compositor's blur) it erases what
  the page's frame painted under it (`Window::erase`, `patches/0052-erasers-windows-linux.patch`) and lays the
  window's own fill and the Space's theme there again, each rounded; what GPUI draws in the page's frame itself (an
  Easel) is cut to the frame's corners the same way (`Window::erase_outside_corners`). The control file's
  `over-pages` lists the parts, and `checks.py`'s `floating-*` steps look at the floating panels' corners in a
  picture of the screen, and `split-ring` at the ring. Context menus are pop-up windows the shell draws (`ui/popup_menu.rs`), and so
  are its alerts and questions and the pages' JavaScript dialogs (`ui/dialogs.rs`).
  Windows draws a border and a shadow around a pop-up window's rectangle and rounds it. A card that fills its window
  leaves its corners to that (`platform::popup_card_corner`); a window that is clear around its card takes the frame
  off (`platform::clear_popup_frame`), or it shows as a box around the card. So does a window that lies on the page
  as a part of the browser window (Capture…). A pop-up on acrylic keeps the rounding and shadow but not the caption's
  frame, which the acrylic would fill as a light band (`platform::popover_material`, `platform::acrylic_popup`).
  On a keyboard layout of another script (Russian, Hebrew) GPUI names the keys that are punctuation or digits on a US
  keyboard by their US symbols in shortcuts (`patches/0078-windows-other-script-shortcuts.patch`), so Ctrl+, and
  Alt+Shift+[ work there as the letters do; typed text keeps the layout's letters.
- **Linux (Wayland)**. With a nonempty `WAYLAND_DISPLAY`, GPUI owns the Wayland window even when
  `DISPLAY` is also set. The command bar renders in the window. Menus and tooltips anchor to their
  owner with the Wayland popup protocol. The page occupies a rounded GPUI image in the same scene
  (`platform/wayland.rs`). The engine receives its bounds and pointer positions in device pixels
  and a separate per-page scale. The shell routes focus, wheel, key and committed text events
  to that page. It requests one frame at a time, backs off on unchanged content and drops the
  image on hide. Hide also invalidates any outstanding response.
  Chromium uses Ozone headless for its offscreen page widgets. Some Wayland EGL
  displays expose only window configurations. If ANGLE's GL or GLES backend
  cannot find an RGBA8 pbuffer, Chromium retries it once on a surfaceless
  display, even when XWayland is present. WebKitGTK uses a GTK offscreen
  window. Ladybird sends the pixels from its page view over the private host socket. This path
  copies frames through CPU memory. Video performance, file drops into sites, rich clipboard
  formats and input-method composition need separate checks on a live desktop.
- **Linux (X11):** the Chrome engine's message loop runs the thread. Chromium's loop there is its own epoll pump,
  which never iterates GLib or reads GPUI's event loop, so GPUI exposes its calloop descriptor
  (`patches/0004-linux-attached.patch`) and the Chrome engine's layer watches it on a thread and posts a task to the
  UI thread whenever it turns readable, plus a 16 ms tick for work GPUI queued without one
  (`openarc_chrome::embed::watch_fd`). GPUI's
  window has a 32-bit ARGB visual, and X refuses a window of the screen's default depth as its direct child, so each
  page sits in a holder window with the default visual and its own colormap (`openarc-native`, `x11.rs`), placed
  where the page's element is laid out; Chrome's page window goes inside it. As on Windows, the command bar is a pop-up
  window over the page; it takes X input focus itself, since no window manager focuses an override-redirect window
  (`patches/0006-x11-pop-up-focus.patch`). A page's X11 window takes the keyboard itself, so the window stays
  active while it has it and a click in the window takes it back (`patches/0007-x11-child-window-focus.patch`);
  the window's shortcuts are kept from pages by the Chrome engine's layer (`openarc_chrome::embed::reserve_key`,
  reported as `PageEvent::ReservedKey` and dispatched as the window's actions). At quit, and when the window closes,
  the page holders leave the window first: X destroys a window's children with it, and the engine could not finish
  closing its pages. Where Mesa's software
  renderer is the only device (Xvfb, WSLg), GPUI draws with its GL device: Mesa 23's software Vulkan device
  presents nothing to an X11 window (`patches/0005-software-gl-first.patch`). From Mesa 24.2 the software GL hands
  every frame to the X server through MIT-SHM and shows nothing when the server cannot attach the program's
  shared memory (a root Xvfb in a container, which lacks `CAP_IPC_OWNER`, with the program run as another user):
  the X11 client checks that at start and then draws with the software Vulkan device, which presents there
  (`patches/0035-x11-shared-memory-refused.patch`; the .deb and .rpm recommend Mesa's Vulkan drivers).
- **Chrome engine on Windows and Linux:** there Chrome owns the process the other way round. The program, `openarc`
  (`openarc.exe`), is a launcher: it answers `--version` and the command line agents' commands (`openarc mcp`, `openarc
  tabs`), on Linux hands a second launch's links to the running app, moves a profile of builds that also carried CEF to
  the Chrome engine (`launch::migrate_from_cef`), then starts `chrome-engine/chrome(.exe)` beside it with
  `--openarc-shell=<library>` and the shell's own switches (Linux: `exec`, so Chrome takes the process; Windows: it
  waits for Chrome and returns its exit code). OpenArc's layer in Chrome (`Chromium/engine/openarc/embed_*.cc`, hooked
  into `ChromeMain` by `patches/embed-hooks.patch`) loads the shell's library (`openarc_chrome_shell`, the same build's
  `openarc-desktop` library) once the browser has started and calls its `openarc_shell_attach` with a page table
  (`openarc_embed.h`). Each page is a `WebContents` in a views widget that is a child window of the shell's page holder;
  a patch taken from CEF's `views_widget` patch (BSD; `Chromium/engine/patches/native-parent-widget.patch`) gives
  widgets that native parent. Calls into the shell's library are exempt from control-flow integrity's indirect-call
  check, which Linux's official build enables. The pages are tabs of a hidden Chrome `Browser` per profile, so Chrome's
  tab helpers attach; see the Chrome engine section of [gpui-parity.md](gpui-parity.md) for what is checked live.
  On Windows the windows are chrome.exe's, so the shell gives them OpenArc's identity: the process and every window
  take the app id (`OpenArc`, or a test install's `OPENARC_APP_ID`) as their AppUserModelID, the one the installer
  gives its Start menu shortcut, so the taskbar shows the running app on that shortcut's button and a pin of either
  starts `openarc.exe`. The windows also carry `openarc.exe` as their relaunch command and its icon
  (`GPUI_RELAUNCH_COMMAND`, `GPUI_ICON_MODULE`; GPUI patches 0036 and 0037), for a layout without the shortcut.
  Chrome's own windows (undocked DevTools) take the process's AppUserModelID too (`patches/app-user-model-id.patch`).
  A page's Developer Tools window is handed to the shell before Chrome shows it (`devtools_will_show`, appended to
  `oa_chrome_more_events` after version 11), which keeps it out of sight until it docks it beside the page.
  Sites' notifications on Chrome's pages go to the shell instead of Chrome's own popups (`patches/notification-bridge.patch`,
  `openarc/embed_notifications.cc`, embedding table version 11), which posts them with GPUI as Ladybird's
  (`ui/site_notifications.rs`): Windows toasts and Linux's desktop notifications. GPUI's toasts show the app's
  name and icon: the shell names the release's PNG beside the program in `GPUI_NOTIFICATION_ICON`, which GPUI registers
  with the app id (GPUI patch 0038); on Linux the notification names the app, and its icon and desktop entry by the id
  `openarc` (GPUI patch 0040, which also shows the site's icon on both).
  GPUI patch 0054 lets Linux close a notification or replace one with the same tag.
  On Windows and Linux a page's context menu combines the shared layout with the actions Chromium offers
  for the clicked frame. The shell preserves enabled states, checkmarks and submenu nesting. The engine
  discards the previous command set when a new menu opens or the frame navigates.
  A page's `getDisplayMedia()` opens the picker in `ui/window/tab_share.rs`. macOS shows the app's own sheet
  (`openarc_native::screen_share`). On Windows and Linux the engine asks Chromium for screen and window names
  and IDs (`DesktopMediaList`, `openarc/embed_display_share.cc`). The optional `display_media_sources` callback
  at the end of `oa_chrome_more_events` passes them to the shell. The picker (`ui/page_sheets.rs`) lists those
  sources and the window's other eligible tabs with none selected. The user picks one and confirms sharing.
  For a desktop source, the engine accepts only an ID offered to that request and shares no system audio.
  Navigating the requesting frame to a new document invalidates its request. Chromium handles the picker itself
  on older engines, when the system owns the choice (such as a Wayland portal), and when capture policy limits
  the available sources. When a call shares a tab (`tab_share_changed`), eligible rows in the same profile and
  engine show Share This Tab Instead (`page_share_tab_instead`).
- **WebKit on macOS** (`Desktop/openarc-webkit`, `engine/webkit.rs`): a `WKWebView` in each page's container, beside
  the Chromium engine's pages once WebKit is chosen or a site's rule sends a page there, set up and driven as the Mac
  app's `BrowserWebKitPage` (find, zoom, scripts, the agent socket, downloads, permission prompts, private pages,
  Boosts, userscripts, the blocker's content rules, popups, Web Inspector, the profile's extensions and Firefox
  add-ons, Picture in Picture; [engine-switching.md](engine-switching.md#the-gpui-shell)
  lists what it does and lacks). With `--openarc-engine=webkit` it runs alone: with no engine loop to attach to, GPUI
  runs its own, and no Chromium is loaded.
- **The system's web view on Windows and Linux** (`Desktop/openarc-webview`, `engine/webkit.rs`): WebView2 on Windows,
  WebKitGTK 4.1 on Linux, in the page holder as the Chrome engine's pages are, the WebKit engine's counterpart beside
  the Chrome engine, or alone on GPUI's own loop in a bundle without it (`launch::run_on_webkit`)
  ([engine-switching.md](engine-switching.md#windows-and-linux-the-systems-web-view) lists what it does and lacks).
- **Ladybird on macOS:** started inside the running process on its run loop (`oa_ladybird_start` in the Chrome
  engine's layer, which makes and drives its pages as `BrowserChromePage`s), beside the Chrome engine or WebKit.
  `engine/ladybird.rs` gives its tabs the app's `openarc://` pages and runs the site's Boost and the userscripts once
  a page has loaded, as the Mac app's Ladybird tabs do ([ladybird-engine.md](ladybird-engine.md)).
- **Ladybird on Linux:** a process of its own, `openarc-ladybird` (`Ladybird/engine/linux`, built and packaged on the
  Linux build host by `script/ladybird_linux.sh`), beside the Chrome engine or the system's web view. It presents each page in an
  X11 child or sends its backing image to the Wayland shell. `engine/ladybird_host.rs`
  starts it and speaks its socket protocol ([ladybird-engine.md](ladybird-engine.md#linux)).
- **Ladybird on Windows:** the same process with Win32 child windows (`Ladybird/engine/windows`), built natively on
  the Windows machine by `script/ladybird_windows.sh` and laid out as `ladybird\` by `windows-build`
  ([ladybird-engine.md](ladybird-engine.md#windows)).
- **A page is the engine's own view in a slot of GPUI's layout.** On macOS that is GPUI's `NativeView`: an `NSView`
  composited beneath GPUI's content, which GPUI cuts a hole in, so anything GPUI paints after the page (the command
  bar, popovers) shows above it. Each page sits in a container view (`OpenArcPageContainerView`, `openarc-native`)
  that hands keyboard focus to the page's own view when GPUI focuses the slot, for any engine. GPUI composites the
  view as a plain rectangle, so the window paints the page area's rounded corners over it. A click on the page focuses it; the
  window's shortcuts are reserved on the slot (`NativeView::reserve_action`), so a page cannot swallow ⌘T, ⌘L, ⌘W.
- **Element fullscreen** (`ui/window/page_fullscreen.rs`): a page's Fullscreen API request on the Chrome engine (every
  platform; on Windows and Linux the embedding table's `fullscreen_changed`) or Ladybird
  (`PageEvent::FullscreenChanged`) takes the window into full screen with the page alone in it, as the Mac app's
  `followPageFullscreen` does: no sidebar, Library, bars, panels or docked tools, and no insets or corners. Escape (the
  Chrome engine's layer takes it before Chrome's and Ladybird's pages), the page's `exitFullscreen()`, leaving the
  window's full screen and another tab showing end it (`PageEngine::exit_fullscreen`), and the window leaves full screen
  if the page took it there. WebKit shows its own fullscreen window, as in the Mac app. The browser and site windows ask
  for full screen themselves (`openarc_native::allow_full_screen`): with their zoom button hidden AppKit offers none.
- **Logic stays in the Rust core.** The window's Spaces, folders and tabs are the profile's session read and
  written through `CoreSessionStore`; sidebar order and drops through `CoreSidebarTree` and
  `core_sidebar_move_plan`; the tab shown after a close through `CoreTabList`; typed text through
  `core_resolve_navigation`. The shell holds views and view models only.
- **Platform seams** are in `openarc-shell/src/platform.rs`. GPUI already covers menus, key bindings, file dialogs,
  the clipboard, opening addresses and the credential store (Keychain, Credential Manager, Secret Service). The
  shell's own seams: `PageSurface` (where a page goes and the handle its engine embeds into) and `Updater`.
- **Engines** implement `PageEngine` (`openarc-shell/src/engine.rs`) and report through `PageEvent`s on a channel,
  so engine callbacks never run inside a GPUI update. The windows hold `PageEngines`, which sends each call about a
  page to the engine that made it and opens new pages on the active engine.

## Keys and the mouse on Windows and Linux

On Windows and Linux, the shell maps Mac ⌘ to Ctrl and uses standard Chrome and Edge browser shortcuts where Mac keys differ or a standard shortcut belongs to another command (`ui/standard_keys.rs`).

| Key | Does | Mac's key |
| --- | --- | --- |
| Ctrl+S, Ctrl+Shift+S, Ctrl+P | Show or Hide Sidebar, Save Page As, Print | ⌘S, ⇧⌘S, ⌘P |
| Ctrl+H, Ctrl+J, Ctrl+U | History, Downloads, View Source | ⌘Y, ⇧⌘J, ⌥⌘U |
| Ctrl+Shift+I, F12, Ctrl+Shift+J, Ctrl+Shift+C | Developer Tools, JavaScript Console, Inspect Elements | ⌥⌘I, ⌥⌘J, ⌥⌘C |
| F5, Ctrl+R; Ctrl+Shift+R, Ctrl+F5, Shift+F5 | Refresh, Force Refresh | ⌘R, ⇧⌘R |
| F3, Ctrl+G; Shift+F3, Ctrl+Shift+G | Find Next, Find Previous | ⌘G, ⇧⌘G |
| Ctrl+W, Ctrl+F4; Ctrl+Shift+T | Close Tab; Restore Last Closed Tab | ⌘W; ⇧⌘T |
| Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageDown, Ctrl+PageUp | the tab switcher, the next and previous tab | ⌃⇥, ⌥⌘↓ |
| Alt+Left, Alt+Right; Alt+Home | Back, Forward; a new tab | ⌘[, ⌘] |
| Ctrl+L, Alt+D, F6 | the command bar on the page's address | ⌘L |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom | ⌘=, ⌘-, ⌘0 |
| Ctrl+N, Ctrl+Shift+N, F11, Esc | New Window, New Incognito Window, full screen, Stop (from a page that leaves Esc alone) | ⌘N, ⇧⌘N, ⌃⌘F |
| Alt+Shift+C, Ctrl+Shift+H, F9, Alt+Shift+=, Alt+Shift+- | Copy URL, Highlight Selection, Reader, Add Split View, Close Split Pane: the standard keys above took their Mac keys | ⇧⌘C, ⌃⌘H, ⌃⌘R, ⌃⇧=, ⌃⇧- |

Settings ▸ Shortcuts lists these defaults and the extra shortcuts under each command. Labels and tooltips show them using `shortcut_text`. Browser tab and window management keys (opening, closing, and switching tabs and windows) are reserved and never reach a page. Windows handles them through the page holder's reserved actions, and Linux handles them through the engine's `reserve_key`. Ctrl+S, the sidebar's key, is reserved too. Shortcuts such as Ctrl+Shift+S and Ctrl+P go to the page first. A rebuilt Chrome engine reports unhandled keys with `OA_CHROME_KEY_UNHANDLED`, so a web app keeps its own Ctrl+P. Other menu shortcuts reach the shell from a page the same way.

Save Page As on Windows and Linux asks with the system's save dialog, which has no format menu: the name's extension
chooses, `.mhtml` one file, `.htm` the HTML alone, anything else the complete page with its files.

Mouse side buttons go back and forward. The engine handles them over a page and the shell handles them over its own views. Sideways scrolling over the sidebar with a tilted wheel or Shift+wheel steps through Spaces one notch at a time, matching a trackpad's sideways swipe, while vertical scrolling stays on the lists. Dragging a Space icon sideways in the dock moves the Space. Finished downloads drag out of the downloads tray and the Library into pages and other apps. Windows uses the system file drag (`SHDoDragDrop`), X11 uses XDnD (GPUI patch 0043, `Window::start_file_drag`), and Mac uses the view's drag.

## Trackpad gestures

A two-finger scroll reaches the shell as scroll events with a phase, and each platform tells the same gesture its
own way:

| | Fingers | After the fingers lift |
| --- | --- | --- |
| macOS | a start without a delta (twice when the fingers rested first), moves, an end | momentum as moves with no phase, the last one of nothing |
| Windows (Direct Manipulation, GPUI patch 0053) | a start that carries the first delta, moves, an end as the fingers lift; a swipe let go at rest ends without inertia | the viewport's inertia as moves, and nothing after them; a new touch during it starts the next gesture |
| Linux (X11) | none: a touchpad scrolls in lines, as a wheel | none |
| A mouse wheel, anywhere | moves in lines, no phases | none |

`scroll_gestures::Touch` follows a window's gesture through these and names each event's part: its start, the
fingers' moves, its end, its inertia (moves within half a second of the end or of each other), or a loose move from
a device without phases. One handler on the window takes every pixel scroll first (`window/swipes.rs`) and hands the
parts to the Space pager (`sidebar.rs`) and the Library's swipe back (`library.rs`):

- The handler is the window's, since the sidebar leaves the frame once the Library is all the way in, the Library
  once it is all the way out, and the Library moves away from under a pointer that stays where it is. A handler of
  their own missed the gesture's end and left its swipe standing: the Library open with nothing to close it.
- Where a gesture begins decides who may take it: the pages' frame as drawn last, or the Library's hitbox.
- The inertia of a gesture a swipe took moves nothing and never reaches the lists: the lift decided where the swipe
  goes. Before, a swipe in was followed by its own inertia over the Library, which began a swipe back of no
  distance and cut the spring.
- A swipe begins from where the Library stands, so a touch during its spring takes it from there.
- A swipe over the Library that stops sending events counts as let go after 0.3 s: the only end a device without
  phases gives.

Windows and Linux move a page by its frame alone, since the page is a window of its own above what the shell draws.
While the sidebar or the Library moves, the page's near edge travels with it and the far edge stays still, so the page
and the bars over it take a new width each frame, as they do while the chat panel opens. A page that kept its wider
place on the way would carry its far side, and the toolbar's buttons there, past the window's edge and back.

A script cannot make a precision touchpad's scroll on Windows, so the control file plays them
(`window/gesture_check.rs`): `gesture <x> <y> <step>…` dispatches scroll events at a point of the window, 16 ms
apart (`s<dx>,<dy>` a start, `m<dx>,<dy>` a move, `e` the end, `c` a cancel, `l<dx>,<dy>` a wheel's lines, `w<ms>` a
wait); `trace start` and `trace` record each drawn frame with where the page's own window stood after it, as the
system has it; `state` tells how far the Library is in, which swipe is under way, where the pager and the list
stand and where the page was placed. `checks.py`'s `gesture-*` steps play each platform's sequence with them, on
Windows and Linux in the scenario and on the Mac's GPUI copy with `script/gpui_shell/mac_gestures.py`.

## Layout

| Path | What it is |
| --- | --- |
| `ThirdParty/gpui` | GPUI vendored from a pinned commit of its repository, with OpenArc's patches (`script/gpui_vendor.sh`). A newer one is handed to an agent thread ([gpui-updates.md](gpui-updates.md)). |
| `Desktop/openarc-webview` | The system's web view as a page engine on Windows (WebView2) and Linux (WebKitGTK, loaded with `dlopen`), with the calls of `openarc-webkit`. |
| `Desktop/openarc-update` | Updates for Windows and Linux: the release feed, the download's signature check, the install; `openarc-update-tool` signs releases and writes the feed ([releasing.md](releasing.md#windows)). |
| `Desktop/openarc-native` | The platform views pages sit in (macOS: the page container, background windows; Windows: the page holder and owned pop-ups; Linux: the X11 page holder), for every engine. |
| `Desktop/openarc-chrome` | OpenArc's Chrome engine for the shell. macOS: loads `OpenArc Framework.framework`, runs `ChromeMain`, makes and drives pages through the contract. Windows and Linux: the page table Chrome's process hands the shell's library (`embed.rs`). |
| `Desktop/openarc-shell` | The shell: `session.rs` (the session over the core), `engine.rs`, `platform.rs`, `launch.rs` (process start), `ui/` (window, sidebar, command bar, text field, theme, icons). |
| `Desktop/openarc-desktop` | Entry points: `libopenarc_desktop.dylib`, which the Mac app loads; on Windows and Linux the `openarc` program, which starts the Chrome engine (or runs the shell on the system's web view without it), and the library the Chrome engine loads (`openarc_chrome_shell`). |
| `Sources/Browser/GPUIShell`, `Sources/Browser/BrowserInterfaceChoice.swift` | The Mac app's side: `main()` loads the library from `Contents/Frameworks` and hands it the process with the runtime paths (`BrowserRuntimeConfiguration`); the classes the shell finds by name for dictation, updates, authentication and Apple Intelligence. |
| `script/gpui_shell.sh` | Builds, stages, runs and tests the shell; `windows-build`, `windows-run`, `windows-shot`, `windows-stop` drive the Windows build, `windows-package` lays out a release, and `linux-build`, `linux-run`, `linux-shot`, `linux-stop` the Linux one. |
| `script/release_windows.sh`, `script/windows/` | The Windows release: the installer (NSIS), Authenticode, the update feed ([releasing.md](releasing.md#windows)). |
| `script/gpui_shell/parity.py`, `script/gpui_shell/parity/` | The Mac's scenario: the shell's copy on a fixture, each step checked and captured, pictures compared with an accepted run's, transitions frame by frame ([gpui-parity.md](gpui-parity.md)). |
| `script/gpui_shell/checks.py` | The scenario both of the next two play: the parity scenario's steps without the pointer's, then the Chrome engine's own (hidden browser, extension content script and popup, find, `window.opener`, permission prompts, a kept and filled sign-in, a download into the run's folder, a finished archive and disk image sent to the system's app and a video opened in the file viewer, the renderers' sandbox), each checked through the shell's control file and captured. |
| `script/gpui_shell/linux_check.py` | `checks.py` on the Linux build host (Xvfb, the Chrome engine): keys, text and clicks through the X server, sign-ins in a Secret Service of the run's own (oo7-daemon on a private session bus). |
| `script/gpui_shell/linux_wayland_extensions_check.py`, `linux_wayland_extensions_host.py` | Chrome's dialogs about extensions on native Wayland, on the Linux build host. |
| `script/gpui_shell/linux_headless_check.py`, `linux_headless_host.py` | [Headless mode](headless.md) on the Linux build host: `openarc serve` from a shell without a display, driven with the `openarc` commands, its service and its account. |
| `script/linux_headless.sh` | Installs a development build as a machine's headless OpenArc, in a folder the next build does not replace. |
| `script/gpui_shell/windows_check.py` | `checks.py` on the Windows laptop, through `windows_check.ps1`, with pages served from the Linux build host over the shared loopback. |
| `script/gpui_shell/windows_check.ps1` | Runs on the Windows machine: starts the shell in the signed-in user's session, captures its windows (only its own), sends it clicks and keys there, lists its windows and processes, takes a check's sign-ins out of the credential store, and captures a window as PrintWindow draws it (`shot`) or as the screen shows it (`screen-shot`), from an SSH session. |

## The window's title strip

On Windows, and on Linux where the compositor gives a window no title bar, the browser window draws its own
(`ui/window/title_strip.rs`, `ui/caption.rs`; `caption::drawn` says whether). Full screen has none. Small windows,
installed sites and the other windows keep the system's.

- The strip is 40 pt high and the page starts right under it. At its left are the app's button and the sidebar toggle,
  then the sidebar's Back, Forward and Reload in the same line, then the page's title. Minimize, Maximize and Close
  fill the strip's height at the right, 46 pt wide each.
- The OpenArc toolbar takes the title's place in the strip. The toolbar in the page's color stays joined to the page,
  under the strip. The bookmarks bar is under both.
- With the sidebar on the right its header starts under Minimize, Maximize and Close. Hidden, or with a toolbar, its
  toggle is in the strip, left of them.
- The buttons are the system's to hit test (`WindowControlArea`), so Windows shows its own tooltips, and its snap
  layouts over Maximize. The strip and the free part of a toolbar move the window; a double click maximizes it and a
  right click opens the system's window menu.
- The app's button opens a menu with what the Mac has in its menu bar (`app_menu::window_menu_items`): everyday
  commands first, the other menus as submenus, the app's own commands last. Commands a page or a field does by its own
  keys (Copy, Paste) and those only the Mac has are left out.
- On Linux the strip's window also resizes by its edges.

## Tabs along the top

Settings ▸ Appearance ▸ Tabs, and the welcome's Make it yours step, put the tabs in a 42 pt bar along the window's top
(`ui/window/top_tabs.rs`) in place of the docked sidebar. The bar shows the selected Space: pinned tabs as icons, open
folders with their tabs in a tray, a divider, the temporary tabs, New Tab, and the Space's button when there are
several.

- **Toolbar**: the same setting as with a sidebar (Settings ▸ Appearance ▸ Toolbar, View ▸ Show Toolbar). Until the
  person chooses, tabs along the top have one (`prefs::site_toolbar`). It comes right under the tabs, before the
  bookmarks bar (`toolbar_leads`). Without one the bar also has Back, Forward, Reload, the site controls and the
  pinned extensions (`bar_has_page_buttons`), and a press on the shown tab opens its address over the tab.
  The welcome offers the same three choices (`appearance::toolbar_options`), for a sidebar too.
- **Width** (`browser.settings.topTabsWidth`): `shrink` narrows the tabs down to their icons, and only then scrolls;
  `scroll` keeps a width that shows titles, fades at the ends, and adds All Tabs, a list of every tab with its icon. `widths` is the
  arithmetic for both. The welcome asks for it too. A close by the pointer keeps the others' width until the pointer leaves the bar, so the next
  close button comes under it.
- **Drag**: over the bar the tab itself moves with the pointer and the drag preview is hidden (`carry_over_bar`,
  `move_carried`). Past the divider it pins, on a folder it goes in, over the page it opens a split as from the
  sidebar.
- **Moving the window**: the bar's free room drags the window, and so do the gaps in its parts. A 36 pt grip after New
  Tab stays free however many tabs there are (`GRIP`), except in full screen. In a maximized window the tabs take
  presses up to the screen's edge (`reach_up`).
- A tab's menu says Archive Tabs to the Left and to the Right in place of Above and Below.
- The sidebar stays reachable: its button and ⌘S float it over the page (`toggle_floating_sidebar`), as the window's
  edge does.
- `state` of the control file has `top_tabs` (true or false); the bar's controls are `browser.top-tabs.*`.

## Open at Login

Settings ▸ General has Open at Login on macOS and Linux (`openarc-native/src/login_item.rs`). The Mac uses
`SMAppService`; Linux writes the app's desktop file into `~/.config/autostart`, and a Flatpak asks the desktop's
Background portal. The switch reads the system's answer each time Settings comes forward.

## Symbols and pictures

On the Mac the shell asks AppKit for SF Symbols and images drawn at runtime (`ui/symbols.rs`, `openarc_native::settings`). SF Symbols' license keeps them on Apple's systems, so on
Windows and Linux:

- **Symbols** are [Tabler Icons](https://github.com/tabler/tabler-icons) (MIT, listed in `Credits.html`), whose round
  caps and joins and 24-unit grid come closest to SF Symbols. `script/gpui_shell/symbols.py` maps every SF Symbol name
  the shell and the core use to a Tabler glyph and writes `Desktop/openarc-shell/assets/symbols/symbols.txt` from the
  pinned release; `symbols::stand_in_svg` draws a glyph 1.2 times the point size, with a stroke as heavy as the
  symbol's weight (8.2 % of the point size at the regular weight, as SF Symbols draws it), or Tabler's filled glyph
  for a `.fill` symbol. A name without a glyph takes the one of the symbol it extends (`heart.circle.fill` draws
  `heart`), so a Space icon another browser chose keeps its subject. The Mac test
  `stand_in_coverage::every_symbol_in_the_sources_has_a_stand_in` lists the sources' words the system knows as symbols
  and fails for one the map lacks: add it to `symbols.py` and run it.
- **Settings ▸ Max's pictures and banner** are the Mac's scenes drawn again (`settings/max_pictures.rs`): their shapes
  and symbols as an SVG rendered into a picture, their words GPUI text over it.
- **Other browsers' icons** (the import window, Settings ▸ Advanced ▸ Import) come from the installed browser, never from
  the bundle (`openarc-native/src/installed_icon.rs`): on macOS by its bundle identifier; on Windows from the program
  that `Clients\StartMenuInternet` or the list of installed apps names, or its Store package; on Linux from the icon its
  desktop entry names, or a Firefox browser unpacked from an archive, whose profile notes its folder. A browser that is
  gone and left its data shows its initials.
- **App icons** (Settings ▸ Appearance ▸ App Icon, Accounts, About) are the app's own artwork, exported once from the Mac app's assets
  into `Desktop/openarc-shell/assets/app-icons`. On Windows the icon chosen in Settings ▸ Appearance shows in three
  places, each of which takes it from somewhere else (`openarc-native/src/app_icon_windows.rs`):
  - the title bar of a window that keeps the system's, Alt+Tab and its thumbnail's title show the window's own icon: `set_window_icons` makes a
    big and a small icon from the picture, sends `WM_SETICON` to every titled top-level window of the process and
    sets their class's icons, which a window opened later starts with; at launch the first browser window puts a
    chosen icon on (`ui::install`);
  - the taskbar's button of the running windows never shows the window's own icon, since the windows carry an
    AppUserModelID: it shows the icon of the shortcut with that id in the Start menu, and only without such a
    shortcut the windows' relaunch icon (`System.AppUserModel.RelaunchIconResource`). `set_shell_icon` gives the
    icon to both: to the open windows, and through `GPUI_ICON_MODULE` to those opened later;
  - the Start menu's entry and a button pinned to the taskbar show their shortcut's icon: `set_shell_icon` gives it
    to every shortcut with the app's AppUserModelID in the Start menu's programs and among the taskbar's pins, and
    tells the shell they changed.

  The taskbar reads a button's icon once, as it makes the button. Windows 11 follows no later change of the
  shortcut, of the relaunch icon, of the window's icon or of the icon cache (`SHCNE_ASSOCCHANGED`), so after a
  change the app has the taskbar make its button anew: its windows leave the taskbar and come back
  (`ITaskbarList::DeleteTab`, `AddTab`), 0.4 s apart, and the new button takes the icon. The shell reads a changed
  shortcut again in its own time: a button made 7 s after the change showed the new icon, one made within 2.5 s
  the old one for every first change after the app started and for some of the later ones. So the button is made
  anew at once and, after a changed shortcut, once more 8 s later.

  The icon is an `.ico` the app writes into the profile (`App Icons\<name>.ico`), since a shortcut names its icon
  by a path. The shortcuts stay the installer's and the person's: only their icon changes, the uninstaller removes
  its shortcut as before, and an update, which keeps the shortcut, keeps its icon. A new install writes the
  shortcut with the program's icon and the next launch gives it the chosen one again (`ui::install`). The standard
  icon gives a shortcut the program's back, but only one that shows an icon from `App Icons`: an icon the person
  set by hand stays. A copy with a data folder of its own (`OPENARC_DATA_DIR`, as the checks run) leaves the
  shortcuts alone. The control file's `app-icon <name>` chooses an icon as the pane's row does. On Linux the
  desktop shows the launcher's icon and the choice is only stored.
- **Site icons**: `openarc_native::fetch` loads a page's icon address through `request` (WinHTTP, libcurl) and reads a
  `data:` address itself. A page without an icon shows the sidebar's plain rounded square, as on the Mac.
- A shared Space's or folder's symbol picture (`share.rs`) is the stand-in, drawn in the Space's ink.

## Names for agents, checks and assistive technology

Every control gives GPUI a role, a constant id and a name: `.role(…)`, `.accessibility_id("browser.sidebar.new-tab")`, `.aria_label(…)`, and `.aria_value(…)` where it holds a value. Screen readers, `openarc ui` ([agent-access.md](agent-access.md#openarcs-own-interface)) and the checks all find it by these. A text field gets them from the element around it, or from `TextInput::name`. `openarc ui coverage` lists what takes a click and lacks a role or a name; run it on the surface you changed. A row that is chosen says so with `.aria_selected(true)` and a control that is off with `.aria_disabled(true)`, or a check cannot tell. What shows only under the pointer asks `agent::shows_hover(window)`, not `window.is_window_active()`, so `ui hover` shows it too.

On the Mac the page is a native view of its own beside GPUI's, and AccessKit answers for the window with GPUI's elements alone. Patch 0079 of [the vendored GPUI](../ThirdParty/gpui/README.md) adds the native views shown in the window to its accessibility children and to its hit test, so VoiceOver goes from the sidebar into the page. The Chrome engine's hidden windows are left out of the app's lists of windows (`OpenArcChromeApplication` in `Chromium/engine/openarc/engine_main.mm`): AppKit lists a window there whatever the window says of itself. The smoke test's `page-accessibility` reads a page through its window on every engine.

A control that approves something for the person, signs in or shows a secret takes `.person_only()`; a question goes through `dialogs::for_person` or `choose_for_person`. A window that opens over another and takes the keyboard belongs in `window::is_popover` (or the settings' own), so `openarc ui press` reaches it first.

## Tips

Help ▸ Support OpenArc, the last row of Settings ▸ General and the command bar (try `support`) open the Ko-fi page (`TIPS_URL`) in a new tab.

## Reporting a problem

Help ▸ Report an Issue and the command bar (try `bug report` or `отправить баг`) open the same form. Each
browser window has its own draft. A switch includes or leaves out the diagnostic attachment.
Describe the steps to reproduce the problem and what happened. Add an email address if you want a reply:
the server makes it the message's `Reply-To`. The form checks it with the rule the server uses.

The first regular window starts a log for the browser process. All regular windows share one file in
the session directory, `Diagnostics/session-<unix-nanoseconds>-<pid>.log`. The browser keeps the last
five launches. Each file is capped at 10 MiB. When full, it drops the oldest quarter of the events,
keeping the header and complete recent lines. Writes run on a worker. If the queue fills, the browser
can skip disk entries to keep the UI responsive.

Each entry records a window number, elapsed time, event and, for page events, engine. Events cover
window opens and closes, page creation and loads, renderer exits, tab selections and closes, session
save failures and recoveries. The header gives the app and OS versions and architecture. Private
windows record nothing. No event accepts an address, title, user input, browsing history or account ID.

With diagnostics on, each Send drains the queued events and snapshots the open file for this launch.
The browser checks the header, size and event fields again and refuses to upload unexpected content.
The API receives the file and message as multipart form data and attaches the file as `OpenArc-session.log`.
With the switch off or in a private window, only the description and the email address, when there is one, go out as JSON.
Return adds a line in the description and sends from the email field, Tab moves between the two, Command-Return
(Ctrl-Enter on Windows and Linux) sends, and Escape closes the form.

Send posts to `https://api.openarcbrowser.app/v1/issues` without account credentials. The server mails
`support@openarcbrowser.app` and acknowledges the report after SMTP accepts it. After a failure the draft
remains open for retry. For an isolated check, set a runtime suffix and `OPENARC_SYNC_BASE_URL` to a test
server at `http://127.0.0.1:<port>`. Return 503 once and then 202 with `{"accepted":true}`. Verify the same description and the latest file
on retry, then check that both a report with diagnostics off and one from a private window contain
only `message`, and `email` when the field is filled in. Never send a test ticket to the live mailbox.

On macOS, Help ▸ Troubleshooting ▸ Record Trace… saves Chromium performance events locally. Reports never
include trace files or the panic log.

## Building and checking on a Mac

```sh
./build.sh build                                  # the app with the shell's library in Contents/Frameworks
script/gpui_shell.sh test                         # the shell's Rust tests
script/ui_journeys.py --windowless                # the real window in memory, no app built: after every edit
script/quick_tests.py mac linux windows           # both, on the three systems at once (docs/quick-tests.md)
script/gpui_shell.sh run .build/xcode/Build/Products/Debug/OpenArc.app
```

`run` copies the app to `~/Library/Caches/OpenArcGPUIShell/OpenArcGPUI.app` with its own bundle id
(`com.levochkaa.OpenArc.gpuishell`), name and defaults, puts the library in it, signs it, and starts it in the
background with `--runtime-suffix=gpui-shell --no-activate --use-mock-keychain`, as the engine
smoke test does ([smoke-test.md](smoke-test.md)). The copy keeps its profile in `CEF-gpui-shell` and
`Session-gpui-shell`; `--fresh` starts from empty ones. Its log is `~/Library/Caches/OpenArcGPUIShell/app.log`;
`-- --openarc-shell-log=debug` adds input and page events. With `--no-activate` the window opens behind other apps'
windows and keeps drawing as if shown, so cua-driver captures and drives it without taking the front.

The copy runs on a virtual display of its own ([own_display.py](../script/own_display.py), started with
`--parity-background`), so its windows, menus and panels never show on the person's screens, it never becomes the
active app and its clipboard is its own ([gpui-parity.md](gpui-parity.md)). The display goes when the copy stops. One
check with such a display runs at a time: `script/gpui_shell.sh stop` lets the next one start. `run APP --show` opens
the copy on the person's screen instead, only for a copy they asked to look at.

`script/gpui_shell.sh stage APP` puts the library into a built app in place instead.

The crates the shell links beyond the core's, on all three systems, are listed with their licenses in
`Credits.html` (its "Rust crates of the GPUI shell" section); `script/gpui_shell.sh credits` rewrites it after a
crate update or a new GPUI.

`./build.sh build` builds the library with `script/gpui_shell.sh build` (`--release` for `--release`), here or on the
Linux build host as below, while Xcode compiles the app, and stops if it fails; `OPENARC_BUILD_GPUI_SHELL=0` skips that step and stages the
library built last, failing when there is none. A `--release` build is universal like the app ([releasing.md](releasing.md#architectures)): it
builds `aarch64-apple-darwin` and `x86_64-apple-darwin` and merges them with `lipo` into
`Desktop/target/universal/release`. Development builds use the current Mac's architecture. `OPENARC_MAC_ARCHS` accepts `arm64`, `x86_64`, or `arm64 x86_64`.
Xcode's build waits for it and stages it (`script/stage_engines.sh`): the debug profile's library in a
Debug app (about 130 MB), the release profile's stripped of local symbols and debug information in a Release one
(about 33 MB for arm64 alone, 13 MB zipped), with `@rpath/libopenarc_desktop.dylib` as its id and signed with the app's identity.
`OPENARC_GPUI_SHELL_LIBRARY=PATH` stages another library. Staging fails the build when there is no library to
stage, since the app would not start; a build without Chromium (`OPENARC_STAGE_CHROMIUM=0`) carries the shell too,
which then runs on WebKit. A release signs it with the Developer ID and the hardened runtime like the rest of the
app and stops without it ([releasing.md](releasing.md)). The library runs inside the
app's process under the app's entitlements and needs none of its own.

The library targets macOS 13, as the app does (`MACOSX_DEPLOYMENT_TARGET=13.0` and `arm64-apple-macos13.0` in
`script/gpui_shell.sh`, here and on the build host). Its Objective-C shims guard what newer systems brought with
`@available` (section headers in menus, per-profile WebKit stores, Writing Tools, WebKit extensions), and GPUI itself
checks the system where it uses newer AppKit (a window's `CADisplayLink` from macOS 14, else the display's
`CVDisplayLink`). Before macOS 26 Max runs on the ChatGPT plan ([max.md](max.md)), and an engine built for a newer
macOS than the Mac's is left out ([engine-switching.md](engine-switching.md)).

A panic in the shell aborts the app, and the crash report has no message. The shell also appends every panic, with
its backtrace, to `Shell Panics.log` in the profile's session folder (`~/Library/Application Support/OpenArc/Session`
on the Mac, `Session` in the data folder on Windows and Linux). The unstripped library in
`Desktop/target/remote/release` (or `Desktop/target/release`) keeps the symbol table: look the crash report's offsets
up in `nm -n` of the library with the report's UUID (`dwarfdump --uuid`) and demangle with `xcrun llvm-cxxfilt`.

## Building and checking on Windows

The shell cross-builds on the Linux build host (`wsl`) with `cargo-xwin` (`x86_64-pc-windows-msvc`) and Chromium's
own `clang-cl` and `lld-link` from the Linux Chrome engine's tree. One build makes `openarc.exe` and the library the
Chrome engine loads. It lands in `C:\Users\lev\OpenArcGPUI` on the Windows laptop, which is the same machine: the
program, the Chrome engine in `chrome-engine\` (from `~/chrome-engine-win/artifacts/dist`, with the library as
`openarc_chrome_shell.dll`) and Ladybird in `ladybird\`. No CEF release or distribution takes part:

```sh
script/gpui_shell.sh windows-build      # refuses to overwrite a running Windows copy
script/gpui_shell.sh windows-run        # in the background, --no-activate, logs to openarc-shell.log beside it
script/gpui_shell.sh windows-shot /tmp/shot.png
script/gpui_shell.sh windows-close      # as the window's close button; windows-stop ends the process
```

Windows on ARM: `OPENARC_WINDOWS_ARCH=arm64` builds `aarch64-pc-windows-msvc` with the same tools and takes the
engine from `~/chrome-engine-win-arm64/artifacts/dist` (`OPENARC_CHROME_ENGINE_TARGET=win-arm64`). The laptop is x64,
so `windows-build` only compiles it; `windows-package` lays it out for a release. GPUI's Direct3D shaders are the
same bytecode on both. Ladybird is built for x64 only: the arm64 layout has no `ladybird\`, so Settings offers no
Ladybird there.

`script/gpui_shell/windows_check.py` plays the scenario of `checks.py` there (the parity scenario's steps and the
Chrome engine's; named steps or `--area=` for a short run, [gpui-parity.md](gpui-parity.md)), from
`parity.py prepare`'s fixture, with the pages served from the Linux build host over the shared loopback (`networkingMode=mirrored`), its own data and download folders under
`C:\Users\lev\OpenArcGPUI` and its own sign-ins (`--runtime-suffix=parity-check`, taken out of the credential
store at the end); `linux_check.py` plays the same on Linux. A long run plays in four copies side by side
([lanes](gpui-parity.md)): the second one's folder is `C:\Users\lev\OpenArcGPUI-2`, hard links to the first layout, and
its suffix `parity-check-2`. Scenes that need the laptop's pointer, keyboard, front window or screen picker follow in
one copy.

Windows drops clicks and keys sent from a program without administrator rights while a program with them is in front,
even one without a visible window (an uninstaller's background window). The check then says so and asks once, through a
scheduled task with administrator rights, to put the taskbar in front.

Windows also asks once per program file whether it may take connections from the network, over a dimmed screen: each
new copy of the engine brings the question up when the Cast dialog opens. The check closes it unanswered, which leaves
that copy blocked, and touches no other app's question. The scene of the Cast dialog fails in that run, as the question
takes the front, and passes when it plays again.

The scenario's `person-*` steps play the window's basic controls as a person does, with the system's own pointer
and keyboard (`windows_check.ps1`'s `real-click`, `real-move`, `real-drag`, `real-input`): the sidebar's button, the
toolbar's address and buttons, the site control center opened and closed by its button, hover that lets go when the
pointer leaves for the page, a drag of the toolbar's empty place that moves the window, a tab's row, the address
row's menu. The system hit-tests the window for each of them, which a click posted to the window skips: a posted
click reached a button that lay over a window drag area, where a real press started a window move and never came
back up. The other steps press through the control file and tell nothing about what a pointer can reach. On Linux
the same steps go through the X server, as all of `linux_check.py`'s input does. They run only while nobody uses the
laptop: the script waits until two minutes passed since the person's last input, and does not count its own input
or the Alt press the shell itself sends to bring a window of its own forward (`adopt`).

Windows of the desktop session are out of reach from SSH (session 0), so `windows_check.ps1` runs itself as a
scheduled task in the user's session (`schtasks /IT`), under a headless console host (`conhost --headless`), so no
console window comes up on the user's desktop or takes its focus. Such a task runs only while someone is signed in
to the desktop: after a restart, at the sign-in screen, `start` says so instead of starting the shell. A run starts one
such task at its beginning (`helper`, `serve`), which answers on the laptop's loopback for the whole run, over one
connection the SSH server forwards (`ssh -W`), to whoever knows the token it was started with; without it each action
takes a connection, a task and a PowerShell of its own, some seconds. Actions that own a window or switch the keyboard's
input method (`drag-in`, `emoji`, `ime-*`) still start their own. Its input is posted to the shell's windows: clicks and text
work, and a shortcut holds Ctrl down in the shell's thread's keyboard state while its keys are handled. The wheel
(`wheel`) does not scroll a page there: Chromium sends a wheel message on to the window under its screen point,
and the shell's window is behind the user's windows. The profile is
`%LOCALAPPDATA%\OpenArc` (`OPENARC_DATA_DIR` replaces it); the Chrome engine's profile is `Chrome` in it.

## Where the Mac shell builds

A dev build (`build`, `stage`, `run`, `test` and `check` without `--release`) compiles on the Mac, under `nice`. Its Cargo
profile is made for edits (`Desktop/Cargo.toml`): GPUI and the crates are optimized and compiled once, the core is
incremental, and the shell's own code is unoptimized in small codegen units, so an edit to a view recompiles a few of
them in seconds. Debug information holds line numbers only; `CARGO_PROFILE_DEV_DEBUG=full` adds variables for LLDB.
With [sccache](https://github.com/mozilla/sccache) 0.23 or newer (`brew install sccache`) a new checkout takes GPUI and
the crates from a cache all checkouts share, `~/Library/Caches/OpenArcBuild/sccache`, 20 GB at most
(`script/rust_env.sh`; `OPENARC_RUST_CACHE=0` turns it off). A dev build always compiles the shell and
the core in their own checkout, since paths of it are compiled into them.

After an edit to the shell alone, `script/gpui_shell.sh stage APP` puts it into the last built app without an Xcode
build.

A `--release` build compiles on the Linux build host (`wsl`) when it answers, so link-time optimization leaves the
Mac's cores free: the sources go to a tree at the checkout's own path there (`/Users/lev/…`, so
the paths compiled in stay the Mac's), Cargo cross-compiles for `aarch64-apple-darwin` (and `x86_64-apple-darwin` for
a universal build, each target with its own `--target=…-apple-macos` flags) with Chromium's clang and
`ld64.lld` from the Chrome engine's Mac tree (`~/chrome-engine`) and the macOS SDK of its tools
(`~/chrome-engine-tools`; the older `~/cef-mac` tree's where those are missing), and GPUI's shaders, which need Apple's
Metal compiler, compile when the app starts (`gpui_runtime_shaders`). The library comes back to
`Desktop/target/remote/<profile>` (per target in `Desktop/target/remote/<target>/<profile>`, merged into
`Desktop/target/universal/<profile>`; `script/gpui_shell.sh library` prints the one the last build made, as `parity.py`
takes it); the test executables come back and run on the Mac. Warnings fail every Mac build, there and here.
`OPENARC_GPUI_BUILD_HOST=local` builds both kinds on the Mac, `OPENARC_GPUI_BUILD_HOST=<host>` (`wsl`, or another host
with the same layout) builds both there.

## Building and checking on Linux

To check native Wayland use a separate compositor, profile and session bus. Disable XWayland
in the compositor and unset `DISPLAY`. Launch `openarc --openarc-engine=chrome` with its matching
engine package, then repeat with `webkit` and `ladybird`. Verify that the compositor reports an
xdg-shell window. Repeat at output scales 1 and 2, using the compositor's own input and screenshot
tools. `Desktop/openarc-webview/tests/wayland.c` checks the GTK path in isolation.
In a private headless Sway session with its own `OPENARC_DATA_DIR`, start a fresh copy with
`--show-onboarding` and run `python3 script/gpui_shell/linux_wayland_setup_check.py "$pid" "$out"`.
The check records the mapped windows, dismisses setup and verifies that the browser replaces it.
Inspect the captures and open and dismiss the command bar in the newly visible window.

On the same isolated Sway setup, load `script/gpui_shell/fixtures/wayland-forms.html` in
Chromium. Use a single output at 1366×800 (1×), 1710×1000 (1.25×), 2052×1200 (1.5×)
or 2732×1600 (2×). With the page focused and both controls visible, run
`python3 script/gpui_shell/linux_wayland_forms_check.py "$pid" "$out"`.
It uses `wtype` and `grim` to check both popup positions, cancellation, selection and the
logical screen size seen by the page. Keep the profile and Wayland socket private.

`script/gpui_shell/linux_wayland_extensions_check.py` needs none of that by hand: after `linux-build` it starts its own
compositor, profile and bus on the host at 1× and 2× side by side, and takes about a minute. It asks Chrome's
three dialogs about extensions (install, permission, removal), looks for each in the compositor's picture, refuses it
with Escape and accepts it with the pointer. It asks for USB, serial and HID devices too, from a site and from an
extension's page, and for a file the site had on an earlier visit, which `fixtures/file_portal.py` chooses in place of
the desktop's file dialog. `linux_check.py` and `windows_check.py` play the same dialogs as their
`extension-install-…`, `extension-permission-…`, `extension-removal-…` and `device-…` steps (the file's, `file-…`, on
Windows only), `smoke_test.sh` as `extension-dialogs` and `device-pickers`.
The store there is a stand-in page: `--apps-gallery-url` gives it the store's API, in debug builds of the shell only.

On the same private display, open `script/gpui_shell/fixtures/wayland-webgl.html`.
Check that the counter advances and the yellow block moves on blue. The page
checks the two pixel values with WebGL 2. Record the renderer shown by the page
separately from the one used by GPUI. Click **Open another tab**, wait five
seconds and press Ctrl+W. The original counter and drawing must resume, with
at most one frame between the hidden and visible events. Repeat with an
isolated X11 display also available and confirm that the window is still native Wayland.

For X11 or XWayland set `DISPLAY` and unset `WAYLAND_DISPLAY` and `WAYLAND_SOCKET`.
The Xvfb helpers do this explicitly so they cannot open the app on an inherited Wayland session.
The native page holder uses Xlib and XCB on the same connection. On Ubuntu the build needs
`libx11-dev`, `libxext-dev`, `libx11-xcb-dev` and `libxcb1-dev`. Run the two-connection regression
test in `script/gpui_shell/test_x11_page_holder.c` under Xvfb, with Wayland variables unset.

The shell builds on the Linux build host (`wsl`, Ubuntu 22.04), the program and the library the Chrome engine loads in
one build, and lands in `~/openarc-desktop/linux`: `openarc`, the Chrome engine in `chrome-engine/` (from
`~/chrome-engine-linux/artifacts/dist`, with the library as `libopenarc_chrome_shell.so`) and Ladybird in
`ladybird/`:

```sh
script/gpui_shell.sh linux-build
script/gpui_shell.sh linux-run                 # on Xvfb :91, --no-activate, logs to openarc-shell.log beside it
script/gpui_shell.sh linux-shot /tmp/shot.png  # the whole virtual screen
script/gpui_shell.sh linux-run -- --wslg       # a real window on the Windows desktop through WSLg (DISPLAY=:0)
script/gpui_shell.sh linux-shot /tmp/shot.png -- --wslg   # only the shell's own window
script/gpui_shell.sh linux-stop
```

This is the development layout; `script/release_linux.sh` builds the AppImage, .deb and .rpm that ship
([releasing.md](releasing.md#linux)). Without a display the app runs headless, `openarc serve`, on an X server of
its own ([headless.md](headless.md)). `xdotool` drives it on either display. The profile is `$XDG_DATA_HOME/OpenArc` (`OPENARC_DATA_DIR` replaces it;
the scripts use `~/openarc-desktop/data`); the Chrome engine's profile is `Chrome` in it, with its crash reports.
`linux-run` starts the shell on a session bus of its own with no service folders (`/tmp/openarc-dev-bus`; `linux_check.py`
has its own too), and a build not installed by a package or AppImage (no `install-kind` beside the program, no
`$APPIMAGE`) starts Chrome with `--password-store=basic`: on the host's own bus Chrome asks the person's gnome-keyring
for its key, and the keyring's unlock prompt comes up on the laptop's screen through WSLg. Installed builds keep the
keyring. WSL mounts `/tmp/.X11-unix` read-only,
and Xvfb still listens on its abstract socket. Under WSLg, `xdotool type` follows the Windows keyboard layout, which
can turn punctuation into other characters; words type as they are. For an input method, start ibus with its XIM
bridge on the display (`ibus-daemon --daemonize --xim --panel=disable`, then `ibus engine libpinyin`) and the
shell with `XMODIFIERS=@im=ibus`: typed pinyin shows marked in the command bar and Space commits it. Chrome's pages
take the input method through GTK's (`GTK_IM_MODULE=ibus`), which finds ibus by the address file of the display, or
by `IBUS_ADDRESS`: `linux_check.py` starts an ibus of its own on a fixed address and hands it to the shell, as a
stale address file (another ibus on the same display number) left Chrome typing plain letters.

## OpenArc's Chrome engine for Windows and Linux

It builds on the Linux build host beside the Mac's, from a plain Chromium checkout, so the Mac builds and their
automation are untouched ([chromium-build.md](chromium-build.md), [chrome-engine.md](chrome-engine.md)):

```sh
OPENARC_CHROME_ENGINE_TARGET=linux script/chrome_engine.sh fetch   # then all: ~/chrome-engine-linux
OPENARC_CHROME_ENGINE_TARGET=win script/chrome_engine.sh all       # ~/chrome-engine-win, with Microsoft's toolchain
OPENARC_CHROME_ENGINE_TARGET=win-arm64 script/chrome_engine.sh all # ~/chrome-engine-win-arm64, Windows on ARM
```

The Windows engine shares the Linux engine's checkout (`~/chrome-engine-linux/chromium`, `target_os` linux and win;
`~/chrome-engine-win/chromium` and `~/chrome-engine-win-arm64/chromium` link to it) and each builds in an out dir of
its own. depot_tools, the hermetic Xcode and
the Windows toolchain, which `script/chromium_host/win_toolchain.sh` downloads from Microsoft and packs for depot_tools
(the owner accepted Microsoft's licence for it; Ardia's recipe, Apache-2.0), live in `~/chrome-engine-tools`. The
distributions stay on the host (`artifacts/dist`, with the Chromium version they were built from in
`.chromium-version`), where `linux-build`, `windows-build` and the release scripts take them; the checkout's pin is
`Chromium/VERSION`. Neither the shell nor its packages need a CEF release, so a new Chrome stable builds the day it
ships. The Chrome engine for Windows carries chrome.exe's side-by-side `<version>.manifest`.

The trees are large (50–80 GB), and the host's disk is a VHDX on the laptop's C: drive, which grows with them. When
C: filled, WSL's disk returned I/O errors and the host stopped. Keep only `artifacts/dist` of a tree no longer built
(delete the rest), and give the space back to Windows: shut WSL down and run `diskpart`'s `compact vdisk` on the
distribution's `ext4.vhdx` (`fstrim` first; a sparse VHDX cannot be compacted). Chromium's Windows toolchain is read
through its case-insensitive `ciopfs` mount, which needs `libfuse2` and `/dev/fuse` on the host.

## What was taken from Ardia

[Ardia](https://github.com/ardia-browser/ardia) (its own code Apache-2.0) runs a GPUI interface on Chromium the same
way. OpenArc took the design, not code: the engine owning the loop with GPUI attached, pages as native views in
GPUI's layout on macOS, and for the next platforms a child window per page on Windows with owned pop-up windows for
anything over a page, and an X11 child or a texture on Linux. Upstream GPUI now composites native
views on macOS itself, so the macOS patches are only attached mode. On Windows,
`gpui_platform_windows/src/window/native_views.rs` is Ardia's (Apache-2.0, credited in `Credits.html`), adapted to this GPUI; attached mode there is written anew around a
message hook, since Chrome's loop has no call for GPUI. Nothing of Helium's or under the GPL was taken.

## Status

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| GPUI attached to the Chrome engine's loop | done | done (message hook) | done (descriptor watched from Chrome's loop) |
| Page in a GPUI slot, UI over it | done (`NativeView`) | done (child HWND, owned pop-up) | done (X11 holder or Wayland texture) |
| Window: sidebar, Spaces, tabs, folders, address row, command bar | done | done | done |
| Session from and to the profile database | done | done | done |
| Keyboard between page and UI, scrolling, resizing | done | done (scrolling not checked) | done |
| IME in GPUI fields | marked text checked (a dead key); a full composition needs the app active | done (Microsoft Pinyin checked: composition, candidates at the caret) | done (XIM; ibus pinyin checked) |
| IME into Chrome engine pages | Chrome's own | done (Chrome's text services: the emoji panel inserts at the caret, `windows_check.py`'s `ime-*`; Microsoft Pinyin composes in the field, with `child-page-input-method.patch`) | done (Chrome's GTK input method: ibus pinyin marked, committed, its candidates told the caret; `linux_check.py`'s `ime-*`) |
| Chrome engine (`ChromeMain`) under the shell | done | done (hidden browser; extensions, passwords, permissions, downloads, find, `window.opener`, sandbox, the built-in blocker, sign-in and app-link hand-over, element fullscreen, mini players checked) | done (the same, `linux_check.py`) |
| WebKit or the system's web view alone, on GPUI's own loop | done (WKWebView, as the Mac app's WebKit tabs; `--openarc-engine=webkit`) | WebView2 x64 verified in standalone window with navigation, text selection, and Find | done (WebKitGTK, Ladybird beside it; a bundle without the Chrome engine) |
| Site engine rules (`browser.settings.siteEngines`) | Supported | x64 with ChromeMain, switched to WebView2 and back in regular window | x64 with ChromeMain, switched to WebKitGTK and back under Xvfb |
| Switching engines while running | Supported | Chromium, WebView2 and Ladybird on x64 | Chromium, WebKitGTK and Ladybird on x64 |
| Manual [Picture in Picture](picture-in-picture.md) with the Chrome engine | Playing and paused, including reopen on Apple silicon | Playing and paused on x64, including Back to Tab and clean shutdown | Playing and paused on x64 under Xvfb |
| Native plugin host | See [plugins](plugins.md) | [LPAC job and private pipes](windows-plugin-sandbox.md), tested on x64 | Verified seccomp handshake and QuickJS request over file descriptor 3 |
| Ladybird beside the Chromium engine, switched while running | done (in the app's process) | done (its own process, built natively; `windows_check.py`'s `ladybird-*` steps) | done (its own process, `linux_check.py`'s `ladybird-*` steps) |
| Quit: pages close, the engine's loop ends, no helper left | done | done (closing the window) | done |
| Context menus, dialogs, panels over pages | the system's menus (`NSMenu`); alerts are OpenArc's cards as sheets (`OAAlert`, as `BrowserAlert`) | the shell's pop-ups (Windows 11 look, acrylic menus); alerts in OpenArc's card look | the shell's pop-ups (GNOME look); alerts in OpenArc's card look |

On Mac, [Raycast Script Commands](../script/raycast/README.md) use Apple Events to open a URL, select a tab, or show its address. The shell excludes private windows from these commands. The scripts require Automation permission.

On Windows and Linux the first window opens where it was left, maximized when it was: the frame kept is the one the
window returns to from a maximized or minimized state, as the system keeps it, with the maximized state beside it.

A tab's picture for the tab switcher, Peek and the capture card comes from DevTools as the page's whole viewport,
cut and scaled in the shell. DevTools is asked for no clip and no scale: for either it resizes the page's view and
emulates the scale until the picture comes, and a page hidden meanwhile kept both and came back shrunk in a corner
of its place.

Chrome's own pages, and the language sites are asked for, follow Settings ▸ General ▸ App Language from the next launch
on, and the system's language when App Language is System. The Mac app gets this from `AppleLanguages`; on Windows the
launcher passes `--lang` to Chrome, and on Linux it sets `LANGUAGE` (`launch.rs`, `take_app_language`), which WebKitGTK
and GTK's dialogs read too. WebView2 pages stay in the system's language: every process that shares its data folder
must name the same one, and a site's app may start after the setting changed.

On Windows and Linux, file previews use system icons and background thumbnails for supported raster images. On Windows, opening Find or editing an address can temporarily defer unloading hidden WebView2 pages in the same window. The shell checks popup ownership before and after the asynchronous capture.

When ad blocking is enabled, GPUI adds RU AdList to EasyList if any preferred language has the code
`ru`, `uk`, `be`, `kk`, `tt` or `uz`. The Rust core makes this choice. Each list can fall back to its own
bundled copy when the cached download is missing or invalid.

Settings ▸ Privacy ▸ More Block Lists adds five lists, each off until turned on: Annoyances (AdGuard), Extra Tracking
Protection and Malware (uAssets), Scam and Fake Sites (HaGeZi) and Gambling (Steven Black). They are the phones' lists
that suit a desktop, less those for mobile sites and the ones the parser reads too little of. None comes with the app:
a list downloads when it is turned on and again after four days. The names turned on are in
`browser.settings.extraFilterLists`; the core's `content_blocking::extra` holds the lists. An added list blocks also
with Ads or Trackers turned off, and stays out of the sites where its kind (Trackers for Extra Tracking Protection,
Ads for the rest) is allowed and of profiles that keep an ad-blocking extension. Annoyances has exceptions of its own
(`annoyances` in `allowedSitesByKind`), which the phones' page menu sets, and is followed by OpenArc's own rules
(`ANNOYANCES_FIXES`) for what the list leaves behind, such as the backdrop of a banner it hides. WebKit compiles each as content rules
of its own; Ladybird, which keeps three lists, gets it at the end of its kind's.

On Windows, WebView2 passes the request's `Origin` to the blocker for third-party rules. If the header is missing,
it uses only the origin from `Referer`. An opaque or unknown source stays unknown. Site exceptions still use the
top-level page URL.

On Windows, an iframe targeting `_top` reaches WebView2's main navigation handler. For `openarc://share/<id>`,
the handler cancels navigation before asking the shell to import. It requires a matching trusted click on a
link in the top document, recorded once in an isolated script world. Private tabs and redirects never
authorize an import. The click expires after one second, and requests stay cancelled until the listener is
ready. WebView2 158 on x64 passed 14 checks of this handler, including dynamic frames, ordinary links, and
history navigation. This test stopped at the shell callback.

The Windows sidebar uses the same file URL conversion for dropped files and launch arguments. Windows x64
tests cover drive letters, UNC shares, verbatim paths, and escaping. These checks exercise path conversion
only, and dragging a file from Explorer still needs an interactive check.

View → Show Toolbar places a 32 pt bar against the page. GPUI samples the top center of the page
after loading with `OpenArcToolbarColor.js`. A click on the address opens the command bar in the center of the window.
Settings → Appearance → Toolbar → OpenArc Toolbar restores the Space theme and editing at the toolbar field. Clicking the
address in either sidebar still edits it there. New Tab and ⌘T open the command bar in the center.

The Split View button offers right, left, top and bottom before opening search. An existing split keeps its
pane actions. Each pane uses its own Developer Mode and connection indicator.

Selecting **Share Split View…** in the sidebar opens a confirmation showing each title and full address. The shared Rust core validates two to four HTTP or HTTPS pages without credentials. Opening the shared link prompts again before creating new tabs in the selected Space, restoring the order, proportions, orientation, and focused pane from the snapshot. Publishing requires migration `014` and `OPENARC_SHARE_PUBLISH_VERSION=3`. The server defaults to version 2, and earlier clients keep their original list of links.

When the sidebar is narrow, the Space buttons scroll between Library and New Space to keep the selected Space
visible. A long address in a split pane scrolls inside the field with the caret. Tab accepts the site search
offered for a matching shortcut. Backspace in an empty site search restores the typed shortcut. Escape clears
the site search first, then closes the command bar.

On macOS, Add Split View keeps the Library open while you choose the second page, and selecting a
page closes the Library. The Exit command dismisses the command bar first, then the Library. Undo and Restore
from Archive bring back the panes of a split inside a deleted folder or Space. Offline, the command bar can
suggest domains from a small built-in list, and it never opens a suggestion unless you select it.

Moving a Split View to a new or existing Space keeps the focused pane
selected, even if it is not first in the layout. Undo and Redo remember that pane unless the user
has since selected another tab in the destination Space.

On macOS, GPUI groups Archived Tabs and Downloads in Library from 7 through 34 local
calendar days ago under weekly headings. A daylight saving time change does not move the boundary. Other
dates and Mobile keep daily headings.

Settings ▸ Profiles ▸ Open reuses a browser window for that profile or opens its session. Each profile
uses a separate SQLite database. New Window shares tabs and Today groups only within that profile, and
each window keeps its own selection. Favorites and Spaces with no assignment use the window profile,
while an explicit `Default` assignment keeps using the primary profile even in a secondary window.

In GPUI, switching the front window leaves the automatic archive interval tied to the window that
opened Settings. Chrome and the system web views pick the download folder from the profile of the page
that started the transfer.

In GPUI, Ladybird has one persistent store and cannot open a secondary profile. On all engines, account sync, Mobile tabs, publishing
links, and the automation agent are available only for the primary window profile. A secondary profile
cannot fall back to the primary database when its database cannot be opened.

On macOS, GPUI attaches Rename Profile and Delete Unused Profiles to the Settings window that opened
them. Closing that window discards a pending reply.

On macOS, the GPUI Peek card and its clip begin moving when Core Animation commits their layers. On a
fresh opening over a single page, the page fades in the same transaction. Restoring a card from another
tab keeps the page dimmed. The shadow uses a separate layer. On dismissal, the parent window drives the
card and the page behind it from a single clock, accounting for the next display refresh.

The command bar fills unused rows after open tabs with recent visits from the selected profile. Removing a
history suggestion hides it until the next visit and leaves the engine's history intact. On macOS with the
Chrome engine, the shell requires local approval before running a synced Boost script and asks again
after its code changes. The same URL in a private window runs no Boost.

On macOS, ⌘L and ⌘T in a small window keep focus there. Escape and the close button return focus to that page.
A private small window offers Open as Tab in its original private window, even if an ordinary window has since
come to the front.

On macOS, Settings ▸ Links' small window from any app holds New Small Window's shortcut system-wide while its switch
is on (`Sources/Browser/GPUIShell/BrowserGPUIGlobalHotKey.swift`, a Carbon hot key, which needs no Accessibility
permission): the launcher opens over the app in front. A changed shortcut moves the key, turning the switch off lets
it go, and an installed web app's launch holds none. The control file's `small-window-hot-key` tells whether the
system gave the key (`held`, `none`): another app may hold the combination.

With the Chrome engine on macOS, Restore Last Closed Tab reopens a small window in its original profile
and Space and removes its own Archive entry by ID. In GPUI, Close Small Windows also records eligible
pages for undo and leaves private and sign-in pages out of the Archive.

Private command bars skip ordinary history, remote suggestions, online instant answers, and
shared favicon lookups, while local calculations still work. Private tabs bypass the `tab.opening` plugin hook.
For ordinary pages, the fallback favicon service receives only the registrable domain, without a subdomain,
path, or query. IP addresses and names with unknown suffixes stay local.

On Windows x64 and on Linux x64 under Xvfb, the system web view alongside Chromium displayed the
test article and highlighted both search matches with `--openarc-engine=webkit`. The Windows ARM64 shell and
Chromium were cross-compiled and have not been tested on ARM64 hardware.

Checked live on the Mac (cua-driver, isolated copy): the window opens with the saved session; ⌘T opens the command
bar over the page; typed text resolves through the core; Return opens the page in a new tab; titles and loading
state reach the sidebar; clicking a row switches tabs and pages; typing into a page's field reaches the page; the
wheel scrolls the page; resizing the window keeps the page in its slot with rounded corners; a tab dragged in the
sidebar lands where the core's drop plan puts it; the sidebar's edge drags across the page. The Chrome engine's
renderers run from `OpenArc Framework.framework`; the command bar shows over its page; ⌘Q closes the pages and every
process exits.

Checked live on Windows 11 (the laptop, 150% scale): the window opens; the page sits in its
slot at device pixels; text typed into the command bar resolves through the core; Return opens the page in a new tab;
titles reach the sidebar; clicking New Tab opens the command bar as an owned pop-up over the page and it grows with
its suggestions; with a page focused, Ctrl+T opens the command bar and Ctrl+W closes the tab, the next page taking
the keyboard; the page's corners are rounded; closing the window (`windows-close`) closes the pages and ends every process.

Checked live on Linux (the build host's Ubuntu 22.04, on Xvfb and through WSLg with a real window): the window opens
with the saved session and the page fills its slot; clicking New Tab opens the command bar as a pop-up over the page
that takes the keyboard; typed text resolves through the core and Return opens the page in a new tab; titles and
icons' letters reach the sidebar; focus returns to the window when the pop-up closes. With a page focused, ⌃T opens
the command bar, ⌃W closes the tab and the next page takes the keyboard, and ⌃Q quits with every process gone; a
click in the sidebar takes the keyboard from the page; the wheel scrolls the page; resizing keeps the page in its
slot.

## Not done yet

- Linux: fonts beyond the first installed of a short list of desktop faces (`theme::choose_ui_font`).
- What of the earlier AppKit interface the shell still lacks or draws differently is listed feature by feature in
  [gpui-parity.md](gpui-parity.md) (its inventory, and **Where it stands** for the measured differences).
- Custom builds that set a Sentry DSN used to send telemetry through `BrowserTelemetry`. The shell does not
  send usage analytics. Production builds leave the DSN empty.
- The agent's `repl` ([agent-access.md](agent-access.md)) runs on macOS, Linux and Windows. Linux and Windows require
  the plugin host's confinement handshake before sending JavaScript.
- Ladybird applies Adaptive Dark Mode after loading. WebKit on macOS installs the script at document start
  in every frame while the feature is enabled.
- A copy that never becomes the active app (`--parity-background`): its menu items stay disabled, and an
  extension's popup opens only once a page took the keyboard. What Chrome anchors to its hidden window (the print
  preview, a JavaScript dialog) shows over OpenArc's window from the moment a page shows there: the engine's layer
  puts the hidden window over it then (`activateInChrome` in `Chromium/engine/openarc/chrome_page.mm`), not only
  once a page took the keyboard, which a window whose keyboard stayed in the sidebar never did.
- On the Mac a Chrome page opened without an opener (`window.open` with `noopener`, a link or a form sent to a new
  tab) is handed to the profile's last focused page, or, when that page has closed and no other took the keyboard
  since, to the page the window shows or the profile's latest one (`PageHost::Adopt`), as the Windows and Linux
  layer takes the latest page (`embed_page.cc`). When an agent's own tab may have opened it, the shell asks
  DevTools for the real opener (`asks_agent_opener` in `ui/window/windows.rs`), so it becomes the agent's own
  background tab and not the person's, with its referrer. On WebKit and Ladybird a link to a new tab in an
  agent's tab is caught in the page and opened by the agent service (`quiet_watch_script`), without its referrer.
- Sync: the shell runs the core's sync service with the account ([gpui-parity.md](gpui-parity.md), **Sync**); on
  Windows and Linux the session goes to the system's credential store and the requests to WinHTTP and libcurl, built
  and unit-tested there but not yet signed in live. Web sign-in needs the Chrome engine (its callback is handed over
  on every platform) or the Mac's Ladybird. The server is the Mac app's: `OPENARC_SYNC_BASE_URL` in `project.yml`,
  which the Mac carries in its Info.plist and Windows and Linux builds compile in (`Desktop/openarc-shell/build.rs`,
  `account::base_url`). The environment's `OPENARC_SYNC_BASE_URL` replaces it at launch; a copy with a runtime
  suffix, and on Windows and Linux one started with `--no-activate`, has no server without it. The update feed does
  not depend on it (`openarc_update::SERVER`).
  A window's save names the tabs and folders a drop moved; while a save fails sync stops and the window writes
  again every 5 seconds; a close whose Archive write fails puts the tab back; Undo of a removed tab gives it a new
  identity; closing a profile's last window or quitting while its session is not stored asks Cancel, Retry or
  Close Without Saving ([session-recovery.md](session-recovery.md)). `script/test_shell_sync.sh` runs these paths against the
  server ([sync-protocol.md](sync-protocol.md#verification-against-the-server)).
- Updates on Windows and Linux: the updater (`Desktop/openarc-update`, `ui/updates.rs`) installs a Windows build the
  installer put in place ([releasing.md](releasing.md#windows)), and the Linux AppImage replaces itself, while a .deb or
  .rpm install only hears of an update ([releasing.md](releasing.md#linux)).
