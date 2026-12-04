# GPUI shell

OpenArc's second desktop interface: the same window on macOS, Windows and Linux, drawn with
[GPUI](../ThirdParty/gpui/README.md) in Rust. The AppKit interface stays the Mac app's default; the GPUI shell runs
when the app starts with `--openarc-ui=gpui` (or `OPENARC_UI=gpui`), and is the whole app on Windows and Linux.

## Shape

- **The engine owns the process.** The engine starts, runs the UI message loop and quits the process. GPUI is a
  Rust library attached to that loop (`ThirdParty/gpui/patches`): GPUI sets its application delegate and draws its
  windows on the engine's loop, and its quit asks the engine to close every page and end the loop.
  - CEF: `NSApp` is GPUI's application class with CEF's `CefAppProtocol` methods added; `CefRunMessageLoop` runs
    it, and AppKit tells GPUI's delegate when launching finished. A closing page's view leaves the window in
    `DoClose`; leaving that to CEF would close the whole window and stall quitting.
  - Chrome engine (`--openarc-engine=chrome`): `ChromeMain` runs the process with its own `NSApp` class
    (`OpenArcChromeApplication`). GPUI attaches in the engine's `ready` callback, keeps its platform on its delegate
    only and finishes launching at once, since the loop already runs. Pages come from the same contract the AppKit
    interface uses (`Sources/Browser/ChromeEngine/BrowserChromeEngine.h`): made blank, then loaded, as the AppKit
    tabs do, so their address and title are reported; pages Chrome opens itself arrive with their contents
    (`PageEvent::Opened`) and get a tab.
- **A page is the engine's own view in a slot of GPUI's layout.** On macOS that is GPUI's `NativeView`: an `NSView`
  composited beneath GPUI's content, which GPUI cuts a hole in, so anything GPUI paints after the page (the command
  bar, popovers) shows above it. Each page sits in a container view (`OpenArcPageContainerView`, `openarc-native`)
  that hands keyboard focus to the page's own view when GPUI focuses the slot, for any engine. GPUI composites the
  view as a plain rectangle, so the window paints the page area's rounded corners over it. A click on the page focuses it; the
  window's shortcuts are reserved on the slot (`NativeView::reserve_action`), so a page cannot swallow ⌘T, ⌘L, ⌘W.
- **Logic stays in the Rust core.** The window's Spaces, folders and tabs are the profile's session read and
  written through `CoreSessionStore`; sidebar order and drops through `CoreSidebarTree` and
  `core_sidebar_move_plan`; the tab shown after a close through `CoreTabList`; typed text through
  `core_resolve_navigation`. The shell holds views and view models only.
- **Platform seams** are in `openarc-shell/src/platform.rs`. GPUI already covers menus, key bindings, file dialogs,
  the clipboard, opening addresses and the credential store (Keychain, Credential Manager, Secret Service). The
  shell's own seams: `PageSurface` (where a page goes and the handle its engine embeds into) and `Updater`.
- **Engines** implement `PageEngine` (`openarc-shell/src/engine.rs`) and report through `PageEvent`s on a channel,
  so engine callbacks never run inside a GPUI update.

## Layout

| Path | What it is |
| --- | --- |
| `ThirdParty/gpui` | GPUI vendored from a pinned Zed commit, with OpenArc's patches (`script/gpui_vendor.sh`). |
| `Desktop/openarc-native` | The platform views pages sit in (macOS: the page container, background windows), for every engine. |
| `Desktop/openarc-chrome` | OpenArc's Chrome engine for the shell (macOS): loads `OpenArc Framework.framework`, runs `ChromeMain`, makes and drives pages through the contract. |
| `Desktop/openarc-cef` | CEF for the shell: a small C++ layer (`shim/`) with a C interface, and its Rust side. The build script compiles CEF's `libcef_dll_wrapper` with CMake from the CEF export. |
| `Desktop/openarc-shell` | The shell: `session.rs` (the session over the core), `engine.rs`, `platform.rs`, `launch.rs` (process start), `ui/` (window, sidebar, command bar, text field, theme, icons). |
| `Desktop/openarc-desktop` | Entry points: `libopenarc_desktop.dylib`, which the Mac app loads, and the `openarc` executable for Windows and Linux. |
| `Sources/Browser/GPUIShell` | The Mac app's side: `main()` loads the library from `Contents/Frameworks` and hands it the process with the runtime paths (`BrowserRuntimeConfiguration`). |
| `script/gpui_shell.sh` | Builds, stages, runs and tests the shell. |

## Building and checking on a Mac

```sh
./build.sh build                                  # the app, AppKit as before
script/gpui_shell.sh test                         # the shell's Rust tests
script/gpui_shell.sh run .build/xcode/Build/Products/Debug/OpenArc.app
```

`run` copies the app to `~/Library/Caches/OpenArcGPUIShell/OpenArcGPUI.app` with its own bundle id
(`com.levochkaa.OpenArc.gpuishell`), name and defaults, puts the library in it, signs it, and starts it in the
background with `--openarc-ui=gpui --runtime-suffix=gpui-shell --no-activate --use-mock-keychain`, as the engine
smoke test does ([cef-smoke-test.md](cef-smoke-test.md)). The copy keeps its profile in `CEF-gpui-shell` and
`Session-gpui-shell`; `--fresh` starts from empty ones. Its log is `~/Library/Caches/OpenArcGPUIShell/app.log`;
`-- --openarc-shell-log=debug` adds input and page events. With `--no-activate` the window opens behind other apps'
windows and keeps drawing as if shown, so cua-driver captures and drives it without taking the front.
`script/gpui_shell.sh stage APP` puts the library into a built app in place instead.

The library is built by Cargo, not by Xcode: `./build.sh build` does not build or stage it, and an app without it
starts the AppKit interface when asked for GPUI (it logs why).

## What was taken from Ardia

[Ardia](https://github.com/ardia-browser/ardia) (its own code Apache-2.0) runs a GPUI interface on Chromium the same
way. OpenArc took the design, not code: the engine owning the loop with GPUI attached, pages as native views in
GPUI's layout on macOS, and for the next platforms a child window per page on Windows with owned pop-up windows for
anything over a page, and the page's X11 window reparented into GPUI's on Linux. Upstream GPUI now composites native
views on macOS itself, so OpenArc's GPUI patch is only attached mode. Nothing of Helium's or under the GPL was taken.

## Status

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| GPUI attached to CEF's loop | done | not started | not started |
| Page in a GPUI slot, UI over it | done (`NativeView`) | not started (child HWND, owned pop-ups) | not started (X11 reparenting) |
| Window: sidebar, Spaces, tabs, folders, address row, command bar | done | — | — |
| Session from and to the profile database | done | — | — |
| Keyboard between page and UI, scrolling, resizing | done | — | — |
| IME in GPUI fields | written (GPUI's input handler), not checked live | — | — |
| Chrome engine (`ChromeMain`) under the shell | done | — | — |
| Quit: pages close, the engine's loop ends, no helper left | done (both engines) | — | — |

Checked live on the Mac (cua-driver, isolated copy): the window opens with the saved session; ⌘T opens the command
bar over the page; typed text resolves through the core; Return opens the page in a new tab; titles and loading
state reach the sidebar; clicking a row switches tabs and pages; typing into a page's field reaches the page; the
wheel scrolls the page; resizing the window keeps the page in its slot with rounded corners; a tab dragged in the
sidebar lands where the core's drop plan puts it; the sidebar's edge drags across the page. The same on the Chrome
engine (`-- --openarc-engine=chrome`): its renderers run from `OpenArc Framework.framework` and CEF is not loaded;
the command bar shows over its page; ⌘Q closes the pages and every process exits.

## Not done yet

- Windows and Linux: attached mode, page embedding and input routing for GPUI there, CEF builds for both.
- On the Chrome engine: the shell's own permission prompts (Chrome shows its bubble), downloads, find in page.
- Site icons (rows show the site's first letter), the Space's colors, Favorites editing, folder editing,
  Split View, downloads, extensions' buttons, permission prompts, find in page, context menus beyond the page's own,
  settings, history and the rest of the AppKit interface.
- Sync: the shell reads and writes the session the Mac app syncs, but runs no sync service itself.
- An update channel (`platform::Updater` has no implementation), and staging the library in release builds.
- The Rust crates the shell adds beyond the core's are not yet in `Credits.html`'s generated Rust crates section.
