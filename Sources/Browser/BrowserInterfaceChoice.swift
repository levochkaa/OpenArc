// BrowserInterfaceChoice.swift

import Foundation

// MARK: - BrowserInterface

/// What draws the Mac app's windows: AppKit, or the GPUI shell (docs/gpui-shell.md), which `main()` loads from
/// `Contents/Frameworks` before anything else starts.
@objc enum BrowserInterface: Int {
    case appKit
    case gpui

    /// The value of the setting, of `--openarc-ui=` and of `OPENARC_UI`.
    var key: String {
        switch self {
        case .appKit: "appkit"
        case .gpui: "gpui"
        }
    }

    init?(key: some StringProtocol) {
        switch key {
        case "appkit": self = .appKit
        case "gpui": self = .gpui
        default: return nil
        }
    }
}

// MARK: - BrowserInterfaceChoice

/// The interface setting (Settings ▸ General ▸ Interface). A process draws with one interface from its start, so a
/// change waits for a relaunch. AppKit stays the default; a build without the shell's library runs AppKit whatever
/// the choice.
@objcMembers final class BrowserInterfaceChoice: NSObject {
    static let defaultsKey = "browser.settings.interface"
    static let argumentPrefix = "--openarc-ui="
    static let environmentKey = "OPENARC_UI"
    static let libraryName = "libopenarc_desktop.dylib"
    /// Settings asked to relaunch after the interface changed: the next launch must take the setting, not the
    /// interface this one was asked for.
    static let relaunchRequestedNotification = Notification.Name("BrowserInterfaceChoiceRelaunchRequested")

    static var isGPUIShellAvailable: Bool {
        gpuiShellAvailable(bundlePath: Bundle.main.bundlePath)
    }

    static func preferredInterface(defaults: UserDefaults = .standard) -> BrowserInterface {
        defaults.string(forKey: defaultsKey).flatMap { BrowserInterface(key: $0) } ?? .appKit
    }

    static func setPreferredInterface(_ interface: BrowserInterface, defaults: UserDefaults = .standard) {
        defaults.set(interface.key, forKey: defaultsKey)
    }

    /// The interface a launch draws with: `--openarc-ui=` first, then `OPENARC_UI`, then the setting. GPUI without
    /// the shell's library is AppKit.
    static func launchInterface(
        arguments: [String],
        environment: [String: String],
        preferred: BrowserInterface,
        gpuiShellAvailable: Bool,
    ) -> BrowserInterface {
        var interface = preferred
        if let value = environment[environmentKey], let chosen = BrowserInterface(key: value) {
            interface = chosen
        }
        if let argument = arguments.last(where: { $0.hasPrefix(argumentPrefix) }),
           let chosen = BrowserInterface(key: argument.dropFirst(argumentPrefix.count))
        {
            interface = chosen
        }
        return interface == .gpui && !gpuiShellAvailable ? .appKit : interface
    }

    /// `Contents/Frameworks/libopenarc_desktop.dylib`, the shell `script/gpui_shell.sh` builds and the app build
    /// stages.
    static func libraryPath(bundlePath: String) -> String {
        URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(libraryName)", isDirectory: false)
            .path
    }

    static func gpuiShellAvailable(bundlePath: String, fileManager: FileManager = .default) -> Bool {
        fileManager.fileExists(atPath: libraryPath(bundlePath: bundlePath))
    }

    /// For main(): the interface this launch draws with. A GPUI choice in a build without the shell is logged.
    @objc(currentLaunchInterface) static func currentLaunchInterface() -> BrowserInterface {
        let process = ProcessInfo.processInfo
        let asked = launchInterface(
            arguments: process.arguments,
            environment: process.environment,
            preferred: preferredInterface(),
            gpuiShellAvailable: true,
        )
        guard asked == .gpui else { return .appKit }
        guard isGPUIShellAvailable else {
            NSLog("The GPUI interface was chosen, but this build has no \(libraryName); starting AppKit")
            return .appKit
        }
        return .gpui
    }

    /// A relaunch's arguments after the interface changed: this launch's own, without the interface it was asked for.
    static func relaunchArguments(_ arguments: [String]) -> [String] {
        arguments.filter { !$0.hasPrefix(argumentPrefix) }
    }

    /// The engine the GPUI shell launches on: CEF or the Chrome engine as the launch picks them, and WebKit only for
    /// `--openarc-engine=webkit`, on GPUI's own loop. A WebKit or Ladybird choice launches it on the Chromium engine
    /// chosen underneath, else on what the bundle carries; the shell then starts that engine inside the process and
    /// keeps Chromium to switch back to.
    static func gpuiShellEngine(
        launchEngine: BrowserEngine,
        arguments: [String],
        preferredChromium: BrowserEngine,
        chromeEngineAvailable: Bool,
        cefAvailable: Bool,
    ) -> BrowserEngine {
        if arguments.contains(BrowserEngineChoice.argumentPrefix + BrowserEngine.webKit.key) {
            return .webKit
        }
        if launchEngine == .cef || launchEngine == .chrome {
            return launchEngine
        }
        if preferredChromium == .chrome, chromeEngineAvailable {
            return .chrome
        }
        if cefAvailable {
            return .cef
        }
        return chromeEngineAvailable ? .chrome : .webKit
    }

    @objc(currentGPUIShellEngine) static func currentGPUIShellEngine() -> BrowserEngine {
        gpuiShellEngine(
            launchEngine: BrowserEngineChoice.currentLaunchEngine(),
            arguments: ProcessInfo.processInfo.arguments,
            preferredChromium: BrowserEngineChoice.preferredChromiumEngine(),
            chromeEngineAvailable: BrowserEngineChoice.isChromeEngineAvailable,
            cefAvailable: BrowserEngineChoice.isCEFAvailable,
        )
    }
}
