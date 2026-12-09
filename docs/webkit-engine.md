# WebKit engine

OpenArc can run every page in WebKit, with no Chromium loaded. Settings ▸ General ▸ Engine ▸ WebKit turns it on. It is
stored as a flag of its own (`BrowserWebKitEngine`), which keeps the CEF or Chrome choice underneath. Open pages switch to WebKit immediately without a relaunch ([engine-switching.md](engine-switching.md)); picking CEF or Chrome again switches them back without a relaunch if the process launched on that engine, and otherwise offers a relaunch. `--openarc-engine=webkit`
(or `cef`, `chrome`, `ladybird`) overrides the setting for one launch. Ladybird
([ladybird-engine.md](ladybird-engine.md)) is the other such choice; choosing one clears the other. In a bundle with
no other engine the pop-up shows WebKit alone, dimmed.

Unless WebKit or Ladybird is chosen, a bundle without `Chromium Embedded Framework.framework` uses the Chrome engine if
present, then Ladybird if its framework is present, and otherwise WebKit. This is the base of a Mac App Store build
(below) and the `chrome`, `ladybird`, and `webkit` release editions ([releasing.md](releasing.md#editions)).

## Why

- A Mac App Store app runs in the App Sandbox and ships no private API. CEF's helper processes, its own sandbox and
  its size (the bundle drops from over a gigabyte to 66 MB without it) do not fit there.
- WebKit plays protected video with FairPlay and uses the system's passwords, passkeys and content blockers.

## Shape

- **Launch.** `main()` (`Sources/Browser/BrowserMain.mm`) asks `BrowserEngineChoice` first. On WebKit,
  `BrowserRunWebKitEngine` (`Sources/Browser/WebKit/BrowserWebKitEngineMain.mm`) starts `NSApplication`, creates the
  app and reports the engine ready at once, then runs the loop. CEF is never loaded, and neither is the Chrome engine.
- **Settings.** `BrowserEngineChoice` keeps the Chromium choice in `BrowserChromiumEngine` (`chrome` or absent) and the
  WebKit toggle in `BrowserWebKitEngine`, so turning WebKit off restores the Chromium engine chosen before.
- **Guards.** `BrowserUsesCEF()` is 1 only when CEF is loaded. Every call into CEF outside a CEF page's own code checks
  it, as the Chrome engine already needed; `BrowserUsesWebKitEngine()` marks what WebKit does instead.
- **Pages.** `BrowserTabController` opens every tab as a `BrowserWebKitPage`, the peer page streaming sites already
  used in CEF builds, whatever the address. "Open Page in Chromium" is off. Each profile keeps its own
  `WKWebsiteDataStore(forIdentifier:)`, made from the profile's folder; a private window keeps none.
- **OpenArc's own addresses.** `BrowserWebKitInternalPages` serves `openarc://` and `chrome://`: the empty pages under
  Easels and notes, the credits, and a short "Not Available in WebKit" page for Chromium's own pages (settings,
  history, extensions, bookmarks). The passwords page opens Settings ▸ Passwords, where OpenArc keeps saved sign-ins,
  and says so.
- **Downloads** go to the download folder and appear in the downloads list, where they can be cancelled
  (`BrowserWebKitDownloads`). This also holds for WebKit tabs in a CEF build.
- **Cookie import** from other browsers writes into the profile's WebKit store.
- **View Source** shows the page's source text at its `view-source:` address: WebKit has no source page of its own.
- **`window.print()`** opens the same print panel as File › Print: WKWebView has no public delegate call for it, so a
  page script hands it to the app.
- **Undo.** A WebKit page's text edits use their own undo manager. The window's manager holds tab actions and never
  groups by event, and WebKit's edits used to throw there and quit the app.
- **The agent CLI** works in WebKit pages as in Chromium's: `BrowserWebKitPage` answers `Runtime.evaluate` and
  `Page.captureScreenshot` as Chromium does; clicks, keys and text arrive as AppKit events in the web view
  (`BrowserPeerPageInput`), and snapshots and selectors come from the page's DOM ([agent-access.md](agent-access.md)).

## Data

WebKit keeps its own cookies, storage and caches, apart from Chromium's profile, so sites ask to sign in again after
the switch. OpenArc's own data (Spaces, tabs, notes, Easels, boosts, bookmarks, sync) stays the same on every engine.
Extensions the Chromium profile installed earlier, and Firefox add-ons, run through WebKit's WebExtensions where
WebKit supports them ([extensions-webkit.md](extensions-webkit.md)); new ones from the Chrome Web Store need Chromium.

## Not on WebKit

- Peek cards and small windows open as tabs; web sign-in windows need CEF.
- Developer Tools: pages are inspectable from Safari's Develop menu, but OpenArc's toolbar and menu commands do
  nothing.
- Site notifications: WKWebView gives apps no call for the permission, and `Notification.requestPermission()`
  answers `denied`.
- Chromium's own pages, translation, site settings, battery saver throttling, tracing, screen share through
  OpenArc's picker, and Chromium extensions' toolbar buttons and side panels.
- Chromium's History database, which the history page reads: visits on WebKit do not reach it.

## Building without Chromium

```sh
OPENARC_STAGE_CEF=0 ./build.sh build
```

`script/stage_cef_bundle.sh` then leaves out CEF, its helpers, the Chrome engine and CEF's credits, and signs what
is left; `script/release_edition.sh` removes the same parts from a release copy (`script/bundle_engines.sh` lists
them). The next build without the variable puts them back. `script/cef_smoke_test.sh <app> --engine webkit`
checks such a bundle, or a full one on WebKit ([cef-smoke-test.md](cef-smoke-test.md)).

## Toward the Mac App Store

The WebKit-only bundle runs; these steps remain before a submission:

- App Sandbox entitlements: `com.apple.security.app-sandbox`, network client, user-selected and Downloads folder
  access, camera, microphone, location, print.
- No Sparkle: the store updates the app.
- `BrowserWebKitPage.setAudioMuted` calls WebKit's private `_setPageMuted:`; it needs a public replacement.
- Picture in Picture needs `WKPreferences._setAllowsPictureInPictureMediaPlayback:`, which WKWebView on the Mac leaves
  off; it needs a public replacement too, or Picture in Picture goes.
- `BrowserLaunchWarmup` loads `AppPredictionClient` from `PrivateFrameworks`.
- Features that write outside the container need a sandboxed form or must go: the `openarc` link in `~/.local/bin`,
  native messaging host manifests for other browsers, web apps (`BrowserWebApps.swift`), and imports that read other
  browsers' profiles without an open panel.
