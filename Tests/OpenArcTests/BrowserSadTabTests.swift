// BrowserSadTabTests.swift

import AppKit
import Testing

// MARK: - BrowserSadTabTests

@Suite(.serialized)
@MainActor struct BrowserSadTabTests {
    @Test func aCrashOnScreenShowsTheCrashPageAndABackgroundCrashReloadsWhenShown() async throws {
        let f = SidebarDragFixture(temporary: ["x", "y"])
        let x = f.id("x")
        let y = f.id("y")
        f.model.selectTab(id: x)
        let reloads = f.driver.reloadCount

        f.driver.onRenderProcessTerminated?(x, 5)
        #expect(f.model.crashedTabErrorCodes == [x: 5])
        // Loading again clears it, as ⌘R would.
        f.driver.emitLoadingStateChange(id: x, isLoading: true)
        #expect(f.model.crashedTabErrorCodes.isEmpty)

        // Reload on the crash page reloads the tab.
        f.driver.onRenderProcessTerminated?(x, 5)
        f.model.reloadCrashedTab(id: x)
        #expect(f.model.crashedTabErrorCodes.isEmpty)
        #expect(f.driver.reloadCount == reloads + 1)

        // A tab off screen reloads once it is shown, as in Chrome.
        f.driver.onRenderProcessTerminated?(y, 9)
        #expect(f.model.crashedTabErrorCodes.isEmpty)
        f.model.selectTab(id: y)
        for _ in 0..<50 where f.driver.reloadCount == reloads + 1 {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(f.driver.reloadCount == reloads + 2)
        #expect(f.model.selectedTabID == y)
    }
}
