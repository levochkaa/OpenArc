# Chrome engine

OpenArc can draw Chromium pages with Chrome's own framework (`//chrome:chrome_framework`) instead of CEF.
Settings ▸ General ▸ Engine ▸ Chrome switches it; CEF stays the default. A process loads CEF or the Chrome engine only at launch, so switching between them takes effect after a relaunch, which the setting offers; WebKit and Ladybird switch without one ([engine-switching.md](engine-switching.md)). A launch with
`--openarc-engine=chrome` or `--openarc-engine=cef` overrides the setting once. WebKit, in the same pop-up, runs the
app with no Chromium at all ([webkit-engine.md](webkit-engine.md)), as does Ladybird
([ladybird-engine.md](ladybird-engine.md)); either keeps the CEF or Chrome choice (`BrowserChromiumEngine`) for when
CEF or Chrome is picked again. The pop-up lists only the engines the bundle carries. The `chrome` release edition
carries the Chrome engine without CEF and uses it by default ([releasing.md](releasing.md#editions)).

## Why

- CEF makes every tab a browser of its own. Chrome's framework holds a window's pages as tabs of one Chrome
  `Browser`, which needs less memory in the browser process.
- Chrome's tab helpers (extensions, permissions, autofill, passkeys, find, zoom, favicons) attach to the pages
  as they do to Chrome's own tabs, without CEF's glue.
- A Chrome stable tag can be built the day it ships, without waiting for a CEF branch.

## Shape

- **One bundle, two engines.** The app bundle carries `Chromium Embedded Framework.framework` and, when it was
  built, `OpenArc Framework.framework` (Chrome's framework with OpenArc's layer and its own helpers inside). The
  app never links either: `main()` (`Sources/Browser/BrowserMain.mm`) asks `BrowserEngineChoice` which engine
  this launch runs on, then loads CEF as before or `dlopen`s Chrome's framework and hands the process to
  `OpenArcChromeEngineMain`, which runs `ChromeMain` start to quit. CEF is never loaded on the Chrome engine.
- **Same Chromium, same profile.** The engine builds from the Chromium tag of the exported CEF (158.0.8127.108
  now), and Chrome gets OpenArc's data folder (`~/Library/Application Support/OpenArc/CEF`, profile `Default`)
  as its user data. Cookies, passwords, history and extensions open on either engine, and switching back is safe:
  neither engine meets a profile written by a newer Chromium. Both use the "Chromium Safe Storage" Keychain item.
  Moving the engine to a newer Chromium than CEF's would make switching back a downgrade; move both together.
- **The contract** is `Sources/Browser/ChromeEngine/BrowserChromeEngine.h`, which `Chromium/engine/apply.sh`
  copies into the Chromium tree. A page on the Chrome engine is a `BrowserPeerPage`, the same members
  `BrowserWebKitPage` has, so `BrowserTabController` keeps it in `TabRecord.peerPage` beside WebKit pages and
  shows, navigates, finds, mutes, captures, prints and moves it between windows through the code WebKit pages
  already use. What only a Chrome page does (DevTools protocol, Developer Tools, renderer process, popups,
  downloads, keys) is `BrowserChromePage` and `BrowserChromePageDelegate`.
- **`openarc://` addresses** open on both engines the same way. The tab controller loads Chromium's own page
  for one of Chromium's (`openarc://extensions/` loads `chrome://extensions/`; settings, history, bookmarks and
  passwords too) and shows the page's `chrome://` address as `openarc://`, through
  `BrowserChromeEngineInternalURLs`, as CEF does in `OnBeforeBrowse`. A tab opens only the `chrome://` pages
  that work in a tab, as CEF opens only its own list: `openarc/tab_pages.cc` lists them, checked one by one, and
  a throttle (`patches/tab-pages.patch`) cancels a page's link or script to any other, so the tab keeps its page.
  Left out are pages that hang or crash the app in a tab (`bluetooth-internals`, `history-sync-optin`,
  `signout-confirmation`), Chrome's panels, bubbles and dialogs, Gemini's pages and an address with no page
  (`openarc://nothing`). Add a page to the list only after opening it in a tab on this engine. `openarc://credits` is the engine's own
  `chrome://credits`. The rest (an Easel's or a note's empty page) the layer serves itself: Chrome registers
  `openarc` as a standard, secure, CORS-enabled scheme, as CEF does, and `openarc/scheme.mm` loads its pages with
  the HTML of `BrowserChromeEngineSchemePage`, the same HTML CEF's scheme handler serves. A shared page's Add to
  OpenArc button (`openarc://share/<id>`) goes to the app and the navigation stops.
- **OpenArc's changes to Chromium itself** that are not CEF's (notification permission, the history database,
  the passkey keychain group, the About page's update status) come along: `Chromium/engine/overrides` lists the
  files of `Chromium/chromium_src` the engine takes too. A new override that is pure Chromium belongs there.
  Based on Cra's engine, Secure Input (`ui/base/cocoa/secure_password_input.mm` and
  `content/browser/renderer_host/render_widget_host_view_mac.mm`) stays on only while a password field in the
  active app's key window holds it on both engines, because leaving it on in the background blocked other apps'
  global shortcuts.
- **Fixes to Chromium on both engines**, adapted from Ardia's Chromium patches (Apache-2.0, credited in
  `Credits.html`), are overrides of the same kind:
  - Safe Storage (`chrome/browser/browser_process_impl.cc`): the app's user data directory is never Chromium's
    default, and Chromium 158 reported the "v10" key unavailable there, so cookies and passwords saved before 158
    stopped decrypting. "v10" stays readable; new data goes under "v11".
  - The Safe Storage key is never replaced under existing data (`keychain_password_mac.mm`,
    `browser_process_impl.cc`). A missing item is added only, never updated, and read back when it appeared
    meanwhile; a user data directory that already holds cookies, logins or web data gets a new key only after the
    item has been missing for 3 launches in a row (counted in `OpenArc Safe Storage Missing`). Until then the key
    is reported unavailable and Chromium keeps the data it can't decrypt.
  - Protected preferences survive a new Mac and a changed key (`pref_hash_filter.{h,cc}`,
    `pref_hash_store_impl.cc`): an encrypted hash that doesn't verify falls back to the legacy HMAC, and what the
    first, HMAC-only pass resets on a new Mac is set aside until the Safe Storage key verifies it, so extensions,
    developer mode and startup pages are not lost.
  - SIGTERM (logout, shutdown, an update, `kill`) runs the app's own quit work first (`browser_process_impl.cc`
    posts `OpenArcEngineSessionEnding` from `EndSession()`, which Chrome runs just before it ends the process at
    once): the app saves its session and windows and flushes sync, as quitting does.
  - A copy started with `--no-activate` never makes itself the default browser or a scheme or file type handler
    (`shell_integration_mac.mm`; the app's `BrowserDefaultBrowserService` refuses the same way).
  - A page keeps its last frame (`browser_compositor_view_mac.{h,mm}`, `render_widget_host_view_mac.mm`): across a
    same-site navigation, which swaps the page's view, until the new view draws; and while its window is occluded
    (another Space, a covering window), for up to 10 minutes and never under memory pressure. Each page view in
    OpenArc's windows owns its compositor, so it lost its frame in both cases and showed a blank page.
  - Crashes: a renderer's soft navigation older than its document (`soft_navigation_heuristics.cc`), a reused
    renderer process the extension system lost track of (`renderer_startup_helper.cc`), an extension's tab move
    into or out of a closing window (`tabs_util.cc`).
  - A DevTools session closing no longer clears the page's selection after Find (`find_in_page_handler.cc`).
  - Decrypted passwords and cookies are zeroed before their memory is freed (`password_string.cc`,
    `encryptor.cc`).
  - A Web Store install goes on with the default icon when the listing's icon fails to load
    (`webstore_install_helper.cc`).
- **The layer** (`Chromium/engine/openarc`, linked into Chrome's framework as `//openarc:core`):
  - one hidden Chrome `Browser` per profile holds that profile's pages as background tabs behind a blank one;
    its window is invisible, never key, and rides along with the OpenArc window in use as a child of the same
    frame, so what Chrome anchors to it (JavaScript dialogs, permission bubbles, extension popups) shows over
    OpenArc's window. The window and its views take no pointer events, so Chrome's tab strip under the pointer
    shows no hover or tab hover card: a transparent window that ignores mouse events still gets its tracking
    areas' moves;
  - each page's view lives in OpenArc's windows; `views::OpenArcHostedPageKey` keeps Chrome's window from
    taking it back (`patches/hosted-pages.patch`);
  - a page Chrome opens (a link in a new tab, `window.open`, an extension's tab) becomes an OpenArc tab through
    the opener's delegate, with its contents and `window.opener` intact; a popup or new window a page opens
    (`window.open` with features, a shift-click, Open Link in New Window) is such a tab too, never a Chrome window;
  - closing a tab runs the page's beforeunload (Chrome's dialog shows over the page), pagehide and unload, as
    Chrome's own tab close does; a page that keeps itself keeps its tab. `window.focus()` from another page or a
    click on its notification shows the page's tab;
  - a private profile lives while one of its pages does: when the last goes, its hidden window closes and Chrome
    destroys the profile with its cookies, storage and cache, as when Chrome's last incognito window closes;
  - Chrome's session service neither records nor restores the hidden windows (`omit_from_session_restore`);
    OpenArc keeps its own session;
  - the app's shown tab is Chrome's active tab (`setPageVisible:`), in the main window or, while the app has
    none, any window that can be main, so an extension's popup and `chrome.tabs.query` see the page in use. An
    extension's own page (its action popup, its side panel) never is: should it become active (a popup starts
    blank, so nothing tells it apart until its address loads), the shown page takes Chrome's active tab back.
    The blank tab that holds a hidden window open is left out of `chrome.tabs.query`
    (`patches/extension-tabs-placeholder.patch`), and the hidden windows keep the title `OpenArc Engine Host`,
    whatever Chrome sets, so tools that list windows tell them from OpenArc's;
  - the CEF framework's extension calls (`OpenArcCopyInstalledExtensionsJSON`, `OpenArcSetExtensionEnabled`,
    `OpenArcRunExtensionAction`, `OpenArcRemoveExtension`) are this framework's exports too
    (`openarc/extension_bridge.mm`), so the Extensions menu, toolbar buttons and action popups work as on CEF; a
    popup's page sizes itself to its content (`setAutoResizeMinSize:maxSize:`, `ResizeDueToAutoResize` in
    `browser-delegate.patch`), and a key nothing used goes up its responder chain, so Escape closes it;
  - an extension's keyboard shortcut (`chrome.commands`) pressed in a page runs before the page, from the hidden
    window's `ExtensionKeybindingRegistryViews`;
  - Translate Page uses Chrome's translate agent on the page (`translateToLanguage:`), as CEF's
    `OpenArcTranslatePage` does; Chrome's translate bubble never shows for OpenArc's pages
    (`patches/translate-bubble.patch`): it came up in the hidden window and brought the app to the front;
  - Chrome's download UI never shows for OpenArc's pages (`patches/download-bubble.patch`,
    `g_downloads_ui_off`): `download::ShouldShowDownloadBubble` answers false, so the hidden window's toolbar shows
    no download button, no started animation and no bubble. OpenArc's own downloads list and progress show the
    download. The bubble ("Recent Download History", the finished file, its size and "Done") anchors to the
    hidden window's toolbar, so with the AppKit interface, whose hidden window rides along over the window in use,
    it came up as a window of its own over the address field; the GPUI shell's hidden window is never ordered on
    screen, so its bubble existed but stayed off screen;
  - Chrome's zoom bubble never shows for OpenArc's pages (`patches/zoom-bubble.patch`): OpenArc shows a page's zoom
    in a note of its own. The bubble anchors to the hidden window's toolbar, so zooming a small window's or a Peek
    card's page brought it up over the card;
  - camera and microphone use reach the tab's capture indicator (`MediaStreamCaptureIndicator`);
  - a page's `getDisplayMedia()` shows OpenArc's screen share picker over the page, as on CEF, and the page gets
    the screen or window picked there (`requestScreenShareForOrigin:`);
  - pages are never discarded (`patches/no-page-discards.patch`): a discard gives the tab new contents, and
    `chrome.tabs.discard` or Memory Saver closed OpenArc's tab;
  - downloads of OpenArc's profiles are reported to the page that started them, and Chrome's download and Save Page
    folders follow the app's download folder (Settings ▸ Downloads) in every profile (`setDownloadDirectory:`);
  - the built-in blocker: every request of a frame and every child frame's navigation passes a loader factory of
    the layer's (`openarc/content_blocking.mm`, `patches/content-blocking.patch`), which fails the ones the app's
    filter stops with `ERR_BLOCKED_BY_CLIENT` (`setRequestFilter:`), deciding by the page's and the requesting
    frame's sites as CEF's request handler does;
  - each frame's new document runs the app's scripts as it commits, as CEF's tabs run them when a load starts: the
    filter lists' hiding styles, the site's Boost, the shared theme, the Web Store's renaming and OpenArc's icon on
    `chrome://` pages (`chromePage:scriptsForDocumentInFrameWithURLString:…`);
  - site settings (Page ▸ Site Settings) read and set the content settings of the page's profile, as CEF's request
    context does (`contentSettingForURLString:kind:`);
  - battery saver limits every page to 30 frames a second (`setBatterySaverActive:`), and Help ▸ Record Trace
    records through Chrome's tracing controller (`beginTracingWithCategories:`);
  - Developer Tools open in a window of their own for OpenArc's pages (`patches/devtools-undocked.patch`; docked,
    they would sit in the hidden window), which the app docks beside the page as it docks CEF's, and the menu item
    toggles them. The page menu's Inspect is Chrome's own and opens them without a request of the app's: the app
    then docks the engine's tools window beside the page its title names (`DevTools - ` and the address), in both
    interfaces;
  - Peek cards and small windows show a Chrome page in the card (`BrowserPeekChromePageDelegate` in
    `BrowserTabController.mm`), as CEF's `BrowserPeekClient` does: a shift-click opens Peek and an
    Option-Command-click a small window before Chrome turns the link into a tab (`chromePage:openURLString:…`,
    `g_page_open_url` in `patches/browser-delegate.patch`), and web sign-in windows end at the app's callback;
  - a navigation throttle hands over what CEF's tabs take in `OnBeforeBrowse`, in any frame: a web sign-in's
    `openarc-auth:` callback, an app's link and a shared page's Add to OpenArc button
    (`chromePage:handsOverURLString:mainFrame:`), and a clicked link the setting for pinned tabs sends to Peek
    (`chromePage:peeksLinkToURLString:`);
  - Save Page As saves through Chrome's own Save Page (`savePageToPath:format:`): the page with its files, one
    MHTML file or the HTML alone, from OpenArc's save panel;
  - the page bridge: the scripts CEF's renderer installs in a page's main world (`Sources/Helper/RendererProcessApp.cc`)
    run in the engine's renderer too, from the same sources in `Sources/Shared`, before the page's own scripts:
    `openarc/page_bridge_renderer.cc`, called from Chrome's renderer client (`patches/page-bridge.patch`), installs
    them as each document's main world is made, and they talk to the app over `openarc/page_bridge.mojom` instead
    of CEF's process messages (`chromePage:didReceiveBridgeMessage:…`, `deliverBridgeMessage:…`). Each renderer
    gets the app's settings as its process starts (`setProtectedVideoBridge:testOrigins:safariUserAgent:`). A
    prerendered page posts once it is shown. Based on Ardia's page channel (Apache License 2.0). Through it:
    - address and card forms are OpenArc's, as on CEF: it offers and fills its saved addresses and cards and asks to
      save an address that was sent; Chrome's own address and card autofill stays out
      (`patches/autofill-off.patch`). Password forms stay with Chrome's password manager (`password-prompts.patch`);
    - protected video moves to WebKit as on CEF: the protected media observer reports a failure, a page that leaves
      for a site that plays its video in WebKit moves (`chromePage:movesToWebKitURLString:`), and the site's sign-in
      cookies come along from the Chrome profile (`copyCookiesOfProfilePath:ephemeral:completion:`);
    - the FairPlay bridges play in Chrome's pages: Spotify's audio and Netflix's and Disney+'s video, whose requests
      go out with Safari's user agent and without Chrome's client hints from the built-in blocker's loader factory
      (`setUserAgentProvider:`);
  - cookies imported from another browser go into the profile's cookie store, as CEF's cookie manager sets them
    (`importCookies:profilePath:ephemeral:`);
  - background mode is off (`background_mode.enabled` in local state): with an extension's background page it kept
    Chrome running behind a menu bar icon of its own;
  - OpenArc's quit lets go of the hold Chrome keeps for a DevTools client: started with `--no-startup-window` and
    `--remote-debugging-port` (an automated copy), Chrome keeps running after its windows close until the client
    sends `Browser.close`, so the process stayed with its hidden window. `+quit` (and the embedding layer's quit)
    calls `ChromeDevToolsManagerDelegate::AllowBrowserToClose()` first, as Chrome's own SIGTERM handling does, and
    Chrome then ends as after any quit, with the profile written out: a copy started with `--remote-debugging-port`
    ends every process within a second of its quit, in both interfaces. On Windows and Linux the GPUI shell still sends
    `Browser.close` to its own DevTools port right after the engine's quit (`devtools.rs` in `Desktop/openarc-chrome`)
    until those engines are rebuilt with it. A launch without remote debugging never had the hold;
  - crash reports go to `Crashpad` in the engine's user data folder instead of a Chromium folder in Application
    Support;
  - `OpenArcChromeApplication` is NSApp: Chrome's application class, which its message pump needs, with Cocoa's
    own quit, so OpenArc's app delegate decides.
  - a focused page becomes Chrome's active tab only after Chrome finishes any change in progress and only for the
    last-focused page in a key window; activating during a tab strip change (such as an extension popup's Settings
    opening its options as a tab) hit `TabStripModel`'s reentrancy CHECK. The hidden window's compositor stays
    invisible (`PageHost::StopDrawing`), so the GPU process's display link does not tick for an unseen window. The
    engine runs with `DestroyProfileOnBrowserClose` off so Chrome does not unload a profile when its last Chrome
    window closes while OpenArc's pages are still open in it. It also runs with
    `PartitionAllocUnretainedDanglingPtr:mode/dump_without_crashing` (a dangling `Unretained` pointer is reported, not
    a crash, as CEF's launch sets too: Chrome ships that mode through field trials, which this build has none of) and
    with iCloud Keychain off for new passkeys, as on CEF (`BrowserEngineChoice.swift`).
- **Chrome's own code** changes in `Chromium/engine/patches` (`series` lists the order):
  - `engine-hooks.patch`: OpenArc's start-up part, no AppController or main menu of Chrome's, the framework's
    exports, `//openarc:core` in `chrome_dll`;
  - `hosted-pages.patch`: pages stay in OpenArc's windows;
  - `browser-delegate.patch`: keys (OpenArc's shortcuts before the page, its menus after), element fullscreen in
    OpenArc's window, the link under the pointer for OpenArc's status line, a page's popups and new windows as
    tabs, `window.focus()` to OpenArc, the address another page's write into a loading page's first document
    changes (Chrome then shows about:blank, not the address that never loaded), and a kept beforeunload.
  - `page-dialogs-foremost.patch`: a page's alert, confirm and prompt count as foremost while OpenArc shows the
    page. Chrome asks whether the page is the foreground tab of the last active Browser, which OpenArc's background
    tabs never are, and `confirm()` answered false with no dialog.
  - `private-profile-last-browser.patch`: closing a private profile's last Browser reads the profile through a weak
    pointer, since that Browser's end can destroy the profile and its browser manager with it.
  - `frame-sink-destruction.patch`: a page hidden in OpenArc's window drops its own compositor, and the GPU side of
    it is destroyed without the synchronous wait Chrome does for a window the GPU process draws into, which a Mac
    window never is. The wait stalled tab switches.
  - `openarc-scheme.patch`: the `openarc` scheme in every process, and its loader from OpenArc's layer.
  - `tab-pages.patch`: OpenArc's navigation throttles, which keep its tabs to the `chrome://` pages that work there.
  - `permission-prompts.patch`: a page's permission requests (location, notifications, camera, microphone and the
    rest) go to OpenArc's own prompt, as CEF's do, instead of Chrome's bubble. `openarc/permission_prompt.mm`
    hands them to `BrowserChromePageDelegate` and answers Chrome with Allow, Block or no answer; Chrome remembers
    the site's answer. The hook has a header of its own (`hooks/openarc_permission_hooks.h`), so only the prompt
    factory sees the permissions headers.
  - `context-menu-embedded-view.patch`: lets Chrome's native page context menu (extension items, Look Up, Speech,
    Services, Writing Tools, AutoFill) show in OpenArc's window, which is not a views widget.
  - `fedcm-dialog.patch`: parents the FedCM accounts dialog (sign in with Google and similar) to the tab's hidden
    Browser window instead of the page's widget-less window, avoiding a crash.
  - `browser-element-checks.patch`: skips in-product help events from Settings pages (such as Clear browsing data's
    Cancel) when the hidden window has no tracked BrowserView element, avoiding a Chrome CHECK.
  - `tab-group-sync-closed-window.patch`: lets a saved tab group disconnect during session restore when its window
    no longer exists, avoiding a launch-time CHECK in `GetTabStripModelForLocalGroup`.
  - `page-dialogs.patch`: centers tab-modal dialogs (alert, confirm, prompt, HTTP sign-in prompt, screen-share
    picker, passkeys, certificates) on the page rather than the whole window so a split pane's alert stays over its
    pane, and closes them before teardown so closing a tab under its sign-in prompt does not crash.
  - `password-prompts.patch`: hands the page's sign-ins to OpenArc. Chrome's password manager still finds the
    password forms and decides when a sign-in was sent (forms sent by script and sign-ins in a site's frames
    included); `ChromePasswordManagerClient` gives the sign-in it would ask about to OpenArc, which asks and keeps
    it in its Keychain store as on CEF, and Chrome neither shows its prompt nor saves. `ContentPasswordManagerDriver`
    reports each document with a password field, so OpenArc offers its saved sign-ins; it fills them in an isolated
    world of that frame. Sign-ins Chrome saved before still fill from Chrome's store.
  - `form-history.patch`: Chrome keeps no values typed into text fields and offers none under a field
    (`ChromeAutofillClient::IsAutocompleteEnabled`, `AutocompleteHistoryManager`); the layer deletes the ones it kept
    before when a profile's pages start. Address and card suggestions stay.
  - `mac-key-events.patch`: an NSEvent of a type with no key gets no DOM key instead of a `NOTREACHED` that
    stopped the browser, as CEF's own patch does.
  - `no-page-discards.patch`, `extension-tabs-placeholder.patch`, `translate-bubble.patch`, `download-bubble.patch`,
    `zoom-bubble.patch`, `content-blocking.patch`, `devtools-undocked.patch`, `page-bridge.patch`,
    `autofill-off.patch`: see above.
  - `tpm-metrics-off.patch`: no TPM benchmark on the Mac. It made and deleted Secure Enclave keys in the login
    keychain 45 s after every launch for a histogram nobody receives; CEF already turns it off.
  - `passkey-configured-cached.patch`: while the layer loads a profile, whether iCloud Keychain holds passkeys is
    answered from the last result and refreshed in the background instead of a synchronous XPC per profile.
  - `embed-pages.patch`: on Windows and Linux a page's context menu (`HandleContextMenu`) and its alert, confirm and
    prompt (the tab-modal dialog manager's `CreateNewDialog`) go to the GPUI shell, which draws them: Chrome's own
    would anchor to the hidden window. Both hooks stay null on the Mac, where Chrome's native menu and dialogs show.
  - `dialogs-over-shell.patch`: on Windows and Linux Chrome's own dialogs (the print dialog, file choosers) belong to
    the shell's window, not to the page's widget, a child window inside it. On X11 the dialog is transient for the
    top-level window (the window manager's client window, or the ancestor just below the root), and so is the
    desktop portal's parent handle; on Windows the print and file dialogs are owned by the root window
    (`GetAncestor(GA_ROOT)`), which they also disable while they show. A browser window of Chrome's own is its own
    top level, so nothing changes there, nor on the Mac, which builds none of these files.
- The hooks (`Chromium/engine/hooks`) are null until `OpenArcChromeEngineMain` sets them,
  so the patched code behaves as Chrome's own otherwise.
- The layer is based on Cra's engine bridge (github.com/VictorKildahl/cra, MIT License), credited in
  `Sources/Browser/Resources/Credits.html`.

## Building

The engine builds on the Linux build host, beside CEF ([cef-build.md](cef-build.md)), and comes to the Mac as a
finished framework. `script/chrome_engine.sh` drives it over ssh from the Mac; the host side is
`script/cef_cross/chrome_engine_cross.sh`.

| Step | Command | Notes |
| --- | --- | --- |
| Configure | `./script/chrome_engine.sh prepare` | Copies the CEF build root's Chromium checkout without `src/cef` and `src/out` (once per base), reverts CEF's patches and OpenArc's CEF overrides in every repository, applies the cross-build fixes and OpenArc's layer, runs `gn gen out/OpenArc_arm64`. |
| Build | `./script/chrome_engine.sh build` | Applies the layer again and builds `chrome_framework`. Incremental. |
| Package | `./script/chrome_engine.sh package` | Puts `OpenArc Framework.framework` in the host's `artifacts/dist`. |
| Copy | `./script/chrome_engine.sh pull` | rsyncs the framework to `ThirdParty/chrome-engine/export` in the primary checkout (in this checkout while it uses a CEF export other than the shared one, `cef_remote_build.sh use`) and strips local symbols with Xcode 26.6's `strip -x`. Refuses a framework whose Chromium differs from the exported CEF's. |

`all` runs prepare, build and package. As with CEF, remote steps run in a tmux session on the host (`status`,
`wait`, `WAIT=1`). After a layer change:

```sh
WAIT=1 ./script/chrome_engine.sh build
WAIT=1 ./script/chrome_engine.sh package
./script/chrome_engine.sh pull
./build.sh build                    # stages the exported framework next to CEF and signs it
```

`OPENARC_CEF_REMOTE_HOST` (default `wsl`) picks the host, `OPENARC_CHROME_ENGINE_REMOTE_ROOT` (default
`~/chrome-engine`) the engine's build root, and `OPENARC_CEF_REMOTE_ROOT` (default `~/cef-mac`) the CEF build root
whose checkout, depot_tools and hermetic Xcode the engine uses. The build runs at idle CPU and disk priority;
`NINJA_JOBS` caps its jobs, so the host stays usable for other work. The engine builds the Chromium version of
`ThirdParty/cef/export/include/cef_version.h`; when CEF moves to a new base, run CEF's `fetch` first, then
`prepare` copies the new checkout. The GN arguments match CEF's (official, PGO, ThinLTO, Chrome's codecs) with
`target_os="mac" use_system_xcode=false`; like the cross-built CEF, the framework ships `snapshot_blob.bin`
instead of the V8 context snapshot.

`script/stage_cef_bundle.sh` stages the framework when the export exists and its Chromium is CEF's
(`OPENARC_STAGE_CHROME_ENGINE=0` leaves it out; after CEF moves, the build runs on CEF only until the engine is
rebuilt), and `script/sign_release_app.sh` signs the engine's renderer and GPU helpers with the CEF helpers' entitlements,
and its base and `(Aperitif)` helpers—which run utility processes including the Widevine CDM—with
`Support/OpenArcHelper-Utility.entitlements` (disable-library-validation; see [protected-video.md](protected-video.md)).

## Not yet on the Chrome engine

The CEF code paths stay as they are. On the Chrome engine the extension bridge's CEF tab list does nothing: Chrome
lists its own tabs to extensions.
