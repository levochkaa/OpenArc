// BrowserAgentEngineTests.swift

import AppKit
import Foundation
import JavaScriptCore
import Testing

// MARK: - AgentPage

/// The two kinds of page the agent CLI drives: a Chromium page (the Chrome engine's) answers DevTools' DOM and
/// accessibility methods; a WebKit or Ladybird page answers only scripts, screenshots and input. Every test here runs
/// on both, so an action works alike on every engine.
enum AgentPage: String, CaseIterable, CustomTestStringConvertible {
    case devTools
    case scriptsOnly

    var testDescription: String { rawValue }

    /// Answers like the page: `script` stands for the page running a Runtime.evaluate expression.
    @MainActor func answer(
        _ method: String,
        _ params: [String: Any],
        script: (String) -> Any?,
    ) -> String? {
        func json(_ value: Any) -> String {
            String(data: try! JSONSerialization.data(withJSONObject: value), encoding: .utf8)!
        }
        switch method {
        case "Runtime.evaluate":
            let value = script(params["expression"] as? String ?? "")
            return json(["result": ["type": "object", "value": value ?? NSNull()]])
        case "Input.dispatchKeyEvent", "Input.dispatchMouseEvent", "Input.insertText", "Page.reload":
            return "{}"
        default:
            break
        }
        guard self == .devTools else { return nil }
        switch method {
        case "DOM.getDocument":
            return json(["root": ["nodeId": 1]])
        case "DOM.querySelector":
            return json(["nodeId": params["selector"] as? String == "#go" ? 5 : 0])
        case "DOM.getContentQuads":
            return json(["quads": [[10, 20, 30, 20, 30, 40, 10, 40]]])
        case "DOM.resolveNode":
            return json(["object": ["objectId": "field"]])
        case "Runtime.callFunctionOn":
            let value = script(params["functionDeclaration"] as? String ?? "")
            return json(["result": ["type": "object", "value": value ?? NSNull()]])
        case "Accessibility.getFullAXTree":
            return json(["nodes": [
                ["nodeId": "1", "role": ["value": "RootWebArea"], "childIds": ["2"]],
                [
                    "nodeId": "2",
                    "parentId": "1",
                    "role": ["value": "button"],
                    "name": ["value": "Go"],
                    "backendDOMNodeId": 7,
                ],
            ]])
        default:
            return "{}"
        }
    }
}

@MainActor private func makeAgent(
    _ page: AgentPage,
    deferStarterTab: Bool = false,
    script: @escaping (String) -> Any? = { _ in nil },
)
    -> (BrowserAgentService, FakeBrowserTabDriver)
{
    let driver = FakeBrowserTabDriver()
    let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcAgentEngineTests"))!
    let model = BrowserChromeModel(
        tabDriver: driver,
        sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: deferStarterTab
            ? nil
            : BrowserTabSessionSnapshot(tabs: [
                .init(urlString: "https://example.com/form"),
            ])),
        sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
        commandBarSuggestionProvider: FakeSuggestionProvider(),
        userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
        shortcutStore: BrowserShortcutStore(userDefaults: defaults),
        extensionManager: FakeBrowserExtensionManager(),
        windowTitleHandler: { _ in },
        allTabsClosedHandler: {},
    )
    model.handleContextReady(deferStarterTab: deferStarterTab)
    driver.flushPendingCreateEvents()
    for tab in model.tabs {
        driver.emitTabCreationState(id: tab.id, state: .ready)
    }
    driver.devToolsAnswer = { method, params in page.answer(method, params, script: script) }
    let service = BrowserAgentService(models: { [model] }, approveSignIn: { _, _ in false })
    return (service, driver)
}

/// The page's point for an element script: the middle of #go, as the DevTools page's quad has it. Nothing covers
/// it and it is enabled.
private func elementCenter(_ expression: String) -> Any? {
    if expression.contains("getClientRects") { return [20.0, 30.0] }
    return clickCheck(expression, answer: nil)
}

/// The answer to the check a click makes before pressing: `answer` (`nil` for "go ahead"), wrapped as a page
/// without DevTools returns an element script's value.
private func clickCheck(_ expression: String, answer: [String: Any]?) -> Any? {
    guard expression.contains("elementFromPoint") else { return nil }
    guard expression.contains("const e =") else { return answer }
    return ["found": true, "value": answer.map { $0 as Any } ?? NSNull()]
}

@MainActor private func mouseEvents(_ driver: FakeBrowserTabDriver) -> [[String: Any]] {
    driver.devToolsCalls.filter { $0.method == "Input.dispatchMouseEvent" }.map(\.params)
}

// MARK: - BrowserAgentEngineTests

@MainActor struct BrowserAgentEngineTests {
    @Test(arguments: AgentPage.allCases) func openSkipsTheDeferredStarterTab(page: AgentPage) async throws {
        let url = "https://example.test/target"
        var probes = 0
        let (service, driver) = makeAgent(page, deferStarterTab: true) { expression in
            guard expression.contains("document.readyState") else { return nil }
            probes += 1
            let address = probes == 1 ? "about:blank" : url
            return ["complete", Double(probes), address] as [Any]
        }
        let ready = Task { @MainActor in
            while driver.createdTabRequests.isEmpty {
                try await Task.sleep(for: .milliseconds(10))
            }
            driver.flushPendingCreateEvents()
            for request in driver.createdTabRequests {
                driver.emitTabCreationState(id: request.id, state: .ready)
                driver.emitLoadingStateChange(id: request.id, isLoading: false)
            }
        }
        defer { ready.cancel() }
        let result = try await service.handle(method: "open", params: ["url": url]) as? [String: Any]
        try await ready.value
        #expect(driver.createdTabRequests.map(\.urlString) == [BrowserChromeModel.defaultNewTabURLString, url])
        let requested = try #require(driver.createdTabRequests.last)
        #expect(result?["tab"] as? String == requested.id)
        #expect(result?["url"] as? String == url)
        #expect(probes == 2)
    }

    @Test(arguments: AgentPage.allCases) func aClickPressesTheMiddleOfTheElement(page: AgentPage) async throws {
        let (service, driver) = makeAgent(page, script: elementCenter)
        _ = try await service.handle(method: "click", params: ["selector": "#go"])
        let events = mouseEvents(driver)
        #expect(events.map { $0["type"] as? String } == ["mouseMoved", "mousePressed", "mouseReleased"])
        #expect(events.allSatisfy { $0["x"] as? Double == 20 && $0["y"] as? Double == 30 })
        #expect(events.last?["button"] as? String == "left")
    }

    @Test(arguments: AgentPage.allCases) func aMissingElementSaysSoAlike(page: AgentPage) async {
        let (service, _) = makeAgent(page)
        let error = await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "click", params: ["selector": "#nothing"])
        }
        #expect(error?.message == "Nothing matches #nothing.")
    }

    @Test(arguments: AgentPage.allCases) func fillEmptiesTheFieldThenTypes(page: AgentPage) async throws {
        var cleared = false
        let (service, driver) = makeAgent(page) { expression in
            if expression.contains("this.value = ''") {
                cleared = true
                return ["found": true]
            }
            return nil
        }
        _ = try await service.handle(method: "fill", params: ["selector": "#go", "text": "hello"])
        let calls = driver.devToolsCalls.map(\.method)
        if page == .devTools {
            cleared = calls.contains("Runtime.callFunctionOn")
        }
        #expect(cleared)
        // The change report reads the page after typing, so the text is the last input, not the last call.
        #expect(calls.last { $0.hasPrefix("Input.") } == "Input.insertText")
        #expect(driver.devToolsCalls.last { $0.method == "Input.insertText" }?.params["text"] as? String == "hello")
    }

    @Test(arguments: AgentPage.allCases) func aSnapshotRefLeadsTheNextClick(page: AgentPage) async throws {
        let (service, driver) = makeAgent(page) { expression in
            if expression.contains("store.byRef") {
                return #"- button "Go" [ref=e1]"#
            }
            if expression.contains("elementFromPoint") {
                return clickCheck(expression, answer: nil)
            }
            if expression.contains(#"byRef.get("e1")"#) {
                return [20.0, 30.0]
            }
            return nil
        }
        let snapshot = try await service.handle(method: "snapshot", params: ["interactive": true]) as? [String: Any]
        #expect((snapshot?["snapshot"] as? String)?.contains(#"- button "Go" [ref=e1]"#) == true)
        _ = try await service.handle(method: "click", params: ["ref": "@e1"])
        #expect(mouseEvents(driver).count == 3)
        if page == .devTools {
            let quads = driver.devToolsCalls.first { $0.method == "DOM.getContentQuads" }
            #expect(quads?.params["backendNodeId"] as? Int == 7)
        }
        let error = await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "click", params: ["ref": "@e9"])
        }
        #expect(error?.message == "No @e9 on this page. Take a snapshot first (`snapshot -i`).")
    }

    @Test(arguments: AgentPage.allCases) func aCoveredClickNamesWhatCoversIt(page: AgentPage) async {
        let (service, driver) = makeAgent(page) { expression in
            if expression.contains("getClientRects") { return [20.0, 30.0] }
            if expression.contains("scrollIntoView"), !expression.contains("elementFromPoint") {
                return expression.contains("const e =") ? ["found": true] : nil
            }
            return clickCheck(expression, answer: ["covered": #"dialog "Cookies""#])
        }
        let error = await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "click", params: ["selector": "#go"])
        }
        #expect(error?.message.hasPrefix(#"#go is covered by dialog "Cookies"."#) == true)
        #expect(mouseEvents(driver).filter { $0["type"] as? String == "mousePressed" }.isEmpty)
    }

    @Test func actionSetupRunsAsOneExpression() async throws {
        let (service, driver) = makeAgent(.scriptsOnly, script: elementCenter)
        _ = try await service.handle(method: "click", params: ["selector": "#go"])
        let scripts = driver.devToolsCalls.compactMap { $0.params["expression"] as? String }
        let setup = try #require(scripts.first { $0.contains("new MutationObserver") })
        let context = try #require(JSContext())
        context.evaluateScript("""
        var window = this, document = {}, performance = {now: () => 0};
        var observing = false;
        class MutationObserver { observe() { observing = true; } }
        """)
        context.evaluateScript("Promise.resolve((\(setup)))")
        #expect(context.exception == nil)
        #expect(context.evaluateScript("observing && typeof confirm === 'function'")?.toBool() == true)
    }

    @Test(arguments: [1, 2]) func aQueuedClickWaitsForTheLastRelease(count: Int) throws {
        let context = try #require(JSContext())
        let watch = coreAgentQuietWatchScript(key: "watch", captureLinks: false)
        let poll = coreAgentQuietSettleScript(key: "watch", quietMs: 30, idleMs: 15)
        context.evaluateScript("""
        var window = this, parent = window, now = 0, performance = {now: () => now};
        var document = {elementFromPoint: () => target};
        var target = {getAttribute: () => null, getRootNode: () => document};
        var listeners = {};
        function addEventListener(name, handler) { listeners[name] = handler; }
        function removeEventListener(name) { delete listeners[name]; }
        class MutationObserver { observe() {} disconnect() {} }
        \(watch);
        (\(coreAgentClickCheckFunction())).call(target, 10, 20, 'watch', \(count));
        """)
        for _ in 0..<count {
            context.evaluateScript("now += 44")
            #expect(context.evaluateScript("\(poll).done")?.toBool() == false)
            context.evaluateScript("listeners.mouseup({button: 0})")
        }
        #expect(context.evaluateScript("\(poll).done")?.toBool() == false)
        context.evaluateScript("now += 15")
        #expect(context.evaluateScript("\(poll).done")?.toBool() == true)
        #expect(context.evaluateScript("!listeners.mouseup && !window.watch")?.toBool() == true)
        #expect(context.exception == nil)
    }

    @Test func pageScriptsParseAsExpressions() throws {
        let context = try #require(JSContext())
        for script in [BrowserPageToolsScript.jsonViewer, BrowserPageToolsScript.setAdaptiveDarkMode(true)] {
            context.evaluateScript("() => (\n\(script)\n)")
            #expect(context.exception == nil)
        }
    }

    @Test(arguments: AgentPage.allCases) func anActionReportsTheControlsItAdded(page: AgentPage) async throws {
        var clicked = false
        let (service, driver) = makeAgent(page) { expression in
            if expression.contains("store.byRef") {
                return clicked ? "- button \"Go\" [ref=e1]\n- link \"Result\" [ref=e2]" : "- button \"Go\" [ref=e1]"
            }
            if expression.contains("pending") { return ["quiet": 500.0, "pending": 0] }
            return elementCenter(expression)
        }
        let answer = driver.devToolsAnswer
        driver.devToolsAnswer = { method, params in
            if method == "Input.dispatchMouseEvent" { clicked = true }
            return answer?(method, params)
        }
        let result = try await service.handle(method: "click", params: ["selector": "#go"]) as? [String: Any]
        if page == .scriptsOnly {
            #expect(result?["changes"] as? String == #"+ link "Result" [ref=e2]"#)
        } else {
            // The DevTools page's tree is the same before and after.
            #expect(result?["changes"] as? String == "(no visible changes)")
        }
        let quiet = try await service.handle(method: "click", params: ["selector": "#go", "changes": false])
        #expect((quiet as? [String: Any])?["changes"] == nil)
    }

    @Test func anAgentActsOnlyInItsOwnTab() async throws {
        let (service, _) = makeAgent(.devTools, script: elementCenter)
        let error = await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "click", params: ["selector": "#go", "session": "a"])
        }
        #expect(error?.message.hasPrefix("This agent has no tab yet.") == true)
        let here = try await service.handle(method: "here", params: ["session": "a"]) as? [String: Any]
        _ = try await service.handle(method: "click", params: ["selector": "#go", "session": "a", "changes": false])
        #expect(service.sessions["a"]?.current == here?["tab"] as? String)
        let closing = await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "close", params: ["session": "a"])
        }
        #expect(closing?.message.hasPrefix("That is the person's tab.") == true)
    }

    @Test func aPopupBelongsToItsOpenerAndHandoffKeepsSelection() async throws {
        let (service, driver) = makeAgent(.devTools)
        let model = try #require(service.models().first)
        let shown = model.selectedTabID
        func background() throws -> String {
            let url = try #require(URL(string: "https://example.com/"))
            let id = try #require(model.openURLInBackgroundTab(url))
            driver.flushPendingCreateEvents()
            driver.emitTabCreationState(id: id, state: .ready)
            return id
        }
        let opener = try background()
        service.adopt(opener, by: "a", opened: true)
        let popup = try background()
        driver.onTabOpenedFromTab?(popup, opener)
        #expect(model.sidebarSnapshot.agentOwnedTabIDs == [opener, popup])
        #expect(model.isTabMuted(id: popup))
        #expect(service.sessions["a"]?.current == opener)
        _ = try await service.handle(method: "use", params: ["session": "a", "tab": popup])
        #expect(service.sessions["a"]?.current == popup)
        await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(method: "handoff", params: ["session": "b", "tab": popup])
        }
        _ = try await service.handle(method: "handoff", params: ["session": "a"])
        #expect(model.sidebarSnapshot.agentOwnedTabIDs == [opener])
        #expect(!model.isTabMuted(id: popup))
        #expect(service.sessions["a"]?.current == opener)
        #expect(model.selectedTabID == shown)
        driver.targetedNavigationAdmissionResult = false
        await #expect(throws: BrowserAgentError.self) {
            _ = try await service.handle(
                method: "navigate",
                params: ["url": "https://example.com/next", "session": "a"],
            )
        }
        #expect(model.selectedTabID == shown)
    }

    @Test(arguments: AgentPage.allCases) func coordinateInputIsScopedToThePage(page: AgentPage) async throws {
        let (service, driver) = makeAgent(page)
        _ = try await service.handle(method: "mouse", params: [
            "action": "drag", "x": 11, "y": 15, "toX": 50, "toY": 20, "changes": false,
        ])
        let events = mouseEvents(driver)
        #expect(events.first?["type"] as? String == "mouseMoved")
        #expect(events.last?["type"] as? String == "mouseReleased")
        #expect(events.last?["x"] as? Int == 50)
        #expect(events.dropFirst(2).first?["buttons"] as? Int == 1)
        #expect(service.focusEmulatedTabs.isEmpty)
    }

    @Test func aBatchStopsAtTheFirstFailure() async throws {
        let (service, _) = makeAgent(.devTools, script: elementCenter)
        let answers = try await service.handle(method: "batch", params: ["steps": [
            ["method": "type", "params": ["text": "a", "changes": false], "line": "type a"],
            ["method": "click", "params": ["selector": "#nothing"], "line": "click #nothing"],
            ["method": "press", "params": ["key": "Enter"], "line": "press Enter"],
        ]]) as? [[String: Any]]
        #expect(answers?.count == 3)
        #expect(answers?[0]["result"] != nil)
        #expect(answers?[1]["error"] as? String == "Nothing matches #nothing.")
        #expect(answers?[2]["skipped"] as? Bool == true)
    }

    @Test(arguments: AgentPage.allCases) func keysAndTextGoThroughInput(page: AgentPage) async throws {
        let (service, driver) = makeAgent(page)
        _ = try await service.handle(method: "type", params: ["text": "abc"])
        _ = try await service.handle(method: "press", params: ["key": "Enter"])
        let calls = driver.devToolsCalls
        #expect(calls.first { $0.method == "Input.insertText" }?.params["text"] as? String == "abc")
        let keys = calls.filter { $0.method == "Input.dispatchKeyEvent" }.map(\.params)
        #expect(keys.map { $0["type"] as? String } == ["keyDown", "keyUp"])
        #expect(keys.first?["code"] as? String == "Enter")
    }

    @Test func checkBySelectorReusesResolvedNodeWithoutRequeryingDocument() async throws {
        var checked = false
        let (service, driver) = makeAgent(.devTools) { expression in
            if expression.contains("this.type === 'checkbox'") {
                return checked
            }
            if expression.contains("pending") { return ["done": true, "quiet": 50.0, "pending": 0] }
            return elementCenter(expression)
        }
        let original = driver.devToolsAnswer
        driver.devToolsAnswer = { method, params in
            if method == "Input.dispatchMouseEvent", params["type"] as? String == "mouseReleased" {
                checked = true
            }
            return original?(method, params)
        }
        let result = try await service.handle(method: "check", params: [
            "selector": "#go",
            "changes": false,
        ]) as? [String: Any]
        #expect(result?["checked"] as? Bool == true)
        let getDocCount = driver.devToolsCalls.count { $0.method == "DOM.getDocument" }
        #expect(getDocCount == 1, "check must reuse the resolved node so selector nodeIds are not invalidated")
    }

    @Test func screenshotDefaultsToWebPAndRespectsExtension() async throws {
        let (service, driver) = makeAgent(.devTools)
        let original = driver.devToolsAnswer
        driver.devToolsAnswer = { method, params in
            if method == "Page.captureScreenshot" {
                return #"{"data":"AQID"}"#
            }
            return original?(method, params)
        }
        let defaultShot = try await service.handle(method: "screenshot", params: [:]) as? [String: Any]
        let defaultPath = try #require(defaultShot?["path"] as? String)
        defer { try? FileManager.default.removeItem(atPath: defaultPath) }
        #expect(defaultShot?["format"] as? String == "webp")
        #expect(defaultPath.hasSuffix(".webp"))

        let pngPath = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("openarc-test-\(UUID().uuidString).png")
            .path
        defer { try? FileManager.default.removeItem(atPath: pngPath) }
        let pngShot = try await service.handle(method: "screenshot", params: ["path": pngPath]) as? [String: Any]
        #expect(pngShot?["format"] as? String == "png")
        let captureCalls = driver.devToolsCalls.filter { $0.method == "Page.captureScreenshot" }
        #expect(captureCalls.first?.params["format"] as? String == "webp")
        #expect(captureCalls.first?.params["optimizeForSpeed"] as? Bool == true)
        #expect(captureCalls.last?.params["format"] as? String == "png")
    }
}

// MARK: - RecordingEngineView

/// The engine's view: records the AppKit events a page without DevTools gets.
private final class RecordingEngineView: NSView, @MainActor NSTextInputClient {
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    var events = [(type: NSEvent.EventType, point: NSPoint, keyCode: UInt16, characters: String?)]()
    var inserted = [String]()

    override func mouseDown(with event: NSEvent) { record(event) }
    override func mouseUp(with event: NSEvent) { record(event) }
    override func mouseMoved(with event: NSEvent) { record(event) }
    override func keyDown(with event: NSEvent) { record(event) }
    override func keyUp(with event: NSEvent) { record(event) }

    func insertText(_ string: Any, replacementRange _: NSRange) { inserted.append("\(string)") }
    func setMarkedText(_: Any, selectedRange _: NSRange, replacementRange _: NSRange) {}
    func unmarkText() {}
    func selectedRange() -> NSRange { NSRange(location: NSNotFound, length: 0) }
    func markedRange() -> NSRange { NSRange(location: NSNotFound, length: 0) }
    func hasMarkedText() -> Bool { false }
    func attributedSubstring(forProposedRange _: NSRange, actualRange _: NSRangePointer?) -> NSAttributedString? { nil }
    func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }
    func firstRect(forCharacterRange _: NSRange, actualRange _: NSRangePointer?) -> NSRect { .zero }
    func characterIndex(for _: NSPoint) -> Int { 0 }

    private func record(_ event: NSEvent) {
        let isKey = event.type == .keyDown || event.type == .keyUp
        events.append((
            event.type,
            convert(event.locationInWindow, from: nil),
            isKey ? event.keyCode : 0,
            isKey ? event.characters : nil,
        ))
    }
}

// MARK: - BrowserPeerPageInputTests

@MainActor struct BrowserPeerPageInputTests {
    @Test func aClickLandsWhereTheCSSPointIs() async throws {
        let (window, engineView) = makePage()
        defer { window.close() }
        for type in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let answer = try await perform(
                "Input.dispatchMouseEvent",
                ["type": type, "x": 25, "y": 10, "button": "left", "clickCount": 1],
                in: #require(window.contentView),
            )
            #expect(answer == "{}")
        }
        #expect(engineView.events.map(\.type) == [.mouseMoved, .leftMouseDown, .leftMouseUp])
        #expect(engineView.events.allSatisfy { $0.point == NSPoint(x: 50, y: 20) })
    }

    @Test func keysAndTextReachTheEngineView() async throws {
        let (window, engineView) = makePage()
        defer { window.close() }
        let page = try #require(window.contentView)
        let original = window.firstResponder
        _ = await perform("Input.insertText", ["text": "hello"], in: page)
        _ = await perform(
            "Input.dispatchKeyEvent",
            ["type": "keyDown", "key": "Enter", "code": "Enter", "text": "\r"],
            in: page,
        )
        _ = await perform("Input.dispatchKeyEvent", ["type": "keyUp", "key": "Enter", "code": "Enter"], in: page)
        _ = await perform(
            "Input.dispatchKeyEvent",
            ["type": "rawKeyDown", "key": "ArrowDown", "code": "ArrowDown"],
            in: page,
        )
        #expect(engineView.inserted == ["hello"])
        #expect(engineView.events.map(\.type) == [.keyDown, .keyUp, .keyDown])
        #expect(engineView.events.map(\.keyCode) == [36, 36, 125])
        #expect(engineView.events.first?.characters == "\r")
        #expect(try engineView.events.last?
            .characters == String(Character(#require(UnicodeScalar(NSDownArrowFunctionKey)))))
        #expect(window.firstResponder === original)
    }

    @Test func aPageOutOfAWindowTakesNoInput() async {
        let engineView = RecordingEngineView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
        let answer = await perform("Input.insertText", ["text": "x"], in: engineView)
        #expect(answer == nil)
        #expect(engineView.inserted.isEmpty)
        #expect(!BrowserPeerPageInput.handles("DOM.getDocument"))
    }

    /// A page 200 × 100 points wide whose viewport is 100 × 50 CSS pixels: zoomed to 200 %.
    private func perform(_ method: String, _ params: [String: Any], in view: NSView) async -> String? {
        let json = String(data: try! JSONSerialization.data(withJSONObject: params), encoding: .utf8)!
        return await withCheckedContinuation { continuation in
            BrowserPeerPageInput.answer(
                method,
                params: json,
                in: view,
                devTools: { _, _, done in done(#"{"result":{"type":"object","value":[100,50]}}"#) },
                reload: { _ in },
                completion: { continuation.resume(returning: $0) },
            )
        }
    }

    private func makePage() -> (NSWindow, RecordingEngineView) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 300, height: 200),
            styleMask: [.titled],
            backing: .buffered,
            defer: true,
        )
        window.isReleasedWhenClosed = false
        let container = NSView(frame: NSRect(x: 0, y: 0, width: 300, height: 200))
        let engineView = RecordingEngineView(frame: NSRect(x: 50, y: 50, width: 200, height: 100))
        container.addSubview(engineView)
        window.contentView = container
        return (window, engineView)
    }
}
