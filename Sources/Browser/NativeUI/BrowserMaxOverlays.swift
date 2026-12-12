// BrowserMaxOverlays.swift

import AppKit
import Combine

// MARK: - BrowserMaxOverlays

/// The Max cards over a window: Tidy Downloads' rename note at the sidebar's
/// bottom and the 5-Second Preview beside the pointer.
@MainActor final class BrowserMaxOverlays {
    // MARK: Private

    private weak var model: BrowserChromeModel?
    private weak var host: NSView?
    private let renameCard = BrowserDownloadRenameCard()
    private let previewCard = BrowserLinkPreviewCard()
    private var observations = Set<AnyCancellable>()
    private var flagsMonitor: Any?
    private var keyMonitor: Any?
    private var sidebarFrame: CGRect?
    private var contentFrame = CGRect.zero
    /// The pointer in the host's coordinates when the shown preview began.
    private var previewAnchor: NSPoint?
    private var previewURL: URL?
    private var isSharingPreview = false
    private let renameMotion = BrowserNativeAnimation()
    private let previewMotion = BrowserNativeAnimation()

    init(model: BrowserChromeModel, host: NSView) {
        self.model = model
        self.host = host
        let max = model.maxFeatures
        renameCard.onUndo = { [weak max] in max?.undoDownloadRename() }
        renameCard.onClose = { [weak max] in max?.dismissDownloadRename() }
        renameCard.onHoverChanged = { [weak max] in max?.holdDownloadRename($0) }
        previewCard.onHoverChanged = { [weak self, weak max] hovered in
            guard self?.isSharingPreview == false else { return }
            max?.holdLinkPreview(hovered)
        }
        previewCard.onClick = { [weak self] in
            guard let self, let url = self.model?.maxFeatures.linkPreview?.url else { return }
            self.model?.maxFeatures.dismissLinkPreview()
            self.model?.openURLInNewTab(url, atTop: true)
        }
        previewCard.onShare = { [weak self] button in self?.showShareMenu(under: button) }
        max.$downloadRename
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.showRename($0) }
            .store(in: &observations)
        max.$linkPreview
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.showPreview($0) }
            .store(in: &observations)
        self.flagsMonitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged]) { [weak self] event in
            if event.window === self?.host?.window {
                self?.model?.maxFeatures.shiftDidChange(event.modifierFlags.contains(.shift))
            }
            return event
        }
        self.keyMonitor = NSEvent.addLocalMonitorForEvents(matching: [
            .keyDown,
            .scrollWheel,
            .leftMouseDown,
        ]) { [weak self] event in
            self?.handlePreviewEvent(event) ?? event
        }
    }

    isolated deinit {
        if let flagsMonitor {
            NSEvent.removeMonitor(flagsMonitor)
        }
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
        }
    }

    // MARK: Internal

    /// Places the cards; the root view calls it from its layout with its geometry.
    func layout(sidebarFrame: CGRect, isSidebarShown: Bool, contentFrame: CGRect) {
        self.sidebarFrame = isSidebarShown ? sidebarFrame : nil
        self.contentFrame = contentFrame
        placeRename()
        placePreview()
    }

    /// Escape closes the preview; a click elsewhere, a scroll or a key moves on from it.
    private func handlePreviewEvent(_ event: NSEvent) -> NSEvent? {
        guard !isSharingPreview, event.window === host?.window, let max = model?.maxFeatures,
              max.linkPreview != nil else { return event }
        if event.type == .keyDown, event.keyCode == 53 {
            max.dismissLinkPreview()
            return nil
        }
        if event.type == .keyDown {
            max.dismissLinkPreview()
        } else if !previewCard.bounds.contains(previewCard.convert(event.locationInWindow, from: nil)) {
            max.dismissLinkPreview()
        }
        return event
    }

    private func showRename(_ rename: BrowserDownloadRename?) {
        guard let host else { return }
        guard let rename else {
            guard renameCard.superview != nil else { return }
            renameMotion.start(.easeInOut(0.15)) { [weak self] progress in
                self?.renameCard.alphaValue = 1 - progress
            } completion: { [weak self] in
                guard self?.model?.maxFeatures.downloadRename == nil else { return }
                self?.renameCard.removeFromSuperview()
            }
            return
        }
        renameCard.show(rename)
        if renameCard.superview == nil {
            renameCard.alphaValue = 0
            host.addSubview(renameCard, positioned: .above, relativeTo: nil)
        }
        placeRename()
        renameMotion.start(.easeInOut(0.2)) { [weak self] progress in
            self?.renameCard.alphaValue = max(self?.renameCard.alphaValue ?? 0, progress)
        }
    }

    /// Above the sidebar's footer, or at the page's bottom corner on the
    /// sidebar's side while the sidebar is hidden.
    private func placeRename() {
        guard renameCard.superview != nil, let host else { return }
        let height = BrowserDownloadRenameCard.height
        if let sidebarFrame, sidebarFrame.width > 0 {
            renameCard.frame = NSRect(
                x: sidebarFrame.minX + 8,
                y: sidebarFrame.maxY - height - 52,
                width: max(sidebarFrame.width - 16, 180),
                height: height,
            )
        } else {
            let onRight = (model?.userPreferencesStore.sidebarPosition ?? .left) == .right
            let width: CGFloat = 260
            renameCard.frame = NSRect(
                x: onRight ? contentFrame.maxX - width - 12 : contentFrame.minX + 12,
                y: min(contentFrame.maxY, host.bounds.maxY) - height - 12,
                width: width,
                height: height,
            )
        }
    }

    private func showPreview(_ preview: BrowserLinkPreview?) {
        guard let host else { return }
        guard let preview else {
            previewURL = nil
            previewAnchor = nil
            guard previewCard.superview != nil else { return }
            previewMotion.start(.easeInOut(0.12)) { [weak self] progress in
                self?.previewCard.alphaValue = 1 - progress
            } completion: { [weak self] in
                guard self?.model?.maxFeatures.linkPreview == nil else { return }
                self?.previewCard.removeFromSuperview()
            }
            return
        }
        if preview.url != previewURL, let window = host.window {
            previewURL = preview.url
            previewAnchor = host.convert(window.mouseLocationOutsideOfEventStream, from: nil)
        }
        previewCard.show(preview)
        if previewCard.superview == nil {
            previewCard.alphaValue = 0
            host.addSubview(previewCard, positioned: .above, relativeTo: nil)
            previewMotion.start(.easeInOut(0.16)) { [weak self] progress in
                self?.previewCard.alphaValue = progress
            }
        } else {
            previewCard.alphaValue = 1
        }
        placePreview()
    }

    /// The share button's menu: the summary as text with its link, or the card as a picture. The preview stays
    /// while the menu is open.
    private func showShareMenu(under button: NSView) {
        guard !isSharingPreview, let max = model?.maxFeatures, let text = max.linkPreview?.shareText else { return }
        let menu = BrowserNativeMenus.menu()
        BrowserNativeMenus.add(BrowserStrings.maxPreviewCopySummary, to: menu) {
            let pasteboard = NSPasteboard.general
            pasteboard.clearContents()
            pasteboard.setString(text, forType: .string)
        }
        BrowserNativeMenus.add(BrowserStrings.maxPreviewCopyImage, to: menu) { [weak self] in
            guard let png = self?.previewCard.picturePNG() else { return }
            let pasteboard = NSPasteboard.general
            pasteboard.clearContents()
            pasteboard.setData(png, forType: .png)
        }
        isSharingPreview = true
        max.holdLinkPreview(true)
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY + 4), in: button)
        isSharingPreview = false
        // The card's own hover goes on holding it when the pointer came back onto it.
        let pointer = previewCard.window.map { previewCard.convert($0.mouseLocationOutsideOfEventStream, from: nil) }
        max.holdLinkPreview(pointer.map { previewCard.bounds.contains($0) } ?? false)
    }

    /// Below and right of the pointer, flipped above or left where the page ends.
    private func placePreview() {
        guard previewCard.superview != nil, let anchor = previewAnchor else { return }
        let size = NSSize(width: BrowserLinkPreviewCard.width, height: previewCard.preferredHeight)
        let bounds = contentFrame.insetBy(dx: 8, dy: 8)
        var origin = NSPoint(x: anchor.x + 12, y: anchor.y + 18)
        if origin.x + size.width > bounds.maxX {
            origin.x = max(anchor.x - size.width - 12, bounds.minX)
        }
        if origin.y + size.height > bounds.maxY {
            origin.y = max(anchor.y - size.height - 10, bounds.minY)
        }
        // A pointer that left the page still leaves the card on it.
        origin.x = min(max(origin.x, bounds.minX), max(bounds.maxX - size.width, bounds.minX))
        origin.y = min(max(origin.y, bounds.minY), max(bounds.maxY - size.height, bounds.minY))
        previewCard.frame = NSRect(origin: origin, size: size)
    }
}
