// BrowserGPUIAutomation.swift

import AppKit

// MARK: - BrowserGPUIScriptModel

/// A request goes to exactly one GPUI window. Only JavaScript and Reader reply asynchronously.
@MainActor final class BrowserGPUIScriptModel: BrowserScriptModel {
    typealias Request = (String, String, String, @escaping (String?) -> Void) -> Void

    typealias PageSource = (BrowserAppIntentsBridge.Page, BrowserGPUIScriptModel)

    /// The page a new tab without an address opens.
    private static let defaultNewTabURLString = "https://www.google.com"

    let isIncognito: Bool

    private let request: Request

    var state: BrowserScriptState? {
        guard let json = send("state") else { return nil }
        return try? JSONDecoder().decode(BrowserScriptState.self, from: Data(json.utf8))
    }

    var scriptTabs: [BrowserScriptState.Tab] { state?.tabs ?? [] }
    var scriptSpaces: [BrowserScriptState.Space] { state?.spaces ?? [] }
    var scriptSelectedTabID: String? { state?.selectedTabID }
    var scriptSelectedSpaceID: String? { state?.selectedSpaceID }
    var scriptAllowsJavaScript: Bool { send("allowsJavaScript") == "true" }

    init(isIncognito: Bool, request: @escaping Request) {
        self.isIncognito = isIncognito
        self.request = request
    }

    /// Shortcuts only sees loaded web pages in profile windows. A shared tab may be dormant in a peer window.
    static func pages(in windows: [BrowserGPUIScriptModel]) -> [PageSource] {
        var shown = [PageSource]()
        var others = [PageSource]()
        var seen = Set<String>()
        for window in windows where !window.isIncognito {
            guard let state = window.state else { continue }
            for tab in state.tabs where tab.hasPage {
                guard let url = BrowserHandoff.offeredURL(urlString: tab.urlString, isIncognito: false),
                      seen.insert(tab.id).inserted else { continue }
                let page = BrowserAppIntentsBridge.Page(
                    tabID: tab.id, title: tab.displayTitle, url: url, source: window, pageID: tab.pageID,
                )
                if state.selectedTabID == tab.id { shown.append((page, window)) }
                else { others.append((page, window)) }
            }
        }
        return shown + others
    }

    static func readText(
        _ page: BrowserAppIntentsBridge.Page,
        in windows: [BrowserGPUIScriptModel],
        completion: @escaping (String?) -> Void,
    ) {
        guard let window = page.source as? BrowserGPUIScriptModel, !window.isIncognito,
              windows.contains(where: { $0 === window }), let pageID = page.pageID,
              let tab = window.scriptTab(id: page.tabID), tab.id == page.tabID, tab.hasPage, tab.pageID == pageID,
              BrowserHandoff.offeredURL(urlString: tab.urlString, isIncognito: false) == page.url
        else { return completion(nil) }
        window.request("reader", page.tabID, page.url.absoluteString, completion)
    }

    func send(_ operation: String, id: String = "", value: String = "") -> String? {
        // A URL is never an alternate route for an Apple Events script.
        if ["open", "navigate", "small", "link"].contains(operation),
           let colon = value.firstIndex(of: ":"),
           String(decoding: value[..<colon].utf8.filter { $0 > 32 }, as: UTF8.self).lowercased() == "javascript"
        {
            return nil
        }
        var result: String?
        request(operation, id, value) { result = $0 }
        return result
    }

    func scriptTab(id: String) -> BrowserScriptState.Tab? {
        guard let json = send("tab", id: id) else { return nil }
        return try? JSONDecoder().decode(BrowserScriptState.Tab.self, from: Data(json.utf8))
    }

    func scriptOpen(url: URL?, spaceID: String?) -> String? {
        send("open", id: spaceID ?? "", value: url?.absoluteString ?? Self.defaultNewTabURLString)
    }

    func scriptNavigate(id: String, url: String) {
        _ = send("navigate", id: id, value: url)
    }

    func scriptAction(_ action: BrowserScriptAction, id: String) {
        _ = send(action.rawValue, id: id)
    }

    func scriptEvaluate(_ code: String, id: String, completion: @escaping @MainActor (String?) -> Void) {
        request("execute", id, code, completion)
    }
}

// MARK: - BrowserGPUIAutomation

/// The app target owns the scripting classes and App Intents metadata in both interfaces.
@MainActor @objc(OpenArcAutomation) final class BrowserGPUIAutomation: NSObject {
    private static let models = NSMapTable<NSWindow, BrowserGPUIScriptModel>.weakToStrongObjects()

    @objc static var appleScriptWindows: [BrowserScriptWindow] {
        ordered.map { BrowserScriptWindow(window: $0.0, model: $0.1, windowOrder: windowOrder) }
    }

    private static var ordered: [(NSWindow, BrowserGPUIScriptModel)] {
        NSApp.orderedWindows.compactMap { window in
            models.object(forKey: window).map { (window, $0) }
        }
    }

    @objc(registerWindow:incognito:request:)
    static func register(window: NSWindow, incognito: Bool, request: @escaping BrowserGPUIScriptModel.Request) {
        models.setObject(BrowserGPUIScriptModel(isIncognito: incognito, request: request), forKey: window)
        let bridge = BrowserAppIntentsBridge.shared
        bridge.pages = { BrowserGPUIScriptModel.pages(in: ordered.map(\.1)).map(\.0) }
        bridge.readText = { page, done in
            BrowserGPUIScriptModel.readText(page, in: ordered.map(\.1), completion: done)
        }
        bridge.open = { url in
            _ = ordered.first?.1.send("link", value: url.absoluteString)
        }
    }

    @objc(insertInAppleScriptWindows:) static func insertWindow(_ script: BrowserScriptWindow) {
        let previous = Set(ordered.map { ObjectIdentifier($0.0) })
        _ = ordered.first?.1.send("window", value: script.mode)
        guard let (window, model) = ordered
            .first(where: { !previous.contains(ObjectIdentifier($0.0)) && $0.1.isIncognito == script.isIncognito })
        else { return }
        script.attach(window: window, model: model, windowOrder: windowOrder)
    }

    @objc(insertInAppleScriptTabs:) static func insertTab(_ tab: BrowserScriptTab) {
        _ = ordered.first?.1.send("small", value: tab.pendingURLString ?? "")
    }

    @objc(updateActivity:title:url:tabID:)
    static func updateActivity(_ window: NSWindow, title: String, url: String?, tabID: String?) {
        let offered = BrowserHandoff.offeredURL(urlString: url, isIncognito: false)
        BrowserHandoff.update(window, title: title, url: offered, tabID: tabID)
    }

    private static func windowOrder() -> [NSWindow] {
        ordered.map(\.0)
    }
}
