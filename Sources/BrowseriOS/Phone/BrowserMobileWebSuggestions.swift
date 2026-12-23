// BrowserMobileWebSuggestions.swift

import Foundation

// MARK: - BrowserMobileWebSuggestions

/// Asks the search engine what people search for that starts with the typed
/// text. Only Google answers; a newer query cancels the one in flight.
@MainActor final class BrowserMobileWebSuggestions {
    // MARK: Internal

    static let maximumCount = 8

    /// The latest answer and the query it answers.
    private(set) var query = ""
    private(set) var suggestions = [String]()

    var onChange: (() -> Void)?

    // MARK: Private

    private let session: URLSession
    private var task: Task<Void, Never>?

    /// Its own session: the shared one would keep what was typed on disk.
    init(session: URLSession = URLSession(configuration: .ephemeral)) {
        self.session = session
    }

    /// The request and the answer's format live in the Rust core (`web::links`, docs/rust-core.md).
    nonisolated static func url(for query: String) -> URL? {
        coreSearchSuggestionsUrl(query: query).flatMap(URL.init(string:))
    }

    /// The suggestions in the engine's JSON answer: `[query, [suggestion…], …]`.
    nonisolated static func parse(_ data: Data) -> [String] {
        coreSearchSuggestions(data: data)
    }

    // MARK: Internal

    /// The suggestions for `query`, if they are what was asked last.
    func suggestions(for query: String) -> [String] {
        self.query.caseInsensitiveCompare(query) == .orderedSame ? suggestions : []
    }

    /// Asks for `query` shortly, unless another keystroke comes first; an
    /// empty query, or nil, stops asking.
    func request(_ rawQuery: String?) {
        task?.cancel()
        let query = rawQuery?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !query.isEmpty, let url = Self.url(for: query) else {
            task = nil
            if !suggestions.isEmpty {
                self.query = ""
                suggestions = []
                onChange?()
            }
            return
        }
        let session = session
        task = Task { [weak self] in
            try? await Task.browserSleep(for: .milliseconds(80))
            guard !Task.isCancelled, let (data, _) = try? await session.data(from: url), !Task.isCancelled else {
                return
            }
            let suggestions = Array(Self.parse(data).prefix(Self.maximumCount))
            guard let self else { return }
            self.query = query
            self.suggestions = suggestions
            onChange?()
        }
    }
}
