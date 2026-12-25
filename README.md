# OpenArc

OpenArc is an open-source browser for macOS, with apps for iPhone, iPad and Android. Its interface is the GPUI shell, written in Rust, over OpenArc's Chrome engine, a build of Chromium. The layout centers on a workspace: a sidebar of Spaces, pinned tabs, and folders, plus a command bar and split view. Accounts are optional. With an account, Spaces, tabs, and Boosts sync across Macs, iPhones, and iPads; without one, all data stays on your device. Settings ▸ General ▸ Engine can also run pages on WebKit or Ladybird.

[Lev Poznyakov](https://github.com/levochkaa) created OpenArc. Releases are on the [releases page](https://github.com/levochkaa/OpenArc/releases), and the app updates itself. The iPhone and iPad app is on the [App Store](https://apps.apple.com/app/openarc/id6832347016), and its betas are on [TestFlight](https://testflight.apple.com/join/cDCTGXg8).

<p align="center">
  <img src="Website/public/videos/hero.webp" width="880" alt="Three OpenArc windows, one for each Space: Travel in orange, Work in blue and Reading in green">
</p>

## On the Mac

<table>
  <tr>
    <td width="50%"><img src="docs/media/sidebar.webp" alt="⌘S hides the sidebar so the page fills the OpenArc window, then brings it back"><br><b>Sidebar.</b> Tabs live in a sidebar that hides when you want the whole window for the page.</td>
    <td width="50%"><img src="docs/media/spaces.webp" alt="A swipe moves from the orange Travel Space to blue Work, then to green Reading, each with its own tabs"><br><b>Spaces.</b> Work, study and everything else in one window, each with its own pins, color and profile.</td>
  </tr>
  <tr>
    <td><img src="docs/media/command.webp" alt="⌘T opens the command bar, three letters find a tab in another Space, and Return switches to it"><br><b>Command bar.</b> ⌘T searches tabs in every Space, history, bookmarks and commands as you type.</td>
    <td><img src="docs/media/split.webp" alt="A page about Belém Tower flies in beside a Lisbon travel guide and docks as a Split View"><br><b>Split View.</b> Put up to four pages side by side or stacked in one window.</td>
  </tr>
  <tr>
    <td><img src="docs/media/peek.webp" alt="A Shift-click on Cascais in a Lisbon travel guide opens its page in a card, which scrolls and closes again"><br><b>Peek.</b> Shift-click a link to open it in a card. Escape closes it, ⌘O keeps it as a tab.</td>
    <td><img src="docs/media/boost.webp" alt="The Boost panel gives a Wikipedia article a new font, drags its color from sand through pink to blue, turns it dark, then resets it"><br><b>Boosts.</b> Change a site's colors and fonts, and it stays that way next time.</td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/media/pip.webp" width="100%" alt="Switching to another tab lifts a playing video of an aurora out of the window, and switching back puts it in its page"><br><b>Picture in Picture.</b> Leave a playing video and it pops out. Go back to put it in place.</td>
  </tr>
</table>

With [Raycast Script Commands](script/raycast/README.md), you can open a URL, switch to a tab by title or address, and show the selected tab’s URL.

## On iPhone, iPhone Duo and iPad

<p align="center">
  <img src="docs/media/iphone-spaces.jpg" width="24%" alt="Pinned sites and open tabs in a Travel Space on iPhone">
  <img src="docs/media/iphone-tabs.jpg" width="24%" alt="Swiping through open tabs as cards">
  <img src="docs/media/iphone-search.jpg" width="24%" alt="A web search with an option to ask Google AI Mode">
  <img src="docs/media/iphone-blocking.jpg" width="24%" alt="Per-site settings that block ads, trackers and cookie banners">
</p>
<p align="center">
  <img src="docs/media/ipad-spaces.jpg" width="47%" alt="A Travel Space with pinned sites and open tabs on iPad">
  <img src="docs/media/duo-tabs.jpg" width="50%" alt="Open tabs in a grid on an unfolded iPhone Duo">
</p>

Tabs open as cards on iPhone and in a grid on iPad and iPhone Duo. Pinch in on the cards to see the grid, or spread two fingers to switch back. OpenArc remembers your choice.

Choose a search engine and an AI assistant separately. Turn on Ask AI First to send your query to the assistant when you press Return. Tap the search engine row for a web search instead.

## On Android

<p align="center">
  <img src="docs/media/android-spaces.jpg" width="24%" alt="Pinned sites, a folder and open tabs in a Travel Space on an Android phone">
  <img src="docs/media/android-tabs.jpg" width="24%" alt="Swiping through open tabs as cards on an Android phone">
  <img src="docs/media/android-blocking.jpg" width="24%" alt="Per-site settings that block ads, trackers, cookie banners and pop-ups">
  <img src="docs/media/android-extensions.jpg" width="24%" alt="An extension showing the outline of a page in a sheet over it">
</p>
<p align="center">
  <img src="docs/media/android-tablet.jpg" width="48%" alt="A Travel Space open over a page on an Android tablet">
  <img src="docs/media/android-foldable.jpg" width="48%" alt="Open tabs in a grid on an unfolded Android phone">
</p>

The Android app is for phones and tablets with a 64-bit ARM processor and Android 10 or later. Its APK is `OpenArc-Android-…-arm64.apk` on the [releases page](https://github.com/levochkaa/OpenArc/releases). Pages open in OpenArc's own Chromium with extensions, and tabs, Spaces and folders sync with your computers.

Every APK of package `com.levochkaa.openarc` is signed with one certificate. `apksigner verify --print-certs` shows its SHA-256:

```text
F2:EC:4F:05:47:21:AA:79:D1:AF:4F:10:40:86:2E:F9:DA:4D:E0:1F:70:7D:07:C7:80:31:11:F9:20:50:D6:F0
```

## Repository

| Path | Contents |
| --- | --- |
| `Desktop` | The desktop interface, the GPUI shell: Rust, with the macOS, Windows and Linux layers under it ([docs/gpui-shell.md](docs/gpui-shell.md)) |
| `Core` | The Rust core every platform shares: address parsing, sync rules, the session store ([docs/rust-core.md](docs/rust-core.md)) |
| `Sources/Browser` | What the Mac app keeps in Swift and Objective-C++: the entry that loads the shell, and the system services and native views the shell calls ([docs/appkit-ui.md](docs/appkit-ui.md)) |
| `Sources/Shared` | Page scripts and protected media code the app shares with the Chrome engine's renderer |
| `Sources/BrowseriOS` | iPhone and iPad app, on the App Store |
| `Android` | Android app: Kotlin and plain Android views over the core and OpenArc's Chromium ([docs/android-app.md](docs/android-app.md)) |
| `Chromium` | The Chrome engine: OpenArc's layer, patches and overrides for a plain Chromium checkout, and its version (`VERSION`) |
| `Backend` | Rust server for accounts, sync, and shared links at `api.openarcbrowser.app` ([README](Backend/README.md)) |
| `Website` | The openarcbrowser.app site: landing page, privacy policy, terms, and support |
| `docs` | Design notes for individual features |

## Building

The Mac app runs on macOS 13 and later; Ladybird needs macOS 14.4 and Max's Apple Intelligence macOS 26 ([docs/releasing.md](docs/releasing.md#editions)). To build it you need an Apple Silicon Mac with macOS 26, Xcode 27.2 at `/Applications/Xcode-27.2.0.app` for the apps, Xcode 26.6 at `/Applications/Xcode-26.6.0.app` for the Chrome engine's macOS SDK, and [XcodeGen](https://github.com/yonaskolb/XcodeGen) and [SwiftFormat](https://github.com/nicklockwood/SwiftFormat) (`brew install xcodegen swiftformat`).

The Mac app needs OpenArc's Chrome engine, Chrome's own framework built from Chromium with OpenArc's layer. It builds on a Linux x64 build host, from a plain Chromium checkout of about 70 GB; the first build takes a few hours. It uses the macOS 26.5 SDK from Xcode 26.6, which its Chromium expects. [docs/chromium-build.md](docs/chromium-build.md) covers the host; from the Mac:

```bash
./script/chrome_engine.sh xcode           # the macOS SDK to the host, once
WAIT=1 ./script/chrome_engine.sh fetch    # Chromium at the tag in Chromium/VERSION
WAIT=1 ./script/chrome_engine.sh all      # prepare, build, package
./script/chrome_engine.sh pull            # the framework into ThirdParty/chrome-engine/export
```

Then:

```bash
./build.sh build       # build the Mac app
./build.sh test        # run its tests
./build.sh run         # build and launch it
./build.sh ios-build   # build the iOS app for the simulator
```

`build.sh` signs with the project's Apple team by default. Without access to that team, sign with your own or turn signing off:

```bash
DEVELOPMENT_TEAM=YOURTEAMID ./build.sh build
./build.sh build --no-code-signing
./build.sh test --no-code-signing
```

`./build.sh --help` lists every action.

Accounts and sync use `https://api.openarcbrowser.app`. Set `OPENARC_SYNC_BASE_URL` in the environment to use another server, such as a local instance from `Backend/README.md`. `BrowserHostedService.isEnabled` in `Sources/Browser/BrowserSyncPlatformConfiguration.swift` disables accounts, sync, and the Beta update channel for a local-only build.

[docs/releasing.md](docs/releasing.md) covers signing, notarization and updates. [docs/ios-testflight.md](docs/ios-testflight.md) covers iOS builds for TestFlight.

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers setup, conventions and pull requests. [SECURITY.md](SECURITY.md) covers reporting vulnerabilities.

## License

OpenArc is released under the [MIT License](LICENSE). You may use, change and sell it, in open or closed-source products, as long as copies keep the license with its copyright line naming the project's creator.

OpenArc is an independent project. It is not affiliated with, endorsed by or sponsored by The Browser Company of New York, Inc. Arc is a trademark of its owner.
