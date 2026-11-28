// BrowserCommandBarAnswerView.swift

import AppKit

// MARK: - BrowserCommandBarAnswerView

/// Apple Intelligence's answer under the command bar's field: the text as it
/// is written, selectable, scrolling past 280 points.
final class BrowserCommandBarAnswerView: NSView {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        text.isEditable = false
        text.isSelectable = true
        text.drawsBackground = false
        text.textContainerInset = NSSize(width: Self.inset - 5, height: 0)
        text.textContainer?.lineFragmentPadding = 5
        text.isVerticallyResizable = true
        text.isHorizontallyResizable = false
        text.autoresizingMask = [.width]
        scroll.documentView = text
        addSubview(scroll)
        caption.font = .systemFont(ofSize: 11, weight: .medium)
        caption.textColor = BrowserChromeColors.secondaryText
        caption.lineBreakMode = .byTruncatingTail
        addSubview(caption)
        badge.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .semibold))
        badge.contentTintColor = BrowserChromeColors.secondaryText
        addSubview(badge)
        setAccessibilityIdentifier("browser.command.answer")
        text.setAccessibilityIdentifier("browser.command.answer.text")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override var isFlipped: Bool { true }

    func show(_ answer: BrowserCommandBarAnswer) {
        let body: String
        let color: NSColor
        if let error = answer.error {
            body = error
            color = BrowserChromeColors.secondaryText
        } else if answer.text.isEmpty {
            body = BrowserStrings.maxAnswerThinking
            color = BrowserChromeColors.secondaryText
        } else {
            body = answer.text
            color = BrowserChromeColors.primaryText
        }
        let attributed = NSAttributedString(string: body, attributes: [
            .font: NSFont.systemFont(ofSize: 14),
            .foregroundColor: color,
            .paragraphStyle: {
                let style = NSMutableParagraphStyle()
                style.lineSpacing = 3
                return style
            }(),
        ])
        if text.attributedString() != attributed {
            text.textStorage?.setAttributedString(attributed)
        }
        caption.stringValue = answer.isFinished
            ? BrowserStrings.maxAnswerCaption
            : BrowserStrings.maxAnswerWriting
        needsLayout = true
    }

    /// The height for the text at `width`, between 60 and 280 points.
    func height(forWidth width: CGFloat) -> CGFloat {
        guard let container = text.textContainer, let manager = text.layoutManager else { return 80 }
        container.containerSize = NSSize(width: max(width - Self.inset * 2, 40), height: .greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        let textHeight = ceil(manager.usedRect(for: container).height)
        return min(max(textHeight + Self.top + Self.bottom, 60), 280)
    }

    override func layout() {
        super.layout()
        badge.frame = NSRect(x: Self.inset, y: 12, width: 12, height: 12)
        caption.frame = NSRect(x: Self.inset + 16, y: 10, width: bounds.width - Self.inset * 2 - 16, height: 15)
        scroll.frame = NSRect(x: 0, y: Self.top, width: bounds.width, height: max(bounds.height - Self.top - 8, 0))
        text.frame.size.width = scroll.contentSize.width
    }

    // MARK: Private

    private static let inset: CGFloat = 12
    private static let top: CGFloat = 32
    private static let bottom: CGFloat = 14

    private let scroll = NSScrollView()
    private let text = NSTextView()
    private let caption = NSTextField(labelWithString: "")
    private let badge = NSImageView()
}
