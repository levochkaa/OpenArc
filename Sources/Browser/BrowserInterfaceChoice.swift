// BrowserInterfaceChoice.swift

import Foundation

// MARK: - BrowserInterface

/// What draws the Mac app's windows: the GPUI shell (docs/gpui-shell.md), which `main()` loads from
/// `Contents/Frameworks` before anything else starts. AppKit stays only for the developer's comparison copy
/// (docs/gpui-parity.md) until its code goes.
@objc enum BrowserInterface: Int {
    case appKit
    case gpui
}

// MARK: - BrowserInterfaceChoice

/// The interface a launch draws with. Every launch is the GPUI shell's: no setting, argument or environment
/// variable a person has picks AppKit, and an `appkit` left in `browser.settings.interface` by an earlier build
/// counts for nothing.
@objcMembers final class BrowserInterfaceChoice: NSObject {
    static let libraryName = "libopenarc_desktop.dylib"
    /// For the developer's comparison copy only: AppKit, and only in a copy with a profile of its own or its web app.
    static let developerAppKitArgument = "--openarc-developer-appkit"

    private static let isolatingPrefixes = ["--runtime-suffix=", "--web-app-bundle="]

    /// GPUI, unless `--openarc-developer-appkit` stands beside a `--runtime-suffix=` or `--web-app-bundle=` with a
    /// value, as `--parity-background` must (BrowserMain.mm).
    static func launchInterface(arguments: [String]) -> BrowserInterface {
        let isolated = arguments.contains { argument in
            isolatingPrefixes.contains { argument.hasPrefix($0) && argument.count > $0.count }
        }
        return isolated && arguments.contains(developerAppKitArgument) ? .appKit : .gpui
    }

    /// `Contents/Frameworks/libopenarc_desktop.dylib`, the shell `script/gpui_shell.sh` builds and the app build
    /// stages.
    static func libraryPath(bundlePath: String) -> String {
        URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(libraryName)", isDirectory: false)
            .path
    }

    /// For main(): the interface this launch draws with.
    @objc(currentLaunchInterface) static func currentLaunchInterface() -> BrowserInterface {
        launchInterface(arguments: ProcessInfo.processInfo.arguments)
    }

    /// The engine the GPUI shell launches on: the Chrome engine, and WebKit only for `--openarc-engine=webkit` or a
    /// bundle without the Chrome engine, on GPUI's own loop. A WebKit or Ladybird choice launches it on the Chrome
    /// engine too; the shell then starts that engine inside the process and keeps Chromium to switch back to.
    static func gpuiShellEngine(arguments: [String], chromeEngineAvailable: Bool) -> BrowserEngine {
        if arguments.last(where: { $0.hasPrefix(BrowserEngineChoice.argumentPrefix) })
            == BrowserEngineChoice.argumentPrefix + BrowserEngine.webKit.key
        {
            return .webKit
        }
        return chromeEngineAvailable ? .chrome : .webKit
    }

    @objc(currentGPUIShellEngine) static func currentGPUIShellEngine() -> BrowserEngine {
        BrowserEngineChoice.migrateStoredChromiumEngine()
        return gpuiShellEngine(
            arguments: ProcessInfo.processInfo.arguments,
            chromeEngineAvailable: BrowserEngineChoice.isChromeEngineAvailable,
        )
    }
}
