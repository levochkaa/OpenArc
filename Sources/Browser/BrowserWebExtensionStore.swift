// BrowserWebExtensionStore.swift

import Foundation

// MARK: - BrowserWebExtensionSource

/// Where an extension came from, which decides how it installs and updates.
enum BrowserWebExtensionSource: String, Codable {
    case chromeWebStore
    case firefoxAddons
    /// Installed by Chromium in the Mac profile; WebKit pages load it read-only.
    case chromiumProfile

    var core: CoreWebExtensionSource {
        switch self {
        case .chromeWebStore: .chromeWebStore
        case .firefoxAddons: .firefoxAddons
        case .chromiumProfile: .chromiumProfile
        }
    }

    // MARK: Internal

    init(_ core: CoreWebExtensionSource) {
        self =
            switch core {
            case .chromeWebStore: .chromeWebStore
            case .firefoxAddons: .firefoxAddons
            case .chromiumProfile: .chromiumProfile
            }
    }
}

// MARK: - BrowserWebExtensionStoreItem

/// An extension's page in a store: the Chrome Web Store's ID, or an AMO slug,
/// numeric ID or GUID. The rules live in the Rust core (`extensions::store`).
struct BrowserWebExtensionStoreItem: Equatable {
    /// The Chromium version WebKit pages name to Google's update service,
    /// which serves only packages that run on it.
    static let chromiumVersion = coreWebExtensionChromiumVersion()

    let source: BrowserWebExtensionSource
    let identifier: String

    /// The package's address: Google's update service for the Chrome Web
    /// Store, the add-on's API record for AMO.
    var metadataURL: URL? {
        coreWebExtensionMetadataUrl(item: core).flatMap(URL.init(string:))
    }

    var core: CoreWebExtensionStoreItem {
        CoreWebExtensionStoreItem(source: source.core, identifier: identifier)
    }

    /// The item a store page shows; nil for other pages.
    init?(pageURL url: URL) {
        guard let item = coreWebExtensionStoreItem(pageUrl: url.absoluteString) else { return nil }
        self.init(source: BrowserWebExtensionSource(item.source), identifier: item.identifier)
    }

    init(source: BrowserWebExtensionSource, identifier: String) {
        self.source = source
        self.identifier = identifier
    }

    static func isChromeID(_ string: String) -> Bool {
        coreWebExtensionIsChromeId(text: string)
    }

    /// AMO slugs are letters, digits, `-` and `_`; numeric IDs and GUIDs
    /// (`name@domain` or `{uuid}`) name the same add-ons.
    static func isAddonSlug(_ string: String) -> Bool {
        coreWebExtensionIsAddonSlug(text: string)
    }

    static func chromeDownloadURL(id: String) -> URL? {
        coreWebExtensionChromeDownloadUrl(id: id).flatMap(URL.init(string:))
    }

    /// One request asks about every installed Chrome Web Store extension.
    static func chromeUpdateCheckURL(versions: [(id: String, version: String)]) -> URL? {
        coreWebExtensionChromeUpdateCheckUrl(versions: versions.map { CoreWebExtensionVersion(
            id: $0.id,
            version: $0.version,
        ) })
        .flatMap(URL.init(string:))
    }

    static func amoAddonURL(_ identifier: String) -> URL? {
        coreWebExtensionAmoAddonUrl(identifier: identifier).flatMap(URL.init(string:))
    }

    /// Whether a download may come from this address: HTTPS on Google's or
    /// Mozilla's hosts.
    static func isTrustedDownload(_ url: URL?, source: BrowserWebExtensionSource) -> Bool {
        guard let url else { return false }
        return coreWebExtensionIsTrustedDownload(url: url.absoluteString, source: source.core)
    }
}

// MARK: - BrowserAMOAddon

/// The parts of an AMO add-on record an install needs.
struct BrowserAMOAddon: Equatable {
    struct Version: Equatable {
        let version: String
        let file: File
    }

    struct File: Equatable {
        let url: URL
        let hash: String
        let size: Int?
    }

    let guid: String
    let slug: String
    let currentVersion: Version

    static func decode(_ data: Data) throws -> BrowserAMOAddon {
        let addon = try coreWebExtensionAmoAddon(data: data)
        guard let url = URL(string: addon.fileUrl) else { throw CoreAmoAddonError.Unreadable }
        return BrowserAMOAddon(
            guid: addon.guid,
            slug: addon.slug,
            currentVersion: Version(
                version: addon.version,
                file: File(url: url, hash: addon.fileHash, size: addon.fileSize.map(Int.init)),
            ),
        )
    }
}

// MARK: - BrowserChromeUpdateResponse

/// Google's update service answer: per extension, a newer version and its
/// package address, or nothing.
enum BrowserChromeUpdateResponse {
    struct Update: Equatable {
        let id: String
        let version: String
        let codebase: URL
        let sha256: String?
    }

    static func updates(from data: Data) -> [Update] {
        coreWebExtensionChromeUpdates(data: data).compactMap { update in
            URL(string: update.codebase).map {
                Update(id: update.id, version: update.version, codebase: $0, sha256: update.sha256)
            }
        }
    }
}

// MARK: - BrowserWebExtensionVersion

enum BrowserWebExtensionVersion {
    /// Dotted versions compare part by part, numbers as numbers: `4.9.135`
    /// is newer than `4.9.99`.
    static func isNewer(_ candidate: String, than installed: String) -> Bool {
        coreWebExtensionIsNewer(candidate: candidate, installed: installed)
    }
}

// MARK: - BrowserWebExtensionUpdateSchedule

/// Updates are checked on launch, about once a day.
struct BrowserWebExtensionUpdateSchedule: Equatable {
    static let standard = BrowserWebExtensionUpdateSchedule(interval: coreWebExtensionUpdateInterval())

    /// A little under a day, so a check on each morning's launch still runs.
    let interval: TimeInterval

    /// Due when never checked, a day has passed, or the clock went back.
    func isDue(lastCheck: Date?, now: Date) -> Bool {
        coreWebExtensionUpdateIsDue(
            lastCheck: lastCheck?.timeIntervalSinceReferenceDate,
            now: now.timeIntervalSinceReferenceDate,
            interval: interval,
        )
    }

    /// When the next check is due.
    func nextCheck(after lastCheck: Date?, now: Date) -> Date {
        Date(timeIntervalSinceReferenceDate: coreWebExtensionNextUpdateCheck(
            lastCheck: lastCheck?.timeIntervalSinceReferenceDate,
            now: now.timeIntervalSinceReferenceDate,
            interval: interval,
        ))
    }
}
