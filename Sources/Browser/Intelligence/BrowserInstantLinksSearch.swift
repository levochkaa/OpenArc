// BrowserInstantLinksSearch.swift

import Foundation

// MARK: - BrowserInstantLinksSearch

/// Instant Links' web search: the person's search engine loads its results
/// in the tab, with their sign-ins and consent, and a script reads the
/// organic results off the page, best first, without ads.
enum BrowserInstantLinksSearch {
    /// Result titles on each engine's page, best first; the generic rule
    /// below catches pages whose markup changed.
    static func resultSelectors(for engine: BrowserSearchEngine) -> [String] {
        switch engine {
        case .google: ["#search a:has(h3)", "#rso a:has(h3)"]
        case .microsoftBing: ["#b_results li.b_algo h2 a"]
        case .yahoo: ["#web .algo h3 a", "#web h3 a"]
        case .duckDuckGo: ["a[data-testid=\"result-title-a\"]", "a.result__a"]
        case .ecosia: ["a[data-test-id=\"result-link\"]", "a.result__link", "article a:has(h2)"]
        case .brave: [".snippet[data-type=\"web\"] .result-content > a", "#results .snippet a.heading-serpresult"]
        case .qwant: ["[data-testid=\"webResult\"] a:has(h2)", "a[data-testid=\"serTitle\"]"]
        case .yandex: ["li.serp-item a.OrganicTitle-Link", "li.serp-item h2 a"]
        case .baidu: ["#content_left .result h3 a", "#content_left h3 a"]
        }
    }

    /// A script that answers the result links as a JSON array once the page
    /// lists them, and an empty array before.
    static func resultsScript(for engine: BrowserSearchEngine) -> String {
        let selectors = resultSelectors(for: engine) + ["a:has(h3)", "a:has(h2)"]
        let list = selectors.map { "'" + $0.replacingOccurrences(of: "'", with: "\\'") + "'" }.joined(separator: ",")
        return """
        (() => {
          const engineHost = location.hostname.split('.').slice(-2).join('.');
          const ad = '[data-text-ad],.b_ad,.ads-ad,[data-testid="ad"],.result--ad,.ad_result,[data-type="ad"]';
          const unwrap = href => {
            let url;
            try { url = new URL(href, location.href); } catch (e) { return null; }
            const p = url.searchParams;
            if (url.pathname === '/url' && (p.get('q') || p.get('url'))) return p.get('q') || p.get('url');
            if (url.pathname === '/l/' && p.get('uddg')) return p.get('uddg');
            if (url.hostname.endsWith('bing.com') && url.pathname.startsWith('/ck/') && p.get('u')) {
              const u = p.get('u').replace(/^a1/, '').replace(/-/g, '+').replace(/_/g, '/');
              try { return atob(u + '='.repeat((4 - u.length % 4) % 4)); } catch (e) { return null; }
            }
            const ru = url.pathname.match(/\\/RU=([^/]+)\\//);
            if (ru) { try { return decodeURIComponent(ru[1]); } catch (e) { return null; } }
            return url.href;
          };
          const out = [];
          for (const selector of [\(list)]) {
            let anchors;
            try { anchors = document.querySelectorAll(selector); } catch (e) { continue; }
            for (const a of anchors) {
              if (a.closest(ad) || a.closest('header,nav,footer')) continue;
              const target = unwrap(a.getAttribute('href') || '');
              if (!target || !/^https?:/.test(target)) continue;
              let host;
              try { host = new URL(target).hostname; } catch (e) { continue; }
              // Google's /goto, Brave's /go and Baidu's /link hide the address; following them is a click.
              const redirect = /baidu\\.com\\/link/.test(target) || /^https?:\\/\\/[^/]*google\\.[^/]+\\/(goto|url)\\?/.test(target)
                || /^https:\\/\\/search\\.brave\\.com\\/go\\//.test(target);
              if (!redirect && (host === engineHost || host.endsWith('.' + engineHost))) continue;
              if (!out.includes(target)) out.push(target);
            }
            if (out.length >= 5) break;
          }
          return JSON.stringify(out.slice(0, 8));
        })()
        """
    }

    /// The result links in a script's answer, in order.
    static func resultURLs(fromScriptValue value: String?) -> [URL] {
        guard let data = value?.data(using: .utf8),
              let strings = try? JSONDecoder().decode([String].self, from: data)
        else { return [] }
        return strings.compactMap(URL.init(string:)).filter { ["http", "https"].contains($0.scheme?.lowercased()) }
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
