// BrowserPageLinkDrag.swift

import AppKit

// MARK: - BrowserPageLinkDrag

/// Dragging the address out of the address row: the page's link, with its
/// title, goes wherever it is dropped, as a link in Messages or Mail, a
/// `.webloc` on the desktop, or a tab in another window.
@MainActor final class BrowserPageLinkDrag: NSObject, NSDraggingSource {
    private var endHandler: (() -> Void)?

    /// A capsule with the page's icon and title, as links show while dragged.
    private static func image(title: String, favicon: NSImage?) -> NSImage {
        let font = NSFont.systemFont(ofSize: 13, weight: .medium)
        let text = String(title.prefix(60)) as NSString
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.labelColor]
        let textWidth = ceil(text.size(withAttributes: attributes).width)
        let size = NSSize(width: min(textWidth, 320) + 44, height: 28)
        return NSImage(size: size, flipped: false) { rect in
            NSColor.windowBackgroundColor.withAlphaComponent(0.95).setFill()
            NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 14, yRadius: 14).fill()
            NSColor.separatorColor.setStroke()
            NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 14, yRadius: 14).stroke()
            let icon = favicon ?? NSImage(systemSymbolName: "globe", accessibilityDescription: nil)
            icon?.draw(in: NSRect(x: 10, y: 6, width: 16, height: 16))
            text.draw(
                with: NSRect(x: 32, y: 7, width: rect.width - 42, height: 16),
                options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
                attributes: attributes,
            )
            return true
        }
    }

    func draggingSession(_: NSDraggingSession, sourceOperationMaskFor _: NSDraggingContext) -> NSDragOperation {
        [.copy, .link]
    }

    func draggingSession(_: NSDraggingSession, endedAt _: NSPoint, operation _: NSDragOperation) {
        endHandler?()
        endHandler = nil
    }

    /// Starts the drag from `view` with the current event; false when there is no page to hand out.
    @discardableResult func begin(
        urlString: String,
        title: String,
        favicon: NSImage?,
        from view: NSView,
        onEnd: @escaping () -> Void,
    ) -> Bool {
        guard let event = NSApp.currentEvent, let url = URL(string: urlString), url.scheme != nil else { return false }
        let pasteboardItem = NSPasteboardItem()
        pasteboardItem.setString(url.absoluteString, forType: .URL)
        pasteboardItem.setString(url.absoluteString, forType: .string)
        pasteboardItem.setString(title, forType: NSPasteboard.PasteboardType("public.url-name"))
        let item = NSDraggingItem(pasteboardWriter: pasteboardItem)
        let image = Self.image(title: title.isEmpty ? url.host ?? url.absoluteString : title, favicon: favicon)
        let point = view.convert(event.locationInWindow, from: nil)
        item.setDraggingFrame(
            NSRect(
                x: point.x - 12,
                y: point.y - image.size.height / 2,
                width: image.size.width,
                height: image.size.height,
            ),
            contents: image,
        )
        endHandler = onEnd
        let session = view.beginDraggingSession(with: [item], event: event, source: self)
        session.animatesToStartingPositionsOnCancelOrFail = true
        return true
    }
}
