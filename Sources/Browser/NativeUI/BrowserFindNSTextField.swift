// BrowserFindNSTextField.swift

import AppKit

// MARK: - BrowserFindNSTextField

final class BrowserFindNSTextField: NSTextField {
    // MARK: Internal

    static let textFont = NSFont.systemFont(ofSize: 13)

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: 18)
    }

    var focusPermission: () -> Bool = { true }
    var pendingFocus = false
    var pendingSelectAll = false
    var lastFocusRequestID = 0

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)

        isBezeled = false
        isBordered = false
        drawsBackground = false
        focusRingType = .none
        isEditable = true
        isSelectable = true
        font = Self.textFont
        textColor = BrowserChromeColors.findBarText
        cell?.usesSingleLineMode = true
        cell?.wraps = false
        cell?.isScrollable = true
        cell?.lineBreakMode = .byClipping
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func becomeFirstResponder() -> Bool {
        let didBecomeFirstResponder = super.becomeFirstResponder()
        applyEditorAppearance()
        selectAllTextIfNeeded()
        return didBecomeFirstResponder
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()

        if pendingFocus {
            focusWhenPossible()
        }
    }

    /// The field takes the keys only when the bar is shown or asked for again (Command-F): a refresh
    /// while it is open leaves the keys where the person put them, such as a field in the page.
    func sync(text: String, isPresented: Bool, focusRequestID: Int) {
        if stringValue != text {
            stringValue = text
        }

        guard isPresented else {
            pendingFocus = false
            pendingSelectAll = false
            if let window, isEditing(in: window) {
                window.makeFirstResponder(nil)
            }
            return
        }

        if focusRequestID != lastFocusRequestID {
            lastFocusRequestID = focusRequestID
            pendingFocus = true
            pendingSelectAll = true
        }

        if pendingFocus {
            focusWhenPossible()
        }
    }

    private func isEditing(in window: NSWindow) -> Bool {
        window.firstResponder === self || window.firstResponder === currentEditor()
    }

    /// Takes the keys once for the pending request; without a window it waits for one.
    private func focusWhenPossible() {
        guard let window else {
            return
        }

        if isEditing(in: window) {
            pendingFocus = false
            applyEditorAppearance()
            selectAllTextIfNeeded()
            return
        }

        DispatchQueue.main.async { [weak self] in
            guard let self, pendingFocus, let window = self.window else {
                return
            }

            pendingFocus = false
            guard focusPermission() else {
                pendingSelectAll = false
                return
            }

            window.makeFirstResponder(self)
            applyEditorAppearance()
            selectAllTextIfNeeded()
        }
    }

    private func selectAllTextIfNeeded() {
        guard pendingSelectAll else {
            return
        }

        if let editor = currentEditor() as? NSTextView {
            editor.selectAll(nil)
            pendingSelectAll = false
            return
        }

        if window?.firstResponder === self {
            selectText(nil)
            pendingSelectAll = false
        }
    }

    private func applyEditorAppearance() {
        guard let editor = currentEditor() as? NSTextView else {
            return
        }

        editor.insertionPointColor = .controlAccentColor
        editor.textColor = BrowserChromeColors.findBarText
        editor.drawsBackground = false
        editor.font = Self.textFont
        editor.textContainerInset = NSSize(width: 0, height: 1)
    }
}
