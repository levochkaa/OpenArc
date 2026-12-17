// BrowserAlert.swift

import AppKit

// MARK: - BrowserAlert

/// OpenArc's alerts and questions: a card shown as a sheet on the window (centered and rounded by the system),
/// an optional icon tile, a bold title, a message, an optional field or accessory view and a row of buttons
/// at the trailing edge. The default button shows a Return key and the cancel button an Esc key.
///
/// The API follows `NSAlert`: buttons are added default first and laid out right to left, and the response of
/// the button added n-th is `.alertFirstButtonReturn + n`.
@MainActor final class BrowserAlert: NSObject {
    // MARK: Internal

    enum ButtonRole {
        /// Follows the key equivalent: Return makes it the blue default, anything else a plain button.
        case automatic
        case destructive
        case cancel
    }

    /// Titles that make a button the cancel button (Escape) when it is added, as `NSAlert` does for "Cancel".
    static var cancelTitles: Set<String> {
        [
            BrowserStrings.cancelAction,
            BrowserStrings.shareCancel,
            BrowserStrings.boostCancel,
            BrowserStrings.bookmarksCancel,
            BrowserStrings.javaScriptDialogCancel,
            BrowserStrings.syncAccountDeleteCancel,
            BrowserStrings.settingsQuitWarningCancel,
            BrowserStrings.noteCancelButton,
            "Cancel",
        ]
    }

    var messageText = ""
    var informativeText = ""
    /// A picture shown as is, 62 points square (an app or extension icon).
    var icon: NSImage?
    /// An SF Symbol shown in a rounded tile; ignored when `icon` is set.
    var symbolName: String?
    /// Kept for call sites written for `NSAlert`; the look does not change with it.
    var alertStyle = NSAlert.Style.informational
    /// A view under the message, as wide as the text column.
    var accessoryView: NSView?
    var showsSuppressionButton = false

    private(set) var buttons = [NSButton]()

    // MARK: Private

    private let panel: BrowserAlertPanel
    private let card = BrowserAlertCardView()
    private var suppression: NSButton?
    private weak var cancellation: NSButton?
    private var completion: ((NSApplication.ModalResponse) -> Void)?
    private var retainedSelf: BrowserAlert?
    private var isRunningModal = false

    /// The sheet's window, available before it is shown.
    var window: NSWindow { panel }

    /// The "Don't ask again" check box, made on first use.
    var suppressionButton: NSButton? {
        if suppression == nil {
            let button = NSButton(checkboxWithTitle: "", target: nil, action: nil)
            button.font = .systemFont(ofSize: BrowserChromeLayout.alertMessageFontSize)
            suppression = button
        }
        return suppression
    }

    private var initialFirstResponder: NSResponder? {
        if let field = Self.firstEditableField(in: accessoryView) { return field }
        return buttons.first { $0.keyEquivalent == "\r" } ?? buttons.first
    }

    init(nonactivating: Bool = false) {
        self.panel = BrowserAlertPanel(
            contentRect: NSRect(x: 0, y: 0, width: BrowserChromeLayout.alertWidth, height: 200),
            styleMask: nonactivating
                ? [.titled, .fullSizeContentView, .nonactivatingPanel]
                : [.titled, .fullSizeContentView, .docModalWindow],
            backing: .buffered,
            defer: true,
        )
        super.init()
        panel.titlebarAppearsTransparent = true
        panel.titleVisibility = .hidden
        panel.isMovable = false
        panel.isMovableByWindowBackground = false
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.backgroundColor = BrowserChromeColors.alertBackground
        panel.animationBehavior = .alertPanel
        for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            panel.standardWindowButton(kind)?.isHidden = true
        }
        panel.contentView = card
        panel.alert = self
        panel.setAccessibilityRole(.window)
        panel.setAccessibilitySubrole(.dialog)
    }

    /// An alert that reports `error`: its description as the title, its recovery suggestion as the message.
    convenience init(error: Error) {
        self.init()
        let error = error as NSError
        self.messageText = error.localizedDescription
        self.informativeText = error.localizedRecoverySuggestion ?? error.localizedFailureReason ?? ""
    }

    /// A field in the alert's look, for `accessoryView`.
    static func textField(value: String, placeholder: String = "") -> NSTextField {
        let field = BrowserAlertTextField(string: value)
        field.placeholderString = placeholder
        field.frame.size = NSSize(
            width: BrowserChromeLayout.alertContentWidth,
            height: BrowserChromeLayout.alertFieldHeight,
        )
        return field
    }

    /// An alert with one OK button over the key window, for Objective-C callers.
    @objc(presentWithTitle:message:) static func present(title: String, message: String) {
        let alert = BrowserAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.runModal()
    }

    private static func sheetParent() -> NSWindow? {
        guard let window = NSApp.keyWindow ?? NSApp.mainWindow, window.isVisible, !window.isSheet,
              window.attachedSheet == nil, !(window is NSPanel) || window.styleMask.contains(.titled)
        else { return nil }
        return window
    }

    private static func firstEditableField(in view: NSView?) -> NSTextField? {
        guard let view else { return nil }
        if let field = view as? NSTextField, field.isEditable { return field }
        for subview in view.subviews {
            if let field = firstEditableField(in: subview) { return field }
        }
        return nil
    }

    @discardableResult func addButton(withTitle title: String, role: ButtonRole = .automatic) -> NSButton {
        let button = BrowserAlertButton(title: title)
        button.target = self
        button.action = #selector(buttonPressed(_:))
        button.tag = NSApplication.ModalResponse.alertFirstButtonReturn.rawValue + buttons.count
        switch role {
        case .automatic:
            if buttons.isEmpty {
                button.keyEquivalent = "\r"
            } else if Self.cancelTitles.contains(title) {
                button.keyEquivalent = "\u{1b}"
            }
        case .destructive:
            button.hasDestructiveAction = true
            if buttons.isEmpty { button.keyEquivalent = "\r" }
        case .cancel:
            cancellation = button
            // When Cancel is the safe default, both Return and Escape choose it.
            button.keyEquivalent = buttons.isEmpty ? "\r" : "\u{1b}"
        }
        buttons.append(button)
        return button
    }

    /// Leave the keyboard with the person even when they are typing in this browser.
    func askWithoutFocus(over parent: NSWindow, timeout: TimeInterval) async -> NSApplication.ModalResponse {
        prepare()
        panel.setFrameTopLeftPoint(NSPoint(x: parent.frame.midX - panel.frame.width / 2, y: parent.frame.maxY - 48))
        parent.addChildWindow(panel, ordered: .above)
        defer { parent.removeChildWindow(panel) }
        let expiry = Task { @MainActor [weak self] in
            try await Task.sleep(for: .seconds(timeout))
            self?.finish(.abort)
        }
        defer { expiry.cancel() }
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                completion = { continuation.resume(returning: $0) }
                panel.orderFront(nil)
            }
        } onCancel: { [weak self] in
            Task { @MainActor in self?.finish(.abort) }
        }
    }

    /// Shows the alert as a sheet on `window` and calls `handler` with the button chosen.
    func beginSheetModal(
        for window: NSWindow,
        completionHandler handler: ((NSApplication.ModalResponse) -> Void)? = nil,
    ) {
        prepare()
        completion = handler
        retainedSelf = self
        let parent = window.attachedSheet == nil ? window : nil
        if let parent {
            parent.beginSheet(panel) { [weak self] response in
                self?.finish(response)
            }
        } else {
            // A sheet is up already: queue behind it as AppKit does.
            window.beginCriticalSheet(panel) { [weak self] response in
                self?.finish(response)
            }
        }
        panel.makeFirstResponder(initialFirstResponder)
    }

    /// Shows the alert as a sheet on the key window, or centered on the screen when there is none, and waits
    /// for a button.
    @discardableResult func runModal() -> NSApplication.ModalResponse {
        prepare()
        isRunningModal = true
        defer { isRunningModal = false }
        if let parent = Self.sheetParent() {
            parent.beginSheet(panel)
            panel.makeFirstResponder(initialFirstResponder)
            let response = NSApp.runModal(for: panel)
            parent.endSheet(panel, returnCode: response)
            panel.orderOut(nil)
            return response
        }
        panel.center()
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(initialFirstResponder)
        let response = NSApp.runModal(for: panel)
        panel.orderOut(nil)
        return response
    }

    /// Lays the card out now, so callers can read `window`'s size before showing it.
    func layout() {
        prepare()
    }

    // MARK: Fileprivate

    fileprivate func cancel() {
        guard let button = cancellation ?? buttons.first(where: { $0.keyEquivalent == "\u{1b}" })
            ?? buttons.first(where: { Self.cancelTitles.contains($0.title) })
            ?? (buttons.count == 1 ? buttons.first : nil),
            button.isEnabled else { return }
        button.performClick(nil)
    }

    private func prepare() {
        if buttons.isEmpty { addButton(withTitle: "OK") }
        if buttons.count == 1, !buttons.contains(where: { $0.keyEquivalent == "\u{1b}" }) {
            // A lone button answers Escape too, without showing the key.
            (buttons[0] as? BrowserAlertButton)?.answersEscape = true
        }
        card.configure(
            icon: icon,
            symbolName: icon == nil ? symbolName : nil,
            title: messageText,
            message: informativeText,
            accessory: accessoryView,
            suppression: showsSuppressionButton ? suppressionButton : nil,
            buttons: buttons.compactMap { $0 as? BrowserAlertButton },
        )
        panel.setContentSize(card.frame.size)
        panel.setAccessibilityLabel(messageText)
    }

    @objc private func buttonPressed(_ sender: NSButton) {
        let response = NSApplication.ModalResponse(rawValue: sender.tag)
        if isRunningModal {
            NSApp.stopModal(withCode: response)
        } else if let parent = panel.sheetParent {
            parent.endSheet(panel, returnCode: response)
        } else {
            finish(response)
        }
    }

    private func finish(_ response: NSApplication.ModalResponse) {
        panel.orderOut(nil)
        let handler = completion
        completion = nil
        retainedSelf = nil
        handler?(response)
    }
}

// MARK: - BrowserAlertPanel

private final class BrowserAlertPanel: NSPanel {
    override var canBecomeKey: Bool { !styleMask.contains(.nonactivatingPanel) }

    weak var alert: BrowserAlert?

    override func cancelOperation(_: Any?) {
        alert?.cancel()
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == 53, event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
            alert?.cancel()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

// MARK: - BrowserAlertCardView

private final class BrowserAlertCardView: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    // MARK: Private

    private let tile = NSView()

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { nil }

    override func updateLayer() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            self.layer?.backgroundColor = BrowserChromeColors.alertBackground.cgColor
            self.tile.layer?.backgroundColor = BrowserChromeColors.alertIconTile.cgColor
        }
    }

    /// A wrapping label whose lines stand `lineHeight` apart, so the card's height follows its line count.
    private static func label(
        _ text: String,
        font: NSFont,
        color: NSColor,
        lineHeight: CGFloat,
        width: CGFloat,
    ) -> NSTextField {
        let field = NSTextField(wrappingLabelWithString: text)
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = lineHeight
        paragraph.maximumLineHeight = lineHeight
        paragraph.lineBreakMode = .byWordWrapping
        field.attributedStringValue = NSAttributedString(string: text, attributes: [
            .font: font,
            .foregroundColor: color,
            .paragraphStyle: paragraph,
            .baselineOffset: (lineHeight - (font.ascender - font.descender)) / 2,
        ])
        field.isSelectable = false
        field.preferredMaxLayoutWidth = width
        let height = ceil(field.cell?
            .cellSize(forBounds: NSRect(
                x: 0,
                y: 0,
                width: width,
                height: .greatestFiniteMagnitude,
            ))
            .height ?? 0)
        field.frame.size = NSSize(width: width, height: height)
        return field
    }

    /// Match the Mac shell's OAAlert. Several full addresses can be taller than the screen.
    private static func messageBody(_ text: String, width: CGFloat) -> NSView {
        let layout = BrowserChromeLayout.self
        func field(_ width: CGFloat) -> NSTextField {
            label(
                text,
                font: .systemFont(ofSize: layout.alertMessageFontSize),
                color: BrowserChromeColors.alertMessage,
                lineHeight: layout.alertMessageLineHeight,
                width: width,
            )
        }
        let message = field(width)
        let limit = 16 * layout.alertMessageLineHeight
        guard message.frame.height > limit else { return message }
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: width, height: limit))
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        // A permanent scroll bar narrows the text column. Measure again so the last line is reachable.
        let available = scroll.contentSize.width
        let document = available < width ? field(available) : message
        scroll.documentView = document
        document.scroll(NSPoint(x: 0, y: document.isFlipped ? 0 : document.frame.height - limit))
        return scroll
    }

    func configure(
        icon: NSImage?,
        symbolName: String?,
        title: String,
        message: String,
        accessory: NSView?,
        suppression: NSButton?,
        buttons: [BrowserAlertButton],
    ) {
        subviews.forEach { $0.removeFromSuperview() }
        let layout = BrowserChromeLayout.self
        let inset = layout.alertContentInset
        let width = layout.alertContentWidth
        var y = inset

        if let icon {
            let view = NSImageView(image: icon)
            view.imageScaling = .scaleProportionallyUpOrDown
            view.frame = NSRect(x: inset, y: y, width: layout.alertIconSize, height: layout.alertIconSize)
            view.setAccessibilityElement(false)
            addSubview(view)
            y += layout.alertIconSize + layout.alertIconTitleSpacing
        } else if let symbolName,
                  let image = NSImage(systemSymbolName: symbolName, accessibilityDescription: nil)?
                    .withSymbolConfiguration(.init(pointSize: layout.alertSymbolPointSize, weight: .regular))
        {
            tile.frame = NSRect(x: inset, y: y, width: layout.alertIconSize, height: layout.alertIconSize)
            tile.wantsLayer = true
            tile.layer?.cornerRadius = layout.alertIconCornerRadius
            tile.layer?.cornerCurve = .continuous
            let symbol = NSImageView(image: image)
            symbol.contentTintColor = BrowserChromeColors.alertIconSymbol
            symbol.frame = tile.bounds
            symbol.imageAlignment = .alignCenter
            symbol.setAccessibilityElement(false)
            tile.subviews = [symbol]
            addSubview(tile)
            y += layout.alertIconSize + layout.alertIconTitleSpacing
        } else {
            y += layout.alertIconTitleSpacing
        }

        let titleField = Self.label(
            title,
            font: .systemFont(ofSize: layout.alertTitleFontSize, weight: .bold),
            color: BrowserChromeColors.alertTitle,
            lineHeight: layout.alertTitleLineHeight,
            width: width,
        )
        titleField.frame.origin = NSPoint(x: inset, y: y)
        addSubview(titleField)
        y = titleField.frame.maxY
        var gapToButtons = layout.alertMessageButtonsSpacing

        if !message.isEmpty {
            let body = Self.messageBody(message, width: width)
            body.frame.origin = NSPoint(x: inset, y: y + layout.alertTitleMessageSpacing)
            addSubview(body)
            y = body.frame.maxY
        }
        if let accessory {
            let isField = accessory is NSTextField
            y += message.isEmpty ? layout.alertTitleFieldSpacing : layout.alertTitleMessageSpacing
            if isField || accessory.frame.width > width { accessory.frame.size.width = width }
            if isField { accessory.frame.size.height = layout.alertFieldHeight }
            accessory.frame.origin = NSPoint(x: inset, y: y)
            addSubview(accessory)
            y = accessory.frame.maxY
            gapToButtons = layout.alertFieldButtonsSpacing
        }
        if let suppression {
            suppression.sizeToFit()
            suppression.frame.origin = NSPoint(x: inset - 2, y: y + layout.alertTitleMessageSpacing)
            addSubview(suppression)
            y = suppression.frame.maxY
            gapToButtons = layout.alertFieldButtonsSpacing
        }

        y += gapToButtons
        let total = layout.alertWidth
        var x = total - layout.alertButtonInset
        for button in buttons {
            button.sizeToFit()
            x -= button.frame.width
            button.frame.origin = NSPoint(x: x, y: y)
            addSubview(button)
            x -= layout.alertButtonSpacing
        }
        // A row wider than the card wraps nothing: it widens the card instead.
        let overflow = max(0, layout.alertButtonInset - x - layout.alertButtonSpacing)
        if overflow > 0 {
            for button in buttons {
                button.frame.origin.x += overflow
            }
        }
        y += layout.alertButtonHeight + layout.alertButtonInset
        frame = NSRect(x: 0, y: 0, width: total + overflow, height: y)
        needsDisplay = true
    }
}

// MARK: - BrowserAlertButton

/// A button of the alert's row: the blue default, the red destructive one, or the plain one, with the key that
/// presses it drawn after the title.
final class BrowserAlertButton: NSButton {
    // MARK: Internal

    enum Style { case primary, destructive, secondary }

    // MARK: Private

    private enum Hint {
        case returnKey
        case escape

        var width: CGFloat {
            switch self {
            case .returnKey: BrowserChromeLayout.alertReturnHintSize.width
            case .escape: BrowserChromeLayout.alertEscapeHintSize.width
            }
        }
    }

    override class var cellClass: AnyClass? {
        get { BrowserAlertButtonCell.self }
        set {}
    }

    override var wantsUpdateLayer: Bool { true }
    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        let layout = BrowserChromeLayout.self
        let titleWidth = ceil((title as NSString).size(withAttributes: [.font: font ?? .systemFont(ofSize: 13)]).width)
        var width = layout.alertButtonPadding * 2 + titleWidth
        if let hint { width += layout.alertHintSpacing + hint.width }
        return NSSize(width: width, height: layout.alertButtonHeight)
    }

    /// Escape presses it without showing the key (the only button of an alert).
    var answersEscape = false

    private var isHovered = false { didSet { needsDisplay = true } }
    private var isPressed = false { didSet { needsDisplay = true } }

    var style: Style {
        if hasDestructiveAction { return .destructive }
        return keyEquivalent == "\r" ? .primary : .secondary
    }

    private var hint: Hint? {
        switch keyEquivalent {
        case "\r": .returnKey
        case "\u{1b}": answersEscape ? nil : .escape
        default: nil
        }
    }

    convenience init(title: String) {
        self.init(frame: .zero)
        self.title = title
        isBordered = false
        bezelStyle = .regularSquare
        setButtonType(.momentaryPushIn)
        wantsLayer = true
        focusRingType = .none
        font = .systemFont(ofSize: BrowserChromeLayout.alertButtonFontSize)
    }

    override func sizeToFit() {
        frame.size = intrinsicContentSize
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        ))
    }

    override func mouseEntered(with _: NSEvent) {
        isHovered = true
    }

    override func mouseExited(with _: NSEvent) {
        isHovered = false
    }

    override func mouseDown(with event: NSEvent) {
        isPressed = true
        super.mouseDown(with: event)
        isPressed = false
    }

    override func draw(_: NSRect) {}

    override func updateLayer() {
        guard let layer else { return }
        layer.masksToBounds = false
        effectiveAppearance.performAsCurrentDrawingAppearance { self.paint(layer) }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func layout() {
        super.layout()
        needsDisplay = true
    }

    /// A text layer draws later, outside the appearance: its color is resolved now.
    private static func resolved(_ color: NSColor) -> NSColor {
        NSColor(cgColor: color.cgColor) ?? color
    }

    private static func returnGlyph(color: NSColor) -> NSImage? {
        let config = NSImage.SymbolConfiguration(
            pointSize: BrowserChromeLayout.alertReturnGlyphPointSize,
            weight: .semibold,
        )
        .applying(.init(paletteColors: [color]))
        return NSImage(systemSymbolName: "return", accessibilityDescription: nil)?.withSymbolConfiguration(config)
    }

    private func paint(_ layer: CALayer) {
        let layout = BrowserChromeLayout.self
        let colors = BrowserChromeColors.self
        let style = style
        let fill: NSColor
        let text: NSColor
        var border: NSColor?
        var shadow: NSColor?
        switch style {
        case .primary:
            fill = colors.alertPrimaryFill
            text = .white
            border = colors.alertPrimaryRing
            shadow = colors.alertPrimaryShadow
        case .destructive:
            fill = colors.alertDestructiveFill
            text = .white
            shadow = colors.alertDestructiveShadow
        case .secondary:
            fill = colors.alertSecondaryFill
            text = colors.alertSecondaryText
            border = colors.alertSecondaryBorder
            shadow = colors.alertSecondaryShadow
        }
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let state: NSColor? =
            if isPressed {
                .black.withAlphaComponent(style == .secondary ? 0.1 : 0.15)
            } else if isHovered {
                style == .secondary && isDark ? .white.withAlphaComponent(0.1) : .black.withAlphaComponent(0.1)
            } else {
                nil
            }
        let shown = state
            .map { fill.blended(withFraction: $0.alphaComponent, of: $0.withAlphaComponent(1)) ?? fill } ?? fill

        layer.sublayers?.forEach { $0.removeFromSuperlayer() }
        let body = CALayer()
        body.frame = bounds
        body.cornerRadius = layout.alertButtonCornerRadius
        body.cornerCurve = .continuous
        body.backgroundColor = shown.cgColor
        if let shadow, shadow.alphaComponent > 0 {
            let under = CALayer()
            under.frame = bounds.offsetBy(dx: 0, dy: 2)
            under.cornerRadius = layout.alertButtonCornerRadius
            under.cornerCurve = .continuous
            under.backgroundColor = shadow.cgColor
            layer.addSublayer(under)
        }
        layer.addSublayer(body)
        if let border, border.alphaComponent > 0 {
            let ring = CALayer()
            ring.frame = bounds.insetBy(dx: -0.5, dy: -0.5)
            ring.cornerRadius = layout.alertButtonCornerRadius + 0.5
            ring.cornerCurve = .continuous
            ring.borderWidth = 1
            ring.borderColor = border.cgColor
            layer.addSublayer(ring)
        }

        let font = font ?? .systemFont(ofSize: layout.alertButtonFontSize)
        let label = CATextLayer()
        let titleSize = (title as NSString).size(withAttributes: [.font: font])
        label.string = NSAttributedString(
            string: title,
            attributes: [.font: font, .foregroundColor: Self.resolved(text)],
        )
        label.contentsScale = window?.backingScaleFactor ?? 2
        label.frame = NSRect(
            x: layout.alertButtonPadding,
            y: floor((bounds.height - titleSize.height) / 2),
            width: ceil(titleSize.width) + 1,
            height: ceil(titleSize.height),
        )
        layer.addSublayer(label)

        guard let hint else { return }
        let hintX = layout.alertButtonPadding + ceil(titleSize.width) + layout.alertHintSpacing
        switch hint {
        case .escape:
            let size = layout.alertEscapeHintSize
            let chip = CALayer()
            chip.frame = NSRect(
                x: hintX,
                y: floor((bounds.height - size.height) / 2),
                width: size.width,
                height: size.height,
            )
            chip.cornerRadius = layout.alertHintCornerRadius
            chip.cornerCurve = .continuous
            chip.backgroundColor = colors.alertEscapeHintFill.cgColor
            layer.addSublayer(chip)
            let hintFont = NSFont.systemFont(ofSize: layout.alertEscapeHintFontSize, weight: .semibold)
            let keyText = "ESC"
            let keySize = (keyText as NSString).size(withAttributes: [.font: hintFont])
            let key = CATextLayer()
            key.string = NSAttributedString(string: keyText, attributes: [
                .font: hintFont,
                .foregroundColor: Self.resolved(colors.alertEscapeHintText),
            ])
            key.contentsScale = label.contentsScale
            key.frame = NSRect(
                x: chip.frame.minX + floor((size.width - keySize.width) / 2),
                y: chip.frame.minY + floor((size.height - keySize.height) / 2),
                width: ceil(keySize.width) + 1,
                height: ceil(keySize.height),
            )
            layer.addSublayer(key)
        case .returnKey:
            let size = layout.alertReturnHintSize
            let chip = CALayer()
            chip.frame = NSRect(
                x: hintX,
                y: floor((bounds.height - size.height) / 2),
                width: size.width,
                height: size.height,
            )
            chip.cornerRadius = layout.alertHintCornerRadius
            chip.cornerCurve = .continuous
            chip.backgroundColor = colors.alertReturnHintFill.cgColor
            layer.addSublayer(chip)
            let ring = CALayer()
            ring.frame = chip.frame.insetBy(dx: -1, dy: -1)
            ring.cornerRadius = layout.alertHintCornerRadius + 1
            ring.cornerCurve = .continuous
            ring.borderWidth = 2
            ring.borderColor = colors.alertReturnHintRing.cgColor
            layer.addSublayer(ring)
            if let glyph = Self.returnGlyph(color: colors.alertReturnHintGlyph) {
                let image = CALayer()
                let glyphSize = glyph.size
                image.frame = NSRect(
                    x: chip.frame.midX - glyphSize.width / 2,
                    y: chip.frame.midY - glyphSize.height / 2,
                    width: glyphSize.width,
                    height: glyphSize.height,
                ).integral
                image.contents = glyph
                image.contentsGravity = .resizeAspect
                image.contentsScale = label.contentsScale
                layer.addSublayer(image)
            }
        }
    }
}

// MARK: - BrowserAlertButtonCell

/// The button's cell keeps its title, key and accessibility but draws nothing: the button's layers draw it.
private final class BrowserAlertButtonCell: NSButtonCell {
    override func draw(withFrame _: NSRect, in _: NSView) {}
    override func drawInterior(withFrame _: NSRect, in _: NSView) {}
    override func drawBezel(withFrame _: NSRect, in _: NSView) {}
    override func drawTitle(_: NSAttributedString, withFrame _: NSRect, in _: NSView) -> NSRect {
        .zero
    }
}

// MARK: - BrowserAlertTextField

/// The alert's field: a rounded fill with a hairline border, the text inset 8 points.
private final class BrowserAlertTextField: NSTextField {
    // MARK: Internal

    override var wantsUpdateLayer: Bool { true }

    convenience init(string: String) {
        self.init(frame: .zero)
        stringValue = string
        isBordered = false
        isBezeled = false
        drawsBackground = false
        focusRingType = .none
        font = .systemFont(ofSize: BrowserChromeLayout.alertMessageFontSize)
        textColor = BrowserChromeColors.alertTitle
        cell = BrowserAlertTextFieldCell(textCell: string)
        cell?.isEditable = true
        cell?.isSelectable = true
        cell?.isScrollable = true
        cell?.wraps = false
        cell?.usesSingleLineMode = true
        cell?.font = font
        (cell as? NSTextFieldCell)?.drawsBackground = false
        (cell as? NSTextFieldCell)?.isBezeled = false
        (cell as? NSTextFieldCell)?.isBordered = false
        wantsLayer = true
    }

    override func updateLayer() {
        guard let layer else { return }
        let layout = BrowserChromeLayout.self
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer.backgroundColor = BrowserChromeColors.alertFieldFill.cgColor
            layer.borderColor = BrowserChromeColors.alertFieldBorder.cgColor
        }
        layer.borderWidth = 1
        layer.cornerRadius = layout.alertFieldCornerRadius
        layer.cornerCurve = .continuous
    }
}

// MARK: - BrowserAlertTextFieldCell

private final class BrowserAlertTextFieldCell: NSTextFieldCell {
    override func drawingRect(forBounds rect: NSRect) -> NSRect {
        let inset = BrowserChromeLayout.alertFieldTextInset
        let base = super.drawingRect(forBounds: rect.insetBy(dx: inset, dy: 0))
        let height = cellSize(forBounds: rect).height
        return NSRect(x: base.minX, y: rect.midY - height / 2, width: base.width, height: height)
    }

    override func edit(
        withFrame rect: NSRect,
        in controlView: NSView,
        editor textObj: NSText,
        delegate: Any?,
        event: NSEvent?,
    ) {
        super.edit(
            withFrame: drawingRect(forBounds: rect),
            in: controlView,
            editor: textObj,
            delegate: delegate,
            event: event,
        )
    }

    override func select(
        withFrame rect: NSRect,
        in controlView: NSView,
        editor textObj: NSText,
        delegate: Any?,
        start selStart: Int,
        length selLength: Int,
    ) {
        super.select(
            withFrame: drawingRect(forBounds: rect),
            in: controlView,
            editor: textObj,
            delegate: delegate,
            start: selStart,
            length: selLength,
        )
    }
}
