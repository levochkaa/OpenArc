// BrowserDownloadRenameCard.swift

import AppKit

// MARK: - BrowserDownloadRenameCard

/// Tidy Downloads' note over the sidebar's bottom: the new name, the old one
/// struck through, Undo and close. It stays while the pointer is on it.
final class BrowserDownloadRenameCard: NSView {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        appearance = NSAppearance(named: .aqua)
        surface.cornerRadius = 10
        surface.fillColor = .white
        surface.strokeColor = NSColor.black.withAlphaComponent(0.08)
        surface.strokeWidth = 1
        shadow = {
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.22)
            shadow.shadowBlurRadius = 12
            shadow.shadowOffset = NSSize(width: 0, height: -3)
            return shadow
        }()
        addSubview(surface)
        heading.font = .systemFont(ofSize: 11, weight: .medium)
        heading.textColor = NSColor(srgbRed: 0.27, green: 0.32, blue: 0.9, alpha: 1)
        newName.font = .systemFont(ofSize: 13, weight: .semibold)
        newName.textColor = .black
        newName.lineBreakMode = .byTruncatingMiddle
        oldName.lineBreakMode = .byTruncatingMiddle
        for view in [heading, newName, oldName, undoButton, closeButton] as [NSView] {
            surface.addSubview(view)
        }
        undoButton.onClick = { [weak self] _ in self?.onUndo() }
        closeButton.onClick = { [weak self] _ in self?.onClose() }
        undoButton.toolTip = BrowserStrings.maxDownloadRenameUndo
        closeButton.toolTip = BrowserStrings.maxDownloadRenameDismiss
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.max.download-rename")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    static let height: CGFloat = 70

    var onUndo: () -> Void = {}
    var onClose: () -> Void = {}
    var onHoverChanged: (Bool) -> Void = { _ in }

    override var isFlipped: Bool { true }

    func show(_ rename: BrowserDownloadRename) {
        heading.stringValue = BrowserStrings.maxDownloadRenamedTo
        newName.stringValue = rename.newName
        newName.toolTip = rename.newName
        oldName.attributedStringValue = NSAttributedString(string: rename.oldName, attributes: [
            .font: NSFont.systemFont(ofSize: 11),
            .foregroundColor: NSColor.black.withAlphaComponent(0.45),
            .strikethroughStyle: NSUnderlineStyle.single.rawValue,
            .strikethroughColor: NSColor.black.withAlphaComponent(0.45),
        ])
        setAccessibilityLabel("\(BrowserStrings.maxDownloadRenamedTo) \(rename.newName)")
        needsLayout = true
    }

    override func layout() {
        super.layout()
        surface.frame = bounds
        let inset: CGFloat = 12
        let buttonSide: CGFloat = 20
        closeButton.frame = NSRect(x: bounds.width - inset - buttonSide + 4, y: 7, width: buttonSide, height: buttonSide)
        undoButton.frame = closeButton.frame.offsetBy(dx: -buttonSide - 2, dy: 0)
        heading.frame = NSRect(x: inset, y: 9, width: undoButton.frame.minX - inset - 4, height: 15)
        newName.frame = NSRect(x: inset, y: 27, width: bounds.width - inset * 2, height: 18)
        oldName.frame = NSRect(x: inset, y: 46, width: bounds.width - inset * 2, height: 15)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
            owner: self,
        ))
    }

    override func mouseEntered(with _: NSEvent) { onHoverChanged(true) }
    override func mouseExited(with _: NSEvent) { onHoverChanged(false) }

    // MARK: Private

    private let surface = BrowserNativeSurface()
    private let heading = NSTextField(labelWithString: "")
    private let newName = NSTextField(labelWithString: "")
    private let oldName = NSTextField(labelWithString: "")
    private let undoButton = BrowserDownloadRenameCardButton(
        symbol: "arrow.uturn.backward",
        label: BrowserStrings.maxDownloadRenameUndo,
        identifier: "browser.max.download-rename.undo",
    )
    private let closeButton = BrowserDownloadRenameCardButton(
        symbol: "xmark",
        label: BrowserStrings.maxDownloadRenameDismiss,
        identifier: "browser.max.download-rename.close",
    )
}

// MARK: - BrowserDownloadRenameCardButton

/// A small symbol button on the card, gray with a soft hover fill.
final class BrowserDownloadRenameCardButton: BrowserNativePressableView {
    init(symbol: String, label: String, identifier: String) {
        super.init(frame: .zero)
        image.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .bold))
        image.contentTintColor = NSColor.black.withAlphaComponent(0.5)
        image.imageScaling = .scaleNone
        addSubview(image)
        fill.cornerRadius = 5
        fill.strokeWidth = 0
        fill.fillColor = .clear
        addSubview(fill, positioned: .below, relativeTo: image)
        onHoverChanged = { [weak self] hovered in
            self?.fill.fillColor = hovered ? NSColor.black.withAlphaComponent(0.07) : .clear
        }
        setAccessibilityLabel(label)
        setAccessibilityIdentifier(identifier)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        fill.frame = bounds
        image.frame = bounds
    }

    private let image = NSImageView()
    private let fill = BrowserNativeSurface()
}
