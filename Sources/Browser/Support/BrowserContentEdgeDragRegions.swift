// BrowserContentEdgeDragRegions.swift

import AppKit
import QuartzCore

// MARK: - BrowserSidebarLocalMonitorCleanup

private final class BrowserSidebarLocalMonitorCleanup: @unchecked Sendable {
    // MARK: Internal

    var monitor: Any?

    deinit {
        remove()
    }

    func set(_ monitor: Any?) {
        remove()
        self.monitor = monitor
    }

    func remove() {
        guard let monitor else {
            return
        }

        NSEvent.removeMonitor(monitor)
        self.monitor = nil
    }
}

// MARK: - BrowserSidebarHoverOverlayDismissNSView

final class BrowserSidebarHoverOverlayDismissNSView: NSView {
    // MARK: Internal

    var isPresented = false
    var sidebarFrame = CGRect.zero
    var allowsPointerSyncDismissal = true
    var onPointerMovement: () -> Void = {}
    var onPressInside: ((NSPoint) -> Void)?
    var onDismiss: () -> Void = {}
    var trackingArea: NSTrackingArea?

    // MARK: Private

    private let localMonitorCleanup = BrowserSidebarLocalMonitorCleanup()

    var sidebarFrameInWindow: CGRect {
        convert(sidebarFrame, to: nil)
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        postsFrameChangedNotifications = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func hitTest(_: NSPoint) -> NSView? {
        nil
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        updateTrackingAreas()
        syncLocalMonitor()
        schedulePointerSync()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        schedulePointerSync()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        removeHoverTrackingArea()

        guard isPresented else {
            return
        }

        let trackingArea = NSTrackingArea(
            rect: .zero,
            options: [.activeInKeyWindow, .inVisibleRect, .mouseEnteredAndExited, .mouseMoved],
            owner: self,
            userInfo: nil,
        )
        addTrackingArea(trackingArea)
        self.trackingArea = trackingArea
    }

    override func mouseMoved(with event: NSEvent) {
        onPointerMovement()
        dismissIfNeeded(for: event.locationInWindow)
    }

    override func mouseExited(with _: NSEvent) {
        guard isPresented else {
            return
        }

        onPointerMovement()
        dismissIfPointerIsPastSidebarTrailingEdge()
    }

    func update(
        isPresented: Bool,
        sidebarFrame: CGRect,
        allowsPointerSyncDismissal: Bool,
        onPointerMovement: @escaping () -> Void,
        onDismiss: @escaping () -> Void,
    ) {
        let shouldRefreshTracking = self.isPresented != isPresented
        let shouldSyncPointer = shouldRefreshTracking
            || self.sidebarFrame != sidebarFrame
            || self.allowsPointerSyncDismissal != allowsPointerSyncDismissal

        self.isPresented = isPresented
        self.sidebarFrame = sidebarFrame
        self.allowsPointerSyncDismissal = allowsPointerSyncDismissal
        self.onPointerMovement = onPointerMovement
        self.onDismiss = onDismiss

        if shouldRefreshTracking {
            updateTrackingAreas()
            syncLocalMonitor()
        }

        if shouldSyncPointer {
            schedulePointerSync()
        }
    }

    private func schedulePointerSync() {
        guard allowsPointerSyncDismissal else {
            return
        }

        DispatchQueue.main.async { [weak self] in
            self?.dismissIfPointerOutsideSidebar()
        }
    }

    private func dismissIfPointerOutsideSidebar() {
        guard isPresented, !bounds.isEmpty, let window else {
            return
        }

        dismissIfNeeded(for: window.mouseLocationOutsideOfEventStream)
    }

    private func dismissIfNeeded(for locationInWindow: NSPoint) {
        // The sidebar sits on either window edge; leaving it toward the page dismisses.
        let sidebar = sidebarFrameInWindow
        guard isPresented, !bounds.isEmpty, BrowserChromeLayout.pointerLeftHoverSidebar(
            x: locationInWindow.x,
            sidebar: sidebar,
            onLeadingEdge: sidebar.midX < convert(bounds, to: nil).midX,
        ) else {
            return
        }

        onDismiss()
    }

    private func syncLocalMonitor() {
        guard isPresented, window != nil else {
            removeLocalMonitor()
            return
        }

        installLocalMonitorIfNeeded()
    }

    private func installLocalMonitorIfNeeded() {
        guard localMonitorCleanup.monitor == nil else {
            return
        }

        localMonitorCleanup.set(NSEvent.addLocalMonitorForEvents(
            matching: [.mouseMoved, .leftMouseDown, .rightMouseDown, .otherMouseDown],
        ) { [weak self] event in
            guard let self else {
                return event
            }

            handleMonitoredEvent(event)
            return event
        })
    }

    private func handleMonitoredEvent(_ event: NSEvent) {
        guard isPresented,
              let sourceWindow = event.window,
              let targetWindow = window
        else {
            return
        }

        let locationInTargetWindow: NSPoint
        if sourceWindow === targetWindow {
            locationInTargetWindow = event.locationInWindow
        } else {
            let screenRect = sourceWindow.convertToScreen(
                NSRect(origin: event.locationInWindow, size: .zero),
            )
            locationInTargetWindow = targetWindow.convertFromScreen(screenRect).origin
        }

        if event.type == .leftMouseDown, sourceWindow === targetWindow,
           sidebarFrameInWindow.contains(locationInTargetWindow)
        {
            onPressInside?(locationInTargetWindow)
        }
        onPointerMovement()
        dismissIfNeeded(for: locationInTargetWindow)
    }

    private func dismissIfPointerIsPastSidebarTrailingEdge() {
        guard isPresented, let window else {
            return
        }

        dismissIfNeeded(for: window.mouseLocationOutsideOfEventStream)
    }

    private func removeHoverTrackingArea() {
        guard let trackingArea else {
            return
        }

        removeTrackingArea(trackingArea)
        self.trackingArea = nil
    }

    private func removeLocalMonitor() {
        localMonitorCleanup.remove()
    }
}
