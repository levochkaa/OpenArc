# WebKit engine

OpenArc can run every page in WebKit with no Chromium loaded. Settings ▸ General ▸ Engine ▸ WebKit turns it on and stores it in `BrowserWebKitEngine`. Open pages switch to WebKit immediately without a relaunch ([engine-switching.md](engine-switching.md)). Picking Chrome switches them back without a relaunch if the process launched on the Chrome engine; otherwise it offers a relaunch. `--openarc-engine=webkit` (or `chrome`, `ladybird`; `cef`, the engine of earlier versions, means `chrome`) overrides the setting for one launch. Ladybird ([ladybird-engine.md](ladybird-engine.md)) is the other such choice; choosing one clears the other. In a bundle with no other engine, the pop-up shows WebKit alone, dimmed.

Unless WebKit or Ladybird is chosen, a bundle uses the Chrome engine if it carries `OpenArc Framework.framework`, then Ladybird if its framework is present, and otherwise WebKit. This is the base of a Mac App Store build (below) and the `ladybird` and `webkit` release editions ([releasing.md](releasing.md#editions)).

## Why

- A Mac App Store app runs in the App Sandbox and ships no private API. Chromium's helper processes, its own sandbox and its size (the bundle drops from several hundred megabytes to 66 MB without it) do not fit there.
- WebKit plays protected video with FairPlay and uses the system's passwords, passkeys and content blockers.

## Shape

- **Launch.** `main()` (`Sources/Browser/BrowserMain.mm`) loads the GPUI shell, which reads the engine choice first (`launch.rs`, `EngineChoice`). On WebKit it runs WebKit pages on GPUI's own loop (`run_on_webkit`). The Chrome engine is never loaded.
- **Settings.** `BrowserEngineChoice` keeps the Chromium engine in `BrowserChromiumEngine` (`chrome`; earlier versions' `cef` or an absent value turns into `chrome` at launch) and the WebKit toggle in `BrowserWebKitEngine`, so turning WebKit off goes back to the Chrome engine.
- **Guards.** `BrowserUsesChromium()` is 1 only when the Chrome engine loaded at launch. Every call into Chromium outside a Chrome engine page's own code checks it; `BrowserUsesWebKitEngine()` marks what WebKit does instead.
- **Pages.** `BrowserTabController` opens every tab as a `BrowserWebKitPage` (the peer page streaming sites also use on the Chrome engine), whatever the address. "Open Page in Chromium" is off. Each profile keeps its own `WKWebsiteDataStore(forIdentifier:)`, made from the profile's folder; a private window keeps none. macOS 13 has no such stores: there the default profile keeps the default store, and another profile's pages get a store of their own for the run (`nonPersistent()`), so profiles never share cookies but those pages sign in again after a relaunch. Extensions on WebKit pages need macOS 15.4; View › Add Add-on to WebKit Pages and View › Add-ons in WebKit Pages are left out before it ([extensions-webkit.md](extensions-webkit.md)).
- **OpenArc's own addresses.** `BrowserWebKitInternalPages` serves `openarc://` and `chrome://`: the empty pages under
  Easels and notes, the credits, and a short "Not Available in WebKit" page for Chromium's own pages (settings,
  history, extensions, bookmarks). The passwords page opens Settings ▸ Passwords, where OpenArc keeps saved sign-ins,
  and says so.
- **Downloads**. WebKit stores the source profile key when a transfer starts and uses that profile's folder when it receives the suggested filename. This also applies to WebKit tabs alongside Chrome. Library lists the downloads and lets users cancel them (`BrowserWebKitDownloads`).
- **Cookie import** from other browsers writes into the profile's WebKit store.
- **View Source** shows the page's source text at its `view-source:` address: WebKit has no source page of its own.
- **`window.print()`** opens the same print panel as File › Print: WKWebView has no public delegate call for it, so a
  page script hands it to the app.
- **Undo.** A WebKit page's text edits use their own undo manager. The window's manager holds tab actions and never
  groups by event, and WebKit's edits used to throw there and quit the app.
- **Sidebar slide.** WebKit shows a new width a few frames late too. While only the page's left edge moves, the GPUI
  shell's web view (`OpenArcShellWebKitWebView`, `Desktop/openarc-webkit/shim/openarc_webkit_mac.m`) stands so that the
  older frame ends at the still right edge, and takes the next width once WebKit says its own shows
  (`_doAfterNextPresentationUpdate:`).
- **The agent CLI** works in WebKit pages as in Chromium's: `BrowserWebKitPage` answers `Runtime.evaluate` and
  `Page.captureScreenshot` as Chromium does; clicks, keys and text arrive as AppKit events in the web view
  (`BrowserPeerPageInput`), and snapshots and selectors come from the page's DOM ([agent-access.md](agent-access.md)).

## Data

WebKit keeps its own cookies, storage and caches, apart from Chromium's profile, so sites ask to sign in again after
the switch. OpenArc's own data (Spaces, tabs, notes, Easels, boosts, bookmarks, sync) stays the same on every engine.
Extensions the Chromium profile installed earlier, and Firefox add-ons, run through WebKit's WebExtensions where
WebKit supports them ([extensions-webkit.md](extensions-webkit.md)); new ones from the Chrome Web Store need Chromium.

## Not on WebKit

- Peek cards and small windows open as tabs; web sign-in windows need the Chrome engine.
- Developer Tools: pages are inspectable from Safari's Develop menu, but OpenArc's toolbar and menu commands do
  nothing.
- Site notifications: WKWebView gives apps no call for the permission, and `Notification.requestPermission()`
  answers `denied`.
- Chromium's own pages, translation, site settings, battery saver throttling, tracing, screen share through
  OpenArc's picker, and Chromium extensions' toolbar buttons and side panels.
- Chromium's History database, which the history page reads: visits on WebKit do not reach it.

## Building without Chromium

```sh
OPENARC_STAGE_CHROMIUM=0 ./build.sh build
```

`script/stage_engines.sh` then leaves out the Chrome engine and Chromium's credits, stages the GPUI shell, which runs on its own loop there ([gpui-shell.md](gpui-shell.md)), and signs what is left; `script/release_edition.sh` removes the same parts from a release copy (`script/bundle_engines.sh` lists them). The next build without the variable puts them back. `script/smoke_test.sh <app> --engine webkit` checks such a bundle, or a full one on WebKit ([smoke-test.md](smoke-test.md)).

## Toward the Mac App Store

The WebKit-only bundle runs, in the App Sandbox too: a copy of it with its own bundle id, signed with
`com.apple.security.app-sandbox`, network client and server, and user-selected and Downloads folder access, starts
the GPUI shell in its container (2026-12-20), draws its window and loads a page handed to it with `open -g -a`; the
system log held one refusal, WebKit's lookup of `com.apple.Safari.SafeBrowsing.Service`. Nothing builds or signs such
a copy yet; these steps remain before a submission:

- App Sandbox entitlements in the project, beyond those of that copy: camera, microphone, location, print, and the
  keychain group passkeys use.
- Agent access: the socket's path in the container (`…/Containers/<bundle id>/Data/Library/Application
  Support/OpenArc/agent.sock`) is 103 characters for a three-letter account name, the most a socket's path takes,
  and longer for any other; the shell then serves no socket ("path must be shorter than SUN_LEN"), and the `openarc`
  command outside the sandbox looks beside the unsandboxed app's data. It needs a short path both can reach (an app
  group's container), or goes.
- The shell's Mac layer calls private methods of WebKit and AppKit (`Desktop/openarc-webkit/shim`,
  `Desktop/openarc-native/shim`): WebKit's find (`_findString:options:maxCount:`, `_setFindDelegate:`), the web
  inspector (`_inspector`, `developerExtrasEnabled`), `_webProcessIdentifier`, and the window's corner mask and
  ordering animations (`_cornerMask`, `_setOrderFrontAnimationType:`). Each needs a public replacement or goes.
- No Sparkle: the store updates the app.
- Muting a page calls WebKit's private `_setPageMuted:`; it needs a public replacement.
- Picture in Picture needs WebKit's `allowsPictureInPictureMediaPlayback` preference, which WKWebView on the Mac
  leaves off; it needs a public replacement too, or Picture in Picture goes.
- Features that write outside the container need a sandboxed form or must go: the `openarc` link in `~/.local/bin`,
  native messaging host manifests for other browsers, web apps, the plugins' and the agent's sandboxed helper
  processes (`sandbox-exec` inside the App Sandbox), and imports that read other browsers' profiles without an open
  panel.
