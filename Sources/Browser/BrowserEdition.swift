// BrowserEdition.swift

import Foundation

// MARK: - BrowserEdition

/// The release edition this bundle is: which engines it carries besides WebKit (docs/releasing.md).
/// `script/release_edition.sh` writes it into Info.plist; a bundle without the key, as every local build is, is `full`.
/// `cef` is the standard one: the website's download, and what apps without an edition setting update to. Settings
/// picks the edition updates install (`BrowserUserPreferencesStore.updateEdition`), this one by default.
enum BrowserEdition: String, CaseIterable, Identifiable {
    case cef
    case full
    case chrome
    case ladybird
    case webkit

    // MARK: Internal

    static let infoPlistKey = "OpenArcEdition"

    static let current = BrowserEdition(infoDictionary: Bundle.main.infoDictionary)

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .cef: BrowserStrings.updateEditionCEF
        case .full: BrowserStrings.updateEditionFull
        case .chrome: BrowserStrings.updateEditionChrome
        case .ladybird: BrowserStrings.updateEditionLadybird
        case .webkit: BrowserStrings.updateEditionWebKit
        }
    }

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
/// cef, so the server serves that edition's appcast. A feed without an edition serves cef, which is what apps from
/// before editions read too. While the chosen edition differs from the installed one, `from=<installed>` asks the
/// server to leave out the appcast's deltas: they patch the chosen edition's earlier builds, not this bundle.
enum BrowserUpdateFeed {
    static func url(
        configured: URL,
        channel: BrowserUpdateChannel,
        edition: BrowserEdition,
        installed: BrowserEdition? = nil,
    ) -> URL? {
        let installed = installed ?? edition
        guard channel == .beta || edition != .cef || installed != edition else {
            return configured
        }

        var components = URLComponents(url: configured, resolvingAgainstBaseURL: false)
        var queryItems = components?.queryItems ?? []
        queryItems.removeAll { ["channel", "edition", "from"].contains($0.name) }
        if channel == .beta {
            queryItems.append(URLQueryItem(name: "channel", value: "beta"))
        }
        if edition != .cef {
            queryItems.append(URLQueryItem(name: "edition", value: edition.rawValue))
        }
        if installed != edition {
            queryItems.append(URLQueryItem(name: "from", value: installed.rawValue))
        }
        components?.queryItems = queryItems
        return components?.url
    }
}
