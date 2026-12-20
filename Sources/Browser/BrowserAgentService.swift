// BrowserAgentService.swift

import AppKit
import Foundation

// MARK: - BrowserAgentError

struct BrowserAgentError: Error {
    let message: String

    init(_ message: String) { self.message = message }
}

// MARK: - BrowserAgentService

/// What the `openarc` command line and MCP server can do. A signed-in password is
/// typed by the browser after the person agrees and never comes back in a result.
@MainActor final class BrowserAgentService {
    /// Seconds to wait for a DevTools answer; a script may take a while, a stalled page never answers.
    static let devToolsTimeout: Double = 60
    /// The key of a node on an engine without DevTools' DOM (WebKit, Ladybird): a script expression that finds the
    /// element in the page, in place of DevTools' node ids.
    static let scriptNodeKey = "openArcScript"
    static let scriptNodeMissingKey = "openArcMissing"

    /// Focuses a field and empties it, so typed text replaces what it held.
    static let clearFieldFunction = coreAgentClearFieldFunction()

    /// Who sent the request being answered, for the person to see while it acts.
    @TaskLocal static var caller: BrowserAgentCaller?

    // MARK: Internal

    /// Windows an agent may reach. Incognito windows are left out.
    var models: () -> [BrowserChromeModel]
    /// Asks the person before a saved password goes into a page.
    var approveSignIn: @MainActor (_ username: String, _ host: String) async -> Bool

    /// Each agent session's tabs: the ones it opened, and the one its commands go to.
    var sessions = [String: BrowserAgentSession]()
    var idleCleanup: Task<Void, Never>?
    /// Tabs an action is running in now; with the sessions' own tabs, they are kept drawn (`refreshAgentTabs`).
    var actingTabs = Set<String>()
    /// Tabs told to act as focused, so a page in the background takes keys as the front one does.
    var focusEmulatedTabs = Set<String>()

    /// Refs by DOM node, for the document (`documentID`) the snapshot read; a new document drops them.
    var refsByTab = [String: (document: String, refs: [Int: String])]()
    /// What each ref showed in its tab's snapshots, to tell a gone or changed element from the one the agent saw.
    var refLabels = [String: [String: CoreAgentRefLabel]]()
    /// The highest ref number a tab handed out, over all its documents: a new document's refs go on from it, so a
    /// ref from an earlier page never names an element of the new one.
    var refFloor = [String: Int]()
    /// Refs of a tab's earlier documents, to say so when an agent uses one.
    var retiredRefs = [String: Set<String>]()
    var sealedTabs = [String: Set<String>]()
    /// Each tab's last outline per scope, so the next snapshot can say what changed.
    var outlinesByTab = [String: (urlString: String, outlines: [String: String])]()
    /// Last interactive outline per tab/URL so consecutive actions reuse `before` without a second AX-tree pass.
    var cachedInteractiveOutline = [String: (url: String, outline: String)]()
    /// Tabs where CDP `Accessibility.enable` / `DOM.enable` / lean media blocking were already enabled.
    var accessibilityEnabledTabs = Set<String>()
    var domEnabledTabs = Set<String>()
    var leanTabs = Set<String>()
    /// Tabs whose last snapshot came from the page's own DOM, by document: their refs live in the page, in
    /// `window[scriptRefsKey]`.
    var scriptRefTabs = [String: String]()
    let scriptRefsKey = "__openArcAgentRefs" + UUID().uuidString.prefix(8)
    /// Whether the person lets this caller in; asked before its first request is answered.
    var admit: (BrowserAgentCaller, pid_t) async -> Bool = { _, _ in true }

    private var sensitiveFields = [String: Set<Int64>]()

    /// Callers by the process on the other end of the socket.
    private var callers = [pid_t: BrowserAgentCaller]()

    init(
        models: @escaping () -> [BrowserChromeModel],
        approveSignIn: @escaping @MainActor (_ username: String, _ host: String) async -> Bool,
    ) {
        self.models = models
        self.approveSignIn = approveSignIn
    }

    static func encode(_ value: [String: Any]) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: value, options: [.withoutEscapingSlashes])) ??
            Data("{}".utf8)
        return String(data: data, encoding: .utf8) ?? "{}"
    }

    // MARK: Encoding

    static func javaScriptLiteral(_ text: String) -> String? {
        coreAgentJavascriptLiteral(text: text)
    }

    private static func color(hex: String) -> BrowserSpaceTheme.Color? {
        coreAgentColor(hex: hex).map { BrowserSpaceTheme.Color($0.red, $0.green, $0.blue) }
    }

    private static func screenshotFormat(_ params: [String: Any]) -> String {
        if let explicit = (params["format"] as? String)?.lowercased(),
           ["webp", "png", "jpeg", "jpg"].contains(explicit)
        {
            return explicit == "jpg" ? "jpeg" : explicit
        }
        if let path = params["path"] as? String {
            switch (path as NSString).pathExtension.lowercased() {
            case "png": return "png"
            case "jpeg", "jpg": return "jpeg"
            case "webp": return "webp"
            default: break
            }
        }
        return "webp"
    }

    /// Answers one line from the client process `peer`, once the person has let it in.
    func respond(toLine line: String, peer: pid_t) async -> String {
        let caller = callers[peer] ?? (peer > 0
            ? BrowserAgentCaller.of(pid: peer)
            : BrowserAgentCaller(
                agent: nil,
                appPath: nil,
            ))
        callers[peer] = caller
        guard await admit(caller, peer) else {
            let request = line.data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0) }
            var response: [String: Any] = ["error": BrowserStrings.agentConsentRefused(caller.title)]
            if let id = (request as? [String: Any])?["id"] { response["id"] = id }
            return Self.encode(response)
        }
        return await Self.$caller.withValue(caller) { await respond(toLine: line) }
    }

    /// Answers one line from the app's own chat, which the person started: nothing to ask, and its pill names the
    /// chat.
    func respondAsChat(toLine line: String) async -> String {
        await Self.$caller.withValue(.chat) { await respond(toLine: line) }
    }

    /// Answers one line of the socket protocol.
    func respond(toLine line: String) async -> String {
        guard let data = line.data(using: .utf8),
              let request = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let method = request["method"] as? String
        else { return Self.encode(["error": "That request is not valid JSON."]) }
        let id = request["id"]
        var response = [String: Any]()
        if let id { response["id"] = id }
        do {
            response["result"] = try await handle(method: method, params: request["params"] as? [String: Any] ?? [:])
        } catch let error as BrowserAgentError {
            response["error"] = error.message
        } catch {
            response["error"] = error.localizedDescription
        }
        return Self.encode(response)
    }

    func handle(method: String, params: [String: Any]) async throws -> Any {
        try Task.checkCancellation()
        touchSession(params)
        return try await answer(method: method, params: params)
    }

    /// The windows of the profile `params` names by id or name, key window first; every window without one.
    func windows(_ params: [String: Any]) throws -> [BrowserChromeModel] {
        let all = models()
        guard let wanted = (params["profile"] as? String)?.lowercased(), !wanted.isEmpty else { return all }
        let matching = all.filter {
            $0.profile.id.lowercased() == wanted || $0.profile.displayName.lowercased() == wanted
        }
        guard !matching.isEmpty else {
            throw BrowserAgentError("No open window has the profile \(wanted). See `openarc profiles`.")
        }
        return matching
    }

    /// The window an agent's command goes to when it names no tab.
    func window(_ params: [String: Any]) throws -> BrowserChromeModel {
        guard let model = try windows(params).first else { throw BrowserAgentError("OpenArc has no window open.") }
        return model
    }

    func target(_ params: [String: Any]) throws -> (model: BrowserChromeModel, tab: BrowserChromeModel.Tab) {
        if let id = params["tab"] as? String {
            if let found = tab(id), try windows(params).contains(where: { $0 === found.model }) {
                return found
            }
            throw BrowserAgentError("No tab \(id). Run `openarc tabs`.")
        }
        // An agent's commands go to its own tab, never to whatever the person has in front.
        if let session = session(params) {
            guard let id = sessions[session]?.current, let found = tab(id),
                  try windows(params).contains(where: { $0 === found.model })
            else {
                throw BrowserAgentError(
                    "This agent has no tab yet. `openarc open <url>` opens one in the background; `openarc here` "
                        + "takes the page the person is looking at; `--tab <id>` picks one from `openarc tabs`.",
                )
            }
            return found
        }
        guard let model = try windows(params).first, let tab = model.currentTab else {
            throw BrowserAgentError("No tab is selected. Run `openarc open <url>`.")
        }
        return (model, tab)
    }

    /// The tab, with its page created, as a dormant pin has none yet.
    func loadedTarget(_ params: [String: Any]) async throws -> (BrowserChromeModel, BrowserChromeModel.Tab) {
        let (model, tab) = try target(params)
        if tab.creationState == .ready, !model.hasNoPage(tab.id) {
            model.wakeTabIfFrozen(tab.id)
            return (model, tab)
        }
        model.loadAgentPageIfNeeded(id: tab.id)
        for _ in 0..<75 {
            try? await Task.sleep(for: .milliseconds(200))
            if let current = model.tabs.first(where: { $0.syncID == tab.syncID && $0.creationState == .ready }) {
                if current.id != tab.id, let session = session(params), sessions[session]?.current == tab.id {
                    adopt(current.id, by: session, opened: false)
                }
                return (model, current)
            }
        }
        throw BrowserAgentError("That tab's page did not start in time.")
    }

    func devTools(
        _ model: BrowserChromeModel,
        _ tabID: String,
        _ method: String,
        _ params: [String: Any] = [:],
    ) async throws -> [String: Any] {
        guard let data = try await devToolsAnswer(model, tabID, method, params).data(using: .utf8),
              let dictionary = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { throw BrowserAgentError("The page did not answer \(method).") }
        return dictionary
    }

    /// An accessibility tree DevTools answers, read by the core without turning it into Foundation objects.
    func devToolsTree(
        _ model: BrowserChromeModel,
        _ tabID: String,
        _ params: [String: Any] = [:],
    ) async throws -> CoreAgentTree {
        guard let tree = try await coreAgentTree(
            json: devToolsAnswer(model, tabID, "Accessibility.getFullAXTree", params),
        ) else { throw BrowserAgentError("The page did not answer Accessibility.getFullAXTree.") }
        return tree
    }

    func run(_ model: BrowserChromeModel, _ tabID: String, script: String) async throws -> Any? {
        let result = try await devTools(model, tabID, "Runtime.evaluate", [
            "expression": script, "returnByValue": true, "awaitPromise": true,
        ])
        if let details = result["exceptionDetails"] as? [String: Any] {
            let exception = details["exception"] as? [String: Any]
            throw BrowserAgentError(
                exception?["description"] as? String ?? details["text"] as? String ?? "The script failed.",
            )
        }
        return (result["result"] as? [String: Any])?["value"]
    }

    func ensureDOMEnabled(_ model: BrowserChromeModel, _ tabID: String) async throws {
        guard !domEnabledTabs.contains(tabID) else { return }
        _ = try await devTools(model, tabID, "DOM.enable")
        domEnabledTabs.insert(tabID)
    }

    func applyLeanMode(_ lean: Bool, _ model: BrowserChromeModel, _ tabID: String) async {
        if lean {
            guard !leanTabs.contains(tabID) else { return }
            _ = try? await devTools(model, tabID, "Network.enable")
            if await (try? devTools(
                model,
                tabID,
                "Network.setBlockedURLs",
                ["urls": coreAgentLeanBlockedUrls()],
            )) != nil {
                leanTabs.insert(tabID)
            }
        } else if leanTabs.remove(tabID) != nil {
            _ = try? await devTools(model, tabID, "Network.setBlockedURLs", ["urls": []])
        }
    }

    func waitForLoad(
        _ model: BrowserChromeModel,
        _ tabID: String,
        timeout: Double = 15,
        previousOrigin: Double? = nil,
        newTab: Bool = false,
    ) async {
        // A new WebKit view reports its initial about:blank as complete before navigation starts.
        let probeScript = newTab
            ? "[document.readyState, performance.timeOrigin, location.href]"
            : "[document.readyState, performance.timeOrigin]"
        let start = Date()
        var sawLoading = false
        while Date().timeIntervalSince(start) < timeout {
            let elapsed = Date().timeIntervalSince(start)
            // Ladybird keeps the old document until the new one's response arrives, but marks the tab loading at once.
            let loading = model.tabs.first { $0.id == tabID }?.isLoading ?? false
            if loading { sawLoading = true }
            if !loading {
                let probe = try? await run(model, tabID, script: probeScript)
                if let pair = probe as? [Any],
                   let state = pair.first as? String,
                   state == "complete",
                   !(newTab && pair.count > 2 && pair[2] as? String == "about:blank")
                {
                    let origin = (pair.count > 1 ? pair[1] as? Double : nil)
                    if let previousOrigin {
                        if origin != previousOrigin || sawLoading || elapsed >= 0.08 {
                            return
                        }
                    } else {
                        return
                    }
                } else if let state = probe as? String, state == "complete" {
                    // Mock engines in unit tests may answer a plain "complete" string.
                    return
                }
            }
            let delayMs = elapsed < 0.2 ? 10 : (elapsed < 1.0 ? 25 : 80)
            try? await Task.sleep(for: .milliseconds(delayMs))
        }
    }

    func pageSummary(_ model: BrowserChromeModel, _ tabID: String) -> [String: Any] {
        let tab = model.tabs.first { $0.id == tabID }
        return ["tab": tabID, "title": tab?.title ?? "", "url": tab?.urlString ?? ""]
    }

    func requiredString(_ params: [String: Any], _ key: String) throws -> String {
        guard let value = params[key] as? String, !value.isEmpty else {
            throw BrowserAgentError("Missing \(key).")
        }
        return value
    }

    /// Script addresses would get around the scripts being off after a sign-in.
    func webURL(_ text: String) throws -> URL {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let candidate = URL(string: trimmed).flatMap { $0.scheme == nil ? nil : $0 }
            ?? BrowserBookmarkEditor.normalizedAddress(trimmed).flatMap(URL.init(string:))
        guard let url = candidate, ["http", "https", "file", "openarc"].contains(url.scheme?.lowercased() ?? "") else {
            throw BrowserAgentError("\(text) is not an address OpenArc will open for an agent.")
        }
        return url
    }

    func filteredSnapshot(_ method: String, _ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let query = method == "find" ? try requiredString(params, "query") : nil
        let text = try await outline(params, model, tab).outline
        let filtered = coreAgentFilteredOutline(outline: text, query: query, form: method == "form")
        var result = pageSummary(model, tab.id)
        result["snapshot"] = coreAgentBudget(text: filtered, limit: coreAgentSnapshotBudget())
        return result
    }

    func snapshot(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let (outline, previous) = try await outline(params, model, tab)
        // An agent reads a budget of the page, what it can act on first; `full` lifts it.
        let full = params["full"] as? Bool == true
        let limit = full
            ? UInt32(BrowserAgentSnapshot.maximumLength)
            : coreAgentSnapshotBudget()
        var result = pageSummary(model, tab.id)
        if !full, params["showDiff"] as? Bool != true, let previous,
           let compact = coreAgentAutoDiff(previous: previous, current: outline, limit: limit)
        {
            result["snapshot"] = compact
            result["autoDiff"] = true
        } else {
            result["snapshot"] = coreAgentBudget(text: outline, limit: limit)
        }
        result["diff"] = coreAgentBudget(
            text: previous.map { BrowserAgentSnapshot.diff(from: $0, to: outline) } ?? outline,
            limit: limit,
        )
        return result
    }

    /// The whole outline of the page or of the element `params` names, and the last one taken with the same scope
    /// and filter on the same page, for a diff.
    func outline(
        _ params: [String: Any],
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
    ) async throws -> (outline: String, previous: String?) {
        let interactive = params["interactive"] as? Bool ?? false
        let (document, hasSensitive) = await documentProbe(model, tab)
        let outline: String
        let axAvailable: Bool
        if accessibilityEnabledTabs.contains(tab.id) {
            axAvailable = true
        } else if await (try? devTools(model, tab.id, "Accessibility.enable")) != nil {
            accessibilityEnabledTabs.insert(tab.id)
            axAvailable = true
        } else {
            axAvailable = false
        }
        if axAvailable {
            outline = try await accessibilityOutline(
                params,
                interactive: interactive,
                document: document,
                hasSensitive: hasSensitive,
                model,
                tab,
            )
            scriptRefTabs[tab.id] = nil
        } else {
            // An engine without DevTools: the page outlines its own DOM.
            let root: String? =
                if params["ref"] != nil || params["selector"] != nil {
                    try await node(params, model, tab, reading: true)[Self.scriptNodeKey] as? String
                } else {
                    nil
                }
            if scriptRefTabs[tab.id] != document {
                retire(tab.id)
                // The page's store numbers refs on from the tab's earlier documents.
                if let store = Self.javaScriptLiteral(scriptRefsKey) {
                    _ = try? await run(model, tab.id, script: """
                    window[\(store)] ??= {byRef: new Map(), refOf: new WeakMap(), next: \(refFloor[tab.id, default: 0] +
                        1)}
                    """)
                }
            }
            let script = BrowserAgentSnapshot.pageOutlineScript(
                storeKey: scriptRefsKey,
                interactiveOnly: interactive,
                root: root.map { "((\($0)) ?? null)" },
            )
            guard let pageOutline = try await run(model, tab.id, script: script) as? String else {
                throw BrowserAgentError("That element is not on the page.")
            }
            outline = pageOutline
            refsByTab[tab.id] = nil
            scriptRefTabs[tab.id] = document
        }
        var labels = refLabels[tab.id] ?? [:]
        for label in coreAgentRefLabels(outline: outline) {
            labels[label.reference] = label
            if let number = Int(label.reference.dropFirst()) {
                refFloor[tab.id] = max(refFloor[tab.id, default: 0], number)
            }
        }
        refLabels[tab.id] = labels
        if interactive, params["ref"] == nil, params["selector"] == nil {
            cachedInteractiveOutline[tab.id] = (tab.urlString, outline)
        }
        // The diff compares with the last outline of the same page, scope and filter.
        let key = "\(interactive) \(params["ref"] ?? "") \(params["selector"] ?? "")"
        var outlines = outlinesByTab[tab.id]
        if outlines?.urlString != tab.urlString {
            outlines = (tab.urlString, [:])
        }
        let previous = outlines?.outlines[key]
        outlines?.outlines[key] = outline
        outlinesByTab[tab.id] = outlines
        return (outline, previous)
    }

    // MARK: Acting

    /// A DOM node from a snapshot ref or a CSS selector, in DevTools' terms; on an engine without DevTools' DOM, a
    /// script node (`scriptNodeKey`) that finds the element in the page.
    /// A ref names the element the agent saw: one from an earlier document, gone from the page or turned into
    /// another control is refused with what happened, and nothing acts on it. `reading` lets a read find the same
    /// control again when the page redrew it, if exactly one has its role and name.
    func node(
        _ params: [String: Any],
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
        reading: Bool = false,
    ) async throws -> [String: Any] {
        if let ref = params["ref"] as? String {
            return try await refNode(ref, model, tab, reading: reading)
        }
        let selector = try requiredString(params, "selector")
        let domOK: Bool
        if domEnabledTabs.contains(tab.id) {
            domOK = true
        } else if await (try? devTools(model, tab.id, "DOM.enable")) != nil {
            domEnabledTabs.insert(tab.id)
            domOK = true
        } else {
            domOK = false
        }
        guard domOK else {
            guard let literal = Self.javaScriptLiteral(selector) else {
                throw BrowserAgentError("Nothing matches \(selector).")
            }
            return [
                Self.scriptNodeKey: "document.querySelector(\(literal))",
                Self.scriptNodeMissingKey: "Nothing matches \(selector).",
            ]
        }
        let document = try await devTools(model, tab.id, "DOM.getDocument", ["depth": 0])
        guard let rootID = (document["root"] as? [String: Any])?["nodeId"] as? Int else {
            throw BrowserAgentError("The page has no document yet.")
        }
        let found = try await devTools(model, tab.id, "DOM.querySelector", ["nodeId": rootID, "selector": selector])
        guard let nodeID = found["nodeId"] as? Int, nodeID != 0 else {
            throw BrowserAgentError("Nothing matches \(selector).")
        }
        return ["nodeId": nodeID]
    }

    func center(
        of node: [String: Any],
        _ model: BrowserChromeModel,
        _ tabID: String,
    ) async throws -> (x: Double, y: Double) {
        if let expression = node[Self.scriptNodeKey] as? String {
            let value = try await run(model, tabID, script: """
            (() => { const e = \(expression); if (!e) return null;
            try { e.scrollIntoView({block: 'center', inline: 'center', behavior: 'instant'}); }
            catch (_) { e.scrollIntoView(); }
            const r = e.getClientRects()[0]; return r ? [r.left + r.width / 2, r.top + r.height / 2] : []; })()
            """)
            guard let point = value as? [Double] else {
                throw BrowserAgentError(node[Self.scriptNodeMissingKey] as? String ?? "That element is gone.")
            }
            guard point.count == 2 else { throw BrowserAgentError("That element has no place on screen.") }
            return (point[0], point[1])
        }
        _ = try await devTools(model, tabID, "DOM.scrollIntoViewIfNeeded", node)
        let quads = try await devTools(model, tabID, "DOM.getContentQuads", node)
        guard let quad = (quads["quads"] as? [[Double]])?.first, quad.count == 8 else {
            throw BrowserAgentError("That element has no place on screen.")
        }
        return ((quad[0] + quad[2] + quad[4] + quad[6]) / 4, (quad[1] + quad[3] + quad[5] + quad[7]) / 4)
    }

    func click(_ params: [String: Any], count: Int = 1) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let target = try await node(params, model, tab)
        return try await clickNode(target, params, model, tab, count: count)
    }

    func clickNode(
        _ target: [String: Any],
        _ params: [String: Any],
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
        count: Int = 1,
    ) async throws -> [String: Any] {
        // A page an agent drives is kept drawn behind the shown one; it shows within a moment. One that stays
        // hidden (several panes on screen, or an engine that keeps it so) draws nothing, so the engine can't aim
        // a pointer press at it, and the element gets the same events from a script instead.
        var hidden = try await run(model, tab.id, script: "document.visibilityState") as? String == "hidden"
        for _ in 0..<5 where hidden {
            try? await Task.sleep(for: .milliseconds(50))
            hidden = try await run(model, tab.id, script: "document.visibilityState") as? String == "hidden"
        }
        if hidden {
            try await waitUntilEnabled(target, model, tab.id)
            _ = try await call(BrowserAgentSnapshot.clickScript, arguments: [count], on: target, model, tab.id)
            return pageSummary(model, tab.id)
        }
        let point = try await clickPoint(of: target, params, model, tab.id, count: count)
        var events = [("mouseMoved", 0, 0)]
        for click in 1...count {
            events += [("mousePressed", 1, click), ("mouseReleased", 0, click)]
        }
        for (type, buttons, clickCount) in events {
            var event: [String: Any] = ["type": type, "x": point.x, "y": point.y, "buttons": buttons]
            if type != "mouseMoved" {
                event["button"] = "left"
                event["clickCount"] = clickCount
            }
            _ = try await devTools(model, tab.id, "Input.dispatchMouseEvent", event)
        }
        return pageSummary(model, tab.id)
    }

    // MARK: Private

    /// The tab `id` in any window.
    func tab(_ id: String) -> (model: BrowserChromeModel, tab: BrowserChromeModel.Tab)? {
        for model in models() {
            if let tab = model.tabs.first(where: { $0.id == id }) {
                return (model, tab)
            }
        }
        return nil
    }

    func screenshot(_ params: [String: Any], save: Bool = true) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        var format = Self.screenshotFormat(params)
        var capture: [String: Any] = [
            "format": format,
            "optimizeForSpeed": true,
            "captureBeyondViewport": params["fullPage"] as? Bool ?? false,
        ]
        if format != "png" {
            let quality = (params["quality"] as? Int) ?? (params["quality"] as? Double).map(Int.init) ?? 75
            capture["quality"] = min(max(quality, 1), 100)
        }
        if params["ref"] != nil || params["selector"] != nil {
            capture["clip"] = try await clip(of: node(params, model, tab, reading: true), model, tab.id)
            capture["captureBeyondViewport"] = true
        }
        let annotated = params["annotate"] as? Bool == true
        var labels = [String]()
        if annotated {
            labels = try await showRefLabels(model, tab)
        }
        var shot = try? await devTools(model, tab.id, "Page.captureScreenshot", capture)
        if shot?["data"] == nil, format != "png" {
            format = "png"
            capture["format"] = "png"
            capture.removeValue(forKey: "quality")
            shot = try await devTools(model, tab.id, "Page.captureScreenshot", capture)
        }
        let viewportScript = annotated
            ? "(() => { (\(BrowserAgentSnapshot.removeLabelsScript)); return [innerWidth, innerHeight, devicePixelRatio]; })()"
            : "[innerWidth, innerHeight, devicePixelRatio]"
        let viewport = try? await run(model, tab.id, script: viewportScript) as? [Double]
        guard let base64 = shot?["data"] as? String, let data = Data(base64Encoded: base64) else {
            throw BrowserAgentError("The page gave no picture. A background tab may need `openarc select` first.")
        }
        let ext = format == "jpeg" ? "jpg" : format
        let path = params["path"] as? String ?? FileManager.default
            .temporaryDirectory
            .appendingPathComponent("openarc-\(UUID().uuidString.prefix(8)).\(ext)")
            .path
        var result = pageSummary(model, tab.id)
        if save {
            try data.write(to: URL(fileURLWithPath: path))
            result["path"] = path
        }
        result["format"] = format
        result["bytes"] = data.count
        if let viewport, viewport.count == 3 {
            result["viewport"] = ["width": viewport[0], "height": viewport[1], "scale": viewport[2]]
        }
        if annotated {
            result["refs"] = labels
        }
        if params["includeData"] as? Bool == true {
            result["data"] = base64
        }
        return result
    }

    /// Reads the document identity and whether any sensitive input matches the current DOM in one JS call.
    private func documentProbe(_ model: BrowserChromeModel, _ tab: BrowserChromeModel.Tab) async -> (String, Bool?) {
        let selector = Self.javaScriptLiteral(coreAgentSensitiveSelector()) ?? "''"
        let raw = try? await run(
            model,
            tab.id,
            script: "[performance.timeOrigin, !!document.querySelector(\(selector))]",
        )
        if let pair = raw as? [Any], let origin = pair.first as? Double {
            return (String(origin), pair.count > 1 ? pair[1] as? Bool : nil)
        }
        if let origin = raw as? Double {
            return (String(origin), nil)
        }
        return (tab.urlString, nil)
    }

    private func answer(method: String, params: [String: Any]) async throws -> Any {
        switch method {
        case "status": status()
        case "tabs": try tabList(params)
        case "profiles": profileList()
        case "open": try await open(params)
        case "select": try select(params)
        case "use": try use(params)
        case "handoff": try await handoff(params)
        case "mouse": try await reportingChanges(params) { params in try await self.input("mouse", params) }
        case "close": try close(params)
        case "navigate": try await navigate(params)
        case "back": try await history(params, forward: false)
        case "forward": try await history(params, forward: true)
        case "reload": try await reload(params)
        case "read": try await read(params)
        case "find", "form":
            try await filteredSnapshot(method, params)
        case "snapshot": try await snapshot(params)
        case "click": try await reportingChanges(params) { params in try await self.click(params) }
        case "fill": try await reportingChanges(params, fastLocal: true) { params in try await self.fill(params) }
        case "type": try await reportingChanges(params, fastLocal: true) { params in try await self.type(params) }
        case "press": try await reportingChanges(params) { params in try await self.input("press", params) }
        case "scroll": try await reportingChanges(params) { params in try await self.scroll(params) }
        case "screenshot": try await screenshot(params)
        case "eval": try await evaluate(params)
        case "wait": try await wait(params)
        case "hover": try await reportingChanges(params) { params in try await self.hover(params) }
        case "dblclick": try await reportingChanges(params) { params in try await self.click(params, count: 2) }
        case "choose": try await reportingChanges(params, fastLocal: true) { params in try await self.choose(params) }
        case "check": try await reportingChanges(params, fastLocal: true) { params in try await self.check(
                params,
                on: true,
            ) }
        case "uncheck": try await reportingChanges(params, fastLocal: true) { params in try await self.check(
                params,
                on: false,
            ) }
        case "upload": try await reportingChanges(params) { params in try await self.upload(params) }
        case "pdf": try await pdf(params)
        case "viewport": try await viewport(params)
        case "history": try history(params)
        case "notes": try notes(params)
        case "note": try note(params)
        case "downloads": try downloads(params)
        case "download": try await download(params)
        case "logins": logins(params)
        case "signin": try await signIn(params)
        case "bookmarks": try bookmarks(params)
        case "spaces": try spaceList(params)
        case "space.new": try newSpace(params)
        case "space.select": try selectSpace(params)
        case "space.update": try updateSpace(params)
        case "pin": try pin(params)
        case "split": try split(params)
        case "commandbar": try commandBar(params)
        case "repl": try await repl(params)
        case "batch": try await batch(params)
        case "here": try await here(params)
        case "dialog": try await dialog(params)
        case "commands": try commands(params)
        case "command": try command(params)
        case let method where method.hasPrefix("scripts."): try await scripts(method, params)
        case let method where method.hasPrefix("themes."): try themes(method, params)
        case let method where method.hasPrefix("plugins."): try await plugins(method, params)
        default: throw BrowserAgentError("Unknown command \(method). Run `openarc help`.")
        }
    }

    /// DevTools' answer as JSON text.
    private func devToolsAnswer(
        _ model: BrowserChromeModel,
        _ tabID: String,
        _ method: String,
        _ params: [String: Any],
    ) async throws -> String {
        let json = (try? JSONSerialization.data(withJSONObject: params)).flatMap { String(data: $0, encoding: .utf8) }
        // A page that stopped drawing never answers some methods; the agent hears so instead of waiting forever.
        var timedOut = false
        let result: String? = await withCheckedContinuation { continuation in
            var resumed = false
            let timeout = Task { @MainActor in
                try? await Task.sleep(for: .seconds(Self.devToolsTimeout))
                guard !resumed else { return }
                resumed = true
                timedOut = true
                continuation.resume(returning: nil)
            }
            model.executeDevTools(method: method, paramsJSON: json ?? "{}", tabID: tabID) { answer in
                guard !resumed else { return }
                resumed = true
                timeout.cancel()
                continuation.resume(returning: answer)
            }
        }
        if timedOut {
            throw BrowserAgentError(
                "The page did not answer \(method) in \(Int(Self.devToolsTimeout)) seconds. It may be showing a "
                    + "dialog of its own: `openarc select` shows the tab to the person.",
            )
        }
        guard let result else { throw BrowserAgentError("The page did not answer \(method).") }
        return result
    }

    /// Remember a password input even when the site changes its type to show the password.
    private func maskedFields(_ model: BrowserChromeModel, _ id: String) async throws -> [Int64]? {
        let document = try await devTools(model, id, "DOM.getDocument", ["depth": 0])
        guard let root = (document["root"] as? [String: Any])?["nodeId"] as? Int else { return nil }
        let found = try await devTools(model, id, "DOM.querySelectorAll", [
            "nodeId": root, "selector": coreAgentSensitiveSelector(),
        ])
        guard let ids = found["nodeIds"] as? [Int] else { return nil }
        for nodeID in ids {
            let backend = try await backendID(of: ["nodeId": nodeID], model, id)
            sensitiveFields[id, default: []].insert(Int64(backend))
        }
        return Array(sensitiveFields[id] ?? [])
    }

    /// The outline of Chromium's accessibility tree, with refs kept by DOM node.
    private func accessibilityOutline(
        _ params: [String: Any],
        interactive: Bool,
        document: String,
        hasSensitive: Bool?,
        _ model: BrowserChromeModel,
        _ tab: BrowserChromeModel.Tab,
    ) async throws -> String {
        let tree = try await devToolsTree(model, tab.id)
        var known = refsByTab[tab.id]
        if known?.document != document {
            retire(tab.id)
            // A placeholder ref on no node carries the numbering on from the tab's earlier documents.
            let floor = refFloor[tab.id, default: 0]
            known = (document, floor > 0 ? [Self.numberingNode: "e\(floor)"] : [:])
        }
        let scope: Int? =
            if params["ref"] != nil || params["selector"] != nil {
                try await backendID(of: node(params, model, tab, reading: true), model, tab.id)
            } else {
                nil
            }
        let frames = await frameTrees(in: tree, model, tab.id)
        let masked: [Int64]? =
            if tree.hasTextField() {
                if hasSensitive == false {
                    Array(sensitiveFields[tab.id] ?? [])
                } else {
                    try? await maskedFields(model, tab.id)
                }
            } else {
                []
            }
        var refs = known?.refs ?? [:]
        guard let outline = BrowserAgentSnapshot.outline(
            tree: tree,
            frames: frames,
            interactiveOnly: interactive,
            refs: &refs,
            scope: scope,
            maskedNodes: masked,
        ) else { throw BrowserAgentError("That element is not in the page's accessibility tree.") }
        refsByTab[tab.id] = (document, refs)
        return outline
    }

    private func status() -> [String: Any] {
        [
            "app": "OpenArc",
            "windows": models().count,
            "tabs": models().reduce(0) { $0 + $1.tabs.count },
            "selectedTab": models().first?.selectedTabID as Any,
        ]
    }

    private func tabList(_ params: [String: Any]) throws -> [[String: Any]] {
        let shown = try windows(params)
        let agent = session(params).flatMap { sessions[$0] }
        return models().enumerated().flatMap { index, model -> [[String: Any]] in
            guard shown.contains(where: { $0 === model }) else { return [] }
            return model.tabs.map { tab in
                var row: [String: Any] = [
                    "id": tab.id,
                    "title": tab.displayTitle,
                    "url": tab.urlString,
                    "window": index,
                    "profile": model.profile.id,
                    "selected": tab.id == model.selectedTabID,
                    "loaded": tab.creationState == .ready,
                    "pinned": tab.placement != .temporary,
                ]
                if let agent {
                    row["yours"] = agent.owned.contains(tab.id)
                    row["current"] = agent.current == tab.id
                }
                return row
            }
        }
    }

    // MARK: Tabs

    private func open(_ params: [String: Any]) async throws -> [String: Any] {
        let url = try webURL(requiredString(params, "url"))
        let model = try window(params)
        let session = session(params)
        // A background tab leaves the page the person is looking at on screen; an agent's tabs always open there.
        let background = params["background"] as? Bool == true || session != nil
        let opened = background ? model.openURLInBackgroundTab(url) : model.openURLInNewTab(url)
        if model.lastTabOpeningStopped {
            throw BrowserAgentError("A plugin's tab.opening hook stopped this tab.")
        }
        // A deferred starter tab can open alongside the requested tab and become ready first.
        guard let opened else { throw BrowserAgentError("The new tab could not be opened.") }
        if let session {
            adopt(opened, by: session, opened: true)
        }
        try await waitForNewTab(opened, in: model, lean: params["lean"] as? Bool == true)
        return pageSummary(model, opened)
    }

    private func waitForNewTab(_ id: String, in model: BrowserChromeModel, lean: Bool = false) async throws {
        let start = Date()
        while Date().timeIntervalSince(start) < 15 {
            if model.tabs.contains(where: { $0.id == id && $0.creationState == .ready }) {
                refreshAgentTabs()
                if model.agentOwnedTabIDs.contains(id) { model.setTabMuted(true, id: id) }
                if lean {
                    await applyLeanMode(true, model, id)
                }
                await waitForLoad(model, id, newTab: true)
                return
            }
            let delayMs = Date().timeIntervalSince(start) < 0.3 ? 10 : 40
            try? await Task.sleep(for: .milliseconds(delayMs))
        }
        throw BrowserAgentError("The new tab did not start in time.")
    }

    private func select(_ params: [String: Any]) throws -> [String: Any] {
        let (model, tab) = try target(params)
        if let session = session(params) {
            adopt(tab.id, by: session, opened: false)
        }
        model.selectTab(id: tab.id)
        return pageSummary(model, tab.id)
    }

    private func close(_ params: [String: Any]) throws -> [String: Any] {
        let (model, tab) = try target(params)
        let owner = session(params)
        if let owner, sessions[owner]?.owned.contains(tab.id) != true {
            throw BrowserAgentError("That is the person's tab. An agent closes only the tabs it opened.")
        }
        guard model.closeTab(id: tab.id) else { throw BrowserAgentError("The tab could not be closed.") }
        if let owner { release(tab.id, from: owner) }
        refsByTab[tab.id] = nil
        refLabels[tab.id] = nil
        cachedInteractiveOutline[tab.id] = nil
        accessibilityEnabledTabs.remove(tab.id)
        domEnabledTabs.remove(tab.id)
        leanTabs.remove(tab.id)
        focusEmulatedTabs.remove(tab.id)
        scriptRefTabs[tab.id] = nil
        // A beforeunload prompt can still cancel this close. A surviving page stays protected.
        if self.tab(tab.id) == nil {
            sealedTabs[tab.id] = nil
            sensitiveFields[tab.id] = nil
        }
        return ["closed": tab.id]
    }

    private func navigate(_ params: [String: Any]) async throws -> [String: Any] {
        let url = try webURL(requiredString(params, "url"))
        let (model, tab) = try await loadedTarget(params)
        cachedInteractiveOutline[tab.id] = nil
        let previousOrigin = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
        if let lean = params["lean"] as? Bool {
            await applyLeanMode(lean, model, tab.id)
        }
        guard model.navigateAgentTab(id: tab.id, toURLString: url.absoluteString) else {
            throw BrowserAgentError("Could not navigate this tab in the background.")
        }
        await waitForLoad(model, tab.id, previousOrigin: previousOrigin)
        return pageSummary(model, tab.id)
    }

    private func history(_ params: [String: Any], forward: Bool) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        cachedInteractiveOutline[tab.id] = nil
        let previousOrigin = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
        _ = try await run(model, tab.id, script: forward ? "history.forward()" : "history.back()")
        await waitForLoad(model, tab.id, previousOrigin: previousOrigin)
        return pageSummary(model, tab.id)
    }

    private func reload(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        cachedInteractiveOutline[tab.id] = nil
        let previousOrigin = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
        _ = try await devTools(model, tab.id, "Page.reload")
        await waitForLoad(model, tab.id, previousOrigin: previousOrigin)
        return pageSummary(model, tab.id)
    }

    // MARK: Reading

    /// A page's text: one element's with a selector, else the page's main content as `core_agent_read_script`
    /// lays it out. `urls` reads each address in a tab of its own in the background, closed after.
    private func read(_ params: [String: Any]) async throws -> [String: Any] {
        if let urls = params["urls"] as? [String], !urls.isEmpty {
            return try await readPages(urls, params)
        }
        let (model, tab) = try await loadedTarget(params)
        let limit = params["full"] as? Bool == true ? UInt32(BrowserAgentSnapshot.maximumLength) : coreAgentReadBudget()
        let text: String
        if let selector = (params["selector"] as? String).flatMap(Self.javaScriptLiteral) {
            text = try await run(model, tab.id, script: "(document.querySelector(\(selector))||{}).innerText||''")
                as? String ?? ""
        } else {
            let script = coreAgentReadScript(withLinks: params["links"] as? Bool == true, maximum: limit)
            text = try await run(model, tab.id, script: script) as? String ?? ""
        }
        var result = pageSummary(model, tab.id)
        result["text"] = String(text.prefix(Int(limit)))
        return result
    }

    private func readPages(_ urls: [String], _ params: [String: Any]) async throws -> [String: Any] {
        let withLinks = params["links"] as? Bool == true
        let limit = params["full"] as? Bool == true ? UInt32(BrowserAgentSnapshot.maximumLength) : coreAgentReadBudget()
        let lean = params["lean"] as? Bool == true
        // Gather profile cookies once when a Chromium tab is available, so authenticated fetches work too.
        let cookieSource = try? await loadedTarget(params)
        var cookieHeaders = [String: String]()
        if let (model, tab) = cookieSource {
            let validURLs = urls.compactMap { try? webURL($0).absoluteString }
            if !validURLs.isEmpty,
               let cookies = try? await devTools(model, tab.id, "Network.getCookies", ["urls": validURLs]),
               let list = cookies["cookies"] as? [[String: Any]], !list.isEmpty
            {
                for address in validURLs {
                    guard let parsed = URL(string: address), let host = parsed.host?.lowercased() else { continue }
                    let matching = list.compactMap { cookie -> String? in
                        guard let name = cookie["name"] as? String,
                              let value = cookie["value"] as? String,
                              let domain = (cookie["domain"] as? String)?.lowercased()
                        else { return nil }
                        let cleanDomain = domain.hasPrefix(".") ? String(domain.dropFirst()) : domain
                        guard host == cleanDomain || host.hasSuffix("." + cleanDomain) else { return nil }
                        return "\(name)=\(value)"
                    }
                    if !matching.isEmpty {
                        cookieHeaders[address] = matching.joined(separator: "; ")
                    }
                }
            }
        }
        let fetched: [(Int, String?)] = await withTaskGroup(of: (Int, String?).self) { group in
            for (index, address) in urls.enumerated() {
                let cookieHeader = cookieHeaders[address]
                group.addTask {
                    guard let url = URL(string: address),
                          let scheme = url.scheme?.lowercased(),
                          scheme == "http" || scheme == "https"
                    else { return (index, nil) }
                    var request = URLRequest(url: url)
                    request.timeoutInterval = 10
                    request.httpShouldHandleCookies = false
                    request.setValue("text/html,application/xhtml+xml;q=0.9,*/*;q=0.8", forHTTPHeaderField: "Accept")
                    if let cookieHeader {
                        request.setValue(cookieHeader, forHTTPHeaderField: "Cookie")
                    }
                    guard let (data, response) = try? await URLSession.shared.data(for: request),
                          let http = response as? HTTPURLResponse,
                          (200..<300).contains(http.statusCode)
                    else { return (index, nil) }
                    let contentType = http.value(forHTTPHeaderField: "Content-Type")?.lowercased() ?? ""
                    guard contentType.isEmpty || contentType.contains("html") || contentType.contains("xml") else {
                        return (index, nil)
                    }
                    let html = String(data: data, encoding: .utf8) ?? String(decoding: data, as: UTF8.self)
                    let finalURL = http.url?.absoluteString ?? address
                    let extracted = coreAgentExtractHtml(
                        html: html,
                        baseUrl: finalURL,
                        withLinks: withLinks,
                        maximum: limit,
                    )
                    guard !extracted.needsBrowser else { return (index, nil) }
                    return (index, "## \(extracted.title) — \(finalURL)\n\(extracted.text)")
                }
            }
            var results = [(Int, String?)]()
            for await item in group {
                results.append(item)
            }
            return results
        }
        var sections = [String?](repeating: nil, count: urls.count)
        var fallbackIndices = [Int]()
        for (index, section) in fetched {
            if let section {
                sections[index] = section
            } else {
                fallbackIndices.append(index)
            }
        }
        fallbackIndices.sort()
        // Any SPA / non-2xx page falls back to lean background tabs, closed immediately after reading.
        for index in fallbackIndices {
            let address = urls[index]
            var opened = params
            opened["url"] = address
            opened["background"] = true
            if lean { opened["lean"] = true }
            let reader = UUID().uuidString
            opened["session"] = reader
            defer {
                let owned = sessions.removeValue(forKey: reader)?.owned ?? []
                for id in owned {
                    tab(id)?.model.closeTab(id: id)
                }
                refreshAgentTabs()
            }
            let page = try await open(opened)
            guard let id = page["tab"] as? String else { continue }
            var reading = params
            reading["urls"] = nil
            reading["tab"] = id
            let result = try await read(reading)
            let title = result["title"] as? String ?? ""
            sections[index] = "## \(title) — \(result["url"] as? String ?? address)\n\(result["text"] as? String ?? "")"
        }
        return ["text": sections.compactMap(\.self).joined(separator: "\n\n")]
    }

    private func evaluate(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        if let sealed = sealedTabs[tab.id] {
            let origin = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
            guard let origin, !sealed.contains(String(origin)) else {
                throw BrowserAgentError(
                    "Scripts are off on this page after a sign-in filled its password. Load another page first.",
                )
            }
        }
        let value = try await run(model, tab.id, script: requiredString(params, "script"))
        return ["value": value ?? NSNull()]
    }

    private func wait(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let timeout = (params["timeout"] as? Double) ?? 15
        if let ms = params["ms"] as? Double {
            try? await Task.sleep(for: .milliseconds(Int(max(0, min(ms, 60000)))))
            return ["waited": ms]
        }
        let selector = params["selector"] as? String
        let text = params["text"] as? String
        guard selector != nil || text != nil else {
            await waitForLoad(model, tab.id, timeout: timeout)
            return pageSummary(model, tab.id)
        }
        let start = Date()
        while true {
            let remaining = timeout - Date().timeIntervalSince(start)
            guard remaining > 0 else {
                throw BrowserAgentError("Nothing matched in \(Int(timeout)) seconds.")
            }
            let remainingMs = UInt32(max(50, min(remaining * 1000, 60000)))
            let script = coreAgentWaitScript(selector: selector, text: text, timeoutMs: remainingMs)
            do {
                if try await run(model, tab.id, script: script) as? Bool == true {
                    return pageSummary(model, tab.id)
                }
                throw BrowserAgentError("Nothing matched in \(Int(timeout)) seconds.")
            } catch let error as BrowserAgentError {
                if error.message.hasPrefix("Nothing matched") { throw error }
                // Navigation can destroy the execution context mid-wait; wait for load and retry.
                await waitForLoad(model, tab.id, timeout: max(1, remaining))
            }
        }
    }

    private func fill(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let text = params["text"] as? String ?? ""
        let filled = try await call(
            Self.clearFieldFunction,
            arguments: [text],
            on: node(params, model, tab),
            model,
            tab.id,
        )
        if filled as? Bool != true, !text.isEmpty {
            _ = try await devTools(model, tab.id, "Input.insertText", ["text": text])
        }
        return pageSummary(model, tab.id)
    }

    private func type(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        _ = try await devTools(model, tab.id, "Input.insertText", ["text": requiredString(params, "text")])
        return pageSummary(model, tab.id)
    }

    private func input(_ method: String, _ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        guard let json = coreAgentInputEvents(method: method, paramsJson: Self.encode(params)),
              let events = try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [[String: Any]]
        else { throw BrowserAgentError("Invalid \(method) input. See openarc help.") }
        let command = method == "press" ? "Input.dispatchKeyEvent" : "Input.dispatchMouseEvent"
        for (index, event) in events.enumerated() {
            do {
                _ = try await devTools(model, tab.id, command, event)
            } catch {
                // Never leave a button held if a drag fails halfway through.
                if index > 1, index < events.count - 1, let release = events.last {
                    _ = try? await devTools(model, tab.id, command, release)
                }
                throw error
            }
        }
        return pageSummary(model, tab.id)
    }

    private func scroll(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        _ = try await devTools(model, tab.id, "Input.dispatchMouseEvent", [
            "type": "mouseWheel", "x": 200, "y": 200,
            "deltaX": params["dx"] as? Double ?? 0,
            "deltaY": params["dy"] as? Double ?? 600,
        ])
        return pageSummary(model, tab.id)
    }

    // MARK: Passwords

    /// Names only: the saved sign-ins for a site, never their passwords.
    private func logins(_ params: [String: Any]) -> [[String: Any]] {
        guard let store = (try? window(params))?.passwordStore else { return [] }
        let host = (params["host"] as? String)?.lowercased()
        return store.allLogins()
            .filter { login in host.map { login.host.lowercased().contains($0) } ?? true }
            .map { ["origin": $0.origin, "username": $0.username] }
    }

    private func signIn(_ params: [String: Any]) async throws -> [String: Any] {
        let (model, tab) = try await loadedTarget(params)
        let initialOwner = owner(of: tab.id)
        guard let store = model.passwordStore,
              let origin = BrowserChromeModel.passwordOrigin(ofURLString: tab.urlString)
        else { throw BrowserAgentError("Passwords are not available on this page.") }
        let saved = store.allLogins().filter { $0.origin == origin }
        let wanted = params["username"] as? String
        guard let login = wanted.map({ name in saved.first { $0.username == name } }) ?? saved.first else {
            throw BrowserAgentError("No saved sign-in for \(origin). See `openarc logins`.")
        }
        guard saved.count == 1 || wanted != nil else {
            let names = saved.map(\.username).joined(separator: ", ")
            throw BrowserAgentError("Several sign-ins for \(origin): \(names). Pass one as username.")
        }
        let document = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
        try Task.checkCancellation()
        guard await approveSignIn(login.username, login.host) else {
            throw BrowserAgentError("The person declined this sign-in.")
        }
        let current = try? await run(model, tab.id, script: "performance.timeOrigin") as? Double
        try Task.checkCancellation()
        guard initialOwner == owner(of: tab.id) else {
            throw BrowserAgentError("The tab was handed off while waiting for sign-in approval.")
        }
        guard let document, document == current, let live = model.tabs.first(where: { $0.id == tab.id }),
              live.urlString == tab.urlString
        else {
            throw BrowserAgentError("The page changed while waiting for sign-in approval.")
        }
        guard let password = store.password(for: login) else {
            throw BrowserAgentError("The password could not be read.")
        }
        guard model.fillPasswordInMainFrame(
            username: login.username,
            password: password,
            origin: origin,
            tabID: tab.id,
        ) else {
            throw BrowserAgentError("This page has no frame to sign in on.")
        }
        // The value now sits in the page, so scripts can't read it back from here.
        sealedTabs[tab.id, default: []].insert(String(document))
        return ["signedInAs": login.username, "origin": origin]
    }

    // MARK: Browser data

    private func bookmarks(_ params: [String: Any]) throws -> [[String: Any]] {
        let model = try window(params)
        let query = (params["query"] as? String)?.lowercased()
        func flatten(_ items: [BrowserBookmarkItem], folder: String) -> [[String: Any]] {
            items.flatMap { item -> [[String: Any]] in
                if item.isFolder {
                    return flatten(
                        item.children,
                        folder: folder.isEmpty
                            ? item.displayTitle
                            : "\(folder)/\(item.displayTitle)",
                    )
                }
                let text = "\(item.displayTitle) \(item.urlString ?? "")".lowercased()
                guard query.map(text.contains) ?? true else { return [] }
                return [["title": item.displayTitle, "url": item.urlString ?? "", "folder": folder]]
            }
        }
        return flatten(model.bookmarksModel.bookmarkBarItems, folder: "")
    }

    // MARK: Spaces and layout

    private func spaceList(_ params: [String: Any]) throws -> [[String: Any]] {
        let model = try window(params)
        return model.spaces.map {
            ["id": $0.id, "title": $0.title, "icon": $0.systemImageName, "selected": $0.id == model.selectedSpaceID]
        }
    }

    private func space(_ params: [String: Any], _ model: BrowserChromeModel) throws -> BrowserChromeModel.Space {
        let wanted = try requiredString(params, "space")
        guard let space = model.spaces.first(where: { $0.id == wanted || $0.title.lowercased() == wanted.lowercased() })
        else { throw BrowserAgentError("No Space \(wanted). See `openarc spaces`.") }
        return space
    }

    /// A Space with a title, an optional icon and a theme from one color, as #rrggbb.
    private func newSpace(_ params: [String: Any]) throws -> [String: Any] {
        let model = try window(params)
        guard model.supportsSpaces else { throw BrowserAgentError("This window has no Spaces.") }
        model.createNewSpace()
        guard let id = model.selectedSpaceID else { throw BrowserAgentError("The Space was not made.") }
        if let title = params["title"] as? String {
            model.setTitle(title, forSpaceID: id)
        }
        if let icon = params["icon"] as? String {
            model.setIcon(icon, forSpaceID: id)
        }
        if let hex = params["color"] as? String, let color = Self.color(hex: hex) {
            _ = model.setTheme(BrowserSpaceTheme(key: color, colorCount: 3, wheel: .analogous), forSpaceID: id)
        }
        return ["id": id]
    }

    private func updateSpace(_ params: [String: Any]) throws -> [String: Any] {
        let model = try window(params)
        let space = try space(params, model)
        if let title = params["title"] as? String {
            model.setTitle(title, forSpaceID: space.id)
        }
        if let icon = params["icon"] as? String {
            model.setIcon(icon, forSpaceID: space.id)
        }
        if let hex = params["color"] as? String, let color = Self.color(hex: hex) {
            _ = model.setTheme(BrowserSpaceTheme(key: color, colorCount: 3, wheel: .analogous), forSpaceID: space.id)
        }
        return ["updated": space.id]
    }

    private func selectSpace(_ params: [String: Any]) throws -> [String: Any] {
        let model = try window(params)
        let space = try space(params, model)
        model.selectSpace(id: space.id)
        return ["selected": space.id]
    }

    private func pin(_ params: [String: Any]) throws -> [String: Any] {
        let (model, tab) = try target(params)
        model.togglePinned(forTabID: tab.id)
        let pinned = model.tabs.first { $0.id == tab.id }?.placement != .temporary
        return ["tab": tab.id, "pinned": pinned]
    }

    private func split(_ params: [String: Any]) throws -> [String: Any] {
        let url = try webURL(requiredString(params, "url"))
        guard try window(params).openURLInSplitView(url) else {
            throw BrowserAgentError("Split View is not available here.")
        }
        return ["split": url.absoluteString]
    }

    /// Shows the command bar with `query` typed in it, or closes it.
    private func commandBar(_ params: [String: Any]) throws -> [String: Any] {
        let model = try window(params)
        if params["close"] as? Bool == true {
            model.dismissCommandBar()
            return ["open": false]
        }
        if !model.commandBarModel.isPresented {
            model.presentCommandBar()
        }
        model.commandBarModel.query = params["query"] as? String ?? ""
        return [
            "open": model.commandBarModel.isPresented,
            "results": model.commandBarModel.suggestions.map(\.displayText),
            "suggestions": model.commandBarModel.suggestions.map {
                ["kind": "\($0.kind)", "title": $0.displayText, "url": $0.resolvedURLString]
            },
        ]
    }

    private func commands(_ params: [String: Any]) throws -> [[String: Any]] {
        let model = try window(params)
        return BrowserCommandID.allCases.map { id in
            [
                "id": id.rawValue,
                "title": model.shortcutStore.descriptor(for: id).menuTitle,
                "available": model.isCommandBarActionAvailable(id),
            ]
        }
    }

    private func command(_ params: [String: Any]) throws -> [String: Any] {
        let name = try requiredString(params, "id")
        guard let id = BrowserCommandID(rawValue: name) else {
            throw BrowserAgentError("Unknown command \(name). See `openarc commands`.")
        }
        let model = try window(params)
        guard model.isCommandBarActionAvailable(id) else {
            throw BrowserAgentError("\(name) is not available right now.")
        }
        model.performToolbarCommand(id)
        return ["ran": name]
    }
}
