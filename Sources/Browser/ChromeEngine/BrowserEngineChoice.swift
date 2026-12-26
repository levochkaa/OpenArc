// BrowserEngineChoice.swift

import Foundation
import Security

// MARK: - BrowserEngine

/// What draws the app's pages: Chrome's own framework with OpenArc's layer (Chromium/engine), WebKit, which loads no
/// Chromium at all (docs/webkit-engine.md), or Ladybird, also without Chromium (docs/ladybird-engine.md). The raw
/// values stay those of earlier versions, whose first engine is gone.
@objc enum BrowserEngine: Int {
    case chrome = 1
    case webKit = 2
    case ladybird = 3

    /// The value of the setting and of `--openarc-engine=`.
    var key: String {
        switch self {
        case .chrome: "chrome"
        case .webKit: "webkit"
        case .ladybird: "ladybird"
        }
    }

    /// `cef`, the Chromium engine of earlier versions, reads as the Chrome engine.
    init?(key: some StringProtocol) {
        switch String(key) {
        case BrowserEngineChoice.legacyChromiumEngineKey, "chrome": self = .chrome
        case "webkit": self = .webKit
        case "ladybird": self = .ladybird
        default: return nil
        }
    }
}

// MARK: - BrowserEngineChoice

/// The engine setting. A change moves the app's pages to the chosen engine while it runs
/// (`applyPreferredEngine`): WebKit and Ladybird start inside any process, but the Chrome engine loads only at
/// launch, so a switch to it from a process launched on WebKit or Ladybird waits for a relaunch. The Chrome engine
/// is the default. A build without Ladybird's framework runs Ladybird's choice on the Chrome engine, and a build
/// without the Chrome engine runs on Ladybird when it carries Ladybird, else on WebKit.
@objcMembers final class BrowserEngineChoice: NSObject {
    /// The Chromium engine's setting, `chrome` since the Chrome engine is the only one. Earlier versions also stored
    /// `cef` here, or nothing for it, which `migrateStoredChromiumEngine` turns into `chrome`.
    static let defaultsKey = "BrowserChromiumEngine"
    static let legacyChromiumEngineKey = "cef"
    static let webKitDefaultsKey = "BrowserWebKitEngine"
    static let ladybirdDefaultsKey = "BrowserLadybirdEngine"
    /// `--openarc-engine=chrome`, `webkit` or `ladybird` overrides the setting for one launch; `cef` means `chrome`.
    static let argumentPrefix = "--openarc-engine="
    static let frameworkName = "OpenArc Framework"
    static let entryPointName = "OpenArcChromeEngineMain"
    static let ladybirdFrameworkName = "OpenArc Ladybird"
    static let ladybirdEntryPointName = "OpenArcLadybirdEngineMain"
    /// Settings asks the app to relaunch on the engine just chosen.
    static let relaunchRequestedNotification = Notification.Name("BrowserEngineChoiceRelaunchRequested")
    /// The engine new pages open on changed while the app runs; each window moves its pages there.
    static let activeEngineDidChangeNotification = Notification.Name("BrowserEngineChoiceActiveEngineDidChange")

    /// Features the Chrome engine always runs with. To Chrome every OpenArc page is a background tab of a hidden
    /// window, and a discarded tab gets new contents that OpenArc's tab never sees, so Chrome discards none.
    /// Chrome also unloads a profile once its last Chrome window closes; OpenArc's pages live outside Chrome's
    /// windows, so the profile would go with pages still in it (a crash in `ProfileDestroyer::Timeout`), and
    /// OpenArc's profiles stay loaded until it quits.
    /// A dangling `Unretained` pointer is reported, not a crash: Chrome ships that mode through its field
    /// trials, which this build has none of, and the parameter's own default stops the whole browser.
    /// Passkeys are saved in OpenArc's keychain group unless the app carries Apple's browser passkey entitlement
    /// (`hasBrowserPasskeyEntitlement`): without it iCloud Keychain refuses Chromium, which would fall back to a
    /// phone's QR code, so its iCloud Keychain features stay off; with it they stay on and new passkeys go to
    /// iCloud Keychain (docs/passkeys.md).
    /// A page's screen share goes through OpenArc's own picker: from Chromium 160 on macOS 26.4 and later, Chrome
    /// captures a screen or window only through a session of the system's sharing picker, so the source OpenArc's
    /// picker names would not start.
    /// Bookmarks stay in the profile's plain `Bookmarks` file, which OpenArc reads and writes itself: from Chromium
    /// 160 Chrome keeps an encrypted copy, trusts it over the file at launch, and wrote it back over every change
    /// made since.
    /// A WebGL page in a background tab gives back its canvases' antialiasing and depth buffers, a worker's canvas
    /// too, and gets them again when it shows. The shell's `chrome_feature_switches` does the same on Windows and
    /// Linux, and keeps the bookmarks plain there too.
    static let enabledChromeFeatures = [
        "DisableTabDiscarding",
        "WebGLDeleteBuffersInBackground",
        "OffscreenCanvasPropagateVisibility",
        "PartitionAllocUnretainedDanglingPtr:mode/dump_without_crashing",
    ]
    /// Chromium's features that make iCloud Keychain the place for new passkeys.
    static let iCloudKeychainPasskeyFeatures = [
        "WebAuthenticationICloudKeychainForGoogle",
        "WebAuthenticationICloudKeychainForActiveWithDrive",
        "WebAuthenticationICloudKeychainForActiveWithoutDrive",
        "WebAuthenticationICloudKeychainForInactiveWithDrive",
        "WebAuthenticationICloudKeychainForInactiveWithoutDrive",
    ]

    /// The entitlement Apple grants browsers for passkeys in iCloud Keychain
    /// (`ASAuthorizationWebBrowserPublicKeyCredentialManager`).
    static let browserPasskeyEntitlement = "com.apple.developer.web-browser.public-key-credential"

    /// Whether this process was signed with `browserPasskeyEntitlement` set to true.
    static let hasBrowserPasskeyEntitlement: Bool = {
        guard let task = SecTaskCreateFromSelf(nil) else { return false }
        let value = SecTaskCopyValueForEntitlement(task, browserPasskeyEntitlement as CFString, nil)
        return (value as? Bool) == true
    }()

    /// The engine the app's pages open on now, and the switch of the pages to another one, which returns false
    /// when this process cannot run it. BrowserApplicationController connects both to the engine bridge.
    @MainActor static var activeEngineProvider: () -> BrowserEngine = { .chrome }
    @MainActor static var pageEngineActivator: (BrowserEngine) -> Bool = { _ in false }

    static var disabledChromeFeatures: [String] {
        disabledFeatures(passkeysEntitled: hasBrowserPasskeyEntitlement)
    }

    static var isChromeEngineAvailable: Bool {
        frameworkBinaryPath(bundlePath: Bundle.main.bundlePath) != nil
    }

    static var isLadybirdEngineAvailable: Bool {
        ladybirdFrameworkBinaryPath(bundlePath: Bundle.main.bundlePath) != nil
    }

    /// The engine the setting picks in this bundle, without the launch's argument.
    static var preferredAvailableEngine: BrowserEngine {
        launchEngine(
            arguments: [],
            preferred: preferredEngine(),
            chromeEngineAvailable: isChromeEngineAvailable,
            ladybirdAvailable: isLadybirdEngineAvailable,
        )
    }

    @MainActor static var activeEngine: BrowserEngine {
        activeEngineProvider()
    }

    static var availableEngines: [BrowserEngine] {
        availableEngines(chromeEngineAvailable: isChromeEngineAvailable, ladybirdAvailable: isLadybirdEngineAvailable)
    }

    static func disabledFeatures(passkeysEntitled: Bool) -> [String] {
        ["UrgentPageDiscarding", "DestroyProfileOnBrowserClose", "EncryptBookmarks"]
            + (passkeysEntitled ? [] : iCloudKeychainPasskeyFeatures)
            + ["UseSCContentSharingPicker"]
    }

    /// The engine the user chose, whatever this build carries: Ladybird or WebKit while its toggle is on, else the
    /// Chrome engine.
    static func preferredEngine(defaults: UserDefaults = .standard) -> BrowserEngine {
        if defaults.bool(forKey: ladybirdDefaultsKey) {
            return .ladybird
        }
        return defaults.bool(forKey: webKitDefaultsKey) ? .webKit : .chrome
    }

    /// An install that ran on the Chromium engine of earlier versions, by choice or as their default, runs on the
    /// Chrome engine: the setting says so from now on, for the GPUI shell too, which reads the same key. WebKit's and
    /// Ladybird's toggles stay. Returns true when it changed the setting.
    @discardableResult static func migrateStoredChromiumEngine(defaults: UserDefaults = .standard) -> Bool {
        guard defaults.string(forKey: defaultsKey) != BrowserEngine.chrome.key else { return false }
        defaults.set(BrowserEngine.chrome.key, forKey: defaultsKey)
        return true
    }

    /// Settings ▸ General ▸ Engine: Chrome turns WebKit and Ladybird off; WebKit or Ladybird turns the other off.
    static func setPreferredEngine(_ engine: BrowserEngine, defaults: UserDefaults = .standard) {
        switch engine {
        case .chrome:
            defaults.set(BrowserEngine.chrome.key, forKey: defaultsKey)
            setWebKitPreferred(false, defaults: defaults)
            setLadybirdPreferred(false, defaults: defaults)
        case .webKit:
            setWebKitPreferred(true, defaults: defaults)
        case .ladybird:
            setLadybirdPreferred(true, defaults: defaults)
        }
    }

    /// The engines Settings offers, in their order: those this bundle carries. WebKit is the system's.
    static func availableEngines(chromeEngineAvailable: Bool, ladybirdAvailable: Bool) -> [BrowserEngine] {
        [
            chromeEngineAvailable ? .chrome : nil,
            .webKit,
            ladybirdAvailable ? .ladybird : nil,
        ].compactMap(\.self)
    }

    /// The WebKit toggle. Off, the app goes back to the Chrome engine.
    static func isWebKitPreferred(defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: webKitDefaultsKey)
    }

    /// WebKit and Ladybird each draw every page, so turning one on turns the other off.
    static func setWebKitPreferred(_ preferred: Bool, defaults: UserDefaults = .standard) {
        if preferred {
            defaults.set(true, forKey: webKitDefaultsKey)
            defaults.removeObject(forKey: ladybirdDefaultsKey)
        } else {
            defaults.removeObject(forKey: webKitDefaultsKey)
        }
    }

    /// The Ladybird toggle. Off, the app goes back to the Chrome engine.
    static func isLadybirdPreferred(defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: ladybirdDefaultsKey)
    }

    static func setLadybirdPreferred(_ preferred: Bool, defaults: UserDefaults = .standard) {
        if preferred {
            defaults.set(true, forKey: ladybirdDefaultsKey)
            defaults.removeObject(forKey: webKitDefaultsKey)
        } else {
            defaults.removeObject(forKey: ladybirdDefaultsKey)
        }
    }

    /// Relaunch after an engine change with the saved choice, even when several overrides were passed.
    static func relaunchArguments(_ arguments: [String]) -> [String] {
        arguments.filter { !$0.hasPrefix(argumentPrefix) }
    }

    /// The engine a launch runs on: the argument's, else the setting's. Ladybird without its framework runs on the
    /// Chrome engine, and the Chrome engine without its framework on Ladybird or WebKit, the first the bundle
    /// carries.
    static func launchEngine(
        arguments: [String],
        preferred: BrowserEngine,
        chromeEngineAvailable: Bool,
        ladybirdAvailable: Bool = false,
    ) -> BrowserEngine {
        var engine = preferred
        if let argument = arguments.last(where: { $0.hasPrefix(argumentPrefix) }),
           let chosen = BrowserEngine(key: argument.dropFirst(argumentPrefix.count))
        {
            engine = chosen
        }
        if engine == .ladybird, !ladybirdAvailable {
            engine = .chrome
        }
        if engine == .chrome, !chromeEngineAvailable {
            engine = ladybirdAvailable ? .ladybird : .webKit
        }
        return engine
    }

    /// Moves the pages to the engine the setting now picks. False when this process cannot run it, which a
    /// relaunch fixes: a Chromium engine it did not launch with.
    @MainActor @discardableResult static func applyPreferredEngine() -> Bool {
        let engine = preferredAvailableEngine
        return engine == activeEngine || pageEngineActivator(engine)
    }

    /// The framework's binary in an app bundle, `Contents/Frameworks/OpenArc Framework.framework/Versions/<v>/…`,
    /// or nil when the bundle doesn't carry the Chrome engine or the engine needs a newer macOS than this one.
    static func frameworkBinaryPath(bundlePath: String, fileManager: FileManager = .default) -> String? {
        let versions = URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(frameworkName).framework/Versions", isDirectory: true)
        guard let entries = try? fileManager.contentsOfDirectory(atPath: versions.path) else { return nil }
        // Chrome's framework names its one version folder after the Chromium version; Current links to it.
        let version = entries.contains("Current") ? "Current" : entries.sorted().last
        guard let version else { return nil }
        let binary = versions.appendingPathComponent(version, isDirectory: true)
            .appendingPathComponent(frameworkName, isDirectory: false)
            .resolvingSymlinksInPath()
        return loadableBinary(binary.path, fileManager: fileManager)
    }

    /// The Ladybird framework's binary in an app bundle, `Contents/Frameworks/OpenArc Ladybird.framework/Versions/A/…`,
    /// or nil when the bundle doesn't carry the Ladybird engine or the engine needs a newer macOS than this one
    /// (Ladybird needs macOS 14.4).
    static func ladybirdFrameworkBinaryPath(bundlePath: String, fileManager: FileManager = .default) -> String? {
        let binary = URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(ladybirdFrameworkName).framework", isDirectory: true)
            .appendingPathComponent(ladybirdFrameworkName, isDirectory: false)
            .resolvingSymlinksInPath()
        return loadableBinary(binary.path, fileManager: fileManager)
    }

    /// The Chromium version of the Chrome engine in an app bundle: its framework's version folder, which Chrome
    /// names after the version. Nil when the bundle doesn't carry the engine.
    @objc(chromiumVersionWithBundlePath:fileManager:)
    static func chromiumVersion(bundlePath: String, fileManager: FileManager = .default) -> String? {
        let versions = URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent("Contents/Frameworks/\(frameworkName).framework/Versions", isDirectory: true)
        guard let entries = try? fileManager.contentsOfDirectory(atPath: versions.path) else { return nil }
        return entries.filter { $0 != "Current" && $0.first?.isNumber == true }.sorted().last
    }

    /// For main(): the engine this launch runs on. The setting of earlier versions moves to the Chrome engine first.
    @objc(currentLaunchEngine) static func currentLaunchEngine() -> BrowserEngine {
        migrateStoredChromiumEngine()
        return launchEngine(
            arguments: ProcessInfo.processInfo.arguments,
            preferred: preferredEngine(),
            chromeEngineAvailable: isChromeEngineAvailable,
            ladybirdAvailable: isLadybirdEngineAvailable,
        )
    }

    /// Where Ladybird keeps its profile: cookies, history and caches, apart from Chromium's and WebKit's. The
    /// runtime's data folder (`…/OpenArc/CEF`, or `CEF-<suffix>` for an isolated runtime; the name earlier versions
    /// gave it, kept so the data stays where it is) holds Chromium's; Ladybird's sits beside it with the same suffix.
    @objc(ladybirdDataPathForCacheRoot:) static func ladybirdDataPath(cacheRoot: String) -> String {
        let root = URL(fileURLWithPath: cacheRoot, isDirectory: true)
        let name = root.lastPathComponent
        let suffix = name.hasPrefix("CEF") ? String(name.dropFirst("CEF".count)) : "-\(name)"
        return root.deletingLastPathComponent().appendingPathComponent("Ladybird\(suffix)", isDirectory: true).path
    }

    /// Chrome's switches for a launch on its framework: OpenArc's data folder as Chrome's user data, and none
    /// of Chrome's own start-up windows or prompts.
    static func chromeArguments(
        executablePath: String,
        arguments: [String],
        userDataPath: String,
        bundleIdentifier: String?,
    ) -> [String] {
        var result = [executablePath]
        result.append("--user-data-dir=\(userDataPath)")
        result.append("--no-first-run")
        result.append("--no-default-browser-check")
        result.append("--no-startup-window")
        // Only switches go on; a page address in the arguments is the app's to open, not Chrome's.
        let switches = arguments.dropFirst().filter { $0.hasPrefix("--") && !$0.hasPrefix(argumentPrefix) }
        // Chromium reads one --enable-features and one --disable-features, so the launch's own lists join ours.
        let enable = "--enable-features=", disable = "--disable-features="
        func features(_ prefix: String) -> [String] {
            switches.filter { $0.hasPrefix(prefix) }
                .flatMap { $0.dropFirst(prefix.count).split(separator: ",").map(String.init) }
        }
        result += switches.filter { !$0.hasPrefix(enable) && !$0.hasPrefix(disable) }
        let enabled = features(enable) + enabledChromeFeatures.filter { !features(enable).contains($0) }
        // Chromium clones the app to survive in-place updates. Isolated copies never update, and killing
        // one skips Chromium's cleanup, leaving the whole bundle on disk.
        var defaults = disabledChromeFeatures
        if bundleIdentifier != BrowserDefaultBrowserService.defaultBundleIdentifier {
            defaults.append("MacAppCodeSignClone")
        }
        let requested = features(disable)
        let disabled = requested + defaults.filter { !requested.contains($0) }
        result.append(enable + enabled.joined(separator: ","))
        result.append(disable + disabled.joined(separator: ","))
        return result
    }

    @objc(chromeArgumentsForUserDataPath:) static func chromeArguments(userDataPath: String) -> [String] {
        chromeArguments(
            executablePath: ProcessInfo.processInfo.arguments.first ?? Bundle.main.executablePath ?? "OpenArc",
            arguments: ProcessInfo.processInfo.arguments,
            userDataPath: userDataPath,
            bundleIdentifier: Bundle.main.bundleIdentifier,
        )
    }

    /// An engine's binary this Mac can load: there, and not built for a newer macOS (`BrowserSystemVersion`). Settings
    /// and the update editions then leave the engine out, as for a bundle without it.
    private static func loadableBinary(_ path: String, fileManager: FileManager) -> String? {
        fileManager.isExecutableFile(atPath: path) && BrowserSystemVersion.canLoad(binaryAt: path) ? path : nil
    }
}
