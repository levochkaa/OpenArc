// BrowserInterfaceChoice.swift

import Foundation

// MARK: - BrowserInterfaceChoice

/// The Mac app's interface is the GPUI shell (docs/gpui-shell.md), which `main()` loads from `Contents/Frameworks`
/// before anything else starts: where its library is, and the engine it launches on.
@objcMembers final class BrowserInterfaceChoice: NSObject {
    static let libraryName = "libopenarc_desktop.dylib"

    /// `Contents/Frameworks/libopenarc_desktop.dylib`, the shell `script/gpui_shell.sh` builds and the app build
    /// stages.
    static func libraryPath(bundlePath: String) -> String {
        URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(libraryName)", isDirectory: false)
            .path
    }

    /// The engine whose loop the GPUI shell launches on: the Chrome engine when it is the launch's engine
    /// (`BrowserEngineChoice.launchEngine`: `--openarc-engine=`, else the setting, in a bundle that carries it), and
    /// otherwise `.webKit`, GPUI's own loop, where the shell starts WebKit or Ladybird itself and no Chromium loads.
    /// A WebKit or Ladybird choice made while the app runs on the Chrome engine keeps Chromium until the next launch.
    static func gpuiShellEngine(
        arguments: [String],
        preferred: BrowserEngine,
        chromeEngineAvailable: Bool,
        ladybirdAvailable: Bool,
    ) -> BrowserEngine {
        let launch = BrowserEngineChoice.launchEngine(
            arguments: arguments,
            preferred: preferred,
            chromeEngineAvailable: chromeEngineAvailable,
            ladybirdAvailable: ladybirdAvailable,
        )
        return launch == .chrome ? .chrome : .webKit
    }

    @objc(currentGPUIShellEngine) static func currentGPUIShellEngine() -> BrowserEngine {
        BrowserEngineChoice.migrateStoredChromiumEngine()
        return gpuiShellEngine(
            arguments: ProcessInfo.processInfo.arguments,
            preferred: BrowserEngineChoice.preferredEngine(),
            chromeEngineAvailable: BrowserEngineChoice.isChromeEngineAvailable,
            ladybirdAvailable: BrowserEngineChoice.isLadybirdEngineAvailable,
        )
    }
}
