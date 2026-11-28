// BrowserFindAskViews.swift

import AppKit

// MARK: - BrowserFindAskRow

/// Under Find, for text that reads as a question: "Ask about this page" with
/// the question, and ⌘↩.
final class BrowserFindAskRow: BrowserNativePressableView {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        fillColor = BrowserChromeColors.findBarFill
        cornerRadius = BrowserChromeLayout.findBarCornerRadius
        strokeWidth = 0
        wantsLayer = true
        shadow = {
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.2)
            shadow.shadowBlurRadius = 8
            shadow.shadowOffset = NSSize(width: 0, height: -3)
            return shadow
        }()
        icon.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .semibold))
        icon.contentTintColor = BrowserChromeColors.findBarSymbol
        title.font = .systemFont(ofSize: 13, weight: .medium)
        title.textColor = BrowserChromeColors.findBarControl
        title.lineBreakMode = .byTruncatingTail
        keys.font = .systemFont(ofSize: 11, weight: .semibold)
        keys.textColor = BrowserChromeColors.findBarSymbol
        keys.stringValue = "⌘↩"
        for view in [icon, title, keys] {
            addSubview(view)
        }
        onHoverChanged = { [weak self] hovered in
            self?.fillColor = hovered ? BrowserChromeColors.findBarFill.blended(
                withFraction: 0.08,
                of: .labelColor,
            ) ?? BrowserChromeColors.findBarFill : BrowserChromeColors.findBarFill
        }
        setAccessibilityRole(.button)
        setAccessibilityIdentifier("browser.find.ask")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override var isFlipped: Bool { true }

    func update(query: String) {
        let text = BrowserStrings.maxAskOnPageRow(query.trimmingCharacters(in: .whitespacesAndNewlines))
        guard title.stringValue != text else { return }
        title.stringValue = text
        setAccessibilityLabel(text)
        needsLayout = true
    }

    override func layout() {
        super.layout()
        icon.frame = NSRect(x: 12, y: (bounds.height - 16) / 2, width: 16, height: 16)
        let keysWidth = ceil(keys.attributedStringValue.size().width) + 4
        keys.frame = NSRect(x: bounds.width - 12 - keysWidth, y: (bounds.height - 15) / 2, width: keysWidth, height: 15)
        title.frame = NSRect(
            x: icon.frame.maxX + 8,
            y: (bounds.height - 17) / 2,
            width: max(keys.frame.minX - 8 - icon.frame.maxX - 8, 0),
            height: 17,
        )
    }

    // MARK: Private

    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let keys = NSTextField(labelWithString: "")
}

// MARK: - BrowserFindAnswerCard

/// Ask on Page's answer under Find, written as it comes, selectable.
final class BrowserFindAnswerCard: BrowserNativeSurface {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        fillColor = BrowserChromeColors.findBarFill
        cornerRadius = BrowserChromeLayout.findBarCornerRadius
        strokeWidth = 0
        wantsLayer = true
        shadow = {
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.2)
            shadow.shadowBlurRadius = 8
            shadow.shadowOffset = NSSize(width: 0, height: -3)
            return shadow
        }()
        addSubview(answer)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.find.answer")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override var isFlipped: Bool { true }

    func show(_ value: BrowserCommandBarAnswer) {
        answer.show(value)
        setAccessibilityLabel(value.text)
        needsLayout = true
    }

    func height(forWidth width: CGFloat) -> CGFloat {
        answer.height(forWidth: width)
    }

    override func layout() {
        super.layout()
        answer.frame = bounds
    }

    // MARK: Private

    private let answer = BrowserCommandBarAnswerView()
}
