# Contributing to OpenArc

Thanks for helping. Bug reports, fixes, features, docs, forks and extensions are all welcome.

## Before you start

- Search the issues first. For a larger change, open an issue describing it so we can agree on the approach before you write it.
- Report security problems privately as described in [SECURITY.md](SECURITY.md), not in a public issue.

## Setup

Follow [Building](README.md#building) in the README. The CEF build is a one-time cost. Later checkouts and worktrees reuse it with `./build.sh prepare-worktree`.

## Making a change

- Desktop UI (macOS, Windows, Linux) is the GPUI shell in Rust (`Desktop/openarc-shell`, [docs/gpui-shell.md](docs/gpui-shell.md)); iOS UI is UIKit in Swift 6. Use Objective-C++ only where code talks to a browser engine or low-level platform APIs.
- The Mac app has no AppKit interface. AppKit and Swift there are only for a native view or system service the shell hosts or calls; [docs/appkit-ui.md](docs/appkit-ui.md) lists what stays, with `BrowserChromeColors`, `BrowserChromeLayout` and the shared controls in `Sources/Browser/NativeUI` for those views.
- Write tests with Swift Testing, not XCTest. Move tests you touch to Swift Testing.
- Resize or thumbnail images with `BrowserImageThumbnailer`.
- Format changed Swift files with SwiftFormat and the repository's `.swiftformat`.
- Build and test the parts you changed; [AGENTS.md](AGENTS.md#build-verification) lists the commands for each. For the Mac app, `./build.sh build` must finish without warnings, and `./build.sh test` must pass.
- Changing `Chromium/chromium_src` means rebuilding CEF for both Debug and Release on the exported CEF version. Do not delete Chromium's `out/` directories.
- When you add an open-source dependency, add its license to `Sources/Browser/Resources/Credits.html` in the same change.
- [AGENTS.md](AGENTS.md) and [CLAUDE.md](CLAUDE.md) hold the same rules for coding agents. Change both together.

## Commits and pull requests

- Name commits `<type>(<scope>): <message>` in lowercase. The type is `feature` for something users notice, `fix` for a bug, or `tech` for internal work. The scope is optional, as in `fix(sync): keep deleted tabs deleted`.
- Keep each pull request to one topic. Describe what changed, why, and how you checked it. Include screenshots for UI changes.

## License

OpenArc is released under the [MIT License](LICENSE). Your contributions are released under it too, and you keep the copyright to them.

Forks are welcome, including private and commercial ones. Keep [LICENSE](LICENSE) with its copyright line in what you distribute.
