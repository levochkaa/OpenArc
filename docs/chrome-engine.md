# Chrome engine

OpenArc renders Chromium pages with Chrome's framework (`//chrome:chrome_framework`), built from `Chromium/engine`.
This Chrome engine is the Mac app's default and only Chromium engine. Settings ▸ General ▸ Engine lists only the
engines the bundle carries: Chrome, WebKit, and Ladybird (see [releasing.md](releasing.md#editions) for release
editions). A process loads the Chrome engine only at launch, so switching to it from WebKit or Ladybird requires a
relaunch, which the setting offers; WebKit and Ladybird switch without relaunching
([engine-switching.md](engine-switching.md)). Launching with `--openarc-engine=chrome` overrides the setting for that
run. WebKit ([webkit-engine.md](webkit-engine.md)) and Ladybird ([ladybird-engine.md](ladybird-engine.md)) run without
Chromium and keep the stored `BrowserChromiumEngine` value for when Chrome is selected again. Earlier versions also
supported CEF: a stored `BrowserChromiumEngine` of `cef` (or none) becomes `chrome` at launch, and
`--openarc-engine=cef` maps to `chrome`.

## Why

- Chrome's framework holds a window's pages as tabs of one Chrome `Browser` instead of one browser per tab, reducing
  browser-process memory.
- Chrome's tab helpers (extensions, permissions, autofill, passkeys, find, zoom, favicons) attach to pages just as
  they do to Chrome's own tabs, with no OpenArc glue code.
- A Chrome stable tag can be built the day it ships.

## Shape

- **One bundle.** The app bundle carries `OpenArc Framework.framework` (Chrome's framework with OpenArc's layer and
  helpers inside). The app never links it. `main()` (`Sources/Browser/BrowserMain.mm`) asks `BrowserEngineChoice`
  which engine to run; for Chrome, it `dlopen`s the framework and hands the process to `OpenArcChromeEngineMain`,
  which runs `ChromeMain` from start to quit. `BrowserUsesChromium()` returns 1 when the Chrome engine loaded at
  launch; calls into Chromium outside a Chrome page's own code check it.
- **One Chromium for every platform.** The engine builds from the Chromium tag in `Chromium/VERSION`
  (160.0.8195.45 now), a plain Chromium checkout with no CEF, so a Chrome stable builds the day it ships
  ([chromium-build.md](chromium-build.md), [chromium-updates.md](chromium-updates.md)). Chrome gets OpenArc's data
  folder (`~/Library/Application Support/OpenArc/CEF`, profile `Default`) as its user data, so profiles CEF wrote
  open on it, and uses the "Chromium Safe Storage" Keychain item as CEF did.
- **The contract** is `Sources/Browser/ChromeEngine/BrowserChromeEngine.h`, which `Chromium/engine/apply.sh`
  copies into the Chromium tree. The Mac shim (`Desktop/openarc-chrome/shim/openarc_chrome_mac.mm`) uses
  `BrowserChromePage` and `BrowserChromePageDelegate` to connect Chrome to the shell's page and event APIs.
- **`openarc://` addresses.** For Chromium's built-in pages (`openarc://extensions/` loads `chrome://extensions/`;
  settings, history, bookmarks, and passwords too), the tab controller loads the `chrome://` page and displays its URL
  as `openarc://` via `BrowserChromeEngineInternalURLs`. Tabs open only `chrome://` pages that work in a tab:
  `openarc/tab_pages.cc` lists them, verified one by one, and a throttle (`patches/tab-pages.patch`) cancels any link
  or script navigation to unlisted pages so the tab keeps its current page. Omitted pages include ones that hang or
  crash in a tab (`bluetooth-internals`, `history-sync-optin`, `signout-confirmation`), Chrome's panels, bubbles, and
  dialogs, Gemini's pages, and nonexistent addresses (`openarc://nothing`). Add a page to the list only after opening
  it in a tab on this engine. `openarc://credits` maps to the engine's `chrome://credits`. The layer serves the
  remaining pages (such as an Easel's or note's empty page) itself: Chrome registers `openarc` as a standard, secure,
  CORS-enabled scheme, and `openarc/scheme.mm` loads HTML provided by the app (`setSchemePageProvider:`, from the Rust
  core's `web::internal_pages` through the shell, `launch.rs` and `Desktop/openarc-chrome/shim/openarc_chrome_mac.mm`). A shared page's Add to OpenArc button
  (`openarc://share/<id>`) routes to the app and cancels navigation.
- **OpenArc's changes to Chromium itself** (notification permission, the history database, the passkey keychain
  group, the About page's update status) are full copies of Chromium files in `Chromium/chromium_src`, which
  `apply.sh` copies over the tree. Objective-C zombies stay off (`chrome/app/chrome_main_delegate.cc`): they route
  every dealloc through a hook and keep the last 10000 freed objects alive, about 1.5 ms per tab switch.
  Based on Cra's engine, Secure Input (`ui/base/cocoa/secure_password_input.mm` and
  `content/browser/renderer_host/render_widget_host_view_mac.mm`) stays on only while a password field in the
  active app's key window holds it, because leaving it on in the background blocked other apps'
  global shortcuts.
- **The page keeps to the edge that stays still** (macOS). A page draws a new width a few frames late, and Chromium
  shows the older frame at the view's left edge until then, so with the sidebar moving that edge the page's right side
  ran off and came back, by up to 110 pt. The page's container (`OpenArcPageContainerView`,
  `Desktop/openarc-native/shim/openarc_native_mac.m`) compares each new frame with the last one in the window and,
  while only the left edge moves, sets `openArcTrailingContents` on its layer. Then the size shown follows the page's
  own frames (`browser_compositor_view_mac.mm`) and `ui/accelerated_widget_mac/display_ca_layer_tree.mm` stands each
  one at the right edge, in the same commit as the frame. A page that does not answer takes the view's size after
  250 ms. The WebKit page does the same in its own view (`docs/webkit-engine.md`).
- **The page's window stands still on Windows and X11.** It is as large as the browser window, and the shell's holder
  around it cuts it to the page's frame (`Desktop/openarc-shell/src/platform/page_window.rs`): on X11 by its shape alone,
  since the server drops the part of a window's picture that leaves the screen even for a moment. While one edge of the
  frame moves, the cut and the page's place inside its window change and the window does not. `page_set_frame`
  (table version 22, `openarc/embed_page.cc`) resizes the page there and holds the window's next picture until the page
  has drawn its new size, for up to 12 frames. A page that only travels, as between Spaces, takes its window along. An
  older engine, Ladybird and the system web views fill the holder as before. On Wayland the shell draws the page's
  picture itself and keeps an older one at its own size, at the edge that stands still (`platform/wayland.rs`).
- **The product's name**: Chromium's own messages say OpenArc (`patches/product-name.patch`, the same file as in
  `android/patches`). Names of Google's products, such as Chrome Web Store, stay.
- **Fixes to Chromium**, adapted from Ardia's Chromium patches (Apache-2.0, credited in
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
  - Crashes: a reused renderer process the extension system lost track of (`renderer_startup_helper.cc`), an
    extension's tab move into or out of a closing window (`tabs_util.cc`), a context menu opened without a click
    of its own (from Developer Tools or an agent), which took another window's last click for its place and
    AppKit put off every screen (`menu_utils.mm`: only a click in the menu's window places it).
  - A DevTools session closing no longer clears the page's selection after Find (`find_in_page_handler.cc`).
  - Decrypted passwords and cookies are zeroed before their memory is freed (`password_string.cc`,
    `encryptor.cc`).
  - A Web Store install goes on with the default icon when the listing's icon fails to load
    (`webstore_install_helper.cc`).
- **The layer** (`Chromium/engine/openarc`, linked into Chrome's framework as `//openarc:core`):
  - one hidden Chrome `Browser` per profile holds that profile's pages as background tabs behind a blank one;
    its window is invisible, never key, and rides along with the OpenArc window in use as a child of the same
    frame, from the moment a page shows there or takes the keyboard, so what Chrome anchors to it (JavaScript dialogs, permission bubbles, extension popups) shows over
    OpenArc's window. The window and its views take no pointer events, so Chrome's tab strip under the pointer
    shows no hover or tab hover card: a transparent window that ignores mouse events still gets its tracking
    areas' moves;
  - each page's view lives in OpenArc's windows; `views::OpenArcHostedPageKey` keeps Chrome's window from
    taking it back (`patches/hosted-pages.patch`);
  - a page Chrome opens (a link in a new tab, `window.open`, an extension's tab) becomes an OpenArc tab through
    the opener's delegate, with its contents and `window.opener` intact. One without an opener (`noopener`, a
    form sent to a new tab, an extension's tab) goes through the profile's last focused page, or else the page
    the window shows or the profile's latest one, and is closed only when the profile has no page left; a popup
    or new window a page opens
    (`window.open` with features, a shift-click, Open Link in New Window) is such a tab too, never a Chrome window;
  - closing one tab by hand (Close Tab, a row's ×, Archive Tab) runs the page's beforeunload, pagehide and unload, as
    Chrome's own tab close does; Chrome's dialog asks on the Mac, the shell's on Windows and Linux. A page that keeps
    itself keeps its tab. Closing many tabs at once, automatic closing and agents' `openarc close` do not ask
    (`ui/window/asked_close.rs`). `window.focus()` from another page or a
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
  - on macOS, `chrome.action.openPopup()` checks the visible page's key window. Chromium resolves the
    extension's own popup for the active tab. The shell rechecks the page, profile and focus when it receives
    the request. It cannot replace an open panel, run the toolbar action, grant `activeTab` or supply a fallback
    tab URL or title. Closing the page before delivery leaves a request that expires after five seconds.
    See `patches/extension-action-popup.patch` and `chromePage:showActionPopup:completion:`.
  - `patches/extension-side-panel.patch` forwards `chrome.sidePanel.open()` and `close()` to the shell after
    Chrome checks the request. An extension can call `setOptions()` to choose its path at runtime, even without
    a manifest path. The engine resolves the URL against the requesting extension and checks the origin.
    The panel opens in the selected page's profile, between the page and chat. A tab-specific panel closes
    when its tab loses selection. A global panel can stay open across tabs in the same profile.
  - the extension calls the app makes (`OpenArcCopyInstalledExtensionsJSON`, `OpenArcSetExtensionEnabled`,
    `OpenArcRunExtensionAction`, `OpenArcRemoveExtension`) are this framework's exports
    (`openarc/extension_bridge.mm`), so the Extensions menu, toolbar buttons and action popups work; a
    popup's page sizes itself to its content (`setAutoResizeMinSize:maxSize:`, `ResizeDueToAutoResize` in
    `browser-delegate.patch`), and a key nothing used goes up its responder chain, so Escape closes it;
  - an extension's keyboard shortcut (`chrome.commands`) pressed in a page runs before the page, from the hidden
    window's `ExtensionKeybindingRegistryViews`;
  - Translate Page uses Chrome's translate agent on the page (`translateToLanguage:`); Chrome's translate bubble never
    shows for OpenArc's pages (`patches/translate-bubble.patch`): it came up in the hidden window and brought the app
    to the front;
  - Chrome's download UI never shows for OpenArc's pages (`patches/download-bubble.patch`,
    `g_downloads_ui_off`): `download::ShouldShowDownloadBubble` answers false, so the hidden window's toolbar shows
    no download button, no started animation and no bubble. OpenArc's own downloads list and progress show the
    download. The hidden window's toolbar would otherwise anchor a second download bubble over the page.
    Chrome holds a file that comes over plain http until the person keeps it in that bubble (pictures, sound, video and
    text excepted, and this computer's own servers). The layer reports such a download as insecure
    (`OA_CHROME_DOWNLOAD_INSECURE`, `insecure` on the Mac), the shell asks as the Android app does
    (`ui/window/insecure_downloads.rs`), and the answer is `download_accept_insecure` or a cancel. A file a plain http
    link on an https page leads to never gets that far: Chrome refuses it, as in Chrome itself.
    Chrome also holds a file that could harm the computer: one whose address is on Safe Browsing's list on the device,
    an extension (`crx`) from a link on a site the person has not visited before, and on Windows the kinds `cfg`, `dll`,
    `ini`, `local`, `manifest` and `scf`. Such a download is reported as harmful
    (`OA_CHROME_DOWNLOAD_HARMFUL`, `harmful` on the Mac), and the same question says so; a file held for both reasons
    gets one question;
  - Chrome's zoom bubble never shows for OpenArc's pages (`patches/zoom-bubble.patch`): OpenArc shows a page's zoom
    in a note of its own. The bubble anchors to the hidden window's toolbar, so zooming a small window's or a Peek
    card's page brought it up over the card;
  - Cast (View ▸ Cast, a web app's Cast…, a player's Cast… in the context menu) opens Chrome's Cast dialog, which
    lists and searches for TVs and speakers to play the page on. The page contract's `cast` (the GPUI shell's
    `page_context_command` "cast" on Windows and Linux, `-[BrowserChromePage cast]` on the Mac) and the context menu's
    `chrome:cast` (`IDC_ROUTE_MEDIA`) reach `MediaRouterDialogController`; `patches/cast-dialog.patch` shows the
    dialog over the page, centred under the page's top edge, instead of over the hidden window's toolbar, and for a
    site's own `PresentationRequest` the same. On the Mac a Cast command that comes while OpenArc is in the
    background (a script, the agent) shows the dialog without bringing OpenArc forward. Devices are found over the
    local network, so macOS asks once for Local Network access (`NSLocalNetworkUsageDescription`, `NSBonjourServices`
    `_googlecast._tcp` in `Support/OpenArc-Info.plist`, as Chrome declares);
  - camera and microphone use reach the tab's capture indicator (`MediaStreamCaptureIndicator`);
  - a page's `getDisplayMedia()` shows OpenArc's screen share picker over the page (screens, windows and the
    window's other tabs), and the page gets the source picked there (`requestScreenShareForOrigin:`; a tab as its
    `tabCaptureID`). The stream keeps how to change its source (`openarc/display_share.cc`, shared with the
    embedding layer), so while a page shares a tab its delegate hears which (`chromePage:didShareTab:`) and
    `shareTabInstead:` shares another tab in its place: the sidebar rows' Share This Tab Instead;
  - pages are never discarded (`patches/no-page-discards.patch`): a discard gives the tab new contents, and
    `chrome.tabs.discard` or Memory Saver closed OpenArc's tab;
  - a WebGL page in a background tab gives back its canvases' antialiasing and depth buffers, a worker's canvas too, and
    gets them again when it shows (`WebGLDeleteBuffersInBackground`, `OffscreenCanvasPropagateVisibility`; on the Mac in
    `BrowserEngineChoice.enabledChromeFeatures`, on Windows and Linux in the shell's `chrome_feature_switches`). Three
    hidden 2048x1536 canvases left the GPU process at 166 MB instead of 519;
  - bookmarks stay in the profile's plain `Bookmarks` file (`EncryptBookmarks` off in
    `BrowserEngineChoice.disabledFeatures` and `chrome_feature_switches`), which the core reads and writes itself. From
    Chromium 160 Chrome also keeps `EncryptedBookmarks2`, trusts it over the file at launch, and a few seconds in wrote
    it back over every change OpenArc had made since; its next stage deletes the plain file. The journey
    `toolbar-bookmarks-survive-restarts` checks it: play it on every new Chromium, and once the feature is gone from
    Chromium's source, the core has to write the encrypted file;
  - Downloads are reported to the page that started them. Each manager uses its own profile's download and
    Save Page folder. On macOS, `setDownloadDirectoryResolver:` supplies the folder by profile directory name.
    On Windows and Linux, the `download_directory` callback at the end of `oa_chrome_more_events` does the
    same. Settings changes refresh existing managers. An older engine still uses the shared folder.
  - the built-in blocker: every request of a frame and every child frame's navigation passes a loader factory of
    the layer's (`openarc/content_blocking.mm`, `patches/content-blocking.patch`), which fails the ones the app's
    filter stops with `ERR_BLOCKED_BY_CLIENT` (`setRequestFilter:`), deciding by the page's and the requesting
    frame's sites;
  - each frame's new document runs the app's scripts as it commits: the
    filter lists' hiding styles, the site's Boost, the shared theme, the Web Store's renaming and OpenArc's icon on
    `chrome://` pages (`chromePage:scriptsForDocumentInFrameWithURLString:…`);
  - site settings (Page ▸ Site Settings) read and set the content settings of the page's profile
    (`contentSettingForURLString:kind:`);
  - battery saver limits every page to 30 frames a second (`setBatterySaverActive:`), and Help ▸ Record Trace
    records through Chrome's tracing controller (`beginTracingWithCategories:`);
  - Developer Tools open in a window of their own for OpenArc's pages (`patches/devtools-undocked.patch`; docked,
    they would sit in the hidden window), which the app docks beside the page before Chrome first shows it
    (`chromePage:willShowDevToolsWindow:`, from the menu item, ⌥⌘I or the page menu's Inspect alike), and the menu
    item toggles them. Docked (`chromePageDevToolsDockSide:` other than 3), their toolbar shows the frontend's close
    button at its end, as Chrome's docked tools do, which closes their window; the frontend's own docked layout is
    not used (it keeps room for the page and puts device mode's toolbar there). Tools that show without the
    hand-over (a frontend that came after a request stopped waiting) still dock beside the page their title names
    (`DevTools - ` and the address);
  - Peek cards and small windows show a Chrome page in the card (`BrowserPeekChromePageDelegate` in
    `Desktop/openarc-chrome/shim/openarc_chrome_mac.mm`): a shift-click opens Peek and an
    Option-Command-click a small window before Chrome turns the link into a tab (`chromePage:openURLString:…`,
    `g_page_open_url` in `patches/browser-delegate.patch`), and web sign-in windows end at the app's callback;
  - a navigation throttle hands over to the app, in any frame: a web sign-in's
    `openarc-auth:` callback, an app's link and a shared page's Add to OpenArc button
    (`chromePage:handsOverURLString:mainFrame:`), and a clicked link the setting for pinned tabs sends to Peek
    (`chromePage:peeksLinkToURLString:`);
  - Save Page As saves through Chrome's own Save Page (`savePageToPath:format:`): the page with its files, one
    MHTML file or the HTML alone, from OpenArc's save panel;
  - the page bridge: OpenArc's main-world scripts from `Sources/Shared` run in the renderer before the page's own
    scripts. `openarc/page_bridge_renderer.cc`, called from Chrome's renderer client (`patches/page-bridge.patch`),
    injects them when each document's main world is created, and they talk to the app over `openarc/page_bridge.mojom`
    (`chromePage:didReceiveBridgeMessage:…`, `deliverBridgeMessage:…`). Each renderer receives the app's settings at
    process startup (`setProtectedVideoBridge:testOrigins:safariUserAgent:`). Prerendered pages post messages once
    shown. Based on Ardia's page channel (Apache License 2.0). Through it:
    - address and card forms are OpenArc's: it offers and fills its saved addresses and cards and asks to
      save an address that was sent; Chrome's own address and card autofill stays out
      (`patches/autofill-off.patch`). Password forms stay with Chrome's password manager (`password-prompts.patch`);
    - passkey requests can go through Google Chrome (`setPasskeyBridge:`; `docs/passkeys.md`);
    - protected video moves to WebKit: the protected media observer reports a failure, a page that leaves
      for a site that plays its video in WebKit moves (`chromePage:movesToWebKitURLString:`), and the site's sign-in
      cookies come along from the Chrome profile (`copyCookiesOfProfilePath:ephemeral:completion:`);
    - the FairPlay bridges play in Chrome's pages: Spotify's audio and Netflix's and Disney+'s video, whose requests
      go out with Safari's user agent and without Chrome's client hints from the built-in blocker's loader factory
      (`setUserAgentProvider:`);
  - cookies imported from another browser go into the profile's cookie store
    (`importCookies:profilePath:ephemeral:`);
  - background mode is off (`background_mode.enabled` in local state): with an extension's background page it kept
    Chrome running behind a menu bar icon of its own;
  - OpenArc's quit lets go of the hold Chrome keeps for a DevTools client: started with `--no-startup-window` and
    `--remote-debugging-port` (an automated copy), Chrome keeps running after its windows close until the client
    sends `Browser.close`, so the process stayed with its hidden window. `+quit` (and the embedding layer's quit)
    calls `ChromeDevToolsManagerDelegate::AllowBrowserToClose()` first, as Chrome's own SIGTERM handling does, and
    Chrome then ends as after any quit, with the profile written out: a copy started with `--remote-debugging-port`
    ends every process within a second of its quit. On Windows and Linux the GPUI shell still sends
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
    a crash: Chrome ships that mode through field trials, which this build has none of) and
    with iCloud Keychain off for new passkeys (`BrowserEngineChoice.swift`).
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
    rest) go to OpenArc's own prompt instead of Chrome's bubble. `openarc/permission_prompt.mm`
    hands them to `BrowserChromePageDelegate` and answers Chrome with Allow, Block or no answer; Chrome remembers
    the site's answer. The hook has a header of its own (`hooks/openarc_permission_hooks.h`), so only the prompt
    factory sees the permissions headers.
  - `context-menu-embedded-view.patch`: lets Chrome's native page context menu (extension items, Look Up, Speech,
    Services, Writing Tools, AutoFill) show in OpenArc's window, which is not a views widget.
  - `mac-context-menu.patch`: lets OpenArc build a page's context menu on the Mac. Before Chrome's menu controller
    shows the menu, `g_page_context_menu_model` passes Chrome's menu and what is under the pointer to
    `openarc/context_menu.mm`, which asks the page's delegate for items
    (`chromePage:contextMenuItemsForContext:chromeItems:`). Chrome's own items keep their Chrome command IDs so
    Chrome runs and updates them while the menu is open (including spelling, extension, and AutoFill items).
    OpenArc's own items (Open Link in Split View, Copy Link to Highlight, Highlight, Search, Save Page, View Source,
    Import Passwords, Capture Image, Translate) route back to the delegate (`chromePage:performContextMenuCommand:`).
    The GPUI shell's pages on the Mac answer with the same layout from the Rust core (`openarc_core::page_menu`,
    through `openarc_chrome::set_context_menu`). Pages whose delegate does not build the menu get Chrome's menu
    unchanged.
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
    it in its Keychain store, and Chrome neither shows its prompt nor saves. `ContentPasswordManagerDriver`
    reports each document with a password field, so OpenArc offers its saved sign-ins; it fills them in an isolated
    world of that frame. Sign-ins Chrome saved before still fill from Chrome's store.
  - `form-history.patch`: Chrome keeps no values typed into text fields and offers none under a field
    (`ChromeAutofillClient::IsAutocompleteEnabled`, `AutocompleteHistoryManager`); the layer deletes the ones it kept
    before when a profile's pages start. Address and card suggestions stay.
  - `mac-key-events.patch`: an NSEvent of a type with no key gets no DOM key instead of a `NOTREACHED` that
    stopped the browser.
  - `no-page-discards.patch`, `extension-tabs-placeholder.patch`, `translate-bubble.patch`, `download-bubble.patch`,
    `zoom-bubble.patch`, `content-blocking.patch`, `devtools-undocked.patch`, `page-bridge.patch`,
    `autofill-off.patch`, `cast-dialog.patch`: see above.
  - `extension-post-install.patch` (Windows and Linux): Chrome opens no dialog after an extension is installed. It
    stood over the hidden window, off the screen and modal, so OpenArc's window took no clicks and could not close.
  - No patch, a file: `apply.sh` puts OpenArc's Windows icon (`Desktop/openarc-desktop/windows/openarc.ico`) in place of
    `chromium.ico`, so Task Manager lists the engine's `chrome.exe` with it. `push_tools` sends it to the build host.
  - `manifest-v2-extensions.patch`: Manifest V2 extensions, the full uBlock Origin among them, install and stay on, and
    `openarc://extensions` does not call them unsupported. Chromium turns every one off, unpacked ones included; one it
    turned off in an earlier version comes back on at the next launch. The Chrome Web Store no longer serves them, so
    they are added with Load unpacked, stay on only while `openarc://extensions` has Developer mode on, as every
    unpacked extension, and do not update themselves.
  - `favicon-kept-offline.patch`: a page keeps its icon when a new download of it gets no answer (after a wake from
    sleep, on a changed network). Chrome took that as a page without an icon and removed the icon from the profile's
    `Favicons` database, which the sidebar and the command bar read. A 404 still removes it.
  - `tpm-metrics-off.patch`: no TPM benchmark on the Mac. It made and deleted Secure Enclave keys in the login
    keychain 45 s after every launch for a histogram nobody receives.
  - `other-passkeys.patch` (macOS): the passkey sheets offer "Use a different passkey", which the app asks for
    elsewhere (`docs/passkeys.md`).
  - `passkey-configured-cached.patch`: while the layer loads a profile, whether iCloud Keychain holds passkeys is
    answered from the last result and refreshed in the background instead of a synchronous XPC per profile.
  - `embed-pages.patch`: on Windows and Linux a page's context menu (`HandleContextMenu`) and its alert, confirm and
    prompt (the tab-modal dialog manager's `CreateNewDialog`) go to the GPUI shell, which draws them: Chrome's own
    would anchor to the hidden window. Both hooks stay null on the Mac, where the system menu
    (`mac-context-menu.patch`) and Chrome's dialogs show.
  - `dialogs-over-page.patch`: Chrome's own dialogs about an extension (its install from the store, a permission it
    asks for, its removal, settings it takes over) show over the page. Chrome names a browser window for most of them,
    and that window is hidden here, so on Windows and Linux nobody saw them and the extension waited forever.
    `g_dialog_window` gives the window of the page in use instead: the focused page of that profile, else its largest
    one in sight, before an extension's narrow popup. A dialog Chrome
    hangs on the extensions button of the hidden window's toolbar, such as the removal, comes up as a window-modal one
    on every system, the Mac too. On Wayland the engine adds the dialog to the page's picture (`Page::CopyWithDialog`),
    since `CopyFromSurface` has the page alone, and gives it the page's pointer and keys. Tab-modal dialogs
    (`page-dialogs.patch`) belong to the page's own window on Windows and Linux for the same reason. Bubbles that Chrome
    hangs on its address bar still go to the hidden window.
  - `prompts-over-page.patch`: the pickers of USB, serial, HID and Bluetooth devices (`chooser_bubble_ui.cc`) and the
    question whether a site may have the files of its last visit again (`FileSystemAccessRestorePermissionBubbleView`)
    show over the page that asks. Chrome hangs them on its address bar and shows them only for its window's active tab.
    Here that window is hidden and its active tab is often another: on Linux and Windows nobody saw them, a request from
    an inactive tab was refused at once, or never answered for files, and on the Mac they stood over the sidebar. A picker is now
    a tab-modal dialog (`ChooserDialogView`, which Chrome has for its apps), and the question about files a bubble at
    the page's top.
  - `dialogs-over-shell.patch`: on Windows and Linux Chrome's own dialogs (the print dialog, file choosers) belong to
    the shell's window, not to the page's widget, a child window inside it. On X11 the dialog is transient for the
    top-level window (the window manager's client window, or the ancestor just below the root), and so is the
    desktop portal's parent handle; on Windows the print and file dialogs are owned by the root window
    (`GetAncestor(GA_ROOT)`), which they also disable while they show. A browser window of Chrome's own is its own
    top level, so nothing changes there, nor on the Mac, which builds none of these files.
  - `native-parent-widget.patch` (linux and win only): a views widget can be a child window of a native parent, the
    GPUI shell's page holder, which the embedding layer hosts each page in. It is CEF's `views_widget.patch` (BSD,
    its licence in the patch and in `Credits.html`).
  - `notification-bridge.patch` (linux and win only): sites' notifications (`Notification`, a service worker's
    `showNotification`) go to the embedding layer's bridge (`openarc/embed_notifications.cc`) in place of the
    system's or Chrome's own message center popups; the GPUI shell posts them as the system's own, and a click on
    one runs the site's click handler. A shell that takes none leaves them to Chrome's message center.
  - `app-user-model-id.patch` (win only): `ShellUtil::GetBrowserModelId` answers the process's explicit
    AppUserModelID when it has one. The GPUI shell gives Chrome's process OpenArc's before it opens a window, so
    Chrome's own windows (undocked DevTools) group with OpenArc's on the taskbar.
- The hooks (`Chromium/engine/hooks`) are null until `OpenArcChromeEngineMain` sets them,
  so the patched code behaves as Chrome's own otherwise.
- The layer is based on Cra's engine bridge (github.com/VictorKildahl/cra, MIT License), credited in
  `Sources/Browser/Resources/Credits.html`.

## Safe Browsing

Use a Google API key restricted to the Safe Browsing API on the Linux build host. Store it in
`~/.config/openarc-release/google-api-key` as a regular file owned by the build user with mode 600. The host script
accepts `OPENARC_GOOGLE_API_KEY_FILE` for a different path. Never put the key in `EXTRA_GN_ARGS` or publish GN
output files.

`engine_args.py` sets `google_api_key` in the build directory's private `args.gn` without passing the key through
shell arguments or tracing. The compiled engine contains the key. If the default file is absent, builds continue
without a built-in key. An invalid, shared, or explicitly selected but missing file stops the build.

Chromium schedules the first update of an empty Safe Browsing database 60–300 seconds after startup. During
that interval, a new profile can open test pages without a warning. Wait for a successful update and nonempty
phishing and malware lists, then navigate to each test page again. On macOS, both AppKit and GPUI displayed
warnings after the update. A GPUI restart with the same profile blocked both test pages before the next update.

Chrome also sends Google the address, the page and the checksum of most downloaded files and of the files a page writes,
for a verdict. OpenArc's requests were refused (403), so they protected nobody and only told Google what the person
downloads: `patches/download-checks.patch` sends none. A file's address is still checked against the lists on the
device. Without a verdict Chrome would hold every installer and disk image from a site the person has not visited
before; the patch keeps what OpenArc did with the refused answers, a question only for the kinds that are always
dangerous.

Test each packaged engine with the phishing and malware pages at
[Safe Browsing tests](https://testsafebrowsing.appspot.com/). A configured key alone does not confirm that the browser warns. On
macOS, both WebKit implementations enable `isFraudulentWebsiteWarningEnabled` independently of the Chrome engine.

## The embedding table's versions (Windows and Linux)

The GPUI shell and the engine on Windows and Linux meet through `Chromium/engine/openarc/openarc_embed.h`, whose
On native Wayland the shell asks for page frames and forwards input through version 17 of
the table. Version 18 adds per-page scale and is the minimum for this backend. Version 19
connects text copied inside Ozone headless to the desktop clipboard. A user paste imports
the current text before the page handles the command. Version 20 tells the shell when a
page's pixels cannot have changed, so an idle page is not copied. Version 21 pauses the
pages of a Wayland window that the compositor no longer presents. Ship the shell and engine together.
X11 continues to use its existing child-window API with older engines.

`OA_CHROME_EMBED_VERSION` counts its changes. The table only grows at its end: a version appends calls to
`oa_chrome_api` and events to `oa_chrome_more_events`, and never changes, moves or removes a member. That keeps
every pairing working:

- A shell on a newer engine starts and uses the calls it knows, which sit where it expects them; the engine reads
  only the events the shell's `oa_chrome_more_events.size` covers, so it never calls one the shell lacks
  (`Desktop/openarc-chrome/src/embed_version.rs`, `accepts`). A shell refuses only a table older than the oldest it
  still reads (version 8).
- A shell on an older engine reads a call or event a version added only when the engine's version has it
  (`member_available`), and the engine copies the shell's events up to its own `sizeof`, so an older engine works as
  it did.
- `oa_chrome_events` is copied whole and cannot grow: new events go to `oa_chrome_more_events`. A new call goes at
  the end of `oa_chrome_api` with the new version in its comment; a new event at the end of `oa_chrome_more_events`
  needs no new version, as its `size` tells the engine whether the shell has it.

So an engine rebuilt with a newer table on the build host does not stop shells built from an older checkout, and a
new shell runs on the engine already there.

## Building

The engine builds on the Linux build host from a plain Chromium checkout and comes to the Mac as a finished
framework; [chromium-build.md](chromium-build.md) has the steps, the host layout and the Windows and Linux targets.
After a layer change:

```sh
WAIT=1 ./script/chrome_engine.sh build
WAIT=1 ./script/chrome_engine.sh package
./script/chrome_engine.sh pull      # ThirdParty/chrome-engine/export in this checkout
./build.sh build                    # stages the framework and signs it
```

The GN arguments are a shipped Chrome's (official, PGO, ThinLTO, Chrome's codecs) with `target_os="mac"
use_system_xcode=false`; the cross-built framework ships V8's startup snapshot (`snapshot_blob.<arch>.bin`) instead of
the V8 context snapshot. A Release build's framework is universal: `pull` merges the `mac-x64` build in
([chromium-build.md](chromium-build.md#universal-framework)).
`pull` also brings `.chromium-version` and Chrome's credits page (`about_credits.html`, what `chrome://credits`
shows).

`script/sign_release_app.sh` signs the engine's renderer and GPU helpers with the renderer entitlements, and its base
and `(Aperitif)` helpers—which run utility processes including the Widevine CDM—with
`Support/OpenArcHelper-Utility.entitlements` (disable-library-validation; see [protected-video.md](protected-video.md)).
