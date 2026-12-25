// BrowserContentBlocking.swift

import Foundation

// MARK: - BrowserFilterListKind

/// The filter lists behind the built-in blocker, one per setting.
enum BrowserFilterListKind: String, CaseIterable, Codable {
    case ads
    case trackers
    case cookieBanners

    // MARK: Internal

    /// The lists behind the setting for the person's languages.
    var sources: [BrowserFilterListSource] {
        sources(forLanguages: Locale.preferredLanguages)
    }

    /// The lists behind the setting. EasyList leaves out the ad networks of
    /// Russian-speaking countries, such as the ones video players there
    /// rotate through, so ads add RU AdList for a person who reads one of
    /// their languages.
    func sources(forLanguages languages: [String]) -> [BrowserFilterListSource] {
        switch self {
        case .ads:
            let codes = languages.compactMap { (Locale(identifier: $0) as NSLocale).languageCode }
            return coreContentBlockingUsesRegionalAds(languages: codes) ? [.easyList, .ruAdList] : [.easyList]
        case .trackers:
            return [.easyPrivacy]
        case .cookieBanners:
            return [.easyListCookie]
        }
    }
}

// MARK: - BrowserFilterListSource

/// One filter list a setting blocks with: where it downloads from and the
/// copy the app ships.
struct BrowserFilterListSource: Hashable {
    static let easyList = BrowserFilterListSource(
        fileName: "ads",
        listName: "EasyList",
        downloadURL: URL(string: "https://easylist.to/easylist/easylist.txt")!,
        bundledResourceName: "filter-list-easylist",
    )
    static let ruAdList = BrowserFilterListSource(
        fileName: "ads-ruadlist",
        listName: "RU AdList",
        downloadURL: URL(string: "https://easylist-downloads.adblockplus.org/advblock.txt")!,
        bundledResourceName: "filter-list-ruadlist",
    )
    static let easyPrivacy = BrowserFilterListSource(
        fileName: "trackers",
        listName: "EasyPrivacy",
        downloadURL: URL(string: "https://easylist.to/easylist/easyprivacy.txt")!,
        bundledResourceName: "filter-list-easyprivacy",
    )
    static let easyListCookie = BrowserFilterListSource(
        fileName: "cookieBanners",
        listName: "EasyList Cookie List",
        downloadURL: URL(string: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt")!,
        bundledResourceName: "filter-list-easylist-cookie",
    )

    /// The name its download and metadata are kept under.
    let fileName: String
    /// The list's name, as its authors call it.
    let listName: String
    let downloadURL: URL
    /// The copy that ships in the app, used until the first download.
    let bundledResourceName: String
}

// MARK: - BrowserContentBlockingSettings

/// What the built-in blocker blocks, and the sites where it stays out.
struct BrowserContentBlockingSettings: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case blocksAds
        case blocksTrackers
        case blocksCookieBanners
        case allowedSites
        case allowedSitesByKind
    }

    // MARK: Internal

    var blocksAds = true
    var blocksTrackers = true
    var blocksCookieBanners = true
    /// Sites allowed to show ads, by host without `www.`; each covers its subdomains.
    private(set) var allowedSites = [String]()
    /// Sites where one list stays out, by list; each site covers its subdomains.
    private(set) var allowedSitesByKind = [String: [String]]()

    var enabledKinds: [BrowserFilterListKind] {
        BrowserFilterListKind.allCases.filter(blocks)
    }

    var isEnabled: Bool { !enabledKinds.isEmpty }

    /// The settings as the core reads them.
    var core: CoreContentBlockingSettings {
        CoreContentBlockingSettings(
            blocksAds: blocksAds,
            blocksTrackers: blocksTrackers,
            blocksCookieBanners: blocksCookieBanners,
            allowedSites: allowedSites,
            allowedSitesByKind: allowedSitesByKind.map { CoreAllowedSites(kind: $0.key, sites: $0.value) },
        )
    }

    init() {}

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.blocksAds = try container.decodeIfPresent(Bool.self, forKey: .blocksAds) ?? true
        self.blocksTrackers = try container.decodeIfPresent(Bool.self, forKey: .blocksTrackers) ?? true
        self.blocksCookieBanners = try container.decodeIfPresent(Bool.self, forKey: .blocksCookieBanners) ?? true
        self.allowedSites = try container.decodeIfPresent([String].self, forKey: .allowedSites) ?? []
        self.allowedSitesByKind = try container.decodeIfPresent(
            [String: [String]].self, forKey: .allowedSitesByKind,
        ) ?? [:]
    }

    init(_ core: CoreContentBlockingSettings) {
        apply(core)
    }

    /// The site a page's allowance is kept under: its host without `www.`.
    /// Nil for pages that are not on the web.
    static func siteKey(forURLString urlString: String) -> String? {
        coreContentBlockingSiteKey(url: urlString)
    }

    func blocks(_ kind: BrowserFilterListKind) -> Bool {
        switch kind {
        case .ads: blocksAds
        case .trackers: blocksTrackers
        case .cookieBanners: blocksCookieBanners
        }
    }

    mutating func setBlocks(_ kind: BrowserFilterListKind, _ on: Bool) {
        switch kind {
        case .ads: blocksAds = on
        case .trackers: blocksTrackers = on
        case .cookieBanners: blocksCookieBanners = on
        }
    }

    /// The lists that apply to a page: the ones turned on, less those its site allows.
    func enabledKinds(forURLString urlString: String) -> [BrowserFilterListKind] {
        coreContentBlockingKinds(settings: core, url: urlString).map(BrowserFilterListKind.init)
    }

    /// Whether a list stays out of the page's site, by itself; `isAllowed(urlString:)` covers all lists.
    func isAllowed(_ kind: BrowserFilterListKind, urlString: String) -> Bool {
        coreContentBlockingIsKindAllowed(settings: core, kind: kind.core, url: urlString)
    }

    /// Lets one list block on the page's site again, or keeps it out there.
    mutating func setAllowed(_ allowed: Bool, kind: BrowserFilterListKind, urlString: String) {
        apply(coreContentBlockingSetKindAllowed(settings: core, allowed: allowed, kind: kind.core, url: urlString))
    }

    /// Whether the list against popups and widgets on pages, while it is on, blocks on the page's site.
    func blocksAnnoyances(urlString: String) -> Bool {
        coreContentBlockingBlocksAnnoyances(settings: core, url: urlString)
    }

    mutating func setAnnoyancesAllowed(_ allowed: Bool, urlString: String) {
        apply(coreContentBlockingSetAnnoyancesAllowed(settings: core, allowed: allowed, url: urlString))
    }

    /// Whether the page's site may not open windows without a tap, while that is blocked.
    func blocksPopups(urlString: String) -> Bool {
        coreContentBlockingBlocksPopups(settings: core, url: urlString)
    }

    mutating func setPopupsAllowed(_ allowed: Bool, urlString: String) {
        apply(coreContentBlockingSetPopupsAllowed(settings: core, allowed: allowed, url: urlString))
    }

    /// The allowed site that covers the host, if any.
    func allowedSite(coveringHost host: String) -> String? {
        coreContentBlockingAllowedSite(settings: core, host: host)
    }

    func isAllowed(urlString: String) -> Bool {
        coreContentBlockingIsAllowed(settings: core, url: urlString)
    }

    /// Allows ads on the page's site, or blocks them again there, also when
    /// an allowance for a parent domain covered it.
    mutating func setAllowed(_ allowed: Bool, urlString: String) {
        apply(coreContentBlockingSetAllowed(settings: core, allowed: allowed, url: urlString))
    }

    mutating func removeAllowedSite(_ site: String) {
        apply(coreContentBlockingRemoveAllowedSite(settings: core, site: site))
    }

    private mutating func apply(_ core: CoreContentBlockingSettings) {
        blocksAds = core.blocksAds
        blocksTrackers = core.blocksTrackers
        blocksCookieBanners = core.blocksCookieBanners
        allowedSites = core.allowedSites
        allowedSitesByKind = Dictionary(
            core.allowedSitesByKind.map { ($0.kind, $0.sites) },
            uniquingKeysWith: { first, _ in first },
        )
    }
}

extension BrowserFilterListKind {
    init(_ core: CoreFilterListKind) {
        self =
            switch core {
            case .ads: .ads
            case .trackers: .trackers
            case .cookieBanners: .cookieBanners
            }
    }

    var core: CoreFilterListKind {
        switch self {
        case .ads: .ads
        case .trackers: .trackers
        case .cookieBanners: .cookieBanners
        }
    }
}

// MARK: - BrowserContentBlocker

/// The blocker both page engines ask: the settings and a ready engine per
/// filter list. Chromium asks from its network thread, so it is safe from any
/// thread; the Rust core keeps its state (`Core/openarc-core/src/content_blocking/blocker.rs`).
final class BrowserContentBlocker: Sendable {
    // MARK: Internal

    static let shared = BrowserContentBlocker()

    let core = CoreContentBlocker()

    /// Scripts by the core's key; an empty one hides nothing.
    private let scripts = BrowserMutex([String: String]())

    var settings: BrowserContentBlockingSettings {
        BrowserContentBlockingSettings(core.settings())
    }

    /// Adds the CSS as an adopted style sheet, which the page's own markup
    /// and content security policy leave alone.
    static func script(addingStyleSheet css: String) -> String {
        coreContentBlockingScript(css: css)
    }

    func update(settings: BrowserContentBlockingSettings) {
        core.update(settings: settings.core)
    }

    func install(_ engine: BrowserFilterEngine?, for kind: BrowserFilterListKind) {
        core.install(kind: kind.core, engine: engine?.core)
    }

    func hasEngine(for kind: BrowserFilterListKind) -> Bool {
        core.hasEngine(kind: kind.core)
    }

    /// Whether a page's request should not load. `documentURLString` is the
    /// tab's page, whose site may be allowed; requests of pages that are not
    /// on the web, such as the browser's own, always load.
    func shouldBlock(
        urlString: String,
        sourceURLString: String?,
        documentURLString: String,
        type: BrowserFilterResourceTypes,
    ) -> Bool {
        core.shouldBlock(
            url: urlString,
            sourceUrl: sourceURLString,
            documentUrl: documentURLString,
            kind: type.rawValue,
        )
    }

    /// CSS that hides the lists' elements in a frame. A frame inside a page
    /// gets only the rules written for its site.
    func hidingStyleSheet(frameURLString: String, documentURLString: String, isMainFrame: Bool) -> String {
        core.hidingStyleSheet(frameUrl: frameURLString, documentUrl: documentURLString, isMainFrame: isMainFrame)
    }

    /// A script that adds the hiding CSS to a new document, or nil when it hides nothing. Scripts run to
    /// hundreds of kilobytes, so the ones the core made stay here under its key instead of crossing again.
    func hidingScript(frameURLString: String, documentURLString: String, isMainFrame: Bool) -> String? {
        guard let key = core.hidingScriptKey(
            frameUrl: frameURLString,
            documentUrl: documentURLString,
            isMainFrame: isMainFrame,
        ) else { return nil }
        if let cached = scripts.withLock({ $0[key] }) {
            return cached.isEmpty ? nil : cached
        }
        let script = core.hidingScript(
            frameUrl: frameURLString,
            documentUrl: documentURLString,
            isMainFrame: isMainFrame,
        ) ?? ""
        scripts.withLock {
            if $0.count > 64 {
                $0.removeAll()
            }
            $0[key] = script
        }
        return script.isEmpty ? nil : script
    }
}

// MARK: - BrowserContentBlockingBridge

/// The blocker for the Chromium engine's Objective-C++ side.
@objc final class BrowserContentBlockingBridge: NSObject {
    /// Chromium's resource types, as the Chrome engine numbers them (Chromium's ResourceType).
    static func resourceType(forEngineType type: Int) -> BrowserFilterResourceTypes? {
        coreFilterResourceType(engineType: Int32(clamping: type)).map(BrowserFilterResourceTypes.init(rawValue:))
    }

    /// Called on the engine's network thread for each request a page makes.
    @objc static func shouldBlockRequest(
        _ urlString: String,
        sourceURLString: String?,
        documentURLString: String,
        resourceType: Int,
    ) -> Bool {
        guard let type = Self.resourceType(forEngineType: resourceType) else { return false }
        return BrowserContentBlocker.shared.shouldBlock(
            urlString: urlString,
            sourceURLString: sourceURLString,
            documentURLString: documentURLString,
            type: type,
        )
    }

    @objc static func hidingScript(
        forFrameURLString frameURLString: String,
        documentURLString: String,
        isMainFrame: Bool,
    ) -> String? {
        BrowserContentBlocker.shared.hidingScript(
            frameURLString: frameURLString,
            documentURLString: documentURLString,
            isMainFrame: isMainFrame,
        )
    }
}
