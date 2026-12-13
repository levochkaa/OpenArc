// BrowserExternalAppLauncher.swift

import AppKit

// MARK: - BrowserExternalAppLauncher

/// A page's link to an app, such as `slack://` or `zoommtg://`, opens that app instead of
/// an error page.
@MainActor @objc final class BrowserExternalAppLauncher: NSObject {
    // MARK: Internal

    @objc static let shared = BrowserExternalAppLauncher()

    /// Schemes the browser loads itself; the rest belong to apps.
    nonisolated static let browserSchemes: Set = [
        "about", "arc", "blob", "chrome", "chrome-error", "chrome-extension", "chrome-search",
        "chrome-untrusted", "data", "devtools", "file", "filesystem", "ftp", "http", "https",
        "isolated-app", "javascript", "openarc", "openarc-auth", "view-source", "ws", "wss",
    ]

    /// A page that keeps sending app links opens at most one this often.
    static let minimumInterval: TimeInterval = 1

    // MARK: Private

    private let handlers: BrowserProtocolHandlers
    private let appURL: @MainActor (URL) -> URL?
    private let open: @MainActor (URL) -> Void
    private let now: @MainActor () -> Date
    private var lastOpenedAt = [ObjectIdentifier?: Date]()

    init(
        handlers: BrowserProtocolHandlers = .shared,
        appURL: @escaping @MainActor (URL) -> URL? = { NSWorkspace.shared.urlForApplication(toOpen: $0) },
        open: @escaping @MainActor (URL) -> Void = { NSWorkspace.shared.open($0) },
        now: @escaping @MainActor () -> Date = Date.init,
    ) {
        self.handlers = handlers
        self.appURL = appURL
        self.open = open
        self.now = now
    }

    /// Whether `urlString` belongs to an app other than the browser.
    @objc func handles(_ urlString: String) -> Bool {
        guard let url = URL(string: urlString), let scheme = url.scheme?.lowercased(),
              !Self.browserSchemes.contains(scheme)
        else { return false }
        if handlers.target(for: url) != nil {
            return true
        }
        guard let app = appURL(url) else { return false }
        return app.standardizedFileURL != Bundle.main.bundleURL.standardizedFileURL
    }

    /// Resolve the destination before deferring the engine callback. Removing a handler while the
    /// page closes must not send the original URL to an external app.
    @objc(prepareOpen:inWindow:privatePage:)
    func prepareOpen(_ urlString: String, in window: NSWindow?, privatePage: ((URL) -> Void)?) -> (() -> Void)? {
        guard handles(urlString), let url = URL(string: urlString) else { return nil }
        let target = handlers.target(for: url)
        return { [weak self, weak window] in
            guard let self, handlers.target(for: url) == target else { return }
            let key = window.map(ObjectIdentifier.init)
            let time = now()
            if let last = lastOpenedAt[key], time.timeIntervalSince(last) < Self.minimumInterval {
                return
            }
            lastOpenedAt[key] = time
            if !handlers.openWithHandler(urlString, privatePage: privatePage) {
                open(url)
            }
        }
    }

    @objc func open(_ urlString: String, in window: NSWindow?) {
        prepareOpen(urlString, in: window, privatePage: nil)?()
    }
}
