// BrowserFilterEngine.swift

import Foundation

// MARK: - BrowserFilterRequest

/// A request as the filters see it: its URL, the site of the document that
/// asked for it, and its kind.
struct BrowserFilterRequest {
    // MARK: Internal

    let urlString: String
    let host: String
    let sourceHost: String
    let type: BrowserFilterResourceTypes
    let isThirdParty: Bool

    /// Nil for URLs that are not web requests, such as `data:` or the browser's own pages.
    init?(
        urlString: String,
        sourceURLString: String?,
        type: BrowserFilterResourceTypes,
        registrableDomain: (String) -> String = BrowserFilterDomains.registrableDomain,
    ) {
        guard let host = Self.host(ofURLString: urlString) else { return nil }
        self.urlString = urlString
        self.host = host
        self.type = type
        let sourceHost = sourceURLString.flatMap(Self.host(ofURLString:)) ?? ""
        self.sourceHost = sourceHost
        self.isThirdParty = !sourceHost.isEmpty && registrableDomain(sourceHost) != registrableDomain(host)
    }

    /// The lowercased host of an http, https, ws or wss URL.
    static func host(ofURLString urlString: String) -> String? {
        coreFilterUrlHost(url: urlString)
    }
}

// MARK: - BrowserFilterDomains

enum BrowserFilterDomains {
    /// The site a host belongs to, such as `example.co.uk` for `ads.example.co.uk`.
    static func registrableDomain(_ host: String) -> String {
        coreRegistrableDomain(host: host)
    }
}

// MARK: - BrowserCompiledNetworkFilter

/// How a network filter's pattern matches; the Rust core matches
/// (`Core/openarc-core/src/content_blocking/engine.rs`).
enum BrowserCompiledNetworkFilter {
    /// Wildcard match of the whole text from `start`: `*` takes any run, `^` one separator.
    static func globMatch(_ pattern: [UInt8], _ text: [UInt8], from start: Int) -> Bool {
        coreFilterGlobMatch(pattern: Data(pattern), text: Data(text), start: UInt32(clamping: start))
    }
}

// MARK: - BrowserCosmeticIndex

/// Element hiding rules as CSS.
enum BrowserCosmeticIndex {
    /// CSS that hides matching elements, one `display: none` rule per few
    /// selectors so an invalid one loses only its neighbors.
    static func styleSheet(_ selectors: [String]) -> String {
        coreHidingStyleSheet(selectors: selectors)
    }
}

// MARK: - BrowserFilterEngine

/// One filter list, ready to answer for requests and pages. The Rust core reads, indexes and asks it.
final class BrowserFilterEngine: Sendable {
    // MARK: Internal

    let core: CoreFilterEngine

    var networkFilterCount: Int { Int(core.networkFilterCount()) }
    var cosmeticFilterCount: Int { Int(core.cosmeticFilterCount()) }

    init(_ list: BrowserParsedFilterList) {
        self.core = CoreFilterEngine.fromList(list: list.core)
    }

    init(text: String) {
        self.core = CoreFilterEngine.fromText(text: text)
    }

    /// Whether the list blocks the request. `documentURLString` is the page
    /// in the tab, whose exceptions may allow everything on it.
    func blocks(_ request: BrowserFilterRequest, documentURLString: String?) -> Bool {
        core.blocks(
            url: request.urlString,
            sourceHost: request.sourceHost,
            kind: request.type.rawValue,
            isThirdParty: request.isThirdParty,
            documentUrl: documentURLString,
        )
    }

    /// What the list's exceptions turn off on a page.
    func documentOptions(forDocumentURLString urlString: String) -> Set<BrowserNetworkFilter.DocumentOption> {
        Set(core.documentOptions(url: urlString).map(BrowserNetworkFilter.DocumentOption.init))
    }

    /// CSS that hides the list's elements on a page at this URL.
    func hidingStyleSheet(forDocumentURLString urlString: String, includesGeneric: Bool = true) -> String {
        core.hidingStyleSheet(url: urlString, includesGeneric: includesGeneric)
    }
}
