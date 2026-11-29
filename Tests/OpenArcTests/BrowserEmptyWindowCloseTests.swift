// BrowserEmptyWindowCloseTests.swift

import AppKit
import Testing

// MARK: - BrowserEmptyWindowCloseTests

@Suite(.serialized)
@MainActor struct BrowserEmptyWindowCloseTests {
    @Test func commandWInAWindowThatShowsNoTabClosesTheWindow() {
        let f = SidebarDragFixture(pinned: [], temporary: ["x"])
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 300),
            styleMask: [.borderless],
            backing: .buffered,
            defer: true,
        )
        window.isReleasedWhenClosed = false
        window.contentView = f.model.hostView
        f.model.selectTab(id: f.id("x"))
        #expect(!f.model.closesWindowOnArchive, "A shown tab closes first")
        // The window's last tab closes, as in a window opened for one page.
        let x = f.id("x")
        f.model.closeTab(id: x)
        f.driver.emitClose(id: x)
        #expect(f.model.selectedTabID == nil)
        #expect(f.model.closesWindowOnArchive)
        window.contentView = nil
        #expect(!f.model.closesWindowOnArchive, "Nothing to close without a window")
    }
}
