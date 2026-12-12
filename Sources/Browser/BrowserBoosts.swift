// BrowserBoosts.swift

import Combine
import Foundation

// MARK: - BrowserBoost

/// A site's own look and behavior: colors, a font, text size and case, its
/// own CSS and JavaScript, and the page elements the user hid by clicking
/// them. It applies to its host and the host's subdomains.
struct BrowserBoost: Codable, Equatable, Identifiable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case syncID
        case host
        case isEnabled
        case css
        case javaScript
        case zappedSelectors
        case title
        case colors
        case fontFamily
        case textCase
        case textZoom
        case scriptHeld
    }

    // MARK: Internal

    /// The selector that keeps icon fonts out of the font and case rules.
    static let textSelector = "*:not(i, .material-symbols-outlined, .material-icons)"

    /// The boost's identity across devices. A boost made again after a delete
    /// gets a new one, since a deleted identity never comes back.
    var syncID: String
    var host: String
    /// Turning a boost on here also lets its synced JavaScript run here.
    var isEnabled: Bool { didSet { if isEnabled { scriptHeld = false } } }
    var css: String
    var javaScript: String
    /// CSS selectors of hidden elements, in the order they were zapped.
    var zappedSelectors: [String]
    /// The name the user gave the Boost; nil shows the default name.
    var title: String?
    /// How the page's colors change; nil keeps the site's own.
    var colors: BrowserBoostColors?
    /// The family every text of the page takes; nil keeps the site's fonts.
    var fontFamily: String?
    var textCase: BrowserBoostTextCase?
    /// The page's size, 1 for the site's own.
    var textZoom: Double?
    /// JavaScript that came from another device and waits for this one: the
    /// boost stays off here until it is turned on here. Never synced.
    var scriptHeld = false

    var id: String { syncID }

    /// Off here because its JavaScript came from another device.
    var holdsScript: Bool { scriptHeld && !isEnabled }

    /// Something to add to pages, whether or not the boost is on.
    var hasContent: Bool { facts.hasContent }

    /// Colors, a font, a case or a size: what the editor's controls change.
    var hasStyle: Bool { facts.hasStyle }

    /// Nothing worth keeping: no content and no name of its own.
    var isEmpty: Bool { facts.isEmpty }

    /// The page's size, 1 when the site keeps its own.
    var zoom: Double { facts.zoom }

    /// The JavaScript pages run, empty while the boost is off.
    var activeJavaScript: String { facts.activeJavaScript }

    /// The rules every frame of the site gets, empty while the boost is off:
    /// the font and case, the user's CSS, then one rule per zapped element, so
    /// a selector the page does not accept drops only its own rule.
    var activeStylesheet: String { facts.activeStylesheet }

    /// The rules only the top document gets, empty while the boost is off:
    /// the page's size and its colors, which also reach the frames inside it.
    var activePageStylesheet: String { facts.activePageStylesheet }

    /// The color map the page's tint needs, nil while the boost is off or has none.
    var activeTintFilter: BrowserBoostTintFilter? { facts.activeTintFilter.map(BrowserBoostTintFilter.init) }

    /// What the core makes of the boost (`Core/openarc-core/src/boosts.rs`).
    var facts: CoreBoostFacts { coreBoostFacts(boost: core) }

    /// What sync carries besides the identity: the whole boost, name and styling included.
    var syncRecord: BrowserSyncBoostRecord {
        BrowserSyncBoostRecord(coreBoostSyncRecord(boost: core))
    }

    var core: CoreBoost {
        CoreBoost(
            syncId: syncID,
            host: host,
            isEnabled: isEnabled,
            css: css,
            javaScript: javaScript,
            zappedSelectors: zappedSelectors,
            title: title,
            colors: colors?.core,
            fontFamily: fontFamily,
            textCase: textCase?.core,
            textZoom: textZoom,
            scriptHeld: holdsScript,
        )
    }

    init(
        host: String,
        isEnabled: Bool = true,
        css: String = "",
        javaScript: String = "",
        zappedSelectors: [String] = [],
        title: String? = nil,
        colors: BrowserBoostColors? = nil,
        fontFamily: String? = nil,
        textCase: BrowserBoostTextCase? = nil,
        textZoom: Double? = nil,
        syncID: String = UUID().uuidString,
    ) {
        self.syncID = syncID
        self.host = host
        self.isEnabled = isEnabled
        self.css = css
        self.javaScript = javaScript
        self.zappedSelectors = zappedSelectors
        self.title = title
        self.colors = colors
        self.fontFamily = fontFamily
        self.textCase = textCase
        self.textZoom = textZoom
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        // Boosts saved before sync get an identity once; the store saves it.
        self.syncID = try container.decodeIfPresent(String.self, forKey: .syncID) ?? UUID().uuidString
        self.host = try container.decode(String.self, forKey: .host)
        self.isEnabled = try container.decodeIfPresent(Bool.self, forKey: .isEnabled) ?? true
        self.css = try container.decodeIfPresent(String.self, forKey: .css) ?? ""
        self.javaScript = try container.decodeIfPresent(String.self, forKey: .javaScript) ?? ""
        self.zappedSelectors = try container.decodeIfPresent([String].self, forKey: .zappedSelectors) ?? []
        // Fields a later version may shape differently are read leniently.
        self.title = try? container.decodeIfPresent(String.self, forKey: .title)
        self.colors = try? container.decodeIfPresent(BrowserBoostColors.self, forKey: .colors)
        self.fontFamily = try? container.decodeIfPresent(String.self, forKey: .fontFamily)
        self.textCase = (try? container.decodeIfPresent(String.self, forKey: .textCase))
            .flatMap(BrowserBoostTextCase.init(rawValue:))
        self.textZoom = try? container.decodeIfPresent(Double.self, forKey: .textZoom)
        self.scriptHeld = (try? container.decodeIfPresent(Bool.self, forKey: .scriptHeld)) ?? false
    }

    init(_ entry: BrowserSyncBoostEntry) {
        self.init(coreBoostFromSync(entry: entry.core))
    }

    init(_ core: CoreBoost) {
        self.init(
            host: core.host,
            isEnabled: core.isEnabled,
            css: core.css,
            javaScript: core.javaScript,
            zappedSelectors: core.zappedSelectors,
            title: core.title,
            colors: core.colors.map(BrowserBoostColors.init),
            fontFamily: core.fontFamily,
            textCase: core.textCase.map(BrowserBoostTextCase.init),
            textZoom: core.textZoom,
            syncID: core.syncId,
        )
        self.scriptHeld = core.scriptHeld
    }

    /// The site of a web address: its lowercased host without a trailing dot
    /// or a leading `www.`. Nil for other schemes.
    static func host(ofURLString urlString: String) -> String? {
        coreBoostHost(url: urlString)
    }

    /// A host as boosts store it, or nil when nothing is left.
    static func normalizedHost(_ host: String) -> String? {
        coreBoostNormalizedHost(host: host)
    }

    /// The host, then each parent domain: `a.b.c`, `b.c`, `c`.
    static func candidateHosts(forHost host: String) -> [String] {
        coreBoostCandidateHosts(host: host)
    }

    /// The name lists and the editor show.
    func displayTitle(defaultTitle: String) -> String {
        coreBoostDisplayTitle(title: title) ?? defaultTitle
    }

    /// Keeps the content and name, and drops every edit of the editor's controls.
    mutating func resetStyle() {
        colors = nil
        fontFamily = nil
        textCase = nil
        textZoom = nil
    }
}

// MARK: - Core catalogs

/// The last few boost lists on the core's side, so asking about one again sends nothing across.
private let boostCatalogs = BrowserMutex([(boosts: [BrowserBoost], catalog: CoreBoostCatalog)]())

extension BrowserBoost {
    /// A core catalog holding `boosts`.
    static func catalog(for boosts: [BrowserBoost]) -> CoreBoostCatalog {
        boostCatalogs.withLock { cached in
            if let hit = cached.first(where: { $0.boosts == boosts }) {
                return hit.catalog
            }
            let catalog = CoreBoostCatalog()
            catalog.update(boosts: boosts.map(\.core))
            cached.insert((boosts, catalog), at: 0)
            if cached.count > 3 {
                cached.removeLast()
            }
            return catalog
        }
    }
}

// MARK: - [BrowserBoost] + matching

extension [BrowserBoost] {
    func boost(id: String) -> BrowserBoost? {
        first { $0.syncID == id }
    }

    /// A site's boosts, in the order they were made.
    func boosts(forHost host: String) -> [BrowserBoost] {
        filter { $0.host == host }
    }

    /// The boosts of the closest domain that has any, on or off.
    func matchingBoosts(forURLString urlString: String) -> [BrowserBoost] {
        BrowserBoost.catalog(for: self).matching(url: urlString).map { self[Int($0)] }
    }

    /// The boosts a page applies: the closest domain's boosts that are on and add something.
    func applicableBoosts(forURLString urlString: String) -> [BrowserBoost] {
        BrowserBoost.catalog(for: self).applicable(url: urlString).map { self[Int($0)] }
    }

    /// The host whose boost a page edits: the closest existing one, else the page's own site.
    func editableHost(forURLString urlString: String) -> String? {
        BrowserBoost.catalog(for: self).editableHost(url: urlString)
    }

    /// Changes the boost with `id`, creating it for `host` first. A boost left
    /// with nothing to add and no name is removed.
    mutating func updateBoost(id: String, host: String, _ change: (inout BrowserBoost) -> Void) {
        let existing = boost(id: id)
        guard let host = BrowserBoost.normalizedHost(existing?.host ?? host) else { return }
        var boost = existing ?? BrowserBoost(host: host, syncID: id)
        change(&boost)
        boost.syncID = id
        self = coreBoostsPutting(boosts: map(\.core), boost: boost.core, host: host).map(BrowserBoost.init)
    }

    mutating func removeBoost(id: String) {
        removeAll { $0.syncID == id }
    }
}

// MARK: - BrowserBoostRefresh

/// What an open page needs after the boosts changed.
enum BrowserBoostRefresh: Equatable {
    case none
    /// The page's stylesheet changed: this script puts the new one in place.
    case restyle(String)
    /// The page's JavaScript changed, which only a new document undoes or runs.
    case reload

    static func refresh(
        forURLString urlString: String,
        from old: [BrowserBoost],
        to new: [BrowserBoost],
    ) -> Self {
        refreshes(forURLStrings: [urlString], from: old, to: new)[0]
    }

    /// What each page needs, asked at once for many pages.
    static func refreshes(
        forURLStrings urlStrings: [String],
        from old: [BrowserBoost],
        to new: [BrowserBoost],
    ) -> [Self] {
        BrowserBoost.catalog(for: old)
            .refreshes(updated: BrowserBoost.catalog(for: new), urls: urlStrings)
            .map {
                switch $0 {
                case .none: .none
                case .restyle(let script): .restyle(script)
                case .reload: .reload
                }
            }
    }
}

// MARK: - BrowserBoostScript

/// The scripts that add a boost to pages. Both engines run the stylesheet and
/// the JavaScript as separate scripts, so a mistake in the user's JavaScript
/// leaves the stylesheet in place.
enum BrowserBoostScript {
    struct ZapPoll: Decodable, Equatable {
        var picked: [String]
        var done: Bool
    }

    /// What a page's style element, colors meta element and SVG filter hold
    /// for a Boost. The top document takes the page rules and the colors:
    /// painted by an engine that can, else as CSS filters with the tint's SVG
    /// filter.
    struct Style: Equatable {
        var stylesheet = ""
        var pageStylesheet = ""
        var colorStylesheet = ""
        var colors = ""
        var tint: BrowserBoostTintFilter?

        var core: CoreBoostStyle {
            CoreBoostStyle(
                stylesheet: stylesheet,
                pageStylesheet: pageStylesheet,
                colorStylesheet: colorStylesheet,
                colors: colors,
                tint: tint?.core,
            )
        }
    }

    static let styleElementID = elementIDs.style
    static let filterElementID = elementIDs.filter
    static let tintFilterID = elementIDs.tint
    static let colorsElementID = elementIDs.colors
    /// Starts zapping in the page: the element under the pointer is outlined,
    /// a click hides it and records its selector, Escape ends. Answers
    /// "started", or "active" when the page already zaps.
    static let zapStartScript = zapScripts.start

    /// The elements zapped since the last poll, and whether zapping ended.
    static let zapPollScript = zapScripts.poll

    /// Ends zapping and answers as the poll does.
    static let zapStopScript = zapScripts.stop

    private static let elementIDs = coreBoostElementIds()

    // MARK: Zapping

    private static let zapScripts = coreBoostZapScripts()

    /// The scripts a new document of the address runs, stylesheet first.
    static func documentScripts(forURLString urlString: String, in boosts: [BrowserBoost]) -> [String] {
        BrowserBoost.catalog(for: boosts).documentScripts(url: urlString)
    }

    static func documentScripts(for boost: BrowserBoost) -> [String] {
        coreBoostDocumentScripts(boost: boost.core)
    }

    static func styleScript(
        stylesheet: String,
        pageStylesheet: String = "",
        colorStylesheet: String = "",
        colors: String = "",
        tint: BrowserBoostTintFilter? = nil,
    ) -> String {
        styleScript(Style(
            stylesheet: stylesheet,
            pageStylesheet: pageStylesheet,
            colorStylesheet: colorStylesheet,
            colors: colors,
            tint: tint,
        ))
    }

    /// Puts the stylesheet last in the document, replacing an earlier one, and
    /// moves it last again once the page is parsed, so its rules win ties. The
    /// top document also takes the page rules and the colors: a meta element
    /// that an engine painting them marks (the Chrome engine), else the
    /// CSS filters and the tint's SVG filter, which color the frames inside it
    /// too. An empty style removes them all.
    static func styleScript(_ style: Style) -> String {
        coreBoostStyleScript(style: style.core)
    }

    /// Runs the user's JavaScript once per document, after the page is parsed.
    static func javaScriptScript(_ javaScript: String) -> String {
        coreBoostJavaScriptScript(javaScript: javaScript)
    }

    /// WebKit's user scripts: every boost's scripts, each run only where its
    /// boost is the one that applies. They run in every frame at document start.
    static func webKitUserScripts(for boosts: [BrowserBoost]) -> [String] {
        coreBoostWebkitUserScripts(boosts: boosts.map(\.core))
    }

    static func zapPoll(fromJSON json: String?) -> ZapPoll? {
        coreBoostZapPoll(json: json).map { ZapPoll(picked: $0.picked, done: $0.done) }
    }
}

// MARK: - BrowserBoostCatalog

/// The boosts both page engines read as documents start. The application
/// controller keeps it equal to the preferences; windows follow `changes` to
/// update their open pages.
@MainActor final class BrowserBoostCatalog {
    struct Change {
        let old: [BrowserBoost]
        let new: [BrowserBoost]
    }

    static let shared = BrowserBoostCatalog()

    let changes = PassthroughSubject<Change, Never>()

    private(set) var boosts = [BrowserBoost]()

    /// The boosts on the core's side, so a new document does not send them across again.
    private let core = CoreBoostCatalog()

    func update(_ boosts: [BrowserBoost]) {
        guard boosts != self.boosts else { return }
        let old = self.boosts
        self.boosts = boosts
        core.update(boosts: boosts.map(\.core))
        changes.send(Change(old: old, new: boosts))
    }

    func documentScripts(forURLString urlString: String) -> [String] {
        core.documentScripts(url: urlString)
    }
}
