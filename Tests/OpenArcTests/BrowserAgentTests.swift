// BrowserAgentTests.swift

import Foundation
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
