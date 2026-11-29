// BrowserSiteSearch.swift

import Foundation

// MARK: - BrowserSiteSearch

/// Site search: typing the start of a keyword in the command bar offers
/// "Search <name>", Tab scopes the bar to that site and Return opens the
/// site's own results. Keywords are Chromium's (`github.com`, or a shortcut
/// such as `@y`), and the address uses `%s` for the query, as in Chrome's
/// search engine settings.
struct BrowserSiteSearch: Codable, Equatable, Identifiable {
    // MARK: Internal

    static let queryPlaceholder = "%s"

    /// The site searches seeded into a new profile, with their chip colors in Display P3.
    static let arcDefaults: [BrowserSiteSearch] = coreSiteSearchDefaults().map(BrowserSiteSearch.init)

    var id: UUID
    var name: String
    var keyword: String
    var urlTemplate: String
    /// Six hex digits of a Display P3 color; nil uses the accent color.
    var colorHex: String?

    var normalizedKeyword: String {
        coreSiteSearchNormalizedKeyword(keyword: keyword)
    }

    var displayName: String {
        coreSiteSearchDisplayName(name: name, keyword: keyword)
    }

    /// A keyword without spaces and an http(s) address with the placeholder.
    var isUsable: Bool {
        coreSiteSearchIsUsable(keyword: keyword, urlTemplate: urlTemplate)
    }

    /// The address before the query, which every results page of the site starts with.
    var resultsURLPrefix: String? {
        coreSiteSearchResultsPrefix(urlTemplate: urlTemplate)
    }

    var core: CoreSiteSearch {
        CoreSiteSearch(id: id.uuidString, name: name, keyword: keyword, urlTemplate: urlTemplate, colorHex: colorHex)
    }

    init(id: UUID = UUID(), name: String, keyword: String, urlTemplate: String, colorHex: String? = nil) {
        self.id = id
        self.name = name
        self.keyword = keyword
        self.urlTemplate = urlTemplate
        self.colorHex = colorHex
    }

    init(_ core: CoreSiteSearch) {
        self.init(
            id: UUID(uuidString: core.id) ?? UUID(),
            name: core.name,
            keyword: core.keyword,
            urlTemplate: core.urlTemplate,
            colorHex: core.colorHex,
        )
    }

    /// The first site whose keyword is the typed text, else the shortest
    /// keyword that starts with at least two typed characters (`git` offers
    /// GitHub). Text with spaces never matches: Tab is the only trigger.
    static func match(for query: String, in searches: [BrowserSiteSearch]) -> BrowserSiteSearch? {
        coreSiteSearchMatch(query: query, searches: searches.map(\.core)).map { searches[Int($0)] }
    }

    /// Chromium's encoding: `+` for spaces in the query string, `%20` in the
    /// path or fragment (Gmail's `#apps/%s`).
    func searchURLString(for query: String) -> String? {
        coreSiteSearchUrl(urlTemplate: urlTemplate, query: query)
    }
}

// MARK: - BrowserSiteSearchImport

/// Site searches from another Chromium browser's `Web Data`: the active
/// entries the user or the browser added, without the default search engines
/// and Chrome's `@tabs` / `@history` / `@bookmarks` shortcuts.
enum BrowserSiteSearchImport {
    /// Every profile of the source, Default first. The database is copied
    /// first, since a running Chromium keeps it locked.
    static func load(
        from source: BrowserBookmarkImportSource,
        fileManager: FileManager = .default,
    ) -> [BrowserSiteSearch]? {
        func rank(_ directory: URL) -> Int {
            directory.lastPathComponent == "Default" ? 0 : 1
        }
        let directories = source.chromiumProfileDirectories(fileManager: fileManager).sorted { rank($0) < rank($1) }
        return load(profileDirectories: directories, fileManager: fileManager)
    }

    /// The searches of these Chromium profiles, the first one's winning a shared
    /// keyword; nil when none has a `Web Data` file.
    static func load(profileDirectories: [URL], fileManager: FileManager = .default) -> [BrowserSiteSearch]? {
        let files = profileDirectories.map { $0.appendingPathComponent("Web Data") }
            .filter { fileManager.fileExists(atPath: $0.path) }
        guard !files.isEmpty else { return nil }
        var result = [BrowserSiteSearch]()
        for file in files {
            for search in (try? load(webDataURL: file, fileManager: fileManager)) ?? []
                where !result.contains(where: { $0.normalizedKeyword == search.normalizedKeyword })
            {
                result.append(search)
            }
        }
        return result
    }

    static func load(webDataURL: URL, fileManager _: FileManager = .default) throws -> [BrowserSiteSearch] {
        guard let keywords = coreImportChromiumKeywords(webData: webDataURL.path) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        return keywords.compactMap { siteSearch(name: $0.name, keyword: $0.keyword, url: $0.url) }
    }

    /// Chromium's `{searchTerms}` becomes `%s`; its encoding and Google
    /// parameters are filled or dropped; any other parameter skips the entry.
    static func siteSearch(name: String?, keyword: String?, url: String?) -> BrowserSiteSearch? {
        coreSiteSearchFromChromium(name: name, keyword: keyword, url: url).map(BrowserSiteSearch.init)
    }

    /// Imported entries replace existing ones with the same address or
    /// keyword, so a renamed keyword (`@y` for YouTube) does not leave the old
    /// one behind.
    static func merge(_ imported: [BrowserSiteSearch], into current: [BrowserSiteSearch]) -> [BrowserSiteSearch] {
        coreSiteSearchMerge(imported: imported.map(\.core), current: current.map(\.core)).map(BrowserSiteSearch.init)
    }
}

extension BrowserSiteSearch {
    /// The same search address: host without `www.`, path and query. Two
    /// searches of one site with different queries (`!w` on DuckDuckGo) differ.
    func hasSameAddress(as template: String) -> Bool {
        coreSiteSearchSameAddress(urlTemplate: urlTemplate, other: template)
    }

    /// A built-in entry still on an earlier built-in color takes the current one.
    var withCurrentDefaultColor: BrowserSiteSearch {
        BrowserSiteSearch(coreSiteSearchWithCurrentDefaultColor(search: core))
    }

    /// A results page's title without the site's name at its end, as
    /// "Code search results · GitHub" or "theo - YouTube".
    func resultsTitle(_ title: String) -> String {
        coreSiteSearchResultsTitle(title: title, name: name, keyword: keyword)
    }

    /// The same search under a new identity, so a restored built-in entry
    /// never shares an ID with the edited one it came from.
    var withNewID: BrowserSiteSearch {
        BrowserSiteSearch(name: name, keyword: keyword, urlTemplate: urlTemplate, colorHex: colorHex)
    }
}
