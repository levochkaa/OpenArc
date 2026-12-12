// BrowserWebKitInternalPages.swift

import Foundation
import WebKit

// MARK: - BrowserWebKitInternalPages

/// Serves `openarc://` and `chrome://` addresses to WebKit pages when the app runs on WebKit alone, as
/// `BrowserSchemeHandlers.mm` does for the Chrome engine: an empty page under an Easel or a note, which the window
/// draws
/// over, and the credits. Chromium's own pages (settings, history, extensions, bookmarks) have no WebKit
/// counterpart; a short page says so. The passwords page points at OpenArc's own, in Settings, which it opens.
@MainActor final class BrowserWebKitInternalPages: NSObject, WKURLSchemeHandler {
    struct Response: Equatable {
        let statusCode: Int
        let mimeType: String
        let body: Data
    }

    // MARK: Internal

    /// Posted when the passwords page's Open Settings link is followed: OpenArc keeps saved sign-ins in Settings.
    @objc static let openPasswordSettings = Notification.Name("BrowserOpenPasswordSettings")

    /// The passwords page's link to Settings, which the app takes rather than a page.
    static let passwordSettingsURLString = corePasswordSettingsUrl()

    static let shared = BrowserWebKitInternalPages()

    static let schemes = [BrowserInternalURLNormalizer.canonicalScheme, BrowserInternalURLNormalizer.chromiumScheme]

    // MARK: Private

    private static let notFound = Response(
        statusCode: 404,
        mimeType: "text/html",
        body: Data((coreInternalPageHtml(page: .notFound) ?? "").utf8),
    )

    /// The page for an internal address; `bundle` holds the credits. The Rust core (`internal_pages`) picks it.
    static func response(for url: URL, bundle: Bundle = .main) -> Response {
        response(for: coreInternalPage(urlString: url.absoluteString, engine: .webKit), bundle: bundle)
    }

    /// The page for an internal address on Ladybird, which shows its own settings and takes the rest from here:
    /// the Easel's and the note's empty pages, the credits, and a short page for the pages Ladybird keeps no
    /// counterpart for (extensions; history and bookmarks, which OpenArc keeps itself). The passwords page opens
    /// OpenArc's own, in Settings. Its status code goes to `statusCode`.
    @objc(ladybirdPageHTMLForURLString:statusCode:)
    static func ladybirdPageHTML(forURLString urlString: String, statusCode: UnsafeMutablePointer<Int>) -> String {
        let page = response(for: coreInternalPage(urlString: urlString, engine: .ladybird), bundle: .main)
        statusCode.pointee = page.statusCode
        return String(decoding: page.body, as: UTF8.self)
    }

    /// Takes an address the app handles instead of a page (the passwords page's Open Settings link): true when it
    /// did, and the navigation should stop.
    @objc static func takeAppAddress(_ urlString: String) -> Bool {
        if BrowserProtocolHandlers.takeHandoff(urlString) {
            return true
        }
        guard coreIsPasswordSettingsUrl(urlString: urlString) else { return false }
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: openPasswordSettings, object: nil)
        }
        return true
    }

    private static func response(for page: CoreInternalPageKind, bundle: Bundle) -> Response {
        switch page {
        case .credits:
            // Chromium's credits (script/stage_engines.sh copies them in with the Chrome engine), else OpenArc's.
            for name in ["ChromiumCredits", "Credits"] {
                if let file = bundle.url(forResource: name, withExtension: "html"),
                   let data = try? Data(contentsOf: file)
                {
                    return Response(statusCode: 200, mimeType: "text/html", body: data)
                }
            }
            return notFound
        case .passwords:
            return html(coreInternalMessagePageHtml(
                title: BrowserStrings.settingsPasswordsTab,
                message: BrowserStrings.passwordsInSettingsMessage,
                linkTitle: BrowserStrings.shareOpenSettings,
                linkUrl: passwordSettingsURLString,
            ))
        case .unavailable:
            return html(coreInternalMessagePageHtml(
                title: BrowserStrings.webKitEngineInternalPageTitle,
                message: BrowserStrings.webKitEngineInternalPageMessage,
                linkTitle: nil,
                linkUrl: nil,
            ))
        case .unavailableOnLadybird:
            return html(coreInternalMessagePageHtml(
                title: BrowserStrings.ladybirdEngineInternalPageTitle,
                message: BrowserStrings.ladybirdEngineInternalPageMessage,
                linkTitle: nil,
                linkUrl: nil,
            ))
        case .notFound:
            return notFound
        case .easel, .note:
            return coreInternalPageHtml(page: page).map(html) ?? notFound
        }
    }

    private static func html(_ source: String) -> Response {
        Response(statusCode: 200, mimeType: "text/html", body: Data(source.utf8))
    }

    func webView(_: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        // A link the app takes leaves the page where it was: no content.
        if Self.takeAppAddress(url.absoluteString) {
            if let response = HTTPURLResponse(url: url, statusCode: 204, httpVersion: "HTTP/1.1", headerFields: [:]) {
                task.didReceive(response)
            }
            task.didFinish()
            return
        }
        let page = Self.response(for: url)
        guard let response = HTTPURLResponse(
            url: url,
            statusCode: page.statusCode,
            httpVersion: "HTTP/1.1",
            headerFields: [
                "Content-Type": "\(page.mimeType); charset=utf-8",
                "Content-Length": String(page.body.count),
            ],
        ) else {
            task.didFailWithError(URLError(.cannotParseResponse))
            return
        }
        task.didReceive(response)
        task.didReceive(page.body)
        task.didFinish()
    }

    func webView(_: WKWebView, stop _: any WKURLSchemeTask) {}
}
