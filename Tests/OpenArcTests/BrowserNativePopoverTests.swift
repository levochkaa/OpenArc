// BrowserNativePopoverTests.swift

import AppKit
import Testing

// MARK: - BrowserNativePopoverTests

@Suite(.serialized)
@MainActor struct BrowserNativePopoverTests {
    // MARK: Internal

    /// Shown again while it closes, the popover waits for the close to end and then shows, so it comes back with
    /// its place in the accessibility tree.
    @Test func aShowDuringACloseWaitsForTheCloseToEnd() throws {
        let (window, anchor) = makeWindow()
        defer { window.close() }
        let popover = makePopover()
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        try #require(waitUntil { popover.isShown })

        popover.performClose(nil)
        #expect(popover.isClosing)
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        #expect(popover.isClosing, "The show waits instead of taking over the close")

        #expect(waitUntil { !popover.isClosing })
        #expect(waitUntil { popover.isShown })
        popover.close()
    }

    /// A close asked for after such a show drops it.
    @Test func aCloseDropsAShowThatWaits() throws {
        let (window, anchor) = makeWindow()
        defer { window.close() }
        let popover = makePopover()
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        try #require(waitUntil { popover.isShown })

        popover.performClose(nil)
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        popover.performClose(nil)

        #expect(waitUntil { !popover.isClosing })
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        #expect(!popover.isShown)
    }

    // MARK: Private

    private func makeWindow() -> (NSWindow, NSView) {
        let window = NSWindow(
            contentRect: NSRect(x: -10000, y: -10000, width: 400, height: 300),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let anchor = NSView(frame: NSRect(x: 180, y: 140, width: 40, height: 20))
        window.contentView?.addSubview(anchor)
        window.orderBack(nil)
        return (window, anchor)
    }

    private func makePopover() -> BrowserNativePopover {
        let popover = BrowserNativePopover()
        let content = NSViewController()
        content.view = NSView(frame: NSRect(x: 0, y: 0, width: 120, height: 80))
        popover.contentViewController = content
        popover.animates = true
        return popover
    }

    /// Lets the run loop turn until `condition` holds, for at most three seconds.
    private func waitUntil(_ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(3)
        while !condition() {
            guard Date() < deadline else { return false }
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
        return true
    }
}
