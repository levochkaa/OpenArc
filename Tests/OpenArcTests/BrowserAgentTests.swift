// BrowserAgentTests.swift

import Foundation
import JavaScriptCore
import Testing

// MARK: - OneLoginStore

private final class OneLoginStore: BrowserPasswordStoring {
    func allLogins() -> [BrowserSavedLogin] { [.init(origin: "https://example.com", username: "me")] }
    func password(for _: BrowserSavedLogin) -> String? { "hunter2" }
    func save(_: String, for _: BrowserSavedLogin) -> Bool { true }
    func delete(_: BrowserSavedLogin) {}
}

@Test func screenShareSourcesUseChromiumsNames() {
    #expect(BrowserScreenShareSource.screen(id: 1, title: "Screen").mediaID == "screen:1:0")
    #expect(BrowserScreenShareSource.window(id: 9, title: "Doc", app: "Pages").mediaID == "window:9:0")
}

@Test(arguments: [1, 2], ["native", "capture", "opener"])
func aQueuedClickWaitsForTheLastRelease(count: Int, mode: String) throws {
    let capture = mode == "capture"
    let opener = mode == "opener"
    let context = try #require(JSContext())
    let watch = coreAgentQuietWatchScript(key: "watch", captureLinks: capture || opener)
    let poll = coreAgentQuietSettleScript(key: "watch", quietMs: 30, idleMs: 15)
    context.evaluateScript("""
    var window = this, parent = window, now = 0, performance = {now: () => now};
    var document = {elementFromPoint: () => target};
    var target = {getAttribute: () => null, getRootNode: () => document};
    var listeners = {};
    function addEventListener(name, handler) { listeners[name] = handler; }
    function removeEventListener(name) { delete listeners[name]; }
    class MutationObserver { observe() {} disconnect() {} }
    class HTMLAnchorElement {
        hasAttribute() { return false }
        relList = {contains: name => name === "opener" && \(opener)}
        target = "_blank"
        protocol = "https:"
        href = "https://example.test/"
    }
    var prevented = 0, anchor = new HTMLAnchorElement();
    function release() {
        listeners.mouseup({button: 0});
        listeners.click?.({
            button: 0, cancelable: true, composedPath: () => [anchor],
            preventDefault() { prevented++ }
        });
    }
    \(watch);
    (\(coreAgentClickCheckFunction())).call(target, 10, 20, 'watch', \(count));
    """)
    for _ in 0..<count {
        context.evaluateScript("now += 44")
        #expect(context.evaluateScript("\(poll).done")?.toBool() == false)
        context.evaluateScript("release()")
    }
    #expect(context.evaluateScript("\(poll).done")?.toBool() == false)
    context.evaluateScript("now += 15")
    #expect(context.evaluateScript("prevented")?.toInt32() == Int32(capture ? count : count - 1))
    let result = try #require(context.evaluateScript("\(poll)"))
    #expect(result.forProperty("done")?.toBool() == true)
    if capture {
        #expect(result.forProperty("link")?.toString() == "https://example.test/")
    } else {
        #expect(result.forProperty("link")?.isNull == true)
    }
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
