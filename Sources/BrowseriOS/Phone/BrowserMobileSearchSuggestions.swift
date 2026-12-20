// BrowserMobileSearchSuggestions.swift

import Foundation

// MARK: - BrowserMobileSearchSuggestions

/// What the search panel lists for a query: the site the query completes to,
/// a web search, open and pinned tabs that match, then the search engine's
/// suggestions.
struct BrowserMobileSearchSuggestions: Equatable {
    struct Item: Equatable {
        enum Kind: Equatable {
            /// Open the address in a new tab.
            case address(String)
            /// Search the web for the text.
            case search(String)
            /// Switch to a tab this browser already has.
            case tab(String)
        }

        let kind: Kind
        let title: String
        let subtitle: String?
        /// The page whose icon the row shows.
        let iconPage: String?
        var isScoped = false
    }

    struct Candidate: Equatable {
        let tabID: String
        let title: String
        let urlString: String
        /// Where the tab lives, such as "Pinned in Work" or "Tab in Work".
        let location: String?
    }

    /// An explicit action beside the typed web search. It never becomes a
    /// suggestion selected by Return or by scrolling the list.
    let assistant: BrowserMobileAISearch?
    let items: [Item]
    /// The host the typed text completes to, such as "apple.com" for "app".
    let completion: String?

    /// The rules live in the core (`core_mobile_search_panel`).
    init(
        query: String,
        candidates: [Candidate],
        searches: [String] = [],
        ai: BrowserMobileAISearch = .off,
        offer: CoreSiteSearch? = nil,
        scope: CoreSiteSearch? = nil,
        limit: Int = 8,
    ) {
        if let scope {
            let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
            self.completion = nil
            self.assistant = nil
            self.items =
                if !text.isEmpty, let url = coreSiteSearchUrl(urlTemplate: scope.urlTemplate, query: text) {
                    [Item(
                        kind: .address(url),
                        title: text,
                        subtitle: BrowserStrings.commandBarSiteSearchOffer(scope.name),
                        iconPage: url, isScoped: true,
                    )]
                } else {
                    []
                }
            return
        }
        let panel = coreMobileSearchPanel(
            query: query,
            tabs: candidates.map {
                CoreSearchTab(tabId: $0.tabID, title: $0.title, urlString: $0.urlString, location: $0.location)
            },
            searches: searches,
            limit: UInt32(clamping: max(limit, 0)),
        )
        self.completion = panel.completion
        var items = panel.rows.map { row in
            let kind: Item.Kind =
                switch row.kind {
                case .address(let urlString): .address(urlString)
                case .search(let query): .search(query)
                case .tab(let tabID): .tab(tabID)
                }
            return Item(kind: kind, title: row.title, subtitle: row.subtitle, iconPage: row.iconPage)
        }
        self.assistant =
            if ai != .off, case .search = items.first?.kind {
                ai
            } else {
                nil
            }
        if let offer {
            items.insert(
                Item(
                    kind: .search(query),
                    title: BrowserStrings.commandBarSiteSearchOffer(offer.name),
                    subtitle: String(mobile: "Tap or press space twice"),
                    iconPage: nil,
                ),
                at: 0,
            )
        }
        self.items = items
    }

    static func host(_ urlString: String) -> String? {
        BrowserMobileFavicons.host(forPage: urlString)
    }
}

// MARK: - BrowserMobileRemovedSuggestions

/// Pages taken out of the search suggestions from a row's menu; they stay
/// out, inline completion included.
enum BrowserMobileRemovedSuggestions {
    private static let key = "BrowserMobileRemovedSuggestions"
    private static let limit = 500

    static func pages(in defaults: UserDefaults = .standard) -> Set<String> {
        Set(defaults.stringArray(forKey: key) ?? [])
    }

    static func remove(_ page: String, in defaults: UserDefaults = .standard) {
        var pages = (defaults.stringArray(forKey: key) ?? []).filter { $0 != page }
        pages.append(page)
        defaults.set(Array(pages.suffix(limit)), forKey: key)
    }
}
