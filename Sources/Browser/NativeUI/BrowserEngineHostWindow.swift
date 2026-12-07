// BrowserEngineHostWindow.swift

import AppKit

// MARK: - BrowserEngineHostWindow

/// The Chrome engine keeps each profile's pages in a hidden Chrome window of its own, transparent and on screen as a
/// child of the window whose page is in use (docs/chrome-engine.md). It stays an accessibility window with Chrome's
/// title and close button, so VoiceOver listed a second window per window and could close the engine's, taking its
/// pages along. Its content belongs to OpenArc's windows, so it leaves the accessibility tree whole.
@MainActor enum BrowserEngineHostWindow {
    /// The engine's one title for its hidden windows (`kHostWindowTitle`).
    static let title = "OpenArc Engine Host"

    static func hideFromAccessibility(_ window: NSWindow) {
        guard window.title == title else { return }
        // A window that is no element hands its children to the app, so they go first.
        window.setAccessibilityChildren([])
        window.setAccessibilityElement(false)
    }
}
