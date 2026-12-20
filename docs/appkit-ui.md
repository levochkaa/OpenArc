# AppKit in the Mac app

The Mac app has no AppKit interface: every window is the [GPUI shell](gpui-shell.md)'s. The AppKit interface's
code is gone (2026-12-20): its entry, application controller, root views, tab controller and browser model
(`BrowserChromeModel`), the sidebar, toolbar, command bar, Settings, Library, Peek, onboarding and the other
windows, and the Swift agent service, plugin service and importers they used. This page says what Swift and AppKit
code stays in `Sources/Browser`, and why. New interface work goes into the shell.

## What stays

- **The entry.** `main()` (`BrowserMain.mm`) loads the shell's library and starts it (`GPUIShell/BrowserGPUIShellMain.mm`);
  `SwiftBridge.mm` gives it the runtime configuration and the session's storage path.
- **What the shell finds by name.** The shell is built without Swift, so its macOS layer
  (`Desktop/openarc-native/shim`) looks these classes up at run time: the chat panel (`OpenArcChat`,
  `GPUIShell/BrowserGPUIChat.swift`, with `NativeUI/BrowserChatView.swift` and `Chat/`), updates (`OpenArcUpdates`,
  Sparkle through `BrowserUpdateController`), Touch ID or the Mac's password before Settings shows a saved password
  (`OpenArcAuthentication`), AppleScript, Shortcuts and Handoff (`OpenArcAutomation`, `BrowserScripting.swift`,
  `BrowserAppIntents.swift`), Apple Intelligence (`OpenArcIntelligence`, `Intelligence/`), the window's theme behind
  GPUI's view (`OpenArcWindowTheme`), the small window's system-wide key (`OpenArcGlobalHotKey`), the download
  location (`BrowserDownloadLocation`), battery saver (`BrowserShellBatterySaver`) and the screen share picker
  (`BrowserScreenSharePicker`).
- **What those use.** Preferences and shortcuts as the shell's Settings store them (`BrowserUserPreferences.swift`,
  `BrowserKeyboardShortcuts.swift`), the engine choice (`ChromeEngine/BrowserEngineChoice.swift`), strings
  (`BrowserStrings*.swift`), Space themes and the chrome's colors and sizes for the hosted views
  (`BrowserSpaceTheme.swift`, `Chrome/`), and the shared controls in `NativeUI`.
- **What iOS and the other targets compile.** The sync client and the session store (`BrowserRemoteSyncClient.swift`,
  `BrowserSyncCoreBridge.swift`, `BrowserSQLiteSessionStore.swift` and their models), content blocking, the web
  extension library, search engines and the strings; `project.yml` lists them per target.
- **What the engines' layers include.** `ChromeEngine/BrowserChromeEngine.h`,
  `LadybirdEngine/BrowserLadybirdEngine.h`, `BrowserPageHistory.h` and the scripts in `Sources/Shared`.

## Shared appearance and controls

A native view the shell hosts uses `BrowserChromeColors` for adaptive colors and `BrowserChromeLayout` for
dimensions, and the controls in `Sources/Browser/NativeUI`:

- `BrowserNativeSurface` and `BrowserChromeBackgroundNSView` provide fills, borders, clipping, and blur.
- `BrowserNativeChromeButton` provides press, hover, keyboard/accessibility, and tooltip behavior, with
  `BrowserNativeTooltipPresenter`'s delayed tooltips.
- `BrowserAlert` is the alert card of the hosted views; the shell's own alerts are in
  `Desktop/openarc-native/shim`.
- `BrowserFaviconNSView` uses the favicon cache. Raster resizing goes through `BrowserImageThumbnailer`.

## Verification

```sh
./build.sh build
./build.sh test
script/gpui_shell.sh test
```

`./build.sh test` runs the Swift tests of what stays; the interface's behaviour is checked in the shell's tests,
the smoke test ([smoke-test.md](smoke-test.md)) and the scenario ([gpui-parity.md](gpui-parity.md)).
