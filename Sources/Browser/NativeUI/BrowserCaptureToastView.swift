// BrowserCaptureToastView.swift

import AppKit

// MARK: - BrowserCaptureToastView

/// A small note at the page's top right after a capture, before the first one,
/// after Copy URL or a zoom change, and after an action it offers to follow up
/// (Archive's Undo, Move to's Go to Space). It follows the window appearance and
/// leaves by itself.
final class BrowserCaptureToastView: NSView {
    // MARK: Internal

    static let didCopyNotification = Notification.Name("BrowserCaptureDidCopy")

    static let height: CGFloat = 42
    static let copiedURLHeight: CGFloat = 46
    static let zoomHeight: CGFloat = 41.5

    override var isFlipped: Bool { true }

    /// The height of what it shows now.
    private(set) var preferredHeight = BrowserCaptureToastView.height

    var fill = NSColor.windowBackgroundColor { didSet { surface.fillColor = fill } }

    /// White text on a dark fill, as over a dark small window's bar.
    var isDark = false { didSet { applyStyle() } }

    /// Send to New Easel for the copied picture; nil hides the button.
    var onNewEasel: ((Data) -> Void)?

    /// The width it wants, for the root view to place it.
    private(set) var preferredWidth: CGFloat = 0

    private let surface = BrowserNativeSurface()
    private let label = NSTextField(labelWithString: "")
    private let saveButton = BrowserCaptureToastButton(title: BrowserStrings.captureToastSave)
    private let shareButton = BrowserCaptureToastButton(
        symbol: "square.and.arrow.up",
        configuration: .init(pointSize: 13, weight: .semibold),
    )
    private let easelButton = BrowserCaptureToastButton(
        symbol: "scribble.variable",
        accessibilityTitle: BrowserStrings.captureToastNewEasel,
    )
    private let actionButton = BrowserCaptureToastButton(title: "")
    private var onAction: (() -> Void)?
    private let keys = BrowserNativeSurface()
    private let keysLabel = NSTextField(labelWithString: "")
    private let trailingLabel = NSTextField(labelWithString: "")
    private var hideWork: DispatchWorkItem?
    private var fadesOut = false
    private var labelLeading: CGFloat = 12
    private var labelOffset: CGFloat = 0
    private var png: Data?
    private var copiedItem: Any?

    private var shortcutWidth: CGFloat { max(37, actionButton.textWidth + 16) }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        appearance = NSAppearance(named: .aqua)
        layer?.shadowOpacity = 0.22
        layer?.shadowRadius = 12
        layer?.shadowOffset = CGSize(width: 0, height: -5)
        surface.cornerRadius = 12
        surface.strokeWidth = 0
        addSubview(surface)
        for view in [label, trailingLabel, keysLabel] {
            view.font = .systemFont(ofSize: 14, weight: .medium)
            view.textColor = .black
            view.lineBreakMode = .byTruncatingTail
        }
        keys.cornerRadius = 5
        keys.strokeWidth = 0
        keys.fillColor = NSColor.black.withAlphaComponent(0.1)
        keys.addSubview(keysLabel)
        for view in [label, saveButton, shareButton, easelButton, actionButton, keys, trailingLabel] as [NSView] {
            surface.addSubview(view)
        }
        actionButton.isHidden = true
        actionButton.setAccessibilityIdentifier("browser.page-note.action")
        actionButton.onClick = { [weak self] in
            guard let self else { return }
            let action = onAction
            hideWork?.cancel()
            isHidden = true
            action?()
        }
        saveButton.onClick = { [weak self] in self?.save() }
        shareButton.onClick = { [weak self] in self?.share() }
        easelButton.onClick = { [weak self] in
            guard let self, let png else { return }
            hideWork?.cancel()
            isHidden = true
            onNewEasel?(png)
        }
        easelButton.toolTip = BrowserStrings.captureToastNewEasel
        easelButton.isHidden = true
        isHidden = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        surface.frame = bounds
        let height = bounds.height
        let y = (height - 18) / 2
        var x = labelLeading
        label.frame = NSRect(
            x: x,
            y: y + labelOffset,
            width: max(0, textWidth(label) - max(0, preferredWidth - bounds.width)),
            height: 18,
        )
        x = label.frame.maxX + 6
        if !keys.isHidden {
            keys.frame = NSRect(x: x, y: (Self.height - 24) / 2, width: textWidth(keysLabel) + 12, height: 24)
            keysLabel.frame = NSRect(x: 6, y: 3, width: textWidth(keysLabel), height: 18)
            x = keys.frame.maxX + 6
            trailingLabel.frame = NSRect(x: x, y: y, width: textWidth(trailingLabel), height: 18)
        }
        if !actionButton.isHidden, !trailingLabel.isHidden {
            actionButton.frame = NSRect(x: x - 2, y: (height - 27) / 2, width: shortcutWidth, height: 27)
            trailingLabel.frame = NSRect(
                x: actionButton.frame.maxX + 4,
                y: y,
                width: textWidth(trailingLabel),
                height: 18,
            )
        } else if !actionButton.isHidden {
            actionButton.frame = NSRect(
                x: x + 4,
                y: (height - 28) / 2,
                width: actionButton.preferredWidth,
                height: 28,
            )
        } else if !saveButton.isHidden {
            saveButton.frame = NSRect(x: x + 4, y: (height - 28) / 2, width: 48, height: 28)
            shareButton.frame = NSRect(x: saveButton.frame.maxX + 6, y: (height - 28) / 2, width: 32, height: 28)
            easelButton.frame = NSRect(x: shareButton.frame.maxX + 6, y: (height - 28) / 2, width: 32, height: 28)
        } else if !shareButton.isHidden {
            shareButton.frame = NSRect(x: x, y: (height - 28) / 2, width: 32, height: 28)
        }
    }

    /// The page's new zoom, such as "110%", for five seconds.
    func showZoom(percent: Int) {
        png = nil
        copiedItem = nil
        preferredHeight = Self.zoomHeight
        labelLeading = 10.5
        labelOffset = 1
        label.stringValue = "\(percent)%"
        keys.isHidden = true
        trailingLabel.isHidden = true
        saveButton.isHidden = true
        shareButton.isHidden = true
        easelButton.isHidden = true
        actionButton.isHidden = true
        preferredWidth = labelLeading * 2 + textWidth(label)
        show(for: 4.8, fading: true)
    }

    /// "Copied Current URL" and Share, after Copy URL from the menu or its shortcut.
    func showCopiedURL(_ url: URL, cleaned: Bool = false) {
        let title = cleaned
            ? BrowserAppLanguage.localized(
                "browser.toast.copied_clean_url",
                comment: "Copied a link after removing trackers.",
            )
            : BrowserStrings.copiedCurrentURLToast
        showCopiedLinks(title, item: url)
    }

    func showCopiedLinks(_ title: String, item: Any) {
        labelLeading = 10
        labelOffset = 0
        png = nil
        copiedItem = item
        preferredHeight = Self.copiedURLHeight
        label.stringValue = title
        keys.isHidden = true
        trailingLabel.isHidden = true
        saveButton.isHidden = true
        shareButton.isHidden = false
        easelButton.isHidden = true
        actionButton.isHidden = true
        preferredWidth = labelLeading + textWidth(label) + 6 + shareButton.preferredWidth + 12
        show(for: 3)
    }

    /// What just happened, such as "Archived", and a button that follows it up,
    /// such as Undo; a click on the button runs it and closes the note.
    func showAction(_ text: String, actionTitle: String?, shortcut: String? = nil, action: (() -> Void)?) {
        guard actionTitle != nil, action != nil else {
            showNote(text)
            return
        }
        labelLeading = 12
        labelOffset = 0
        png = nil
        copiedItem = nil
        preferredHeight = Self.copiedURLHeight
        label.stringValue = text
        keys.isHidden = true
        trailingLabel.isHidden = true
        saveButton.isHidden = true
        shareButton.isHidden = true
        easelButton.isHidden = true
        onAction = action
        if let shortcut, let actionTitle, action != nil {
            preferredHeight = 47
            labelLeading = 10
            label.stringValue = String.localizedStringWithFormat(
                BrowserAppLanguage.localized("browser.toast.undo_leading", comment: "Before the Undo shortcut."),
                text,
            )
            trailingLabel.stringValue = BrowserAppLanguage.localized(
                "browser.toast.undo_trailing",
                comment: "After the Undo shortcut.",
            )
            trailingLabel.isHidden = false
            actionButton.title = shortcut
            actionButton.setAccessibilityLabel(actionTitle + " " + shortcut)
            actionButton.isHidden = false
            preferredWidth = 2 * labelLeading + textWidth(label) + 8 + shortcutWidth + textWidth(trailingLabel)
            show(for: 5, fading: true)
            return
        }
        actionButton.title = actionTitle ?? ""
        actionButton.isHidden = actionTitle == nil || action == nil
        preferredWidth = actionButton.isHidden
            ? labelLeading * 2 + textWidth(label)
            : 12 + textWidth(label) + 10 + actionButton.preferredWidth + 10
        show(for: 5, fading: true)
    }

    /// "Screenshot Copied to Clipboard", Save and Share.
    func showCopied(png: Data) {
        labelLeading = 12
        labelOffset = 0
        copiedItem = nil
        preferredHeight = Self.height
        self.png = png
        label.stringValue = BrowserStrings.captureToastCopied
        keys.isHidden = true
        trailingLabel.isHidden = true
        saveButton.isHidden = false
        shareButton.isHidden = false
        easelButton.isHidden = onNewEasel == nil
        actionButton.isHidden = true
        preferredWidth = 12 + textWidth(label) + 10 + 48 + 6 + 32 + 8 + (easelButton.isHidden ? 0 : 38)
        show(for: 5)
    }

    /// One line of text at the same corner, such as how to leave full screen.
    func showNote(_ text: String) {
        labelLeading = 12
        labelOffset = 0
        png = nil
        copiedItem = nil
        preferredHeight = 41
        label.stringValue = text
        keys.isHidden = true
        trailingLabel.isHidden = true
        saveButton.isHidden = true
        shareButton.isHidden = true
        easelButton.isHidden = true
        actionButton.isHidden = true
        preferredWidth = labelLeading * 2 + textWidth(label)
        show(for: 4, fading: true)
    }

    /// The way to capture without the menu.
    func showHint(keysText: String) {
        labelLeading = 12
        labelOffset = 0
        png = nil
        copiedItem = nil
        preferredHeight = Self.height
        label.stringValue = BrowserStrings.captureToastHintLeading
        keysLabel.stringValue = keysText
        trailingLabel.stringValue = BrowserStrings.captureToastHintTrailing
        keys.isHidden = false
        trailingLabel.isHidden = false
        saveButton.isHidden = true
        shareButton.isHidden = true
        easelButton.isHidden = true
        actionButton.isHidden = true
        preferredWidth = 12 + textWidth(label) + 6 + textWidth(keysLabel) + 12 + 6 + textWidth(trailingLabel) + 12
        show(for: 4)
    }

    private func applyStyle() {
        let ink: NSColor = isDark ? .white : .black
        for view in [label, trailingLabel, keysLabel] {
            view.textColor = ink
        }
        keys.fillColor = ink.withAlphaComponent(0.1)
        for button in [saveButton, shareButton, easelButton, actionButton] {
            button.ink = ink
        }
    }

    private func show(for seconds: TimeInterval, fading: Bool = false) {
        hideWork?.cancel()
        layer?.removeAllAnimations()
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let pop = CABasicAnimation(keyPath: "transform.scale")
            pop.fromValue = 0.78
            pop.toValue = 1
            pop.duration = 0.28
            pop.timingFunction = CAMediaTimingFunction(name: .easeOut)
            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = 0
            fade.toValue = 1
            fade.duration = 0.12
            layer?.add(pop, forKey: "appear")
            layer?.add(fade, forKey: "opacity")
        }
        isHidden = false
        alphaValue = 1
        fadesOut = fading
        superview?.needsLayout = true
        needsLayout = true
        let work = DispatchWorkItem { [weak self] in self?.hide() }
        hideWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: work)
    }

    private func hide() {
        guard fadesOut else {
            isHidden = true
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.2
            animator().alphaValue = 0
        } completionHandler: { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.alphaValue == 0 else { return }
                self.isHidden = true
                self.alphaValue = 1
            }
        }
    }

    private func textWidth(_ field: NSTextField) -> CGFloat {
        ceil((field.stringValue as NSString).size(withAttributes: [.font: field.font as Any]).width) + 4
    }

    private func save() {
        guard let png, let window else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = BrowserStrings.captureFileName
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            do {
                try png.write(to: url, options: .atomic)
            } catch {
                self?.showSaveFailure()
            }
        }
    }

    private func showSaveFailure() {
        showNote(BrowserAppLanguage.localized(
            "browser.toast.capture_save_failed",
            value: "Couldn’t save capture",
            comment: "Writing a capture failed.",
        ))
    }

    private func share() {
        if let copiedItem {
            NSSharingServicePicker(items: [copiedItem])
                .show(relativeTo: shareButton.bounds, of: shareButton, preferredEdge: .minY)
            return
        }
        guard let png else { return }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(BrowserStrings.captureFileName + ".png")
        do {
            try png.write(to: url, options: .atomic)
        } catch {
            showSaveFailure()
            return
        }
        NSSharingServicePicker(items: [url]).show(relativeTo: shareButton.bounds, of: shareButton, preferredEdge: .minY)
    }
}

// MARK: - BrowserCaptureToastButton

private final class BrowserCaptureToastButton: NSView {
    // MARK: Internal

    var onClick: () -> Void = {}

    /// Text, symbol and outline color.
    var ink = NSColor.black {
        didSet {
            (content as? NSTextField)?.textColor = ink
            (content as? NSImageView)?.contentTintColor = ink
            layer?.borderColor = ink.withAlphaComponent(0.12).cgColor
            layer?.backgroundColor = NSColor.white
                .withAlphaComponent(ink == .black ? 0.5 : 0.1)
                .cgColor
        }
    }

    private let content: NSView

    /// A text button's words.
    var title: String {
        get { (content as? NSTextField)?.stringValue ?? "" }
        set {
            (content as? NSTextField)?.stringValue = newValue
            setAccessibilityLabel(newValue)
        }
    }

    /// A text button's width: its words and 10 pt each side, at least Save's 48 pt.
    var preferredWidth: CGFloat {
        content is NSTextField ? max(48, textWidth + 20) : 32
    }

    var textWidth: CGFloat {
        guard let field = content as? NSTextField else { return 0 }
        return ceil((field.stringValue as NSString).size(withAttributes: [.font: field.font as Any]).width)
    }

    init(title: String) {
        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.textColor = .black
        label.alignment = .center
        self.content = label
        super.init(frame: .zero)
        setUp()
    }

    init(
        symbol: String,
        configuration: NSImage.SymbolConfiguration? = nil,
        accessibilityTitle: String = BrowserStrings.tabShareAction,
    ) {
        let image = NSImageView(image: NSImage(
            systemSymbolName: symbol,
            accessibilityDescription: accessibilityTitle,
        ) ?? NSImage())
        if let configuration {
            image.symbolConfiguration = configuration
            image.imageScaling = .scaleNone
            image.imageAlignment = .alignLeft
        }
        image.contentTintColor = .black
        self.content = image
        super.init(frame: .zero)
        setUp()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        if let image = content as? NSImageView, image.symbolConfiguration != nil {
            // NSImageView centers on whole points. An odd-width symbol needs a half point on Retina.
            let width = image.intrinsicContentSize.width
            image.frame = NSRect(x: bounds.midX - width / 2, y: 0, width: width, height: bounds.height)
            return
        }
        let height: CGFloat = content is NSTextField ? 17 : 16
        content.frame = NSRect(x: 0, y: (bounds.height - height) / 2, width: bounds.width, height: height)
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        needsLayout = true
    }

    override func mouseUp(with _: NSEvent) { onClick() }
    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityPerformPress() -> Bool {
        onClick()
        return true
    }

    private func setUp() {
        wantsLayer = true
        layer?.cornerRadius = 7
        layer?.cornerCurve = .continuous
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.black.withAlphaComponent(0.12).cgColor
        layer?.backgroundColor = NSColor.white.withAlphaComponent(0.5).cgColor
        addSubview(content)
    }
}
