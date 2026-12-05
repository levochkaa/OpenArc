// BrowserPageEngines.swift

import Foundation
import os
import Synchronization

// MARK: - BrowserPageEngine

/// The engine that shows a tab's page.
@objc enum BrowserPageEngine: Int {
    case chromium
    case webKit
}

extension BrowserPageEngine {
    var key: String {
        switch self {
        case .webKit: "webkit"
        case .chromium: "chromium"
        }
    }

    init?(key: String) {
        switch key {
        case "chromium": self = .chromium
        case "webkit": self = .webKit
        default: return nil
        }
    }

    init(_ core: CorePageEngine) {
        self =
            switch core {
            case .chromium: .chromium
            case .webKit: .webKit
            }
    }

    var core: CorePageEngine {
        switch self {
        case .chromium: .chromium
        case .webKit: .webKit
        }
    }
}

// MARK: - BrowserPageEnginePolicy

/// Which engine a site opens in. Chromium has a Widevine CDM but no VMP
/// signature, so license servers that check the browser refuse it: a page whose
/// protected video fails in Chromium moves to WebKit, which plays it with
/// FairPlay, and its site keeps opening there. The FairPlay bridge and the
/// user's rules for sites win over that.
@objc final class BrowserPageEnginePolicy: NSObject {
    // MARK: Internal

    enum Key {
        static let movesProtectedVideoToWebKit = "browser.settings.opensStreamingSitesInWebKit"
        static let playsProtectedMediaInChromium = "browser.settings.playsProtectedMediaInChromium"
        static let siteEngines = "browser.settings.siteEngines"
        static let protectedVideoSites = "browser.settings.protectedVideoSites"
    }

    /// Posted on the main thread when a setting or a site's rule changes, so open
    /// pages move to the engine they now belong in.
    @objc static let didChangeNotification = Notification.Name("BrowserPageEnginePolicyDidChange")

    // MARK: Private

    /// The Rust core (`page_engine`) decides; it holds the settings until one changes.
    private static let cachedPolicy = Mutex<CorePageEnginePolicy?>(nil)

    nonisolated(unsafe) static var userDefaults = UserDefaults.standard {
        didSet { invalidatePolicy() }
    }

    /// Pages whose protected video fails in Chromium move to WebKit without
    /// asking, and streaming sites open there; off, such a page offers WebKit.
    static var movesProtectedVideoToWebKit: Bool {
        get { userDefaults.object(forKey: Key.movesProtectedVideoToWebKit) as? Bool ?? true }
        set {
            userDefaults.set(newValue, forKey: Key.movesProtectedVideoToWebKit)
            invalidatePolicy()
            NotificationCenter.default.post(name: didChangeNotification, object: nil)
        }
    }

    /// Sites whose protected video failed in Chromium, by site origin. They open
    /// in WebKit while `movesProtectedVideoToWebKit` is on.
    static var protectedVideoSites: Set<String> {
        get { Set(userDefaults.stringArray(forKey: Key.protectedVideoSites) ?? []) }
        set {
            userDefaults.set(newValue.sorted(), forKey: Key.protectedVideoSites)
            invalidatePolicy()
        }
    }

    @objc static var playsProtectedMediaInChromium: Bool {
        get { userDefaults.bool(forKey: Key.playsProtectedMediaInChromium) }
        set {
            userDefaults.set(newValue, forKey: Key.playsProtectedMediaInChromium)
            invalidatePolicy()
            NotificationCenter.default.post(name: didChangeNotification, object: nil)
        }
    }

    /// CEF's renderer runs the FairPlay bridges; the Chrome engine has none, so there the bridged sites play in
    /// WebKit like any other protected video.
    @objc nonisolated(unsafe) static var hasFairPlayBridge = true {
        didSet { invalidatePolicy() }
    }

    /// Engines the user chose for sites, by site origin.
    static var siteEngines: [String: BrowserPageEngine] {
        get {
            let stored = userDefaults.dictionary(forKey: Key.siteEngines) as? [String: String] ?? [:]
            return stored.compactMapValues(BrowserPageEngine.init(key:))
        }
        set {
            userDefaults.set(newValue.mapValues(\.key), forKey: Key.siteEngines)
            invalidatePolicy()
        }
    }

    private static var policy: CorePageEnginePolicy {
        cachedPolicy.withLock { cached in
            if let cached { return cached }
            let policy = CorePageEnginePolicy(settings: CorePageEngineSettings(
                siteEngines: siteEngines.map { CoreSiteEngine(site: $0.key, engine: $0.value.core) },
                protectedVideoSites: Array(protectedVideoSites),
                movesProtectedVideoToWebkit: movesProtectedVideoToWebKit,
                playsProtectedMediaInChromium: playsProtectedMediaInChromium && hasFairPlayBridge,
            ))
            cached = policy
            return policy
        }
    }

    /// `scheme://host[:port]`, lowercased, for http and https pages; nil otherwise.
    @objc static func site(forURLString urlString: String) -> String? {
        corePageEngineSite(urlString: urlString)
    }

    @objc static func isFairPlaySite(_ urlString: String) -> Bool {
        corePageEngineIsFairplaySite(urlString: urlString)
    }

    /// The bridge plays this page's protected media in Chromium.
    @objc static func bridgesFairPlay(forURLString urlString: String) -> Bool {
        policy.bridgesFairplay(urlString: urlString)
    }

    /// The engine the user chose for the page's site, if any.
    static func rule(forURLString urlString: String) -> BrowserPageEngine? {
        policy.rule(urlString: urlString).map(BrowserPageEngine.init)
    }

    @objc static func hasRule(forURLString urlString: String) -> Bool {
        rule(forURLString: urlString) != nil
    }

    /// The engine a page opens in when the app loads it: typed, restored or opened.
    @objc static func engine(forURLString urlString: String) -> BrowserPageEngine {
        BrowserPageEngine(policy.engine(urlString: urlString))
    }

    // MARK: Internal

    /// Saves the engine for the page's site; nil removes the rule.
    @objc static func setEngine(_ engine: BrowserPageEngine, forURLString urlString: String) {
        guard let site = site(forURLString: urlString) else { return }
        var engines = siteEngines
        engines[site] = engine
        siteEngines = engines
    }

    static func resetSiteEngines() {
        siteEngines = [:]
        protectedVideoSites = []
        NotificationCenter.default.post(name: didChangeNotification, object: nil)
    }

    @objc static func removeRule(forURLString urlString: String) {
        guard let site = site(forURLString: urlString) else { return }
        var engines = siteEngines
        engines[site] = nil
        siteEngines = engines
    }

    private static func invalidatePolicy() {
        cachedPolicy.withLock { $0 = nil }
    }
}

// MARK: - BrowserProtectedMediaAction

/// What a failed protected video does to its Chromium page.
@objc enum BrowserProtectedMediaAction: Int {
    case ignore
    /// A prompt offers WebKit.
    case offer
    /// The page moves to WebKit, and its site is remembered.
    case moveToWebKit

    var name: String {
        switch self {
        case .ignore: "ignore"
        case .offer: "offer"
        case .moveToWebKit: "move to WebKit"
        }
    }
}

extension BrowserPageEnginePolicy {
    /// The action for a page whose protected video failed in Chromium. Pages
    /// without protected video never get here: every report needs a key system
    /// the page asked for and, in the renderer, a video on the page.
    @objc static func protectedMediaAction(
        forURLString urlString: String,
        keySystem: String,
        reason: String,
        notAskedAgain: Set<String>,
    ) -> BrowserProtectedMediaAction {
        let action = decideProtectedMediaAction(
            forURLString: urlString,
            keySystem: keySystem,
            reason: reason,
            notAskedAgain: notAskedAgain,
        )
        protectedMediaLog.info(
            "Protected media failed (\(reason, privacy: .public), \(keySystem, privacy: .public)): \(action.name, privacy: .public)",
        )
        return action
    }

    static func decideProtectedMediaAction(
        forURLString urlString: String,
        keySystem: String,
        reason: String,
        notAskedAgain: Set<String>,
    ) -> BrowserProtectedMediaAction {
        switch policy.protectedMediaAction(
            urlString: urlString, keySystem: keySystem, reason: reason, notAskedAgain: Array(notAskedAgain),
        ) {
        case .ignore: .ignore
        case .offer: .offer
        case .moveToWebKit: .moveToWebKit
        }
    }

    /// Opens the page's site in WebKit from now on, while
    /// `movesProtectedVideoToWebKit` is on, and moves its other open pages.
    @objc static func rememberProtectedVideoSite(forURLString urlString: String) {
        guard let site = site(forURLString: urlString), !protectedVideoSites.contains(site) else { return }
        protectedVideoSites.insert(site)
        NotificationCenter.default.post(name: didChangeNotification, object: nil)
    }
}

private let protectedMediaLog = Logger(subsystem: "com.levochkaa.OpenArc", category: "ProtectedVideo")
