// BrowserMobileOtherAppAddress.swift

import Foundation

// MARK: - BrowserMobileOtherAppAddress

/// An address no browser page can show, such as `instagram://` or
/// `itms-appss://`: it goes to the app that registered its scheme.
enum BrowserMobileOtherAppAddress {
    /// Schemes the browser loads itself or refuses outright.
    private static let browserSchemes: Set = [
        "http", "https", "about", "data", "blob", "file", "javascript", "ftp", "ws", "wss", "view-source",
    ]

    /// Schemes whose system app asks the person itself or only starts a
    /// draft; a tap on such a link opens it without OpenArc asking first.
    private static let tapOpensSchemes: Set = ["tel", "facetime", "facetime-audio", "mailto", "sms"]

    static func matches(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased(), !scheme.isEmpty else { return false }
        return !browserSchemes.contains(scheme) && !scheme.hasPrefix("webkit")
    }

    /// Whether the address opens without a question: a tap on a call, mail
    /// or message link. A page's own redirect always asks.
    static func opensWithoutAsking(_ url: URL, isUserAction: Bool) -> Bool {
        isUserAction && tapOpensSchemes.contains(url.scheme?.lowercased() ?? "")
    }

    /// The question's text, naming the system app when the scheme is one of
    /// its own.
    static func question(for url: URL) -> String {
        let app: String? =
            switch url.scheme?.lowercased() {
            case "itms-apps", "itms-appss", "macappstore", "macappstores": "App Store"
            case "tel": String(localized: "Phone", table: "Mobile")
            case "facetime", "facetime-audio": "FaceTime"
            case "mailto": String(localized: "Mail", table: "Mobile")
            case "sms": String(localized: "Messages", table: "Mobile")
            case "maps": String(localized: "Maps", table: "Mobile")
            default: nil
            }
        guard let app else { return String(localized: "Open this page in another app?", table: "Mobile") }
        return String(format: String(localized: "Open this page in “%@”?", table: "Mobile"), app)
    }
}
