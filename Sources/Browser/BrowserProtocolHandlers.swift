// BrowserProtocolHandlers.swift

import AppKit

// MARK: - BrowserProtocolHandlers

/// Websites as handlers of a scheme's links (`navigator.registerProtocolHandler`), on every engine: a page script
/// hands the page's call over through an `openarc://protocol-handler` address, the person allows it, and links of
/// the scheme from pages, or from other apps once OpenArc opens them, open the site's page. The rules and the
/// list's format are the core's (`protocol_handlers`); the list lives in the app's defaults, which the GPUI shell
/// reads too.
@MainActor @objc final class BrowserProtocolHandlers: NSObject {
    // MARK: Internal

    static let shared = BrowserProtocolHandlers()

    static let handlersKey = "browser.settings.protocolHandlers"
    /// Settings' opt-in: OpenArc becomes the system's handler of `mailto:` links, which go to the chosen site.
    static let emailLinksKey = "browser.settings.opensEmailLinksFromOtherApps"
    static let mailBundleIdentifier = "com.apple.mail"

    /// Notification whose `userInfo["url"]` is a page's handed-over call, posted for the app to ask about.
    nonisolated static let requested = Notification.Name("BrowserProtocolHandlers.requested")

    /// The list changed, for Settings.
    static let changed = Notification.Name("BrowserProtocolHandlers.changed")

    /// The page script every engine runs in pages' main frames.
    @objc nonisolated static var pageScript: String {
        coreProtocolHandlerScript()
    }

    /// Opens a handler's page as a link from elsewhere would open (the app controller sets it).
    var openPage: ((URL) -> Void)?

    // MARK: Private

    private let defaults: UserDefaults

    var handlers: [CoreProtocolHandler] {
        coreProtocolHandlersDecode(json: defaults.string(forKey: Self.handlersKey) ?? "")
    }

    /// Whether the person opted in to opening email links from other apps.
    var opensEmailLinksFromOtherApps: Bool {
        defaults.bool(forKey: Self.emailLinksKey)
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    /// Takes a page script's address; true when it was one, so the page loads nothing.
    @objc nonisolated static func takeHandoff(_ urlString: String) -> Bool {
        guard coreProtocolHandlerHandoff(address: urlString) != nil else { return false }
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: requested, object: nil, userInfo: ["url": urlString])
        }
        return true
    }

    /// The handler a handed-over call asks for, nil when the rules refuse it or the person already allowed it.
    func request(fromHandoff urlString: String) -> CoreProtocolHandler? {
        guard let call = coreProtocolHandlerHandoff(address: urlString),
              let handler = coreProtocolHandlerRequest(scheme: call.scheme, url: call.url, pageUrl: call.page),
              !coreProtocolHandlersContains(handlers: handlers, handler: handler)
        else { return nil }
        return handler
    }

    func allow(_ handler: CoreProtocolHandler) {
        save(coreProtocolHandlersAdding(handlers: handlers, handler: handler))
    }

    func remove(_ handler: CoreProtocolHandler) {
        save(coreProtocolHandlersRemoving(handlers: handlers, handler: handler))
    }

    /// The page a link of a handled scheme opens, nil when no site handles its scheme.
    func target(for url: URL) -> URL? {
        coreProtocolHandlerTarget(handlers: handlers, link: url.absoluteString).flatMap(URL.init(string:))
    }

    /// A system link needs a separate opt-in, even when the site already handles links in web pages.
    func targetFromOtherApp(for url: URL) -> URL? {
        guard url.scheme?.lowercased() == "mailto", opensEmailLinksFromOtherApps else { return nil }
        return target(for: url)
    }

    /// A claimed link stays claimed if its recipient disappears. Never fall back to an external app.
    func openWithHandler(_ urlString: String, privatePage: ((URL) -> Void)? = nil) -> Bool {
        guard let url = URL(string: urlString), let target = target(for: url) else { return false }
        (privatePage ?? openPage)?(target)
        return true
    }

    /// Settings' opt-in. On, OpenArc becomes the system's `mailto:` handler; off, Mail takes the links back if
    /// OpenArc had them. A copy started for checks never changes the owner's handler.
    func setOpensEmailLinksFromOtherApps(_ on: Bool) {
        defaults.set(on, forKey: Self.emailLinksKey)
        guard BrowserWindowPresentation.mayChangeSystemHandlers() else { return }
        let workspace = NSWorkspace.shared
        guard let link = URL(string: "mailto:") else { return }
        let own = Bundle.main.bundleURL.standardizedFileURL
        if on {
            workspace.setDefaultApplication(at: own, toOpenURLsWithScheme: "mailto") { _ in }
        } else if workspace.urlForApplication(toOpen: link)?.standardizedFileURL == own,
                  let mail = workspace.urlForApplication(withBundleIdentifier: Self.mailBundleIdentifier)
        {
            workspace.setDefaultApplication(at: mail, toOpenURLsWithScheme: "mailto") { _ in }
        }
    }

    private func save(_ handlers: [CoreProtocolHandler]) {
        defaults.set(coreProtocolHandlersEncode(handlers: handlers), forKey: Self.handlersKey)
        NotificationCenter.default.post(name: Self.changed, object: self)
    }
}
