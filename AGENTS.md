## Code Preferences

- Target `Swift 6` using the Xcode 27.2 Swift 6.4 toolchain for Swift code and project settings unless a dependency or platform constraint in this repo explicitly requires otherwise.
- Write the desktop UI (macOS, Windows, Linux) in the GPUI shell, `Desktop/openarc-shell`, in Rust: it is the Mac app's only interface (`docs/gpui-shell.md`). Run `script/quick_tests.py --changed` after changing it (`docs/quick-tests.md`). Write iOS/iPadOS UI in `UIKit`, using Swift.
- The Mac app has no AppKit interface; `docs/appkit-ui.md` says what AppKit and Swift code stays in it and why. Use `AppKit` and Swift only for a native view or system service the shell hosts or calls on the Mac (`Desktop/openarc-native`, `Sources/Browser/GPUIShell`), and reuse `BrowserChromeColors`, `BrowserChromeLayout` and the shared controls in `NativeUI` there.
- A user-visible feature, setting or fix made on iOS or Android goes to the other one in the same task, where the system allows it, also when the request or issue names one platform. When it cannot, say why in the report.
- For branded surfaces (the first-run welcome, the About window, the website), read `DESIGN.md` for direction, then the `antislop` skills as the filter, and finish with the antislop Delivery Gate.
- Use `Objective-C` / `Objective-C++` only where interaction with the browser engine (Chromium, WebKit, Ladybird) or low-level platform APIs requires it.
- Put logic every platform needs and that touches no UI or system service (address parsing, sync rules, the session model) in the Rust core, `Core/openarc-core`, and call it from the shell, and from Swift through its UniFFI bindings; see `docs/rust-core.md`.
- Userscripts, interface themes and plugins live in the config folder; their rules are in the core and `docs/plugins.md` describes all three.
- When resizing or thumbnailing raster images, use `BrowserImageThumbnailer` instead of ad hoc `NSImage.draw`/`NSImage(data:)` resizing. Prefer its ImageIO/`CGImageSource` data or URL thumbnail path for encoded images.
- Always write tests with the new `Testing` framework, not `XCTest`, and migrate existing tests when modifying them.

## Build Verification

- While working, run only the checks of what the change touches: the unit tests of the changed module and the named scenario steps of the changed surface. The full scenario runs once, just before the task is finished, not after every edit.
- The Mac on the Chrome engine comes first: a task is finished when it works there. Windows and Linux checks follow when the change can affect them, and do not hold back a task that is about the Mac. The WebKit engine is checked when its own code changes.
- Ladybird scenario runs belong to a Ladybird update (`engine-update` skill) or a change in `Ladybird/`; no other task runs them.
- `script/quick_tests.py --changed` runs the unit tests and the in-memory journeys of what changed on the Mac, Linux and Windows at once, in about a minute, without a screen. Run it before each commit that touches code; add a journey or a unit test with every fix.
- `./build.sh` is the one command for every build: `./build.sh parts` lists the parts beside the Mac and iOS apps, and `./build.sh --on wsl …` builds on the Linux build host all that can build there ([docs/build-slots.md](docs/build-slots.md)). Use `--on wsl` when this Mac is busy.
- Builds, test suites and simulators take turns on this Mac: the scripts wait for a slot by themselves and say so. Never kill or go around a wait, run long commands in the background, put `script/build_slot.py --` before a heavy command no script runs, and stop your simulators as soon as a check is done.
- Keep a separate Codex action named `Build` that runs `./build.sh build`.
- Keep a separate Codex action named `Test` that runs `./build.sh test`.
- For desktop compatibility checks, keep each build's reports and update the [scenario matrix](docs/desktop-compatibility.md). Separate native, emulated and build-only results. Record skips and their reasons.
- Use Xcode 27.2 for build and test verification. The repo scripts export `DEVELOPER_DIR=/Applications/Xcode-27.2.0.app/Contents/Developer` by default. The Chrome engine builds against the macOS 26.5 SDK of Xcode 26.6, which its Chromium expects.
- Before running the `Build` action, run SwiftFormat on every `.swift` file changed in the current task, using the repository `.swiftformat` configuration.
- Build the Chrome engine (Chromium with `Chromium/engine` and `Chromium/chromium_src`, the only Chromium engine on the Mac, Windows and Linux) on the Linux build host with `./script/chrome_engine.sh`, never on the Mac; `docs/chromium-build.md` has the steps and `docs/chrome-engine.md` the engine. A new Chrome stable is built automatically and handed to an agent thread; follow the `engine-update` skill (`.claude/skills/engine-update/SKILL.md`, also `.agents/skills`) for it, and see `docs/chromium-updates.md`. The app needs only the framework in `ThirdParty/chrome-engine/export` (`chrome_engine.sh pull`).
- When changing `Chromium/` (the layer, its patches, `Chromium/chromium_src` overrides), rebuild the engine on the Linux build host (`./script/chrome_engine.sh build`, `package`, `pull`) before the `Build` action; with `OPENARC_CHROME_ENGINE_TARGET=linux` or `win` for the GPUI shell on Windows and Linux.
- The WebKit engine (Settings ▸ General ▸ Engine ▸ WebKit, and every bundle without the Chrome engine) loads no Chromium: guard each call into Chromium outside a Chrome page's own code with `BrowserUsesChromium()`; see `docs/webkit-engine.md`. `script/smoke_test.sh --engine webkit` checks it.
- The Ladybird engine (Settings ▸ General ▸ Engine ▸ Ladybird) loads no Chromium either. When changing `Ladybird/engine` or `Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h`, rebuild it on the Mac with `./script/ladybird_engine.sh` (`build`, `package`, `pull`) before the `Build` action; see `docs/ladybird-engine.md`. A new Ladybird release is handed to an agent thread the same way, with the same skill; see `docs/ladybird-updates.md`. `script/smoke_test.sh --engine ladybird` checks it.
- The chat's agent, pi, is a release the app downloads, pinned in `Core/openarc-core/src/chat/release.rs` and `BrowserChatAgentRelease`; move it with `script/pi_watch.py pin` and check it with `script/chat_agent_check.py`. A new pi release is handed to an agent thread the same way, with the same skill; see `docs/pi-updates.md`.
- GPUI (`ThirdParty/gpui`, the GPUI shell's UI framework) must stay what `script/gpui_vendor.sh` writes from `GPUI_COMMIT` and `patches/`: change a crate only together with its patch (`ThirdParty/gpui/README.md`). A newer GPUI, the one Zed's newest stable release builds with, is handed to an agent thread; follow the `gpui-update` skill (`.claude/skills/gpui-update/SKILL.md`, also `.agents/skills`), and see `docs/gpui-updates.md`.
- Engine rebuilds build the Chromium tag in `Chromium/VERSION` (160.0.8195.45) unless the user explicitly asks to move it; the update automation moves it for each new Chrome stable. Every file in `Chromium/chromium_src` is a full copy of the Chromium file at that tag with OpenArc's changes.
- Do not clobber Chromium `out/` build directories on the build host unless the user explicitly asks for a clean rebuild; `fetch` keeps them, so a new tag builds incrementally.
- Before finishing a task, build and test only the parts it changed, and every part that uses them. Do not build the app for a change that cannot reach it:
  - `Website/`: `./build.sh website test` and `./build.sh website build`.
  - `Backend/`: `./build.sh backend test`; `./build.sh backend sync-test` when requests, storage or the sync protocol change.
  - `Android/`: `script/android.sh test` and `build`; they run on the Linux build host when it answers.
  - `Sources/BrowseriOS` and other iOS-only code: `./build.sh ios-build` and `ios-test`.
  - The Mac app (`Sources/`, `Desktop/`, `Support/`, `Packages/`, the Xcode project, `ThirdParty/`, `build.sh`): the `Build` action, then the `Test` action; `script/gpui_shell.sh test` for the shell. Shared Swift code also needs the iOS checks.
  - `Core/`: `script/rust_core.sh test`, then the checks of the apps that use the changed crate; for `Core/openarc-sync-protocol`, the backend's too.
  - A script in `script/`: its own `script/test_*` when it has one, else run the changed command.
  - Docs, notes and agent instructions alone: no build.
- Check a change of the iOS or Android interface with `script/mobile_ui.sh` (read, touch, picture) and `script/mobile_journeys.py --only <journey>`; both run in simulators of their own. See `docs/mobile-ui-checks.md`.
- Check user-visible changes live yourself; never hand the user a manual checklist. Use an isolated copy as `script/smoke_test.sh` does ([docs/smoke-test.md](docs/smoke-test.md)): its own bundle id, `--runtime-suffix`, `--no-activate`, started with `open -g` on a virtual display of its own (`script/own_display.py`), never on the person's screen, driven in the background through cua-driver. Never use the user's running OpenArc to test a build. For ordinary web tasks, use the configured browser in the background. When asked to check an existing tab, read it without bringing it to the foreground. Install third-party apps a check needs (other browsers, extensions) from official releases yourself. Leave the user only Touch ID, passwords, their own sign-ins and macOS permission prompts; say which steps stayed unchecked and why.
- If the `Build` action emits warnings, fix those warnings before treating the task as complete.
- Run the Mac app's tests after a successful `Build` action, through `./build.sh test`, the same root script used by the Codex `Test` action, and not by calling `xcodebuild test` directly. The test process can never become the active app, so the run leaves the keyboard and the front app alone; a test that needs a key window or an active app takes `OpenArcTestEnvironment.focusTrait` and runs only with `./build.sh test --all`. No test takes it yet, so `--all` runs the same tests as a plain run; it only lets the test process become the active app, so code under test that activates a window may take focus. Run it before a pre-release once such tests exist.
- `build.sh` builds in every checkout share resolved Swift package graphs and one compilation cache under `~/Library/Caches/OpenArcBuild`. Debug builds record the checkout path in debug info as `/^root` (Swift) or `/^src` (Objective-C++); Release builds keep real paths, so dSYMs and crash reports resolve. For Debug, in LLDB run `settings set target.source-map /^root <checkout> /^src <checkout>` before full-path breakpoints or source listing; `./build.sh debug` sets it.

## Commit Workflow

- Commit every task-owned change before finishing the task. Do not leave agent-created changes uncommitted unless the user explicitly asks not to commit.
- Keep commits focused and include only task-owned changes. Preserve pre-existing unrelated changes and never sweep them into a task commit.
- Do not push commits unless the user explicitly asks for a push.
- Work on the thread's worktree branch. Do not merge or fast-forward it into `main`, and do not push `main`, until the owner says so; then rebase on `main`, fast-forward `main` in the main checkout, and push only if asked.
- Releases: raise `MARKETING_VERSION` only for the first pre-release after a stable release; every other pre-release and the stable release itself raise only `CURRENT_PROJECT_VERSION`. A stable release's notes cover everything since the previous stable release; a pre-release's, since the release just before it. See `docs/releasing.md`.
- Name commits as `<type>(<scope>): <message>` when a short scope adds useful context, otherwise `<type>: <message>`.
- Allowed commit types are `feature` for product-visible additions or behavior expansions, `fix` for bugs and regressions, and `tech` for internal work, maintenance, tooling, cleanup, and chores. Use `tech`, not `chore`.
- Keep commit scopes small and lowercase. Keep commit messages lowercase by default, preserving exact capitalization only for identifiers, acronyms, product names, and user-facing strings that require it.
- Keep commit subjects concise and do not end them with a period.
- Add `Co-authored-by: Codex <noreply@openai.com>` to commits created with Codex. Other AI agents should use their own configured identity.

## Open Source Credits

- When adding an open-source project, add or update its entry in `Sources/Browser/Resources/Credits.html` in the same change.
- When updating package versions, refresh affected credit/license text from the upstream GitHub repository if it changed. For Chromium updates, use the engine's credits page (`about_credits.html` beside the pulled framework).

## Instructions

- Read `LOCAL.md` from the main checkout's root before any task, when it exists (`$(git rev-parse --git-common-dir)/../LOCAL.md` in a worktree). It holds this machine's rules and notes kept out of the repository, and they apply on top of this file.
- Keep `AGENTS.md` under 32 KB: Codex does not read a larger one.
