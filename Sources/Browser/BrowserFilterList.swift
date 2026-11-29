// BrowserFilterList.swift

import Foundation

// MARK: - BrowserFilterResourceTypes

/// The kinds of request a network filter names with its type options.
struct BrowserFilterResourceTypes: OptionSet, Hashable {
    static let script = Self(rawValue: 1 << 0)
    static let image = Self(rawValue: 1 << 1)
    static let stylesheet = Self(rawValue: 1 << 2)
    static let object = Self(rawValue: 1 << 3)
    static let xmlHTTPRequest = Self(rawValue: 1 << 4)
    static let subdocument = Self(rawValue: 1 << 5)
    static let ping = Self(rawValue: 1 << 6)
    static let media = Self(rawValue: 1 << 7)
    static let font = Self(rawValue: 1 << 8)
    static let websocket = Self(rawValue: 1 << 9)
    static let other = Self(rawValue: 1 << 10)

    /// Every request but a page's own document, which a filter without type options covers.
    static let all: Self = [
        .script, .image, .stylesheet, .object, .xmlHTTPRequest, .subdocument, .ping, .media, .font, .websocket, .other,
    ]

    let rawValue: UInt16
}

// MARK: - BrowserNetworkFilter

/// One request rule of a filter list: a URL pattern with Adblock Plus anchors
/// and wildcards, and the options it keeps.
struct BrowserNetworkFilter: Equatable {
    enum Anchor: Equatable {
        case none
        /// `|`: the URL starts with the pattern.
        case start
        /// `||`: the pattern starts at the host or at one of its labels.
        case host
    }

    /// What an exception with a document option turns off on matching pages.
    enum DocumentOption: Equatable {
        /// Every filter of the list.
        case document
        /// Element hiding.
        case elementHiding
        /// Element hiding that names no site.
        case genericHiding
    }

    var pattern: String
    var anchor = Anchor.none
    var endAnchor = false
    var isException = false
    var isImportant = false
    var matchCase = false
    /// nil matches both; true only requests to other sites; false only to the page's own.
    var thirdParty: Bool?
    var types = BrowserFilterResourceTypes.all
    var includedDomains = [String]()
    var excludedDomains = [String]()
    var documentOptions = [DocumentOption]()

    /// The pattern is a host with a separator after it, as in `||ads.example^`.
    var hostOnlyPattern: String? {
        coreFilterHostOnlyPattern(filter: core)
    }
}

// MARK: - BrowserCosmeticFilter

/// One element hiding rule: a CSS selector and the sites it applies to.
struct BrowserCosmeticFilter: Equatable {
    var selector: String
    var includedDomains = [String]()
    var excludedDomains = [String]()
    var isException = false

    var isGeneric: Bool { includedDomains.isEmpty }
}

// MARK: - BrowserParsedFilterList

struct BrowserParsedFilterList: Equatable {
    var networkFilters = [BrowserNetworkFilter]()
    var cosmeticFilters = [BrowserCosmeticFilter]()
    /// Rules in a syntax the engine leaves out, such as regular expressions,
    /// redirects, scriptlets and procedural selectors.
    var skippedRuleCount = 0
}

// MARK: - BrowserFilterListParser

/// Reads the Adblock Plus filter syntax that EasyList and its sibling lists use. The Rust core reads it
/// (`Core/openarc-core/src/content_blocking/filters.rs`).
enum BrowserFilterListParser {
    enum Line: Equatable {
        case network(BrowserNetworkFilter)
        case cosmetic(BrowserCosmeticFilter)
        case skipped
        case comment
    }

    static func parse(_ text: String) -> BrowserParsedFilterList {
        BrowserParsedFilterList(coreFilterParse(text: text))
    }

    static func parseLine(_ rawLine: String) -> Line {
        switch coreFilterParseLine(line: rawLine) {
        case .network(let filter): .network(BrowserNetworkFilter(filter))
        case .cosmetic(let filter): .cosmetic(BrowserCosmeticFilter(filter))
        case .skipped: .skipped
        case .comment: .comment
        }
    }
}

// MARK: - Core records

extension BrowserNetworkFilter.Anchor {
    init(_ core: CoreFilterAnchor) {
        self =
            switch core {
            case .none: .none
            case .start: .start
            case .host: .host
            }
    }

    var core: CoreFilterAnchor {
        switch self {
        case .none: .none
        case .start: .start
        case .host: .host
        }
    }
}

extension BrowserNetworkFilter.DocumentOption {
    init(_ core: CoreDocumentOption) {
        self =
            switch core {
            case .document: .document
            case .elementHiding: .elementHiding
            case .genericHiding: .genericHiding
            }
    }

    var core: CoreDocumentOption {
        switch self {
        case .document: .document
        case .elementHiding: .elementHiding
        case .genericHiding: .genericHiding
        }
    }
}

extension BrowserNetworkFilter {
    init(_ core: CoreNetworkFilter) {
        self.init(
            pattern: core.pattern,
            anchor: Anchor(core.anchor),
            endAnchor: core.endAnchor,
            isException: core.isException,
            isImportant: core.isImportant,
            matchCase: core.matchCase,
            thirdParty: core.thirdParty,
            types: BrowserFilterResourceTypes(rawValue: core.types),
            includedDomains: core.includedDomains,
            excludedDomains: core.excludedDomains,
            documentOptions: core.documentOptions.map(DocumentOption.init),
        )
    }

    var core: CoreNetworkFilter {
        CoreNetworkFilter(
            pattern: pattern,
            anchor: anchor.core,
            endAnchor: endAnchor,
            isException: isException,
            isImportant: isImportant,
            matchCase: matchCase,
            thirdParty: thirdParty,
            types: types.rawValue,
            includedDomains: includedDomains,
            excludedDomains: excludedDomains,
            documentOptions: documentOptions.map(\.core),
        )
    }
}

extension BrowserCosmeticFilter {
    init(_ core: CoreCosmeticFilter) {
        self.init(
            selector: core.selector,
            includedDomains: core.includedDomains,
            excludedDomains: core.excludedDomains,
            isException: core.isException,
        )
    }

    var core: CoreCosmeticFilter {
        CoreCosmeticFilter(
            selector: selector,
            includedDomains: includedDomains,
            excludedDomains: excludedDomains,
            isException: isException,
        )
    }
}

extension BrowserParsedFilterList {
    init(_ core: CoreParsedFilterList) {
        self.init(
            networkFilters: core.networkFilters.map(BrowserNetworkFilter.init),
            cosmeticFilters: core.cosmeticFilters.map(BrowserCosmeticFilter.init),
            skippedRuleCount: Int(core.skippedRuleCount),
        )
    }

    var core: CoreParsedFilterList {
        CoreParsedFilterList(
            networkFilters: networkFilters.map(\.core),
            cosmeticFilters: cosmeticFilters.map(\.core),
            skippedRuleCount: UInt32(clamping: skippedRuleCount),
        )
    }
}
