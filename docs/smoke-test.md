# Engine smoke test

`script/smoke_test.sh` checks that a build's engines work under the app's interface, the [GPUI shell](gpui-shell.md). It starts a copy of the app, drives real pages through the agent CLI and the copy's windows through cua-driver, and fails on anything broken. Unit tests (`./build.sh test`) use fake tab drivers and never start an engine, so run this after every Chromium or Ladybird update, before a Beta release. It runs in the background: the copy never activates and its windows stay behind other apps, so the Mac stays usable.

    ./script/chrome_engine.sh pull && ./build.sh build
    script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app

By default, it runs the checks on the Chrome engine ([chrome-engine.md](chrome-engine.md)), starting the copy with `--openarc-engine=chrome` (`--engine chrome` is equivalent). This requires a build that includes `OpenArc Framework.framework` (fetched by `./script/chrome_engine.sh pull`). Every engine runs every check; see [One suite for every engine](#one-suite-for-every-engine) for what skips and why.

`--engine webkit` starts the copy with `--openarc-engine=webkit` ([webkit-engine.md](webkit-engine.md)), on a full build or one built with `OPENARC_STAGE_CHROMIUM=0`. chromium-engine then checks that no Chromium runs (no helper process from the bundle, and the Chrome engine is absent from the main process's text mappings (`lsof -d txt`)), and sandbox checks WebKit's own processes. engine-version expects Safari's user agent, and webkit-engine expects WebKit on both ports.

`--engine ladybird` starts the copy with `--openarc-engine=ladybird` ([ladybird-engine.md](ladybird-engine.md)) for a
build that carries `OpenArc Ladybird.framework`. chromium-engine then checks that pages run in WebContent helpers
from that framework, that no Chromium renderer runs and that the main process loaded no framework but Ladybird's;
sandbox checks that Ladybird's page, image, request, media, audio, video, WebRTC and drawing helpers run in the macOS sandbox.
engine-version expects Ladybird's user agent, and webkit-engine expects WebKit for the site routed there and Ladybird
for the other.

    ./script/ladybird_engine.sh all && ./build.sh build
    script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app --engine ladybird

`--arch x86_64` starts a universal build's Intel slice (`open --arch x86_64`), under Rosetta on Apple silicon, so the
checks run against the x86_64 app, engines and GPUI shell ([releasing.md](releasing.md#architectures)); the
architecture check confirms that every process of the copy runs as x86_64. A Release build is universal; a Debug build
uses this Mac's architecture.

    CONFIGURATION=Release ./build.sh build
    script/smoke_test.sh .build/xcode/Build/Products/Release/OpenArc.app --arch x86_64

When set, the smoke test passes `OPENARC_SYSTEM_VERSION=13.0` to its isolated copy with `open --env`. On a newer Mac, this tests the app's feature checks for macOS 13. The copy still uses the installed operating system and frameworks.

`--only CHECK` (repeatable) runs just that check, for example `--only find-in-page`.

It prints a report and a JSON summary, and writes `report.json`, `app.log`, `notification-log.txt` and screenshots to the report folder (`--out DIR`, by default a new folder in `$TMPDIR`). Exit status: 0 when no check failed, 1 when one did, 2 when the copy did not start. A check is PASS, WARN (works, with a note on what it could not prove), FAIL or SKIP (with the reason). `--help` lists the options.

Needs: an Apple Development signing identity, `cua-driver` with Accessibility and Screen Recording (without it, `--no-gui` runs the rest), and the network for translation.

## The copy

The script copies the app to `~/Library/Caches/OpenArcSmokeTest/OpenArcSmoke.app` and gives it the bundle id `com.levochkaa.OpenArc.smoketest` and the name "OpenArc Smoke", helpers included, so it has defaults, macOS permissions and notification settings of its own, and any prompt it causes names it. It removes `embedded.provisionprofile`, re-signs the helpers (the Chrome engine's inside its framework too, then the framework) and the app with only `get-task-allow`, and presets onboarding as done, agent access on with agents let in without asking, update checks off, and `ApplePersistenceIgnoreState` so AppKit restores no windows. Without it, if a copy crashes while reopening windows, macOS holds the next launch on its modal "unexpectedly quit while reopening windows" alert, blocking the main run loop and failing the window and extension checks.

It starts the copy through LaunchServices with `open -g` and `--no-activate`, `--parity-background`, `--runtime-suffix=smoke-<random>`, `--agent-socket=/tmp/oa-smoke-<random>.sock`, `--use-mock-keychain` (no keychain prompts) and `--load-extension` with the test extension. A copy started from a shell becomes the frontmost app even though it never activates itself; `open -g` keeps it in the background. Its windows, menus and panels open on a virtual display that lasts as long as the copy (`script/own_display.py`, the scenario's helper, [gpui-parity.md](gpui-parity.md)): in the background alone they would still lie over the windows of whoever works on the Mac. One check with such a display runs at a time, and the next waits for it. `open` hands its environment on, so the script takes out `OPENARC_SYNC_BASE_URL` (the copy does not sync) and the `*_proxy` variables: Ladybird takes a proxy from the environment for the person's and keeps WebRTC off the network. Afterwards the script kills it with SIGKILL (SIGTERM shows the quit alert) and deletes the app copy, `CEF-<suffix>` (Chromium's data folder), `Session-<suffix>`, `Chat-<suffix>` (its sign-in included) and the defaults domain.

WebKit stores data under `~/Library/WebKit/<bundle ID>` independently of the runtime suffix.
After stopping a test copy, the smoke and desktop comparison scripts remove its WebKit store.
`--keep` skips cleanup. Later runs also check for abandoned test stores older than seven days.
Run `python3 script/cleanup_test_webkit.py` to preview those candidates or add `--apply` to remove them.
The script requires a known test ID and skips running apps, open stores, symlinks and files owned by other users.

Chromium normally clones the app bundle so a running browser survives an in-place update. OpenArc disables
`MacAppCodeSignClone` for copies with a different bundle ID. The smoke script passes the switch for older builds
and removes the smoke identity's leftover clones after the app and its helpers exit.

Only one run can execute at a time because every run shares the same copy path, bundle ID, and defaults domain. Each run first takes an exclusive lock on `~/Library/Caches/OpenArcSmokeTest/run.lock` and waits while a run from another checkout holds it (`--wait MINUTES`, 30 by default; exits with status 2 on timeout). The lock file records the holder's checkout, app, and engine, and the system releases the lock when that process exits, even on `SIGKILL`. A copy left by `--keep` is not covered; the next run kills it.

`--parity-background` (`BrowserMain.mm`, [gpui-parity.md](gpui-parity.md)) makes activating the app do nothing for the whole process and gives the copy a clipboard of its own: the shell brings its Settings window, sheets and some panels forward by itself, and a sheet on a copy in front held `openarc click` for a minute. The copy's log names what was stopped (`parity-background:` lines in `app.log`). A copy that never becomes the active app has no enabled menu items, so the checks run what a menu item runs through the agent CLI (`openarc command findInPage`) or the shell's control file (`OPENARC_SHELL_CONTROL`, `ui/window/control.rs`: `action openarc::CastPage`, `open-extension <id>`).

`--no-activate` is a launch argument for automated checks: OpenArc then never activates itself and opens its windows behind other apps' windows. Its windows still count as shown (`BrowserMainWindow.occlusionState`), since the check stands in for a person looking at them: on every engine pages draw, take clicks and run what waits for a page in view, such as device enumeration on Ladybird. A copy started with `--agent-socket` leaves `~/.local/bin/openarc` alone.

## One suite for every engine

Every check runs on every engine and tests the feature as a person meets it, through the agent CLI and the copy's
windows, so it needs no engine of its own. The agent CLI drives WebKit and Ladybird pages as it drives Chromium's
([agent-access.md](agent-access.md)), so the checks that click a page run there too.

`ENGINE_GAPS` in `smoke_test.py` lists, per engine, the features it lacks, each with the reason. A check names
the features it needs (`self.check(name, function, needs=(...))`), and skips on an engine that lacks one; a part of
a check asks `self.lacks(feature)` and leaves that part out, saying so in the evidence (the History database on
WebKit and Ladybird, `getDisplayMedia` on Ladybird). A new check needs no entry: it runs everywhere unless it tests
something an engine lacks, and then that feature goes into `ENGINE_GAPS` for that engine. Checks of how an engine
is built (chromium-engine, sandbox, engine-version, webkit-engine) expect what each engine should be.

| Engine | Lacks |
| --- | --- |
| chrome | nothing |
| webkit | Chromium extensions, Chromium's History database, OpenArc's screen share picker, site notifications (WKWebView answers `denied` without a private call), translation, the built-in blocker, Cast |
| ladybird | Chromium extensions, Chromium's History database, WebAuthn, `getDisplayMedia`, translation, the built-in blocker, Cast |

`userscripts`, `theme` and `plugins` check the config folder's features ([plugins.md](plugins.md)) in the copy's own
config folder, `~/.config/openarc-<suffix>`, which the run deletes. `userscripts` also installs a TypeScript fixture
when esbuild is found (`OPENARC_ESBUILD` or `PATH`).

## Checks

| Check | How |
| --- | --- |
| architecture | Every process running from the copy runs as `--arch` asks (this Mac's by default): x86_64 when the kernel marks it translated by Rosetta (`P_TRANSLATED`), else the host's. |
| chromium-engine | The copy's renderer processes run from the helpers inside `OpenArc Framework.framework`. |
| sandbox | `sandbox_check()` returns 1 for every renderer, GPU and utility process of the copy, and none has `--no-sandbox`: a page that breaks the engine stays inside the macOS sandbox. Chromium starts `VideoCaptureService` without a sandbox on macOS, so it is left out. On WebKit, every `com.apple.WebKit.*` process macOS counts as the copy's (`responsibility_get_pid_responsible_for_pid`); on Ladybird, its helpers. |
| no-notification-request-at-launch | `Notification.permission` is `default` (WKWebView may answer `denied` without asking) and `permissions.query` is `prompt` on a page; the system log, streamed from before launch, has no `Requesting authorization` from the copy and no `Sending request for permission` from `usernoted` for its bundle ids; no NotificationCenter banner names "OpenArc Smoke" in the first 10 s. |
| engine-version | `navigator.userAgent` and `userAgentData` report the Chromium major version pinned in `Chromium/VERSION` (or, if that file is absent, the version named by the bundled engine framework). |
| page-load-js-navigation | A fixture page runs its script; `navigate`, `back` and `forward` land on the right titles. |
| webassembly | A page compiles a WebAssembly module and runs it, and no process of the copy wrote a crash report meanwhile. |
| agent-sessions | Acts on a background tab, masks fixture secrets, checks the visible tab and hands back a result. Chrome also runs two sessions concurrently and checks delayed popups, opener and referrer policies, and a POST into a new tab. |
| agent-actions | On `fixtures/agent.html`, `openarc snapshot -i` gives refs for a field, two buttons and a checkbox; `fill`, `type`, `press Enter`, `click` by ref and by selector act on them, one 3000 px down, and the page records each event as trusted. The field sits in a `display: contents` element, and `mouse scroll` moves a page whose `body` carries the overflow. |
| page-accessibility | On `fixtures/agent.html` in the shown window, the window's accessibility tree, read through cua-driver, holds the page's heading, button and link. The check asks the app for its role first, as VoiceOver does: Chrome builds a page's tree only after that. |
| proprietary-codecs | `canPlayType` is `probably` for H.264 (`avc1.42E01E`) and AAC (`mp4a.40.2`); `fixtures/h264-aac.mp4` (2 s, 96x64, made with ffmpeg's `testsrc` and `sine` sources) plays and `currentTime` advances. |
| extension-sees-tabs | The test extension's service worker answers `chrome.tabs.query({})`; the count matches `openarc tabs`, including a tab that was never shown. |
| passkeys | `isUserVerifyingPlatformAuthenticatorAvailable()` and `getClientCapabilities()` resolve. False is a WARN: the copy has no webauthn keychain group. |
| media-devices | `navigator.mediaDevices` exists, `getUserMedia` and `getDisplayMedia` are functions, `enumerateDevices` resolves. |
| history | `openarc history` lists the visited fixture pages on every engine. On the Chrome engine, they also appear in the profile's `History` database, which the history page reads. |
| history-title | Open a unique URL once. After each of two script changes to the page title, the CLI must return the new title and one visit. This checks the live view of history. |
| adaptive-dark-mode | With the Mac in Dark appearance, `openarc command toggleSiteDarkMode` turns `dark-mode.html` dark: in `openarc screenshot` the #f5f5f5 panel goes dark while the #202124 header keeps its colour; `dark-mode-light-only.html` (`color-scheme` `light only`) stays light; the command again turns the site off and the panel is light. Skips in Light appearance. Every engine answers it, each in its own way ([page-tools.md](page-tools.md)). |
| built-in-blocker | `fixtures/blocking.html`, opened at `blocker.localhost` (EasyList hides nothing generic on 127.0.0.1 and localhost), loads `pagead/conversion.js`, which EasyList's `/pagead/conversion.js\|$script` stops on any site, and its twin `pagead/control.js`: the first fails, the second loads, and `#ad_banner` (EasyList's `###ad_banner`) is hidden. WebKit and Ladybird have no built-in blocker. |
| webkit-engine | The copy's `browser.settings.siteEngines` sends a second fixture port to WebKit. The fixture writes the engine it sees into its title, which `openarc tabs` lists: `Engine webkit 42` there, `Engine chromium 42` on the other port. |
| find-in-page | `fixtures/find.html` holds two matches 4000 px apart. In the background, the test runs `openarc command findInPage` (Command-F as a fallback; the shell enables Edit > Find > Find… only in its active window), types the query, and presses Return: typing brings the first match into view and the bar reads 1/2, Return brings the second and 2/2, and Escape closes the bar. WebKit counts matches through its private `_findString:options:maxCount:`. |
| print-preview | `window.print()` opens Chromium's "Print" window, or macOS's print panel on WebKit and Ladybird, over the browser window; Escape, sent in the background, closes it and the page still runs scripts. Chrome anchors the preview to its hidden window, which the engine's layer puts over OpenArc's window as soon as a page shows there (`activateInChrome`, `Chromium/engine/openarc/chrome_page.mm`), so it opens over a copy that never becomes the active app too. A preview that does not appear holds its page: the check says whether the hidden window is over the browser window, and the checks after it open a page of their own. |
| cast-dialog | View ▸ Cast's action, sent through the shell's control file on `fixtures/media.html`, opens the engine's Cast dialog as a new window over the page (not over the page's hidden window), without bringing the copy forward; its accessibility tree names Cast; Escape or closing the tab closes it. Any window another process shows meanwhile (the Local Network prompt) is listed. Not on WebKit or Ladybird. |
| screen-share-picker | `getDisplayMedia` from a click opens OpenArc's picker sheet. With Screen Recording allowed for the copy it shares the first source and checks the track, then stops it; otherwise it presses Cancel and expects `NotAllowedError`. |
| extension-popup | Ask the fixture worker to call `chrome.action.openPopup()` and require it to reject the inactive window. Then invoke the extension through the shell control file (`open-extension`). Its popup must see exactly the selected URL and title, and the fixture must fit without scrolling. Send Escape to that window and require the shell to acknowledge the key, close the popup and retain the owner. Reopen without refocusing the page and require a fresh report. This checks the action and dismissal in the background. The toolbar button and foreground key routing need separate checks. |
| extension-side-panel | Verify that a popup closing itself also dismisses its window. Switch the fixture action to a service worker that sets a panel URL for the active tab and opens it without a manifest default. Switch toolbar styles with the panel open. Check that only the OpenArc toolbar lifts the header off the panel background. Require the page to report back to that tab and close it through the side panel API. Repeat the action. |
| extension-dialogs | The test extension's own page asks for a permission twice and for its removal once. Each time Chrome's dialog comes up as a new window over the page, names its buttons in its accessibility tree and answers: Deny, Allow, then Cancel for the removal. |
| device-pickers | A page in a tab that was not opened last asks for a USB, a serial and an HID device, and for a Bluetooth one when macOS already has a decision on the copy's Bluetooth. Each time Chrome's picker comes up in the middle of the page and its Cancel answers the page. |
| notification-after-site-permission | A click calls `Notification.requestPermission()`; the script presses Allow on OpenArc's prompt. The copy must turn to macOS only after that. The page gets `granted` whatever macOS answers, and the notification fires `onshow`; whether macOS shows it depends on the copy's notification settings and Focus. |
| userscripts | `openarc scripts install` of `fixtures/userscript/smoke.user.js` into the copy's config folder; it runs on `two.html` only (not its `@exclude-match` or `index.html`), `scripts test` prints its log, a bundled TypeScript fixture runs when esbuild is found, an edit to the installed file reaches the next page and `uninstall` removes it. |
| theme | A theme file in the copy's config folder, picked with `openarc themes use`: rows 48 pt, another font and row colours, Back gone from the sidebar (read through accessibility); an edit applies live; `use default` brings 36 pt rows back. Screenshots before, applied and after. |
| plugins | `fixtures/plugins/example` in the copy's config folder; `openarc plugins enable` shows the consent panel, whose Turn On is pressed through accessibility; then its command answers with its setting and a stored count, its view opens in a panel with a row for each tab, two tabs of one title included, its toolbar button shows in the site toolbar, the command bar lists it, `tabs.open`, tab and navigation events, a Keychain secret, `net.fetch` (and its refusal), group and move work, `link.opening` redirects one link `open -b` sends from outside and drops another, its tab.opening hook stops a tab, its theme applies, and disable removes it all. Its tab menu item and its Settings field are pressed and typed with `openarc ui` ([agent-access.md](agent-access.md#openarcs-own-interface)), so neither brings the copy forward. It runs after the other window checks: once a button in the copy was pressed, a print preview brings the copy forward. |
| translate-in-place | `openarc command translatePage` on a German page changes the text at the same address; the command again brings the original back. |
| background-launch | `lsappinfo front` never names the copy during the run; a failure names the checks that ran while it was in front. |
| stability | The main process is alive at the end, and no crash report newer than the launch names the copy's bundle, a helper's included. |

## Set up once per Mac

These depend on decisions macOS keeps for `com.levochkaa.OpenArc.smoketest`, which stay across runs.

- **Screen Recording.** The picker asks ScreenCaptureKit for screens and windows, and macOS prompts while the copy has no decision. The script reads the TCC databases (this needs Full Disk Access for the terminal; otherwise the state is `unknown`) and skips the check until someone decides. To decide: run once with `--allow-system-prompts` and answer the prompt. Allowed: the picker lists screens and windows and the check shares one. Denied: the check covers the sheet and Cancel only.
- **Notifications.** Turn on notifications for "OpenArc Smoke" in System Settings > Notifications to check delivery; while they are off, OpenArc shows its hint about System Settings after Allow, and macOS shows no banner. System Settings lists the copy only while it exists, so run with `--keep` to change its toggle.
- **Launch requests.** The engine asks macOS for notification permission only while macOS has no decision for the app, so once the copy has one, a clean launch proves nothing and no-notification-request-at-launch is a WARN. `--fresh-identity` gives the copy a new bundle id for one run and makes the check conclusive; macOS then keeps a notification entry for that id, and screen-share-picker skips.

## What a person still does

- Answer macOS's own prompts. The notification prompt banner on macOS 26 shows Allow only while the pointer hovers it and gives accessibility no button for it, so the script reads it and leaves it; TCC prompts (Screen Recording) are the person's by rule.
- See passkeys sign in with Touch ID: that needs a build signed with the webauthn keychain group (a Developer ID release), which a re-signed copy is not.

