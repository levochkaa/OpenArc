// BrowserGPUIAutomationTests.swift

import AppKit
import Testing

@MainActor struct BrowserGPUIAutomationTests {
    private typealias Model = BrowserGPUIScriptModel

    private let state = #"""
    {
        "selectedSpaceID":"work","selectedTabID":"shown",
        "spaces":[{"id":"work","title":"Work"},{"id":"home","title":"Home"}],
        "tabs":[
            {"id":"other","spaceID":"home","displayTitle":"Other","urlString":"https://example.org/","location":"pinned","isLoading":false,"hasPage":true},
            {"id":"shown","spaceID":"work","displayTitle":"Shown","urlString":"https://example.org/shown","location":"unpinned","isLoading":true,"hasPage":true},
            {"id":"file","spaceID":"work","displayTitle":"File","urlString":"file:///tmp/test","location":"unpinned","isLoading":false,"hasPage":true},
            {"id":"idle","spaceID":"work","displayTitle":"Sleeping","urlString":"https://example.org/idle","location":"topApp","isLoading":false,"hasPage":false}
        ]
    }
    """#

    @Test func theNativeShellCanReachTheAppTarget() throws {
        let bridge = try #require(NSClassFromString("OpenArcAutomation") as? NSObject.Type)
        for name in [
            "registerWindow:incognito:request:",
            "updateActivity:title:url:tabID:",
            "appleScriptWindows",
            "insertInAppleScriptTabs:",
            "insertInAppleScriptWindows:",
        ] {
            #expect(bridge.responds(to: NSSelectorFromString(name)))
        }
    }

    @Test func shortcutsSkipPrivateWindowsFilesAndDormantTabs() {
        let hidden = Model(isIncognito: true) { _, _, _, _ in Issue.record("Queried a private window") }
        let profile = Model(isIncognito: false) { _, _, _, reply in reply(state) }
        let pages = Model.pages(in: [hidden, profile, profile])
        #expect(pages.map(\.0.tabID) == ["shown", "other"])
        #expect(pages.first?.0.url.absoluteString == "https://example.org/shown")
        #expect(Model.pages(in: [hidden]).isEmpty)
    }

    @Test func readerRechecksTheLiveTabAndUsesItsAddress() {
        var reads = [String]()
        var loaded = true
        let profile = Model(isIncognito: false) { operation, id, value, reply in
            if operation == "state" {
                reply(loaded ? state : nil)
            } else {
                reads.append("\(operation) \(id) \(value)")
                reply("Page text")
            }
        }
        var answers = [String?]()
        for id in ["file", "idle", "gone", "shown"] {
            Model.readText(id: id, in: [profile]) { answers.append($0) }
        }
        loaded = false
        Model.readText(id: "shown", in: [profile]) { answers.append($0) }
        #expect(reads == ["reader shown https://example.org/shown"])
        #expect(answers == [nil, nil, nil, "Page text", nil])
    }

    @Test func onlyThePermissionSwitchAllowsPageScripts() {
        var allowed = false
        let model = Model(isIncognito: false) { operation, _, _, reply in
            #expect(operation == "allowsJavaScript")
            reply(allowed ? "true" : nil)
        }
        let tab = BrowserScriptTab(window: BrowserScriptWindow(), model: model, tabID: "shown")
        let command = NSScriptCommand()
        command.arguments = ["javascript": "1+1"]
        #expect(tab.executeJavascript(command) == nil)
        #expect(command.scriptErrorNumber == -1743)
        tab.URL = " \tJaVa\nScript:1+1"
        allowed = true
        #expect(model.scriptAllowsJavaScript)
    }

    @Test func dictionaryUsesWindowAndSpaceIDsAndKeepsFavoritesPinned() throws {
        var actions = [String]()
        let model = Model(isIncognito: false) { operation, id, value, reply in
            if operation == "state" {
                reply(state)
            } else if operation == "tab" {
                let data = try? JSONSerialization.jsonObject(with: Data(state.utf8)) as? [String: Any]
                let tabs = data?["tabs"] as? [[String: Any]]
                let tab = tabs?.first { $0["id"] as? String == id }
                let encoded = tab.flatMap { try? JSONSerialization.data(withJSONObject: $0) }
                reply(encoded.map { String(decoding: $0, as: UTF8.self) })
            } else {
                actions.append("\(operation):\(id):\(value)")
                reply(operation == "open" ? "new" : nil)
            }
        }
        let window = BrowserScriptWindow()
        let home = BrowserScriptSpace(window: window, model: model, spaceID: "home")
        #expect(home.title == "Home")
        #expect(home.appleScriptTabs.map(\.id) == ["other"])
        let tab = try #require(home.appleScriptTabs.first)
        #expect(tab.location == "pinned")
        tab.location = "unpinned"
        tab.URL = "https://example.org/new"
        let command = NSScriptCommand()
        _ = home.focus(command)
        _ = tab.select(command)
        _ = tab.goBack(command)
        _ = tab.goForward(command)
        _ = tab.reload(command)
        _ = tab.stopLoading(command)
        _ = tab.close(command)
        let favorite = BrowserScriptTab(window: window, model: model, tabID: "idle")
        favorite.location = "unpinned"
        let made = BrowserScriptTab()
        made.URL = "https://example.org/new"
        home.insertInAppleScriptTabs(made)
        #expect(made.id == "new")
        #expect(made.pendingURLString == nil)
        #expect(actions == [
            "togglePin:other:",
            "navigate:other:https://example.org/new",
            "focus:home:", "select:other:", "back:other:", "forward:other:", "reload:other:", "stop:other:",
            "close:other:",
            "open:home:https://example.org/new",
        ])
    }
}
