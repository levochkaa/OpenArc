// BrowserGPUIWindowTheme.swift

import AppKit

/// One background below both the GPUI surface and the native views exposed through it.
/// A docked chat and the sidebar see the same gradient, including during a Space change.
@MainActor @objc(OpenArcWindowTheme) final class BrowserGPUIWindowTheme: NSObject {
    @objc(applyTo:base:theme:toward:progress:) static func apply(
        to content: NSView, base: NSColor?, theme: String, toward: String, progress: CGFloat,
    ) {
        let background: BrowserChromeBackgroundNSView
        if let existing = content.subviews.first(where: { $0 is BrowserChromeBackgroundNSView })
            as? BrowserChromeBackgroundNSView
        {
            background = existing
        } else {
            background = BrowserChromeBackgroundNSView(frame: content.bounds)
            background.autoresizingMask = [.width, .height]
            content.addSubview(background, positioned: .below, relativeTo: nil)
        }
        background.plainFill = base
        background.setTheme(BrowserSpaceTheme(stored: theme), animated: false)
        background.setSwipeTransition(toward: BrowserSpaceTheme(stored: toward), progress: progress)
    }
}
