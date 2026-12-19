// BrowserNativeTabCreationTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserNativeTabCreationTests {
    // MARK: Internal

    @Test func aPageThatAttachesAfterTheCreationWatchdogStillShows() {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.driver.emitTabCreationState(id: f.id("x"), state: .failed)
        #expect(f.model.selectedTabCreationState == .failed)
        // The engine reports a late page as Creating, then Ready.
        f.driver.emitTabCreationState(id: f.id("x"), state: .creating)
        f.driver.emitTabCreationState(id: f.id("x"), state: .ready)
        #expect(f.model.selectedTabCreationState == .ready)
    }

    private func descendants(_ view: NSView) -> [NSView] { view.subviews.flatMap { [$0] + descendants($0) } }
}
