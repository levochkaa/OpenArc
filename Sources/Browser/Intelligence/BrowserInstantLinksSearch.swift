// BrowserInstantLinksSearch.swift

import Foundation

// MARK: - BrowserInstantLinksSearch

/// Instant Links' web search: DuckDuckGo's HTML results, which need no key
/// and list each result's own address.
enum BrowserInstantLinksSearch {
    /// The first results of a search, best first; empty when the search failed.
    static func topResults(for query: String) async -> [URL] {
        var components = URLComponents(string: "https://html.duckduckgo.com/html/")!
        components.queryItems = [URLQueryItem(name: "q", value: query)]
        guard let url = components.url else { return [] }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.setValue(BrowserLinkFetch.userAgent, forHTTPHeaderField: "User-Agent")
        request.setValue("en-US,en;q=0.8", forHTTPHeaderField: "Accept-Language")
        guard let (data, response) = try? await BrowserLinkFetch.session.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200
        else { return [] }
        return BrowserMaxText.searchResultURLs(fromDuckDuckGoHTML: String(decoding: data, as: UTF8.self))
    }
}

// MARK: - BrowserLinkFetch

/// Fetches for Max without the person's cookies or cache, as a plain Safari would.
enum BrowserLinkFetch {
    static let userAgent =
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15"

    static let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCache = nil
        configuration.timeoutIntervalForRequest = 10
        configuration.timeoutIntervalForResource = 15
        return URLSession(configuration: configuration)
    }()

    /// A page's HTML, at most 2 MB, or nil for anything that is not HTML.
    static func html(at url: URL) async -> String? {
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        request.setValue("text/html,application/xhtml+xml", forHTTPHeaderField: "Accept")
        guard let (data, response) = try? await session.data(for: request),
              let http = response as? HTTPURLResponse, (200 ..< 300).contains(http.statusCode),
              (http.mimeType ?? "text/html").contains("html"), data.count <= 2_000_000
        else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
