// BrowserSiteDarkMode.swift

import Foundation
#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

// MARK: - BrowserSiteDarkMode

/// Adaptive Dark Mode: while it is on and OpenArc's appearance is dark,
/// websites show dark, even ones without a dark theme, except the sites
/// turned off for it. Kept on this device; the Mac and the iOS app share it.
@MainActor final class BrowserSiteDarkMode {
    static let shared = BrowserSiteDarkMode()
    /// Posted when Adaptive Dark Mode, a site's exception or the appearance changes.
    static let didChange = Notification.Name("BrowserSiteDarkMode.didChange")

    private static let enabledKey = "browser.adaptiveDarkMode.enabled"
    private static let excludedKey = "browser.adaptiveDarkMode.excludedHosts"

    /// Whether OpenArc's appearance is dark now.
    var isAppearanceDark: () -> Bool = {
        #if os(macOS)
            NSApp?.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        #else
            UIApplication.shared
.connectedScenes
.lazy
.compactMap { $0 as? UIWindowScene }
.first?
                .traitCollection
.userInterfaceStyle == .dark
        #endif
    }

    var isEnabled: Bool {
        didSet {
            guard isEnabled != oldValue else { return }
            defaults.set(isEnabled, forKey: Self.enabledKey)
            changed()
        }
    }

    private let defaults: UserDefaults
    private var excludedHosts: Set<String>
    /// The appearance the last change was posted for.
    private var lastAppearanceDark: Bool?

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.isEnabled = defaults.bool(forKey: Self.enabledKey)
        self.excludedHosts = Set(defaults.stringArray(forKey: Self.excludedKey) ?? [])
    }

    static func host(of urlString: String) -> String? {
        guard let host = URL(string: urlString)?.host?.lowercased(), !host.isEmpty else { return nil }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// On for the site, whatever the appearance.
    func isOn(forURLString urlString: String) -> Bool {
        guard isEnabled, let host = Self.host(of: urlString) else { return false }
        return !excludedHosts.contains(host)
    }

    /// The site's pages show dark now.
    func showsDark(forURLString urlString: String) -> Bool {
        isOn(forURLString: urlString) && isAppearanceDark()
    }

    /// Turns Adaptive Dark Mode on for the site: everywhere when it was off,
    /// or back from the site's exception; or turns it off for the site.
    func toggle(forURLString urlString: String) {
        guard let host = Self.host(of: urlString) else { return }
        if !isEnabled {
            excludedHosts.remove(host)
            saveExcludedHosts()
            isEnabled = true
            return
        }
        if excludedHosts.remove(host) == nil {
            excludedHosts.insert(host)
        }
        saveExcludedHosts()
        changed()
    }

    /// What a WebKit document reads as it starts, to turn dark before it
    /// draws: `__openArcAdaptiveDarkMode.boot`'s argument as JSON.
    func bootConfiguration() -> String {
        let configuration: [String: Any] = [
            "enabled": isEnabled,
            "dark": isAppearanceDark(),
            "excludedHosts": excludedHosts.sorted(),
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: configuration, options: [.sortedKeys]) else {
            return "{}"
        }
        return String(decoding: data, as: UTF8.self)
    }

    /// The appearance may have changed: pages follow it when it did.
    func appearanceChanged() {
        let dark = isAppearanceDark()
        guard dark != lastAppearanceDark else { return }
        lastAppearanceDark = dark
        if isEnabled { changed() }
    }

    private func saveExcludedHosts() {
        defaults.set(excludedHosts.sorted(), forKey: Self.excludedKey)
    }

    private func changed() {
        NotificationCenter.default.post(name: Self.didChange, object: self)
    }
}
