// BrowserEngineHostWindowTests.swift

import AppKit
import Testing

@MainActor struct BrowserEngineHostWindowTests {
    @Test func engineHostWindowLeavesTheAccessibilityTree() {
        let host = window(titled: BrowserEngineHostWindow.title)

        BrowserEngineHostWindow.hideFromAccessibility(host)

        #expect(!host.isAccessibilityElement())
        #expect(host.accessibilityChildren()?.isEmpty ?? true)
    }

    @Test func otherWindowsStayAccessible() {
        let settings = window(titled: "Settings")

        BrowserEngineHostWindow.hideFromAccessibility(settings)

        #expect(settings.isAccessibilityElement())
    }

    private func window(titled title: String) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: true,
        )
        window.isReleasedWhenClosed = false
        window.title = title
        return window
    }
}
