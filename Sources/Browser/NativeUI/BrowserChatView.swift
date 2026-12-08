// BrowserChatView.swift

import AppKit
import Combine

// MARK: - BrowserChatView

/// A chat over its tab's page: the conversation in a centered column, and the message field under it. Before the
/// person signs in, it offers Sign in with ChatGPT instead.
final class BrowserChatView: NSView {
    // MARK: Private

    private static let columnWidth: CGFloat = 720

    // MARK: Internal

    override var isFlipped: Bool { true }

    let chatID: String
    /// Asked to open a link from the conversation.
    var onOpenLink: (URL) -> Void = { _ in }

    private weak var store: BrowserChatStore?
    private var session: BrowserChatSession?
    private var accountCancellable: AnyCancellable?
    private var sessionCancellables = Set<AnyCancellable>()
    private let background = BrowserNativeSurface()
    private let scrollView = NSScrollView()
    private let transcriptView = BrowserChatTranscriptView()
    private let composer = BrowserChatComposer()
    private let signInPanel = BrowserChatSignInPanel()
    private let emptyLabel = BrowserNativeControls.label(
        BrowserStrings.chatEmpty,
        size: 22,
        weight: .semibold,
        color: BrowserChromeColors.primaryText,
    )

    private var isScrolledToBottom: Bool {
        let visible = scrollView.contentView.bounds
        return visible.maxY >= transcriptView.frame.height - 40
    }

    init(chatID: String, store: BrowserChatStore) {
        self.chatID = chatID
        self.store = store
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.chat")
        buildViews()
        self.accountCancellable = store.$account
            .combineLatest(store.$signInError)
            .receive(on: RunLoop.main)
            .sink { [weak self] _, _ in self?.refreshAccount() }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        background.frame = bounds
        signInPanel.frame = bounds
        let column = min(max(bounds.width - 48, 0), Self.columnWidth)
        let x = (bounds.width - column) / 2
        let composerHeight = composer.height(forWidth: column)
        composer.frame = NSRect(x: x, y: bounds.height - composerHeight - 18, width: column, height: composerHeight)
        scrollView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: max(composer.frame.minY - 8, 0))
        emptyLabel.frame = NSRect(x: x, y: max(scrollView.frame.midY - 20, 0), width: column, height: 30)
        transcriptView.layoutRows(width: scrollView.contentSize.width, column: column)
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard window != nil else { return }
        store?.refreshAccount()
        refreshAccount()
    }

    /// Puts the keyboard in the message field.
    @discardableResult func focus() -> Bool {
        guard let window, store?.isSignedIn == true else { return false }
        return window.makeFirstResponder(composer.textView)
    }

    func focusIfOutside() {
        if let responder = window?.firstResponder as? NSView, responder.isDescendant(of: self) {
            return
        }
        focus()
    }

    private func buildViews() {
        background.fillColor = BrowserChromeColors.contentBackground
        addSubview(background)
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.documentView = transcriptView
        transcriptView.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
        transcriptView.onAnswer = { [weak self] question, option in self?.session?.answer(question, with: option) }
        addSubview(scrollView)
        emptyLabel.alignment = .center
        addSubview(emptyLabel)
        composer.onSend = { [weak self] text in self?.send(text) }
        composer.onStop = { [weak self] in self?.session?.stop() }
        composer.onSelectModel = { [weak self] choice in self?.session?.select(choice) }
        composer.onHeightChange = { [weak self] in self?.needsLayout = true }
        addSubview(composer)
        signInPanel.onSignIn = { [weak self] in self?.store?.signIn() }
        signInPanel.onCancel = { [weak self] in self?.store?.cancelSignIn() }
        addSubview(signInPanel)
    }

    private func refreshAccount() {
        guard let store else { return }
        let signedIn = store.isSignedIn
        signInPanel.isHidden = signedIn
        signInPanel.update(signingIn: store.account == .signingIn, error: store.signInError)
        for view in [scrollView, composer, emptyLabel] as [NSView] {
            view.isHidden = !signedIn
        }
        if signedIn {
            attachSession()
        } else {
            sessionCancellables.removeAll()
            session = nil
        }
        needsLayout = true
    }

    private func attachSession() {
        guard session == nil, let store else { return }
        let session = store.session(id: chatID)
        self.session = session
        session.$transcript
            .receive(on: RunLoop.main)
            .sink { [weak self] transcript in self?.show(transcript) }
            .store(in: &sessionCancellables)
        session.$state
            .combineLatest(session.$model, session.$models)
            .receive(on: RunLoop.main)
            .sink { [weak self] state, model, models in
                self?.composer.update(state: state, model: model, models: models)
            }
            .store(in: &sessionCancellables)
        Task { await session.start() }
    }

    private func show(_ transcript: BrowserChatTranscript) {
        let wasAtBottom = isScrolledToBottom
        transcriptView.items = transcript.items
        composer.isRunning = transcript.isRunning
        emptyLabel.isHidden = !transcript.items.isEmpty || store?.isSignedIn != true
        needsLayout = true
        layoutSubtreeIfNeeded()
        if wasAtBottom {
            scrollToBottom()
        }
    }

    private func scrollToBottom() {
        let y = max(transcriptView.frame.height - scrollView.contentView.bounds.height, 0)
        scrollView.contentView.scroll(to: NSPoint(x: 0, y: y))
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }

    private func send(_ text: String) {
        guard let session else { return }
        Task { await session.send(text) }
        scrollToBottom()
    }
}

// MARK: - BrowserChatTranscriptView

/// The conversation's rows, one per item, in a column; a row is rebuilt only when its item changed.
final class BrowserChatTranscriptView: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onOpenLink: (URL) -> Void = { _ in }
    var onAnswer: (BrowserChatTranscript.Question, String) -> Void = { _, _ in }

    var items = [BrowserChatTranscript.Item]() {
        didSet { refreshRows() }
    }

    // MARK: Private

    private var rows = [BrowserChatRowView]()

    func layoutRows(width: CGFloat, column: CGFloat) {
        let x = (width - column) / 2
        var y: CGFloat = 24
        for row in rows {
            let height = row.height(forWidth: column)
            row.frame = NSRect(x: x, y: y, width: column, height: height)
            y += height + row.spacingAfter
        }
        let height = max(y + 16, superview?.bounds.height ?? 0)
        if frame.size != NSSize(width: width, height: height) {
            setFrameSize(NSSize(width: width, height: height))
        }
    }

    private func refreshRows() {
        var reusable = Dictionary(rows.map { ($0.item.id, $0) }, uniquingKeysWith: { first, _ in first })
        var next = [BrowserChatRowView]()
        for item in items {
            if let row = reusable.removeValue(forKey: item.id) {
                if row.item != item {
                    row.item = item
                }
                next.append(row)
            } else {
                let row = BrowserChatRowView(item: item)
                row.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
                row.onAnswer = { [weak self] question, option in self?.onAnswer(question, option) }
                addSubview(row)
                next.append(row)
            }
        }
        for row in reusable.values {
            row.removeFromSuperview()
        }
        rows = next
        superview?.superview?.needsLayout = true
    }
}

// MARK: - BrowserChatRowView

/// One item of the conversation.
final class BrowserChatRowView: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onOpenLink: (URL) -> Void = { _ in }
    var onAnswer: (BrowserChatTranscript.Question, String) -> Void = { _, _ in }

    var item: BrowserChatTranscript.Item {
        didSet { refresh() }
    }

    // MARK: Private

    private let bubble = BrowserNativeSurface()
    private let text = NSTextView(usingTextLayoutManager: false)
    private let icon = NSImageView()
    private let buttons = NSStackView()
    private let linkDelegate = BrowserChatLinkDelegate()

    var spacingAfter: CGFloat {
        switch item {
        case .tool: 4
        default: 16
        }
    }

    init(item: BrowserChatTranscript.Item) {
        self.item = item
        super.init(frame: .zero)
        bubble.cornerRadius = 14
        bubble.fillColor = BrowserChromeColors.buttonBackground
        addSubview(bubble)
        text.isEditable = false
        text.isSelectable = true
        text.drawsBackground = false
        text.textContainerInset = .zero
        text.textContainer?.lineFragmentPadding = 0
        text.delegate = linkDelegate
        linkDelegate.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
        addSubview(text)
        icon.imageScaling = .scaleProportionallyDown
        addSubview(icon)
        addSubview(buttons)
        buttons.orientation = .horizontal
        buttons.spacing = 8
        refresh()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let width = bounds.width
        let textWidth = textFrameWidth(forWidth: width)
        let textHeight = measuredHeight(width: textWidth)
        switch item {
        case .user:
            let used = min(usedWidth(width: textWidth), textWidth)
            let bubbleWidth = used + 28
            bubble.frame = NSRect(x: width - bubbleWidth, y: 0, width: bubbleWidth, height: textHeight + 20)
            text.frame = NSRect(x: width - bubbleWidth + 14, y: 10, width: used, height: textHeight)
        case .notice, .tool:
            icon.frame = NSRect(x: 0, y: 1, width: 14, height: 14)
            text.frame = NSRect(x: 22, y: 0, width: textWidth, height: textHeight)
        case .question:
            bubble.frame = bounds
            text.frame = NSRect(x: 14, y: 12, width: textWidth, height: textHeight)
            buttons.frame = NSRect(x: 14, y: textHeight + 20, width: width - 28, height: 26)
        case .assistant:
            text.frame = NSRect(x: 0, y: 0, width: textWidth, height: textHeight)
        }
    }

    private static func attributes(
        size: CGFloat,
        weight: NSFont.Weight = .regular,
        color: NSColor = BrowserChromeColors.primaryText,
    ) -> [NSAttributedString.Key: Any] {
        [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color]
    }

    func height(forWidth width: CGFloat) -> CGFloat {
        let textWidth = textFrameWidth(forWidth: width)
        let textHeight = measuredHeight(width: textWidth)
        switch item {
        case .user:
            return textHeight + 20
        case .notice, .tool:
            return max(textHeight, 18)
        case .question:
            return textHeight + 28 + 30
        case .assistant:
            return textHeight
        }
    }

    private func textFrameWidth(forWidth width: CGFloat) -> CGFloat {
        switch item {
        case .user: max(width * 0.8 - 28, 40)
        case .notice, .tool: max(width - 22, 40)
        case .question: max(width - 28, 40)
        case .assistant: width
        }
    }

    private func measuredHeight(width: CGFloat) -> CGFloat {
        guard let container = text.textContainer, let manager = text.layoutManager else { return 0 }
        container.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        return ceil(manager.usedRect(for: container).height)
    }

    private func usedWidth(width: CGFloat) -> CGFloat {
        guard let container = text.textContainer, let manager = text.layoutManager else { return width }
        container.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        return ceil(manager.usedRect(for: container).width) + 1
    }

    private func refresh() {
        bubble.isHidden = true
        icon.isHidden = true
        buttons.isHidden = true
        text.toolTip = nil
        switch item {
        case .user(_, let message):
            bubble.isHidden = false
            bubble.fillColor = BrowserChromeColors.buttonBackground
            setText(NSAttributedString(string: message, attributes: Self.attributes(size: 15)))
            setAccessibilityLabel(message)
        case .assistant(_, let message, let thinking):
            let shown = message.isEmpty && !thinking.isEmpty ? BrowserStrings.chatThinking : message
            setText(message.isEmpty
                ? NSAttributedString(
                    string: shown.isEmpty ? "…" : shown,
                    attributes: Self.attributes(size: 15, color: BrowserChromeColors.secondaryText),
                )
                : BrowserNoteMarkdown.attributedString(fromMarkdown: message))
        case .tool(let tool):
            icon.isHidden = false
            let (symbol, color): (String, NSColor) =
                switch tool.state {
                case .running: ("circle.dotted", BrowserChromeColors.secondaryText)
                case .done: ("checkmark.circle", BrowserChromeColors.secondaryText)
                case .failed: ("exclamationmark.circle", .systemRed)
                }
            icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            icon.contentTintColor = color
            setText(NSAttributedString(
                string: tool.title,
                attributes: Self.attributes(size: 13, color: BrowserChromeColors.secondaryText),
            ))
            if !tool.output.isEmpty {
                text.toolTip = String(tool.output.prefix(2000))
            }
        case .notice(_, let message, let isError):
            icon.isHidden = false
            icon.image = NSImage(
                systemSymbolName: isError ? "exclamationmark.triangle" : "info.circle",
                accessibilityDescription: nil,
            )
            icon.contentTintColor = isError ? .systemRed : BrowserChromeColors.secondaryText
            setText(NSAttributedString(
                string: message,
                attributes: Self.attributes(size: 13, color: isError ? .systemRed : BrowserChromeColors.secondaryText),
            ))
        case .question(let question):
            bubble.isHidden = false
            bubble.fillColor = BrowserChromeColors.splitChip
            bubble.strokeColor = BrowserChromeColors.buttonBorder
            buttons.isHidden = false
            let content = NSMutableAttributedString(
                string: question.title,
                attributes: Self.attributes(size: 14, weight: .semibold),
            )
            if !question.detail.isEmpty {
                content.append(NSAttributedString(string: "\n" + question.detail, attributes: [
                    .font: NSFont.monospacedSystemFont(ofSize: 12, weight: .regular),
                    .foregroundColor: BrowserChromeColors.primaryText,
                ]))
            }
            setText(content)
            let views: [NSView] =
                if let answer = question.answer {
                    [BrowserNativeControls.label(
                        answer.isEmpty ? BrowserStrings.chatQuestionExpired : answer,
                        size: 13,
                        color: BrowserChromeColors.secondaryText,
                    )]
                } else {
                    question.options.map { option in
                        BrowserActionButton(option) { [weak self] in self?.onAnswer(question, option) }
                    }
                }
            for view in buttons.arrangedSubviews {
                buttons.removeArrangedSubview(view)
                view.removeFromSuperview()
            }
            for view in views {
                buttons.addArrangedSubview(view)
            }
        }
        needsLayout = true
    }

    private func setText(_ string: NSAttributedString) {
        text.textStorage?.setAttributedString(string)
    }
}

// MARK: - BrowserChatLinkDelegate

/// Opens a link from the conversation in a tab instead of the text view's default.
final class BrowserChatLinkDelegate: NSObject, NSTextViewDelegate {
    var onOpenLink: (URL) -> Void = { _ in }

    func textView(_: NSTextView, clickedOnLink link: Any, at _: Int) -> Bool {
        let url = (link as? URL) ?? (link as? String).flatMap(URL.init(string:))
        guard let url else { return false }
        onOpenLink(url)
        return true
    }
}

// MARK: - BrowserChatComposer

/// The message field under the conversation, with the model it answers with and Send or Stop.
final class BrowserChatComposer: BrowserNativeSurface, NSTextViewDelegate {
    // MARK: Internal

    let textView = BrowserChatTextView(usingTextLayoutManager: false)
    var onSend: (String) -> Void = { _ in }
    var onStop: () -> Void = {}
    var onSelectModel: (BrowserChatModelChoice) -> Void = { _ in }
    var onHeightChange: () -> Void = {}

    var isRunning = false {
        didSet {
            guard isRunning != oldValue else { return }
            sendButton.configureSymbol(
                isRunning ? "stop.circle.fill" : "arrow.up.circle.fill",
                title: isRunning ? BrowserStrings.chatStop : BrowserStrings.chatSend,
            )
        }
    }

    // MARK: Private

    private let placeholder = BrowserNativeControls.label(BrowserStrings.chatPlaceholder, size: 15)
    private let modelButton = NSPopUpButton(frame: .zero, pullsDown: false)
    private let undo = UndoManager()
    private var models = [BrowserChatModelChoice]()
    private var lastHeight: CGFloat = 0
    private lazy var sendButton = BrowserNativeChromeButton(
        symbol: "arrow.up.circle.fill",
        title: BrowserStrings.chatSend,
    ) { [weak self] in
        guard let self else { return }
        if isRunning, textView.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            onStop()
        } else {
            send()
        }
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        fillColor = BrowserChromeColors.contentBackground
        strokeColor = BrowserChromeColors.buttonBorder
        cornerRadius = 16
        textView.isRichText = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.font = .systemFont(ofSize: 15)
        textView.textColor = BrowserChromeColors.primaryText
        textView.textContainerInset = .zero
        textView.textContainer?.lineFragmentPadding = 0
        textView.delegate = self
        textView.setAccessibilityLabel(BrowserStrings.chatPlaceholder)
        textView.setAccessibilityIdentifier("browser.chat.message")
        addSubview(textView)
        placeholder.textColor = BrowserChromeColors.secondaryText
        addSubview(placeholder)
        modelButton.bezelStyle = .inline
        modelButton.isBordered = false
        modelButton.controlSize = .small
        modelButton.font = .systemFont(ofSize: 12)
        modelButton.target = self
        modelButton.action = #selector(modelChanged)
        modelButton.setAccessibilityIdentifier("browser.chat.model")
        addSubview(modelButton)
        addSubview(sendButton)
        sendButton.setAccessibilityIdentifier("browser.chat.send")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let height = textHeight(forWidth: bounds.width - 32)
        textView.frame = NSRect(x: 16, y: 12, width: bounds.width - 32, height: height)
        placeholder.frame = NSRect(x: 16, y: 12, width: bounds.width - 32, height: 20)
        placeholder.isHidden = !textView.string.isEmpty
        modelButton.sizeToFit()
        modelButton.frame = NSRect(
            x: 10,
            y: bounds.height - 32,
            width: min(modelButton.frame.width, bounds.width / 2),
            height: 24,
        )
        sendButton.frame = NSRect(x: bounds.width - 38, y: bounds.height - 36, width: 28, height: 28)
    }

    func height(forWidth width: CGFloat) -> CGFloat {
        textHeight(forWidth: width - 32) + 24 + 28
    }

    func update(state: BrowserChatSession.State, model: BrowserChatModelChoice?, models: [BrowserChatModelChoice]) {
        self.models = models
        modelButton.removeAllItems()
        for choice in models {
            modelButton.addItem(withTitle: choice.name)
        }
        if let model, let index = models.firstIndex(of: model) {
            modelButton.selectItem(at: index)
        }
        modelButton.isHidden = models.isEmpty
        placeholder.stringValue =
            switch state {
            case .failed(let message):
                message
            case .starting:
                BrowserStrings.chatStarting
            default:
                BrowserStrings.chatPlaceholder
            }
        needsLayout = true
    }

    func textView(_: NSTextView, doCommandBy selector: Selector) -> Bool {
        // Return sends; Shift-Return and Option-Return start a new line.
        guard selector == #selector(NSResponder.insertNewline(_:)) else { return false }
        let flags = NSApp.currentEvent?.modifierFlags ?? []
        if flags.contains(.shift) || flags.contains(.option) {
            textView.insertNewlineIgnoringFieldEditor(nil)
            return true
        }
        send()
        return true
    }

    /// The field's own history: the window's undo manager also holds the page's, whose open groups make typing
    /// here throw.
    func undoManager(for _: NSTextView) -> UndoManager? {
        undo
    }

    func textDidChange(_: Notification) {
        placeholder.isHidden = !textView.string.isEmpty
        let height = textHeight(forWidth: bounds.width - 32)
        if height != lastHeight {
            lastHeight = height
            onHeightChange()
        }
    }

    private func textHeight(forWidth width: CGFloat) -> CGFloat {
        guard let container = textView.textContainer, let manager = textView.layoutManager else { return 20 }
        container.containerSize = NSSize(width: max(width, 40), height: .greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        // One line at least, and at most eight before the field scrolls.
        return min(max(ceil(manager.usedRect(for: container).height), 20), 8 * 20)
    }

    private func send() {
        let text = textView.string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        textView.string = ""
        textDidChange(Notification(name: NSText.didChangeNotification))
        onSend(text)
    }

    @objc private func modelChanged() {
        let index = modelButton.indexOfSelectedItem
        guard models.indices.contains(index) else { return }
        onSelectModel(models[index])
    }
}

// MARK: - BrowserChatTextView

/// The message field: plain text, pasted as plain text.
final class BrowserChatTextView: NSTextView {
    override func paste(_ sender: Any?) {
        pasteAsPlainText(sender)
    }
}

// MARK: - BrowserChatSignInPanel

/// In place of the conversation while the app has no ChatGPT sign-in.
final class BrowserChatSignInPanel: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onSignIn: () -> Void = {}
    var onCancel: () -> Void = {}

    // MARK: Private

    private let icon = NSImageView()
    private let title = BrowserNativeControls.label(
        BrowserStrings.chatSignInTitle,
        size: 20,
        weight: .semibold,
        color: BrowserChromeColors.primaryText,
        wraps: true,
    )
    private let message = BrowserNativeControls.label(
        BrowserStrings.chatSignInMessage,
        size: 13,
        color: BrowserChromeColors.secondaryText,
        wraps: true,
    )
    private let status = BrowserNativeControls.label(
        "",
        size: 12,
        color: BrowserChromeColors.secondaryText,
        wraps: true,
    )
    private lazy var signInButton = BrowserActionButton(BrowserStrings.chatSignInButton) { [weak self] in
        self?.onSignIn()
    }

    private lazy var cancelButton = BrowserActionButton(BrowserStrings.chatSignInCancel) { [weak self] in
        self?.onCancel()
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        for label in [title, message, status] {
            label.alignment = .center
            label.maximumNumberOfLines = 0
            addSubview(label)
        }
        icon.image = NSImage(systemSymbolName: BrowserChatURL.symbolName, accessibilityDescription: nil)
        icon.symbolConfiguration = .init(pointSize: 34, weight: .regular)
        icon.contentTintColor = BrowserChromeColors.secondaryText
        addSubview(icon)
        signInButton.bezelColor = .controlAccentColor
        signInButton.keyEquivalent = "\r"
        signInButton.setAccessibilityIdentifier("browser.chat.sign-in")
        addSubview(signInButton)
        addSubview(cancelButton)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.chat.sign-in-panel")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let width = min(max(bounds.width - 48, 0), 420)
        let x = (bounds.width - width) / 2
        var y = max(bounds.midY - 130, 24)
        icon.frame = NSRect(x: (bounds.width - 44) / 2, y: y, width: 44, height: 44)
        y += 60
        title.frame = NSRect(x: x, y: y, width: width, height: 26)
        y += 34
        let messageHeight = message.sizeThatFits(NSSize(width: width, height: .greatestFiniteMagnitude)).height
        message.frame = NSRect(x: x, y: y, width: width, height: messageHeight)
        y += messageHeight + 20
        signInButton.sizeToFit()
        let buttonWidth = signInButton.frame.width + 24
        if cancelButton.isHidden {
            signInButton.frame = NSRect(x: (bounds.width - buttonWidth) / 2, y: y, width: buttonWidth, height: 30)
        } else {
            cancelButton.sizeToFit()
            let total = buttonWidth + 8 + cancelButton.frame.width + 16
            let left = (bounds.width - total) / 2
            signInButton.frame = NSRect(x: left, y: y, width: buttonWidth, height: 30)
            cancelButton.frame = NSRect(
                x: left + buttonWidth + 8,
                y: y,
                width: cancelButton.frame.width + 16,
                height: 30,
            )
        }
        y += 44
        let statusHeight = status.sizeThatFits(NSSize(width: width, height: .greatestFiniteMagnitude)).height
        status.frame = NSRect(x: x, y: y, width: width, height: statusHeight)
    }

    func update(signingIn: Bool, error: String?) {
        signInButton.isEnabled = !signingIn
        cancelButton.isHidden = !signingIn
        if signingIn {
            status.stringValue = BrowserStrings.chatSigningIn
            status.textColor = BrowserChromeColors.secondaryText
        } else {
            status.stringValue = error ?? ""
            status.textColor = .systemRed
        }
        needsLayout = true
    }
}
