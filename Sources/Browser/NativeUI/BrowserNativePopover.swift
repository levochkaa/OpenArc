// BrowserNativePopover.swift

import AppKit

/// Gives native popovers Escape dismissal even when their contents have no enabled first responder.
final class BrowserNativePopover: NSPopover {
    // MARK: Internal

    /// Asked first on Escape; true means it handled the key and the popover stays open.
    var escapeHandler: (() -> Bool)?

    /// Between the start of a close and its end.
    private(set) var isClosing = false

    // MARK: Private

    private weak var anchorWindow: NSWindow?
    private var keyMonitor: Any?
    /// A show asked for while the popover was closing, made once the close is done.
    private var pendingShow: (rect: NSRect, view: NSView, edge: NSRectEdge)?

    override init() {
        super.init()
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(willClose),
            name: NSPopover.willCloseNotification,
            object: self,
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(didClose),
            name: NSPopover.didCloseNotification,
            object: self,
        )
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }
    isolated deinit { removeKeyMonitor() }

    /// Shown again while it closes, an NSPopover comes back once the close ends but without its place in the
    /// accessibility tree, which the close's end takes away: the show waits for the close to finish instead.
    override func show(relativeTo positioningRect: NSRect, of positioningView: NSView, preferredEdge: NSRectEdge) {
        if isClosing {
            pendingShow = (positioningRect, positioningView, preferredEdge)
            return
        }
        pendingShow = nil
        anchorWindow = positioningView.window
        super.show(relativeTo: positioningRect, of: positioningView, preferredEdge: preferredEdge)
        removeKeyMonitor()
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, isShown, event.keyCode == 53,
                  event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
                  event.window === anchorWindow || event.window === contentViewController?.view.window
            else { return event }
            if escapeHandler?() != true {
                performClose(nil)
            }
            return nil
        }
    }

    /// AppKit ends an animated close with `close()` itself, which keeps a show that waits for it.
    override func close() {
        if !isClosing {
            pendingShow = nil
        }
        super.close()
    }

    override func performClose(_ sender: Any?) {
        pendingShow = nil
        super.performClose(sender)
    }

    @objc private func willClose() { isClosing = true }

    @objc private func didClose() {
        isClosing = false
        removeKeyMonitor()
        guard pendingShow != nil else { return }
        // After AppKit is done with the close, which goes on past this notification; a run loop turn, not the
        // main queue, so it also comes inside a nested run of the loop.
        perform(#selector(showPending), with: nil, afterDelay: 0)
    }

    @objc private func showPending() {
        guard let pending = pendingShow, !isClosing else { return }
        pendingShow = nil
        guard !isShown, pending.view.window != nil else { return }
        show(relativeTo: pending.rect, of: pending.view, preferredEdge: pending.edge)
    }

    private func removeKeyMonitor() {
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
            self.keyMonitor = nil
        }
    }
}
