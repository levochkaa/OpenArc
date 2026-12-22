# The debug engine on WebView

`Android/engine-webview` implements `BrowserEngine` and `PageEngine` on the system's WebView, so the Android app's UI runs
without Chromium. Only debug builds of the Gradle app have it; the app people install runs on OpenArc's Chromium.

```kotlin
val engine = WebViewEngine(context, PageTexts(…), hasFakeExtensions = true)
```

`hasFakeExtensions` lists two made-up extensions (`FakeExtensions.kt`), one with a popup and options. Without it
`extensions` is null.

## Shared with the Chromium engine

`Android/engine/…/engine/page` has no WebView code. `PageTools` runs reader mode, translation, page text, icons and page
colors in any engine that can evaluate a script and pass on messages of `PageScripts.CHANNEL`. The scripts are the iOS
app's files in `Sources/BrowseriOS/Resources/Reader`, packed as assets of the `engine` module. An engine with its own theme
color, background color and audio state passes `reportsColors = false`.

## What it does differently from the contract

| Part | On WebView |
| --- | --- |
| Insets | The page starts below the top inset and between the side ones, since WebView cannot move a header pinned to its edge. It reaches behind the bottom bar: the bar's height is `env(safe-area-inset-bottom)` on pages with `viewport-fit=cover`, and the document gets that much padding at its end. A footer pinned to the bottom on other pages stays under the bar. |
| Inset range | `svh` and `lvh` are the same. Only the largest bottom inset is used, for the padding. |
| Page scripts | They run in the page's own world, so a page can see and call them. |
| Private pages | They share a WebView profile of their own, cleared when the last one closes. It is on the disk until then. A WebView without profiles (apksim's) gives them the cookies of the other pages. |
| Content blocking | The core's matcher decides, but WebView does not say what a request is for: the kind is guessed from its headers and address. Hiding rules apply to the main document only, right after it starts. Service workers are not blocked. |
| Adaptive Dark Mode | WebView's algorithmic darkening, on while the app's theme is dark. The page still reports the colors it has without it. |
| Desktop site | The user agent changes and the viewport becomes 1024 pixels wide after the page loads. Client hints still say mobile. |
| Popups | Only after a tap. |
| Dialogs, passwords | One at a time over the selected page. A hidden page, or one behind the browser's own screens, gets Cancel at once; a page may leave without its question. |
| Permissions | Camera, microphone, location, protected media and MIDI. WebView refuses notifications and never asks for the clipboard or sensors. |
| Errors | `message` is Chromium's name for the error, such as `net::ERR_CONNECTION_REFUSED`, not a translated text. |
| Pictures | Drawn by software, without video and some WebGL. |
| Audio | `isPlayingAudio` follows the main document's media elements, not Web Audio or frames. |
| Long press | Links and images. A long press on a video is the page's. |
| Downloads | HTTP and files a page makes (`blob:`, `data:`). They end with the app's process, and a form's POST is sent again as a GET. |
| Saved history | Bytes of a `Bundle`, good for the same device and system version. |
| Tabs from the engine | `onOpenInNewTab` and `onActivate` never come. |

`OVERSCROLL` is on: `onPull` tells how far the finger went, and `setPullOffset` moves the page.

## Checking it

`EngineCheckActivity` (debug sources) runs the engine through the contract on pages of a small server inside the app:

```sh
script/android.sh gradle :engine-webview:assembleDebugAndroidTest
script/android.sh sim Android/engine-webview/build/outputs/apk/androidTest/debug/engine-webview-debug-androidTest.apk \
  --instance oa-engine --fresh --headless --audio null \
  --activity com.levochkaa.openarc.engine.webview.check.EngineCheckActivity
script/android.sh sim logcat oa-engine -d | grep EngineCheck    # "ok …" or "FAILED …", then "finished, 0 failed"
script/android.sh sim ctl oa-engine quit
```

The test APK holds only this module, so the check needs no other part of the app. The second command runs until `quit`.

With `-- --es mode touch` it opens one page and logs scrolls, pulls and long presses, to drive with `sim input`.

WebView works in apksim: it brings Android WebView 145. It has no camera there and no WebView profiles, and those checks are
skipped. `sim ctl oa-engine night yes` reaches the app with the next window change, such as `sim ctl oa-engine rotate 90`.
