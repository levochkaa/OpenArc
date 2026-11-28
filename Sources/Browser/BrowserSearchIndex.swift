// BrowserSearchIndex.swift

import Foundation

// MARK: - BrowserSearchDocument

struct BrowserSearchDocument: Codable {
    var title: String
    var urlString: String
    var visitCount = 0
    var typedCount = 0
    /// Seconds since 1970, or 0 when unknown.
    var lastVisit: TimeInterval = 0
}

extension BrowserSearchDocument {
    var core: CoreSearchDocument {
        CoreSearchDocument(
            title: title,
            urlString: urlString,
            visitCount: Int64(visitCount),
            typedCount: Int64(typedCount),
            lastVisit: lastVisit,
        )
    }
}

// MARK: - BrowserSearchIndex

/// Finds pages in the time of one keystroke; the core keeps the index.
final class BrowserSearchIndex: Sendable {
    let documents: [BrowserSearchDocument]

    private let core: CoreSearchIndex

    init(documents: [BrowserSearchDocument]) {
        self.documents = documents
        self.core = CoreSearchIndex(documents: documents.map(\.core))
    }

    /// Lowercase without accents. The same text always gives the same words.
    static func normalized(_ text: String) -> String {
        coreSearchNormalized(text: text)
    }

    static func words(in text: String) -> [String] {
        coreSearchWords(text: text)
    }

    /// Damerau–Levenshtein, giving up once it passes `limit`.
    static func editDistance(_ a: [UInt8], _ b: [UInt8], limit: Int) -> Int {
        Int(coreSearchEditDistance(a: Data(a), b: Data(b), limit: UInt32(max(limit, 0))))
    }

    /// Document indices, best first. Every word of the query must match somewhere;
    /// documents `include` turns down are left out before the limit.
    func search(
        _ query: String,
        limit: Int,
        now: Date = Date(),
        include: ((BrowserSearchDocument) -> Bool)? = nil,
    ) -> [Int] {
        guard limit > 0 else { return [] }
        let ranked = core.search(
            query: query,
            limit: UInt32(include == nil ? limit : documents.count),
            now: now.timeIntervalSince1970,
            excludedPrefix: nil,
        )
        .map(Int.init)
        guard let include else { return ranked }
        return Array(ranked.lazy.filter { include(self.documents[$0]) }.prefix(limit))
    }
}
