// BrowserInstantLinksSearch.swift

import Foundation

// MARK: - BrowserInstantLinksSearch

/// Instant Links' web search: the person's search engine loads its results
/// in the tab, with their sign-ins and consent, and a script reads the
/// organic results off the page, best first, without ads.
enum BrowserInstantLinksSearch {
    /// Result titles on each engine's page, best first; the script's generic
    /// rules catch pages whose markup changed.
    static func resultSelectors(for engine: BrowserSearchEngine) -> [String] {
        coreInstantLinksResultSelectors(engine: engine.coreEngine)
    }

    /// A script that answers the result links as a JSON array once the page
    /// lists them, and an empty array before. Each engine's result rules live
    /// in the Rust core (`web::instant_links`, docs/rust-core.md).
    static func resultsScript(for engine: BrowserSearchEngine) -> String {
        coreInstantLinksResultsScript(engine: engine.coreEngine)
    }

    /// The result links in a script's answer, in order.
    static func resultURLs(fromScriptValue value: String?) -> [URL] {
        coreInstantLinksResultUrls(value: value).compactMap(URL.init(string:))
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
              let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
              (http.mimeType ?? "text/html").contains("html"), data.count <= 2_000_000
        else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
