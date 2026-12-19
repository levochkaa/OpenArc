// BrowserNativeWindowChromeTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserNativeWindowChromeTests {
    // MARK: Internal

    @Test func transparentWindowMarginsPassPageClicksAndOnlyInterceptTheMargins() {
        let container = NSView(frame: NSRect(x: 0, y: 0, width: 800, height: 600))
        let margins = BrowserNativeWindowMargins(frame: container.bounds)
        container.addSubview(margins)
        margins.configure(blockedLeadingWidth: 240, leading: 0, top: 8, trailing: 8, bottom: 8)
        #expect(margins.hitTest(margins.convert(NSPoint(x: 500, y: 300), to: container)) == nil)
        #expect(margins.hitTest(margins.convert(NSPoint(x: 100, y: 4), to: container)) == nil)
        #expect(margins.hitTest(margins.convert(NSPoint(x: 500, y: 4), to: container)) === margins)
        #expect(margins.hitTest(margins.convert(NSPoint(x: 796, y: 300), to: container)) === margins)
        margins.isHidden = true
        #expect(margins.hitTest(margins.convert(NSPoint(x: 796, y: 300), to: container)) == nil)
    }

    // MARK: Private
}
