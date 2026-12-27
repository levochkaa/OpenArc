// BrowserMobileSiteSettings.swift

import Foundation

// MARK: - BrowserMobileSiteSettings

/// Choices the phone keeps per site (`www.` is the same site).
enum BrowserMobileSiteSettings {
    private static let keepsBarKey = "BrowserMobileSiteSettings.keepsBarExpanded"

    /// Whether scrolling the site's pages collapses the bottom bar.
    static func collapsesBar(onPage urlString: String?, defaults: UserDefaults = .standard) -> Bool {
        guard let host = BrowserMobileFavicons.host(forPage: urlString ?? "") else { return true }
        return !(defaults.stringArray(forKey: keepsBarKey) ?? []).contains(host)
    }

    static func setCollapsesBar(_ collapses: Bool, host: String, defaults: UserDefaults = .standard) {
        var hosts = Set(defaults.stringArray(forKey: keepsBarKey) ?? [])
        if collapses { hosts.remove(host) } else { hosts.insert(host) }
        defaults.set(hosts.sorted(), forKey: keepsBarKey)
    }

    /// The page menu's switches for `host`. `didChangeBlocking`: the open page still shows what was blocked before.
    @MainActor static func switches(
        host: String, defaults: UserDefaults = .standard, didChangeBlocking: @escaping () -> Void,
    ) -> [BrowserMobilePagePanel.Switch] {
        let page = "https://\(host)/"
        let settings = BrowserMobileContentBlocking.settings(defaults)
        let blocked = settings.enabledKinds(forURLString: page)
        // A list turned off in Settings stays off everywhere.
        var switches = BrowserFilterListKind.mobileOrder.map { kind in
            BrowserMobilePagePanel.Switch(
                title: kind.mobileTitle, symbol: kind.mobileSymbol,
                identifier: "browser.siteSettings.block.\(kind.rawValue)",
                isOn: blocked.contains(kind), isEnabled: settings.blocks(kind), isBlocking: true,
            ) { isOn in
                BrowserMobileContentBlocking.setBlocks(kind, isOn, onPage: page, defaults: defaults)
                didChangeBlocking()
            }
        }
        let hidesAnnoyances = BrowserMobileFilter.annoyances.enabled(defaults)
        switches.append(.init(
            title: BrowserMobileFilter.annoyances.title, symbol: "macwindow",
            identifier: "browser.siteSettings.block.annoyances",
            isOn: hidesAnnoyances && settings.blocksAnnoyances(urlString: page), isEnabled: hidesAnnoyances,
            isBlocking: true,
        ) { isOn in
            BrowserMobileContentBlocking.update(defaults) { $0.setAnnoyancesAllowed(!isOn, urlString: page) }
            didChangeBlocking()
        })
        switches.append(.init(
            title: String(mobile: "Block Pop-ups"), symbol: "rectangle.on.rectangle",
            identifier: "browser.siteSettings.block.popups",
            isOn: !BrowserMobileContentBlocking.opensWindows(onPage: page, defaults: defaults),
            isEnabled: BrowserMobilePrivacy.enabled(BrowserMobilePrivacy.popups, defaults: defaults),
            isBlocking: true,
        ) { isOn in
            BrowserMobileContentBlocking.update(defaults) { $0.setPopupsAllowed(!isOn, urlString: page) }
            didChangeBlocking()
        })
        // On for this site; turned on here while Adaptive Dark Mode is off, it turns on everywhere.
        switches.append(.init(
            title: String(mobile: "Adaptive Dark Mode"), symbol: "moon.fill",
            identifier: "browser.siteSettings.adaptiveDarkMode",
            isOn: BrowserSiteDarkMode.shared.isOn(forURLString: page),
        ) { isOn in
            let darkMode = BrowserSiteDarkMode.shared
            if isOn != darkMode.isOn(forURLString: page) { darkMode.toggle(forURLString: page) }
        })
        switches.append(.init(
            title: String(mobile: "Collapse Bottom Bar"), symbol: "iphone.gen3",
            identifier: "browser.siteSettings.collapseBar",
            isOn: collapsesBar(onPage: page, defaults: defaults),
        ) { setCollapsesBar($0, host: host, defaults: defaults) })
        return switches
    }
}

// MARK: - BrowserFilterListKind + Mobile

extension BrowserFilterListKind {
    /// The order the phone lists the blocker's switches in.
    static let mobileOrder: [Self] = [.ads, .cookieBanners, .trackers]

    var mobileTitle: String {
        switch self {
        case .ads: String(mobile: "Block Ads")
        case .cookieBanners: String(mobile: "Block Cookie Banners")
        case .trackers: String(mobile: "Block Trackers")
        }
    }

    var mobileSymbol: String {
        switch self {
        case .ads: "hand.raised.fill"
        case .cookieBanners: "rectangle.bottomthird.inset.filled"
        case .trackers: "eyeglasses"
        }
    }
}
