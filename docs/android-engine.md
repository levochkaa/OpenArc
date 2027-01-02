# The Android app's engine

The Android app ([android-app.md](android-app.md)) runs on OpenArc's own Chromium: Chrome for Android of the tag in
`Chromium/VERSION`, built with the extension system. The desktop's layer ([chrome-engine.md](chrome-engine.md)) is not
in it, because it changes Chrome's desktop UI.

## Build

Chromium is built on the Linux build host ([chromium-build.md](chromium-build.md)), and so is the app's Kotlin
when the host answers.

```sh
export OPENARC_CHROME_ENGINE_TARGET=android WAIT=1
./script/chrome_engine.sh fetch       # the checkout, once per tag
./script/chrome_engine.sh all         # layer, gn gen, build, package
./script/chrome_engine.sh pull        # Chromium's Java API to ThirdParty/chrome-engine-android
./script/chrome_engine.sh app         # Android/app-chromium/build/OpenArc.apk
```

A change in the app needs only `app`; a change in `Chromium/engine/android` needs `all` and `pull` first.

Main settings (`script/chromium_host/engine_build.sh`): `target_cpu = "arm64"`, official build, proprietary codecs,
no 32-bit WebView, and `is_desktop_android = true`. The last one is what brings extensions: upstream builds them only for
Android on computers. `desktop-android-defaults.patch` takes back what else it means there (ChromeOS's user agent, a tab
strip, Vulkan by default). Restored tabs do keep upstream's desktop behaviour of having `WebContents` without a renderer:
an extension that listens to tab events crashes the browser on a tab without them (`frozen-tab-contents.patch`).

## How the APK is put together

Chromium's own build makes the APK, since Chrome's resources, native libraries and Java are generated together there.

1. `:app-chromium:exportApp` (Gradle) collects the app's modules and the libraries Chromium lacks, with `app.json`:
   version and the Maven modules to take from Chromium. `ThirdParty/chrome-engine-android/libraries.txt` says which those
   are, so no class is in the APK twice.
2. `script/chrome_engine.sh app` copies them to `<src>/openarc/app/prebuilt` on the host.
3. `Chromium/engine/android/app/prepare.py` writes the GN description of each library and the manifest: Chrome's own
   without its launcher, first run, widgets, custom tabs and accounts, plus the app's windows. It stops when a new
   Chromium no longer has something it removes.
4. GN builds `//openarc/app:openarc_apk`.

`Android/settings.gradle.kts` includes `:engine-chromium` and `:app-chromium` only when `pull` has brought `api.jar`.

## The two halves

| Part | What it does |
| --- | --- |
| `Android/engine` | The interface the app knows: `BrowserEngine`, `PageEngine`, `EngineExtensions`. |
| `Android/engine-chromium` | Implements it over Chrome's Java classes. |
| `Chromium/engine/android/java`, `*.cc` | Bridges for what Chrome's Java cannot do: `PageBridge` (scripts in an isolated world, page state, downloads), `ExtensionsBridge` (the installed extensions, their sites, install and removal), `ContentBlockingBridge` (the core's request filter). |
| `Chromium/engine/android/patches` | Changes in Chromium's files, applied by `Chromium/engine/apply.sh` in the order of `series`. |

`ChromiumActivity` extends `ChromeActivity`, because tabs, permission prompts, file choosers and extension windows all
expect one. It takes a browser window's place among Chrome's (`ActivityType.TABBED`), builds none of Chrome's toolbar, tab
switcher or menu, and puts the app's view into the window. Chrome starts activities by class name from notifications and
dialogs; the manifest leads `ChromeTabbedActivity` and `ChromeLauncherActivity` to `MainActivity`.
An installed web app's window, `WebAppActivity`, and the one other apps open for a link, `LinkActivity`, are activities of the
same kind.

`onCreate`, `onDestroy`, `onNewIntent` and `onConfigurationChanged` are final in Chrome's activities; `BrowserSession` gets
the same moments through `createBrowserView`, `onWindowDestroyed` and the other hooks.

Things to know when changing it:

- Pages draw into a `SurfaceView` (`PageSurface`), a layer of the system's under the window. In a `TextureView`, as they
  did at first, each frame of a page waits for the window's next one: on a busy device one in five came late while
  scrolling, and in Chrome one in a hundred. SurfaceControl is off (`hasSurfaceControl`), as nothing could take a picture
  of the page then.
- `PageHole` cuts the hole the page shows through itself. The system's own hole goes through every glass that draws the
  page's view again, while a plain `CLEAR` leaves only that glass empty there. `GlassBackdrop.fillHole` puts a small
  picture of the page in (`PageLayer`, `PagePictures`). Glass asks for its part each time it draws, and the part is copied
  once the page has drawn again. The picture is a frame or two late, so it is drawn as far on as the page has scrolled.
  The strip under the clock has a picture of its own (`PageSurface.topPictures`): its blur asks for it with every frame,
  and one picture for it and the bar would be the whole page.
- Copying the page for a card of the switcher, a swipe or a pinch means waiting for the graphics processor, so the main
  thread asks and goes on (`PageEngine.picture`, `PictureFrame`). The finger that comes down on the bar, or the second one on
  the page, has the picture taken, and the tap or the pinch that follows gets that one (`BrowserWindow.picture`). Only a page
  about to give way to another is copied at once (`snapshot`): a moment later its surface shows the next one.
- The driver makes a program for each new kind of drawing when it first comes up, and all of them again after an update of
  the app. The first way into the switcher took two dozen in the midst of its motion. Once the first page has loaded and
  nothing moves, `Rehearsal` (Android 14 and newer) draws the switcher's kinds (`SwitcherScenes`) where nobody sees them, one at a time. A new kind
  of drawing there needs a scene. An emulator keeps no programs between launches, so it shows every launch as the first one.
- The system moves that layer to each place its view is drawn at, on threads of its own, and two at once crash Android 13
  (`SurfaceControl.Transaction.setPosition`). Glass draws the page again, in a menu that opens at a part of the size. So
  `PageHole`, where the page is among the views, never draws the layer's view: `WindowView` does, once in a frame and
  after everything else, and again when a view around the page moved (`PageLayer.place`). The layer also changes a frame
  before the window does, so whatever is to cover a page that changes has to be on the screen first (`Flights.handOver`).
- No parent of the page may fade or become a layer of its own: the hole would only go through that. Moving, scaling and
  round corners are fine.
- A full screen video draws with its page: Chrome's window for it lies under a hole in the page, which an opaque
  surface cannot have (`OverlayFullscreenVideo` is off). Protected video therefore plays only in the quality a site gives
  software decoding.
- The whole app is what gets small when a video goes on outside it (`MiniPlayer`), so the video first has to fill the
  page. Chrome does that for one in full screen; for one in its place on the page `PageBridge.showVideoAlone` puts it in
  full screen, in whatever frame it is, and takes it back when the window is large again. From Android 13 the system
  makes the window small by itself once told that it may; before, the app asks for it as the person leaves.
- The bottom bar is Chromium's own "bottom controls" (`ChromiumPageEngine.placeControls`): it sizes `svh` and `lvh`, holds
  up what a site fixes to the bottom, and ends the page above the bar. `bar-over-page.patch` still draws the page behind it.
- The strip under the status bar is Chromium's "top controls" at their least height, so they never leave
  (`ChromiumPageEngine.topStrip`, a layer of Chrome's `TopControlsStacker`, which overwrites a height set past it): the page is laid out below it, and what a site pins to its top stays there.
  `page-behind-status-bar.patch` draws the page above its own top, behind the strip, by moving the whole page down in its
  frame (`LayerTreeImpl::HeightBehindTopBar`). The browser lifts that frame by as much (`SurfaceLayer::SetHeightAboveOrigin`),
  and every point that goes between the two still counts from the strip's lower edge. Without the strip the patch does
  nothing: a video in full screen, a web app's window, and Android 10 and 11 have none, and the page
  ends below an opaque band. Every tab of a window has it or none does, a PDF's too, whose viewer keeps below it: a page
  shown in a view that only just changed its size stands off by the strip for a few frames.
- Chromium's compositor alone decides where that bar stands while a page scrolls, by the browser's rules
  (`bottom-bar-scroll.patch`): it goes down with the page and comes back after 7 dp the other way. Let go past the middle,
  it goes down by itself; short of it, or at the page's top, it comes back whole. Either way it slows down into its
  place over 0.22 s. Near the page's end, with less than twice its way left, it stays. The view follows what each frame
  reports (`PageEngine.movesBar`, `BarMotion.carried`). Two sides that each work it out drift apart, and a gap opens
  over what the site fixes to the bottom.
- Two fingers closing open the tab switcher only once a move of Chromium's own pinch has reached the page
  (`PageBridge.onPinch`, `ChromiumPage.leavesPinch`). None does where `touch-action` forbids it or the page takes the
  touches with `preventDefault`, as maps do. The pinch's beginning comes in every case and tells nothing. From
  Android 15 on Chromium handles touches in its Viz process, which kept the moves to itself (`pinch-from-viz.patch`).
- A bar that hides fully leaves the page under the gesture line. `ChromiumPage.leaveRoom` then gives the page the system
  bar's height as its safe area (`setDisplayCutoutSafeArea`, in dp), which a bar above that height takes back.
- The pages' view keeps its size under the keyboard, so the keyboard counts as Chrome's strip above the keyboard would
  (`overlayKeyboard`), and only while a page has the focus.
- Tabs are Chrome's, but the app's own model restores them: a restored page is a name and an address until it shows.
- Every live page has a process of its own, and nothing in Chrome's Java ends one before Android is short of memory: fifty
  tabs took 4.6 GB on a 6 GB tablet. `SleepingPages` keeps the pages shown last and puts the others to sleep through
  `PageBridge.sleep`, which is Chromium's own tab discard with its own rules for what must stay live. An open DevTools
  connection keeps a page live too.
- Chrome keeps the choice of a desktop site for a site. The browser keeps it for a tab (`desktop-site-per-tab.patch`).
- Chromium starts a download before the person answers, so a refused file may be complete by then: `ChromiumDownloads`
  deletes it. A closed window answers its open question with no, so no transfer keeps the private profile alive. What a
  killed app left behind, a private page's file included, goes when the engine next starts.
- A file asked for by address (`PageBridge.download`, the image menu) names its page as the referrer. The network service
  refuses a referrer that says more than its policy allows, so another site gets the origin alone; with the page's whole
  address every image from another host failed.
- `downloads.patch` also keeps Chrome's job that resumes a download from being scheduled: it shows Chrome's own
  notification and holds a service in the foreground. The engine resumes by itself when the network is back, while the
  browser's `DownloadService` keeps the process. `download-names.patch` takes out Chrome's questions about an
  unencrypted source and a full disk: the browser's own question names the first, and a transfer the disk stopped says so.
- Chromium holds a file it has a warning about until the person says yes: every APK once it has come, a file whose type can
  do harm, and one whose address is on a list of malware. Its dialog stood over the browser's own question, and after
  Cancel there the question below offered a transfer that was gone. `download-warning.patch` hands the warning to the
  browser instead (`DangerousDownloadDialogBridge.setQuestion`): the one question says it, for every APK too, and its yes
  goes to Chromium.
- A PDF is a "native page": `androidx.pdf` in place of a web page, over Chromium's surface. Chrome first saves the file into
  the cache, in a folder that only Chrome's own start-up makes; `pdf-in-tab.patch` makes it, and lets the browser close the
  viewer's search. Its address starts with `chrome-native://pdf`, and `ChromiumPage.address` turns that back into the file's.
- `androidx.pdf` needs a newer system PDF module, which Android 10 and 11 and some 12 to 14 lack. There `PdfViewer` stands
  in for it, through Chromium's own `PdfEntryPoint`: `PdfReader` draws the pages with Android's `PdfRenderer` in an isolated
  process, one for each file, and `PdfPagesView` scrolls and zooms them. It has no search and no selection of text.
- A PDF of a private tab opens in the tab as well: Chromium keeps the file in memory instead of the cache.
- A PDF ends where the bar begins and reports no color, so the browser reads one off its last lines and goes on with it
  under the bar and the status bar (`PageLook`).
- With a keyboard connected Chromium says how to leave the full screen with a key, and marks the key with bars that only the
  desktop draws; `fullscreen-hint-keys.patch` takes them out.
- `ChromiumNavigationHandler` says "external intent" only when another app has opened. Chromium then closes a tab in which
  the person has gone nowhere yet, or goes back a page. While the browser still asks, the answer is "async action", which
  leaves the page alone; a tab that stayed empty is closed by `ChromiumPageEngine.closeAbandoned` after the answer.
- A tap that leads through a page that only counts the click reaches the app's address without a gesture: a script or a
  `<meta>` refresh goes there. `LinkChain` remembers what began the way, as Chrome's `RedirectHandler` does.
- A link another app sends while Chromium starts was dropped, as the page it is for did not exist yet.
  `intent-at-start.patch` keeps it.
- An extension sees the tabs that have a page, and a tab gets its page when it first shows. With an extension on, the
  workspace hands the engine the others too, one by one, a few seconds after the launch; `ChromiumPage.wait` makes each a
  frozen tab from its saved history, which loads when it shows. Forty of them take about 14 MB.
- The tab groups API takes it that every tab is in one of the browser's windows. A private one is not for an extension that
  may not see it, and the browser crashed; `extension-private-tabs.patch` answers with no window.
- Manifest V2 extensions work as on the desktop: `manifest-v2-extensions.patch` is the desktop's patch
  ([chrome-engine.md](chrome-engine.md)) and also gives Android the schemas of `browserAction` and `pageAction`, which
  Chromium leaves out there. Without them the extension's process stopped at its start.
- Chromium keeps a page left through a link as it was, reader and translation included. `PageScripts` puts it back when
  the person returns, as the page's menu starts over.
- Chromium's own questions name the browser: `product-name.patch` has GRIT write OpenArc for Chromium in every language,
  except in whom the code is by.
- Before Android 13 the app's own language goes into Chromium's setting for it (`ChromiumLanguage`), which it reads first.
  Chromium ends the app when the language changes; `locale-change.patch` waits for the last window to close, so its own
  questions keep the old language until then. It also lets the first window open in another language than the one the
  process started with in the background.
- The app carries Chromium's texts only in the languages OpenArc is translated into: `app-languages.patch` leaves the
  other 33 out. The same patch keeps OpenArc's own English for Australia and Canada and Spanish for Mexico, which
  Chromium does not have and would drop. A new OpenArc language comes out of the patch's list.
- From Android 13 Chrome's activity makes every line of text over half as tall again (`elegantTextHeight`), which no build
  without Chromium shows. `ChromiumActivity.applyThemeOverlays` takes that back for the browser's own views.
- The release build strips resource names. Look Chrome's views up by class.
- `androidx.startup` is not in Chrome's manifest: nothing of the app may rely on it.
- Safe Browsing checks addresses on the device, as the desktop does and with the same key
  ([chrome-engine.md](chrome-engine.md#safe-browsing)): Chrome's Android build asks Google Play services instead, which
  answer only to Chrome. The lists take about 19 MB, come 1 to 5 minutes after the first launch and stay on disk. The
  server refuses them to Chromium's Android client name, `chromium-a`, so the patch keeps `chromium`. Chromium also sends
  Google the address and the checksum of every APK, for a verdict only Chrome gets (ours were refused: no valid key).
  The patch leaves that out; the addresses of downloads are checked on the device like any other.
- At the first launch, with no page open, the engine asks Google for the time and for component updates, and opens a
  connection to the default search engine. Requests for an AI search box, a browser sign-in and a protected media
  certificate, which Chrome also makes, are off in `desktop-android-defaults.patch`.
- Sites get the device's model and Android version when they ask, as in Chrome. With Hide Device Model on in Settings,
  `client-hints.patch` leaves out the model and names Android 10, as the user agent does; renderers that already run are told.
- The page of a certificate error names whom the certificate is for, who issued it and the server's address.
  `PageBridge.describeCertificate` takes them from the failed page and from the DNS answers Chromium still holds; it asks
  the network nothing, so a site behind a proxy is not looked up past it.
- A flick follows the curve of Android's own lists, up to the system's fastest flick, and Chromium adds the speed of
  flicks in a row up. With Smooth Scrolling on, `smooth-scrolling.patch` raises the friction until a flick goes half as
  far, and nothing adds up. From Android 16 on the Viz process turns touches into flicks, so each touch the browser hands
  over says which it is (`TouchTransferState`); the choice needs no restart. Chromium's builds for computers have another
  curve, `DesktopFlingCurveOnAndroid`, which `desktop-android-defaults.patch` leaves off.
- A service worker opens windows through Chrome's `ServiceTabLauncher`; `service-windows.patch` hands the address to
  `BrowserEngine.setSiteOpener`. The page made for it answers the worker's request (`ChromiumEngine.takeRequest`), or
  `clients.openWindow` would never end. One that no page takes within 30 seconds is refused.
- To see what the engine asks the network for, put `_ --log-net-log=/data/data/com.levochkaa.openarc/files/net.json` into
  `/data/local/tmp/chrome-command-line` on an emulator and start the app again. The log holds the Safe Browsing key.
  Metrics, crash reports and field trials are for Google's own Chrome builds and send nothing here.

## In the emulator

Start an Android 10 image with `-gpu host -feature -Vulkan`. Its Vulkan lacks the hardware buffer extension that devices
must have, and Chromium then draws no canvas or WebGL at all, which also empties icons that extensions draw.

## Updating Chromium

The watcher builds a new tag for Android with the desktop's ([chromium-updates.md](chromium-updates.md)). `prepare.py`,
`android_api.py` and the Kotlin adapter are what a new Chromium can break besides the patches: run `pull`, then
`./script/android.sh gradle :engine-chromium:compileReleaseKotlin`, then `app`.
