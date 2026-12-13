// BrowserMouseNavigationButtons.swift

import AppKit

// MARK: - BrowserMouseNavigationButtons

/// A mouse over the window's own views: its side buttons (Back is button 3, Forward 4) go through the page's history
/// outside the page, which takes them itself, and its sideways scrolling over the sidebar (a tilted wheel, or Shift
/// with the wheel) goes through the Spaces as a trackpad's sideways swipe does.
@MainActor final class BrowserMouseNavigationButtons {
    // MARK: Internal

    /// Whether a window point is over the sidebar, and over the page.
    var isOverSidebar: (NSPoint) -> Bool = { _ in false }
    var isOverPage: (NSPoint) -> Bool = { _ in false }
    /// The next Space (+1) or the previous (-1).
    var onSpace: (Int) -> Void = { _ in }
    /// The page's history, forward or back.
    var onHistory: (Bool) -> Void = { _ in }

    // MARK: Private

    private let monitor = BrowserLocalMonitorCleanup()
    private var turned: CGFloat = 0
    private var lastEvent: TimeInterval = 0
    private var lastSwitch: TimeInterval = 0

    /// Whether an event's button is a side button, and which way it goes.
    nonisolated static func direction(buttonNumber: Int) -> Bool? {
        switch buttonNumber {
        case 3: false
        case 4: true
        default: nil
        }
    }

    func start(in window: NSWindow) {
        monitor.set(NSEvent.addLocalMonitorForEvents(matching: [
            .otherMouseUp,
            .scrollWheel,
        ]) { [weak self, weak window] event in
            guard let self, let window, event.window === window else { return event }
            if event.type == .scrollWheel {
                return scrolled(event) ? nil : event
            }
            guard let forward = Self.direction(buttonNumber: event.buttonNumber) else { return event }
            return pressed(forward: forward, at: event.locationInWindow) ? nil : event
        })
    }

    func stop() {
        monitor.remove()
    }

    private func pressed(forward: Bool, at point: NSPoint) -> Bool {
        guard !isOverPage(point) else { return false }
        onHistory(forward)
        return true
    }

    /// A mouse's sideways scroll over the sidebar, a notch a Space; a trackpad's stays the sidebar's swipe.
    private func scrolled(_ event: NSEvent) -> Bool {
        guard !event.hasPreciseScrollingDeltas, abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY),
              isOverSidebar(event.locationInWindow) else { return false }
        let now = event.timestamp
        if now - lastEvent > 0.4 { turned = 0 }
        lastEvent = now
        guard now - lastSwitch >= 0.12 else { return true }
        turned += event.scrollingDeltaX
        guard abs(turned) >= 1 else { return true }
        let offset = turned < 0 ? 1 : -1
        turned = 0
        lastSwitch = now
        onSpace(offset)
        return true
    }
}
