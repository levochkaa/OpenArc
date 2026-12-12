// BrowserHandoff.swift

import AppIntents
import AppKit

// MARK: - BrowserHandoff

/// Handoff: the key window offers its shown page to the person's other
/// devices, and a page handed over from them opens here. Incognito windows
/// and pages that are not on the web offer nothing.
@MainActor enum BrowserHandoff {
    /// The address a window offers, or nil when it offers none.
    static func offeredURL(urlString: String?, isIncognito: Bool) -> URL? {
        guard !isIncognito, let urlString, let url = URL(string: urlString),
              ["http", "https"].contains(url.scheme?.lowercased() ?? ""), url.host?.isEmpty == false
        else { return nil }
        return url
    }

    /// Keeps the window's activity on its shown page; AppKit offers the key
    /// window's one.
    static func update(_ window: NSWindow, title: String, url: URL?, tabID: String?) {
        guard let url else {
            window.userActivity?.invalidate()
            window.userActivity = nil
            return
        }
        let activity = window.userActivity ?? NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
        activity.webpageURL = url
        activity.title = title
        activity.isEligibleForHandoff = true
        activity.isEligibleForSearch = false
        activity.needsSave = true
        // Siri reads the page this names when asked about what is on the screen.
        if #available(macOS 15.2, *) {
            activity.appEntityIdentifier = tabID.map { EntityIdentifier(for: BrowserPageEntity.self, identifier: $0) }
        }
        if window.userActivity !== activity {
            window.userActivity = activity
        }
        if window.isKeyWindow {
            activity.becomeCurrent()
        }
    }

    /// The page handed over from another device, when the activity is one.
    static func handedOverURL(_ activity: NSUserActivity) -> URL? {
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL,
              ["http", "https"].contains(url.scheme?.lowercased() ?? "")
        else { return nil }
        return url
    }
}
