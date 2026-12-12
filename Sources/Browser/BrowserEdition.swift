// BrowserEdition.swift

import Foundation

// MARK: - BrowserEdition

/// The release edition this bundle is: which engines it carries besides WebKit (docs/releasing.md).
/// `script/release_edition.sh` writes it into Info.plist; a bundle without the key, as every local build is, is `full`.
/// `chrome` is the default one: the website's download. Settings picks the edition updates install
/// (`BrowserUserPreferencesStore.updateEdition`), this one by default.
enum BrowserEdition: String, CaseIterable, Identifiable {
    case chrome
    case full
    case ladybird
    case webkit

    // MARK: Internal

    static let infoPlistKey = "OpenArcEdition"

    static let current = BrowserEdition(infoDictionary: Bundle.main.infoDictionary)

    /// The editions Settings offers for updates: those this Mac runs (`coreEditionMinimumSystemVersion`), and the
    /// installed one.
    static var offeredHere: [BrowserEdition] {
        allCases.filter { $0 == current || $0.runsHere }
    }

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .chrome: BrowserStrings.updateEditionChrome
        case .full: BrowserStrings.updateEditionFull
        case .ladybird: BrowserStrings.updateEditionLadybird
        case .webkit: BrowserStrings.updateEditionWebKit
        }
    }

    /// Whether this Mac meets the macOS the edition needs: the Ladybird edition needs Ladybird's.
    var runsHere: Bool {
        let minimum = coreEditionMinimumSystemVersion(edition: rawValue)
        return BrowserSystemVersion.isAtLeast(Int(minimum.major), Int(minimum.minor), Int(minimum.patch))
    }

    /// An unknown value reads as `full`, whose feed every bundle can install.
    init(infoDictionary: [String: Any]?) {
        let value = (infoDictionary?[Self.infoPlistKey] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        self = value.flatMap(BrowserEdition.init(rawValue:)) ?? .full
    }

    /// The edition saved in Settings. `cef`, an edition of builds from before the Chrome engine replaced CEF, reads as
    /// `chrome`, which took its place; an unknown value reads as nil.
    init?(storedValue: String) {
        if storedValue == "cef" {
            self = .chrome
        } else {
            self.init(rawValue: storedValue)
        }
    }
}

// MARK: - BrowserUpdateFeed

/// The Sparkle feed the app reads: `channel=beta` for the Beta channel, and `edition=<name>`, so the server serves that
/// edition's appcast. Every edition names itself: a feed without an edition is what builds from before the Chrome
/// engine replaced CEF read, and the server serves them the default edition without deltas. While the chosen edition
/// differs from the installed one, `from=<installed>` asks the server to leave out the appcast's deltas: they patch the
/// chosen edition's earlier builds, not this bundle.
enum BrowserUpdateFeed {
    static func url(
        configured: URL,
        channel: BrowserUpdateChannel,
        edition: BrowserEdition,
        installed: BrowserEdition? = nil,
    ) -> URL? {
        let installed = installed ?? edition
        var components = URLComponents(url: configured, resolvingAgainstBaseURL: false)
        var queryItems = components?.queryItems ?? []
        queryItems.removeAll { ["channel", "edition", "from"].contains($0.name) }
        if channel == .beta {
            queryItems.append(URLQueryItem(name: "channel", value: "beta"))
        }
        queryItems.append(URLQueryItem(name: "edition", value: edition.rawValue))
        if installed != edition {
            queryItems.append(URLQueryItem(name: "from", value: installed.rawValue))
        }
        components?.queryItems = queryItems
        return components?.url
    }
}
