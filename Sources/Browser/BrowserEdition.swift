// BrowserEdition.swift

import Foundation

// MARK: - BrowserEdition

/// The release edition this bundle is: which engines it carries besides WebKit (docs/releasing.md).
/// `script/release_edition.sh` writes it into Info.plist; a bundle without the key, as every local build is, is `full`.
enum BrowserEdition: String, CaseIterable {
    case full
    case cef
    case chromium
    case ladybird
    case webkit

    // MARK: Internal

    static let infoPlistKey = "OpenArcEdition"

    static let current = BrowserEdition(infoDictionary: Bundle.main.infoDictionary)

    /// An unknown value reads as `full`, whose feed every bundle can install.
    init(infoDictionary: [String: Any]?) {
        let value = (infoDictionary?[Self.infoPlistKey] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        self = value.flatMap(BrowserEdition.init(rawValue:)) ?? .full
    }
}

// MARK: - BrowserUpdateFeed

/// The Sparkle feed the app reads: `channel=beta` for the Beta channel, and `edition=<name>` for an edition other than
/// full, so the server serves that edition's appcast and the app keeps updating within it. The server serves betas,
/// which ship only the full edition, to every edition.
enum BrowserUpdateFeed {
    static func url(configured: URL, channel: BrowserUpdateChannel, edition: BrowserEdition) -> URL? {
        guard channel == .beta || edition != .full else {
            return configured
        }

        var components = URLComponents(url: configured, resolvingAgainstBaseURL: false)
        var queryItems = components?.queryItems ?? []
        queryItems.removeAll { $0.name == "channel" || $0.name == "edition" }
        if channel == .beta {
            queryItems.append(URLQueryItem(name: "channel", value: "beta"))
        }
        if edition != .full {
            queryItems.append(URLQueryItem(name: "edition", value: edition.rawValue))
        }
        components?.queryItems = queryItems
        return components?.url
    }
}
