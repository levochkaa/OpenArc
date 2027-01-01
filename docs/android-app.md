# Android app

The Android app is OpenArc's phone and tablet browser on its own Chromium. It does what the iOS app does
([mobile-phone-shell.md](mobile-phone-shell.md)); [android-features.md](android-features.md) lists every feature and its state.
Android 10 (API 29) and up, arm64 only.

## Layout

| Path | What it is |
| --- | --- |
| `Android/core` | `openarc-core` for Android: `libopenarc_core_android.so` and its UniFFI Kotlin bindings (`uniffi.openarc_core`), written by `script/android.sh core`. |
| `Android/engine` | The engine's interface: `BrowserEngine` (the process) and `PageEngine` (one window's pages). No Chromium and no WebView here. |
| `Android/engine-webview` | A debug engine on the system's WebView, to check the UI without Chromium. Never in a release. |
| `Android/data` | The model: tabs, Spaces, sync, account, settings, downloads, AI services. No views. |
| `Android/device-ai` | Google's on-device models (Gemini Nano, translation) behind interfaces of `data`. |
| `Android/play-billing` | Google Play's purchases behind `data`'s `TipJar` ([Tips](#tips)). |
| `Android/ui` | The shell and every screen. |
| `Android/browser` | What every build of the app shares: the process, one window's session, the manifest. |
| `Android/app` | The WebView build of the app, for checking the UI. Debug only. |
| `Android/engine-chromium`, `Android/app-chromium` | The engine on OpenArc's Chromium and the app over it, once `script/chrome_engine.sh pull` has brought Chromium's API. |
| `Android/check` | What `script/mobile_ui.sh` reads and touches the debug app through ([mobile-ui-checks.md](mobile-ui-checks.md)). |
| `Android/gallery` | Screens on made-up data, without an engine. |
| `Chromium/engine/android` | Chromium's side of that engine, and the APK people install ([android-engine.md](android-engine.md)). |

`ui` and `data` never import `org.chromium` or `android.webkit`. Both builds of the app use the same sources.

## UI

The UI is Android Views built in Kotlin. There is no Compose, and no XML layout or view binding. XML is only what Android
reads itself: the manifest, themes, strings, vector icons, and the widget's `RemoteViews` layout.

- A screen is a class that builds its views in `init`, reads a model and listens to its `StateFlow`s while attached.
- `ui/kit` holds what screens share. Look there before writing a control:
  `Units` (dp, sp), `Spring` and `SpringValue` (iOS spring terms), `animate` and `Curves`, `PressFeedback`, `Haptics`,
  `Glass` (every translucent surface), `Sheet`, `ListScreen`, `Menus`, `Alerts`, `Icons`.
- Glass is blur, a tint and light from above on the edge. From Android 13 a floating pane also bends what is behind its
  rounded rim (`GlassLens`), over a weak blur that leaves shapes to bend; Android 12 has the blur alone, and older ones a
  small blurred picture.
- A blur that changes its strength along the height, under the floating bar and the clock, is one `GradedBlur`, not a
  `GlassView` for each strength. These are drawn with every frame of a page that scrolls, so what they cost the phone's
  graphics the page loses in frames. From Android 13 on one shader makes all of it out of a small picture.
- The bar and the panels are glass over the page (`WindowView.content`); menus and questions, over the page and those
  (`scene`). A menu out of a panel takes the panel's light or dark look (`isDark`), not the system's.
- iOS points are dp, one to one. Timings and curves are the iOS ones.
- Geometry comes from the window's size, insets and hinge. No check of a model, maker or "is tablet".
- Configuration changes do not recreate the activity: views take the new size in `onSizeChanged` and `onConfigurationChanged`.
- Every control has a 48 dp touch target, a content description and works right to left.
- Back closes the topmost thing first through `OnBackPressedDispatcher`, with predictive progress where it moves something.

## Strings

Code names strings as `R.string.oa_close_other_tabs`: the English text of a key in the iOS and Mac tables, in lower case with
underscores (`%@` reads `arg`), after `oa_`, which keeps them apart from Chrome's own strings in the same APK. `script/android_strings.py find TEXT` prints the name. The Gradle build writes the
resources for the languages of those tables. A text only Android needs goes to `Android/strings/android.json` with all
its translations, and `script/android_strings.py check` finds a missing one.

## Building and checking

```sh
script/android.sh core            # the Rust core alone; build and test do it when Core/ changed
script/android.sh build           # the debug app on WebView
script/android.sh test            # unit tests on the JVM
script/mobile_ui.sh launch android --build   # reads and touches the app: mobile-ui-checks.md
script/mobile_journeys.py android # the regression journeys
script/android.sh run oa-panel --profile foldable
script/android.sh sim screenshot oa-panel /tmp/panel.png
script/android.sh sim ctl oa-panel quit
```

On a Mac the core, the builds and the unit tests run on the Linux build host when it answers, each checkout in a tree of
its own there (`~/OpenArcBuilds`, removed after four days without use), and the APK, reports and test results come back.
The APK gets this Mac's debug signature here. `script/build_host.sh setup` puts Java, the SDK, the NDK and sccache on a
new host. `OPENARC_ANDROID_BUILD_HOST=local` builds on the Mac, where a build waits for a [slot](build-slots.md).
Tasks for a device always build on the Mac.

`core` replaces the library, its Kotlin bindings and the library unit tests load all at once, in `.build/rust-core/android`.
Each side carries a hash of the core's interface. Gradle's `:core:checkCore` fails a build where they differ, the one
`script/chrome_engine.sh app` takes the app's libraries from included, and so does the app when it loads the core.

`run` starts the app in Android CLI's `apksim`: one process, no window and no sound. It runs API 37 only, and says nothing
about older Android versions, Chromium, or a phone's own firmware.
It has no table of file types, so a finished download or the Downloads page with a file on it stops the app there.

`Android/profiles` has a profile for each kind of window (`--profile Android/profiles/fold-inner.json`), and
[android-matrix.md](android-matrix.md) says what was checked on which. `apksim` has no hinge and no camera: every gallery
screen takes `--es fold book|table` (`--ei foldAfter MS` folds it later) and `--es cutout top|left|right`. `--ei nodes MS`
logs what TalkBack reads, `--ez frames true` the frame times.

## Web apps

Page menu ▸ Display Options ▸ Add to Home Screen asks the page for its web app manifest (`PageEngine.webApp`, the core's
script and rules in `web_apps`). A site that wants a window of its own there, over HTTPS, becomes a `WebApp`; every other
page gets a shortcut that opens a tab.

- The shortcut's intent holds the whole app: name, start address, scope, display mode, colors. There is no list of apps.
  Only the icon is a file of its own (`WebAppIcons`), for the opening screen and the list of recent apps, and goes after
  the shortcut has.
- `WebAppActivity` is not exported: a pinned shortcut starts it in the browser's name, and no other app can open a window
  without an address bar. Android tells the apps' tasks apart by the address in the intent.
- The window runs in the browser's process and profile, so sign-ins, blocking and extensions are the browser's. Its pages
  (`WebAppPages`) are no tabs: they are in no list, archive or sync.
- Outside the app's scope `SiteBar` names the site. Close goes back through the page's history to the app.
- Links open in the browser through `MainActivity` when the page or the person asks for a tab.
- Pages see `display-mode` from `ChromiumActivity.pageDisplay`. The WebView build always says `browser`.
- The window gives its card in the list of recent apps the site's name and icon (`setTaskDescription`), and each launcher
  takes what it wants. Xiaomi's and POCO's (HyperOS 3) show both. The Pixel's shows the icon, but the name from the
  activity's label in the manifest; Samsung's (One UI, Galaxy S26 Ultra) takes both from there. So the manifest gives
  `WebAppActivity` a label, Web App, and an icon of its own, or the card would look like the browser's. The Pixel's was seen
  running, the others are read from their code. A site's name there needs an APK for each site, which Google's developer
  verification would refuse on most devices.
- Web push comes through Google Play services, also while OpenArc is not running; without them there is none. The page a
  site opens from its notification goes to its app when that is on the Home Screen and the address is in its scope, else to
  a tab (`SiteWindows`). The launcher's pinned shortcuts are the list of apps (`HomeScreen.app`).

## Links from other apps

Many apps open a link in a browser's window over themselves (a Custom Tab). They look for a browser with
`CustomTabsService`, and take another one where the default browser has none.

- `LinkTabsService` is that service. It answers that such windows exist and refuses the rest: nothing loads ahead, and an
  app learns nothing of the page.
- `LinkEntryActivity` takes every web link and shows nothing. An intent with a Custom Tabs session starts `LinkActivity`
  in the same task, so closing it leads back to the app; any other link goes to `MainActivity`, a tab. `MainActivity` cannot
  take both: its launch mode always opens a task of its own.
- The window (`LinkWindow`) has the page and a floating bar, whatever bar is chosen in Settings: Close, the site's name,
  and a menu with Open in Browser, Reload, Copy Link and Share Link. Scrolling shrinks the bar to a pill with the name.
- Its pages (`LinkPages`) are no tabs, as an installed app's are not; both windows share `PagesWindow` and `SitePages`.
  They use the browser's profile. A site that Settings opens privately goes to a private tab instead.
- A page opens the app that made the window without a question (`PageEngine.setClient`): a sign-in ends that way. The
  system names that app, not the intent's own extras. Every other app is still asked about.
- Passkeys do not work in it, as in the browser itself: Android gives them to the browsers on Google's list.
- Left out: the app's own colors, buttons and menu items, a window of part height, Auth Tab and Trusted Web Activity.

## Tips

Settings ▸ Support OpenArc sells one-time tips through Google Play. `PlayTipJar` asks for the products
`openarc.tip.small`, `medium`, `large` and `huge` (`Tip.Size`, the App Store's too) and consumes each purchase, so a tip can
be given again. It unlocks nothing.

- Google Play allows no other way to pay in its copies, and Play Billing works in no other copy. An APK from a file never
  asks: there the row opens the Ko-fi page (`Support.TIPS`), which takes monthly tips too. A copy from Google Play never
  leads to it and has no row until the store returns a product.
- The products are made in Play Console ▸ Monetize ▸ One-time products, with their prices; the page names them
  itself, in the language chosen for the app. That needs a merchant
  account, which Google does not open for every country that may publish apps; Georgia is one of those without.
- The gallery has made-up tips: `--es show tips` in its `SettingsActivity`. The largest one always fails.

## Signing

An APK handed out as a file is signed with `script/android_sign.sh --compress`: its native libraries are compressed
(213 MB instead of 370) and unpacked when the app is installed, so it takes about 120 MB more on the device. Google Play
compresses what it sends by itself, so for it the libraries stay as the build leaves them.

`script/android_sign.sh` signs `Android/app-chromium/build/OpenArc.apk` with the release key and writes
`OpenArc-release.apk` beside it; it checks the certificate and the 16 KB page alignment. Android updates an app only
from an APK signed with the same key, so everyone outside the build machine gets this file and the key never changes:

- `~/.config/openarc-release/openarc-android.p12` (PKCS #12, alias `openarc`, RSA 4096, valid until 2076) and its
  password in `openarc-android.password`, on the Mac and on the build host. Neither goes into the repository.
- The certificate's SHA-256 is in the script. An APK signed by the engine build alone has Chromium's test key: a device
  that has one must remove it before it takes the other.

## Bundle for Google Play

`script/android_bundle.py` makes the signed `Android/app-chromium/build/OpenArc.aab` from the finished APK: GN has no
target for a bundle of ours, and this way both carry the same code. It needs Java 21 and the SDK's `aapt2` and fetches
Google's bundletool once. The bundle is 176 MB; a device downloads about 158 MB, under the 200 from which
Google Play warns of a large download.
In the manifest the store becomes `play` and the permissions to install apps go ([Updates](#updates)).

To see what Google Play would install:

```sh
java -jar ~/Library/Caches/OpenArcBuild/bundletool/bundletool-all-*.jar build-apks --connected-device \
  --device-id=emulator-5554 --bundle=Android/app-chromium/build/OpenArc.aab --output=OpenArc.apks
java -jar ~/Library/Caches/OpenArcBuild/bundletool/bundletool-all-*.jar install-apks --device-id=emulator-5554 \
  --apks=OpenArc.apks
```

These carry the debug key; a device with a release copy must remove it first.

## Updates

A copy installed from a file asks the project's server every six hours at most whether a newer APK is out, as the apps
for Windows and Linux do (`data/updates/AppUpdates.kt`, `GET /v1/releases`). Check for Updates in Settings asks at once. A
message tells of the version once a day, and a row in Settings stays until it is installed. A release counts when its tag is
`v0.6.2-42` (version and version code) and it has `OpenArc-Android-0.6.2-42-arm64.apk`; a pre-release only with Update
Channel in Settings on Beta, which starts on Stable. Builds up to 49 take a pre-release while no newer stable one is out, and
build 43 asks GitHub itself and once a day, so releases there keep their form.

Nothing is downloaded before the person taps Update. Then `updates/UpdateInstall.kt` fetches the APK from the server, which
passes the request on to the CDN, into the app's own folder. Its progress shows above the bar, in Settings and in the
notification of downloads. It goes on after a broken connection, and after the process ended when the person says so.
Install hands the file to Android (`updates/SystemInstaller.kt`):

- The first time Android's page opens where the person allows OpenArc to install apps.
- Android 12 and up then mostly installs without a question; 10 and 11 ask each time.
- Android takes only an APK with the same key that is not older. It ends the app meanwhile and does not start it again, so
  the new version shows a notification that opens it.

Google Play updates its copies by itself and allows no other way, so there the app never asks. It takes a copy for Google
Play's when Google Play installed it, or when the manifest has `com.levochkaa.openarc.store` = `play` as meta-data.
`script/android_bundle.py` writes that and takes out the permissions to install apps. Without them the Downloads page
cannot open an APK either.

## Servers in a debug build

A debuggable build takes other servers from system properties, so a check sends nothing to the real ones:

```sh
adb shell setprop debug.openarc.releases http://127.0.0.1:8080   # releases: /v1/releases
adb shell setprop debug.openarc.reports http://127.0.0.1:8080    # reports of AI answers: /v1/issues
```

`adb reverse tcp:8080 tcp:8080` brings a server of the computer to the device. An empty value takes the property back.
Other builds ignore the properties (`data/system/Installer.kt`).
