// BrowserChromiumHistory.swift

import Foundation

// MARK: - BrowserHistorySearching

protocol BrowserHistorySearching {
    func suggestions(for query: String, maximumCount: Int) -> [BrowserCommandSuggestion]
    /// Pages whose address starts with `prefix`, such as the search engine's
    /// results pages, are left out before the count is taken.
    func suggestions(for query: String, maximumCount: Int, excludingURLPrefix prefix: String?)
        -> [BrowserCommandSuggestion]
    /// The pages to offer before anything is typed, latest first.
    func recentSuggestions(maximumCount: Int) -> [BrowserCommandSuggestion]
    /// Recent pages whose address starts with `prefix`, latest first, one per title:
    /// a site search's earlier results, listed under its chip.
    func recentSuggestions(withURLPrefix prefix: String, maximumCount: Int) -> [BrowserCommandSuggestion]
    /// The latest searches with `engine`, newest first, each once: what the
    /// command bar's magnifier menu lists.
    func recentSearches(engine: BrowserSearchEngine, maximumCount: Int) -> [String]
    /// Reads the history into memory, so typing doesn't wait for the disk.
    func prepareSearchIndex()
    /// Keeps pages from another browser searchable beside this one's history.
    func importDocuments(_ documents: [BrowserSearchDocument])
    /// A page this session showed. The engine writes its history database
    /// only now and then, so the newest pages are kept here meanwhile.
    func noteVisit(title: String, urlString: String)
    /// The engine's saved icons of these pages, by address; pages without one are left out.
    func pageIcons(for urlStrings: [String]) -> [String: Data]
    /// Takes a page out of the command bar's suggestions until it is visited again.
    func removePage(urlString: String)
    /// Visited pages with their visit counts and times, for agents: the best
    /// matches of `query`, or the latest pages when it is empty.
    func pages(matching query: String, maximumCount: Int) -> [BrowserSearchDocument]
}

extension BrowserHistorySearching {
    func pageIcons(for _: [String]) -> [String: Data] { [:] }

    func suggestions(for query: String, maximumCount: Int, excludingURLPrefix prefix: String?)
        -> [BrowserCommandSuggestion]
    {
        guard let prefix else { return suggestions(for: query, maximumCount: maximumCount) }
        return Array(suggestions(for: query, maximumCount: maximumCount + Self.excludedPageAllowance)
            .filter { !$0.resolvedURLString.hasPrefix(prefix) }
            .prefix(maximumCount))
    }

    /// How many more pages are read so that left-out ones don't empty the list.
    static var excludedPageAllowance: Int { 40 }
}

extension BrowserHistorySearching {
    func removePage(urlString _: String) {}
    func pages(matching _: String, maximumCount _: Int) -> [BrowserSearchDocument] { [] }
    func noteVisit(title _: String, urlString _: String) {}
    func recentSuggestions(maximumCount _: Int) -> [BrowserCommandSuggestion] { [] }
    func recentSuggestions(withURLPrefix _: String, maximumCount _: Int) -> [BrowserCommandSuggestion] { [] }
    func recentSearches(engine _: BrowserSearchEngine, maximumCount _: Int) -> [String] { [] }
    func prepareSearchIndex() {}
    func importDocuments(_: [BrowserSearchDocument]) {}
}

// MARK: - BrowserEmptyHistoryStore

struct BrowserEmptyHistoryStore: BrowserHistorySearching {
    func suggestions(for _: String, maximumCount _: Int) -> [BrowserCommandSuggestion] {
        []
    }
}

// MARK: - BrowserChromiumHistoryStore

/// The engine's history and the pages imported or shown this session; the core reads and searches them.
final class BrowserChromiumHistoryStore: BrowserHistorySearching, Sendable {
    private let core: CoreHistoryStore

    init(profileDirectoryCandidates: [URL], fileManager _: FileManager = .default) {
        self.core = CoreHistoryStore(profileDirectories: profileDirectoryCandidates.map(\.path))
    }

    private static func suggestion(_ core: CoreHistorySuggestion) -> BrowserCommandSuggestion {
        var suggestion = BrowserCommandSuggestion(
            kind: .history,
            displayText: core.title,
            detailText: core.detail ?? BrowserStrings.newTabTitle,
            resolvedURLString: core.urlString,
        )
        suggestion.iconData = core.icon
        return suggestion
    }

    func recentSuggestions(maximumCount: Int) -> [BrowserCommandSuggestion] {
        guard maximumCount > 0 else { return [] }
        return core.recentSuggestions(maximum: UInt32(maximumCount)).map(Self.suggestion)
    }

    func recentSuggestions(withURLPrefix prefix: String, maximumCount: Int) -> [BrowserCommandSuggestion] {
        guard maximumCount > 0 else { return [] }
        return core.recentSuggestionsWithPrefix(prefix: prefix, maximum: UInt32(maximumCount)).map(Self.suggestion)
    }

    func recentSearches(engine: BrowserSearchEngine, maximumCount: Int) -> [String] {
        guard maximumCount > 0 else { return [] }
        return core.recentSearches(engine: engine.coreEngine, maximum: UInt32(maximumCount))
    }

    func importDocuments(_ documents: [BrowserSearchDocument]) {
        core.importDocuments(documents: documents.map(\.core))
    }

    /// Reads the newest pages off the main thread. A file that hasn't changed since
    /// the last read keeps the index it has.
    func prepareSearchIndex() {
        core.prepareSearchIndex()
    }

    func suggestions(for query: String, maximumCount: Int) -> [BrowserCommandSuggestion] {
        suggestions(for: query, maximumCount: maximumCount, excludingURLPrefix: nil)
    }

    func suggestions(for query: String, maximumCount: Int, excludingURLPrefix prefix: String?)
        -> [BrowserCommandSuggestion]
    {
        guard maximumCount > 0 else { return [] }
        return core.suggestions(query: query, maximum: UInt32(maximumCount), excludedPrefix: prefix)
            .map(Self.suggestion)
    }

    func noteVisit(title: String, urlString: String) {
        core.noteVisit(title: title, urlString: urlString)
    }

    func removePage(urlString: String) {
        core.removePage(urlString: urlString)
    }

    func pages(matching query: String, maximumCount: Int) -> [BrowserSearchDocument] {
        guard maximumCount > 0 else { return [] }
        return core.pages(query: query, maximum: UInt32(maximumCount)).map(BrowserSearchDocument.init)
    }

    func pageIcons(for urlStrings: [String]) -> [String: Data] {
        core.pageIcons(urlStrings: urlStrings)
    }
}
