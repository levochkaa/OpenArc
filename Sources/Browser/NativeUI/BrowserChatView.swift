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

    private(set) var session: BrowserChatSession?

    private weak var store: BrowserChatStore?
    private var accountCancellable: AnyCancellable?
    private var sessionCancellables = Set<AnyCancellable>()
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

    /// Every model the chat's plan offers, once its agent started.
    var availableModels: [BrowserChatModelChoice] {
        session?.models ?? []
    }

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
            .combineLatest(store.$signInError, store.installer.$state)
            .receive(on: RunLoop.main)
            .sink { [weak self] _, _, _ in self?.refreshAccount() }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        signInPanel.frame = bounds
        let column = min(max(bounds.width - 32, 0), Self.columnWidth)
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
        guard let window, store?.isSignedIn == true, store?.installer.isInstalled == true else { return false }
        return window.makeFirstResponder(composer.textView)
    }

    func focusIfOutside() {
        if let responder = window?.firstResponder as? NSView, responder.isDescendant(of: self) {
            return
        }
        focus()
    }

    private func buildViews() {
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.documentView = transcriptView
        transcriptView.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
        transcriptView.onAnswer = { [weak self] question, option in self?.session?.answer(question, with: option) }
        transcriptView.onOpenHTML = { [weak self] html, title in self?.openInTab(html: html, title: title) }
        transcriptView.onRowHeightChange = { [weak self] in self?.rowHeightChanged() }
        addSubview(scrollView)
        emptyLabel.alignment = .center
        addSubview(emptyLabel)
        composer.onSend = { [weak self] text in self?.send(text) }
        composer.onStop = { [weak self] in self?.session?.stop() }
        composer.onSelectModel = { [weak self] choice in self?.session?.select(choice) }
        composer.onSelectThinkingLevel = { [weak self] level in self?.session?.select(thinkingLevel: level) }
        composer.onToggleFast = { [weak self] in
            guard let store = self?.store else { return }
            store.isFastMode.toggle()
        }
        composer.onHeightChange = { [weak self] in self?.needsLayout = true }
        composer.dictationConfiguration = { [weak self] in
            self?.store?.dictationConfiguration() ?? BrowserDictationConfiguration()
        }
        addSubview(composer)
        signInPanel.onSignIn = { [weak self] in self?.store?.signIn() }
        signInPanel.onCancel = { [weak self] in self?.store?.cancelSignIn() }
        signInPanel.onInstall = { [weak self] in self?.store?.installer.install() }
        signInPanel.onCancelInstall = { [weak self] in self?.store?.installer.cancel() }
        addSubview(signInPanel)
    }

    private func refreshAccount() {
        guard let store else { return }
        let signedIn = store.isSignedIn && store.installer.isInstalled
        signInPanel.isHidden = signedIn
        signInPanel.update(
            install: store.installer.state,
            signingIn: store.account == .signingIn,
            error: store.signInError,
        )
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
            .combineLatest(session.$model, session.$models, store.$shownModels)
            .combineLatest(session.$thinkingLevel, session.$thinkingLevels, store.$isFastMode)
            .receive(on: RunLoop.main)
            .sink { [weak self] first, level, levels, isFast in
                self?.composer.update(
                    state: first.0,
                    model: first.1,
                    models: BrowserChatModelList.menu(models: first.2, shown: first.3, current: first.1),
                    thinkingLevel: level,
                    thinkingLevels: levels,
                    isFast: isFast,
                )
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

    /// A page grew as it loaded: the conversation stays at its end if it was there.
    private func rowHeightChanged() {
        let wasAtBottom = isScrolledToBottom
        needsLayout = true
        layoutSubtreeIfNeeded()
        if wasAtBottom {
            scrollToBottom()
        }
    }

    /// A page the assistant showed, as a file in the chat's folder, in a tab: there it has the whole browser.
    private func openInTab(html: String, title: String) {
        guard let files = store?.files else { return }
        files.makeDirectories()
        let url = files.workDirectory.appendingPathComponent(BrowserChatHTMLDocument.fileName(title: title))
        guard (try? Data(html.utf8).write(to: url, options: .atomic)) != nil else { return }
        onOpenLink(url)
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
    var onOpenHTML: (String, String) -> Void = { _, _ in }
    /// A row's height changed by itself, as a page does once it loads.
    var onRowHeightChange: () -> Void = {}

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
                row.onOpenHTML = { [weak self] html, title in self?.onOpenHTML(html, title) }
                row.onHeightChange = { [weak self] in self?.onRowHeightChange() }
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
    var onOpenHTML: (String, String) -> Void = { _, _ in }
    var onHeightChange: () -> Void = {}

    var item: BrowserChatTranscript.Item {
        didSet { refresh() }
    }

    /// The page `show_html` showed, in place of the tool's row.
    private var htmlView: BrowserChatHTMLView?

    // MARK: Private

    private let bubble = BrowserNativeSurface()
    private let text = NSTextView(usingTextLayoutManager: false)
    private let icon = NSImageView()
    private let buttons = NSStackView()
    private let linkDelegate = BrowserChatLinkDelegate()

    var spacingAfter: CGFloat {
        switch item {
        case .tool: html == nil ? 4 : 16
        default: 16
        }
    }

    private var html: (document: String, title: String)? {
        guard case .tool(let tool) = item, let document = tool.html, tool.state != .failed else { return nil }
        return (document, tool.htmlTitle)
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
        if let htmlView, html != nil {
            htmlView.frame = bounds
            return
        }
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
        if let htmlView, html != nil {
            return htmlView.height
        }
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
        text.isHidden = false
        htmlView?.isHidden = true
        if let html {
            text.isHidden = true
            let view = htmlView ?? {
                let view = BrowserChatHTMLView()
                view.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
                view.onOpenInTab = { [weak self] document, title in self?.onOpenHTML(document, title) }
                view.onHeightChange = { [weak self] in self?.onHeightChange() }
                addSubview(view)
                htmlView = view
                return view
            }()
            view.isHidden = false
            view.show(html: html.document, title: html.title)
            needsLayout = true
            return
        }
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

/// The message field under the conversation, with the model it answers with, dictation, and Send or Stop. While
/// the person dictates, a bar with Cancel, the time, the voice's levels and Done takes the field's place.
final class BrowserChatComposer: BrowserNativeSurface, NSTextViewDelegate {
    // MARK: Internal

    let textView = BrowserChatTextView(usingTextLayoutManager: false)
    var onSend: (String) -> Void = { _ in }
    var onStop: () -> Void = {}
    var onSelectModel: (BrowserChatModelChoice) -> Void = { _ in }
    var onSelectThinkingLevel: (String) -> Void = { _ in }
    var onToggleFast: () -> Void = {}
    var onHeightChange: () -> Void = {}
    /// Dictation's settings, read when a recording ends.
    var dictationConfiguration: () -> BrowserDictationConfiguration = { BrowserDictationConfiguration() }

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
    private let modelButton = BrowserChatMenuButton()
    private let effortButton = BrowserChatMenuButton()
    private lazy var fastButton = BrowserChatToggleButton(
        symbol: "bolt",
        onSymbol: "bolt.fill",
        title: BrowserStrings.chatFast,
    ) { [weak self] in self?.onToggleFast() }

    private let undo = UndoManager()
    private var lastHeight: CGFloat = 0
    private let dictationBar = BrowserChatDictationBar()
    private var dictation = BrowserChatDictationBar.Mode.idle {
        didSet { refreshDictation(from: oldValue) }
    }

    private var recorder: BrowserDictationRecorder?
    private var transcription: Task<Void, Never>?
    private lazy var micButton = BrowserNativeChromeButton(
        symbol: "mic",
        title: BrowserStrings.chatDictate,
    ) { [weak self] in self?.toggleDictation() }

    private lazy var sendButton = BrowserNativeChromeButton(
        symbol: "arrow.up.circle.fill",
        title: BrowserStrings.chatSend,
    ) { [weak self] in
        guard let self else { return }
        switch dictation {
        case .recording:
            finishDictation(send: true)
            return
        case .transcribing:
            return
        case .failed:
            dictation = .idle
        case .idle:
            break
        }
        if isRunning, textView.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            onStop()
        } else {
            send()
        }
    }

    private var isDictating: Bool {
        dictation != .idle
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
        modelButton.setAccessibilityIdentifier("browser.chat.model")
        effortButton.setAccessibilityIdentifier("browser.chat.effort")
        fastButton.setAccessibilityIdentifier("browser.chat.fast")
        fastButton.toolTip = BrowserStrings.chatFastHelp
        for view in [modelButton, effortButton, fastButton, micButton, sendButton] as [NSView] {
            addSubview(view)
        }
        sendButton.setAccessibilityIdentifier("browser.chat.send")
        micButton.setAccessibilityIdentifier("browser.chat.dictate")
        micButton.tooltipShortcut = BrowserChatTextView.dictationShortcut
        textView.onToggleDictation = { [weak self] in self?.toggleDictation() }
        dictationBar.onCancel = { [weak self] in self?.cancelDictation() }
        dictationBar.onDone = { [weak self] in self?.finishDictation(send: false) }
        dictationBar.isHidden = true
        addSubview(dictationBar)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let height = textHeight(forWidth: bounds.width - 32)
        textView.frame = NSRect(x: 16, y: 12, width: bounds.width - 32, height: height)
        placeholder.frame = NSRect(x: 16, y: 12, width: bounds.width - 32, height: 20)
        placeholder.isHidden = !textView.string.isEmpty || isDictating
        if isDictating {
            // One row: the bar, then Send, which ends the dictation and sends it.
            sendButton.frame = NSRect(x: bounds.width - 38, y: (bounds.height - 28) / 2, width: 28, height: 28)
            dictationBar.frame = NSRect(
                x: 8,
                y: (bounds.height - 28) / 2,
                width: sendButton.frame.minX - 12,
                height: 28,
            )
            return
        }
        sendButton.frame = NSRect(x: bounds.width - 38, y: bounds.height - 36, width: 28, height: 28)
        micButton.frame = sendButton.frame.offsetBy(dx: -30, dy: 0)
        // Model, effort and Fast in a row, each as wide as its title; the model's name gives way first.
        var x: CGFloat = 6
        let y = sendButton.frame.minY
        let limit = micButton.frame.minX - 4
        for button in [modelButton, effortButton, fastButton] where !button.isHidden {
            let fitting = button.fittingWidth
            let width = button === modelButton
                ? min(fitting, max(
                    limit - x - (effortButton.isHidden ? 0 : effortButton.fittingWidth)
                        - (fastButton.isHidden ? 0 : fastButton.fittingWidth),
                    40,
                ))
                : fitting
            button.frame = NSRect(x: x, y: y, width: width, height: sendButton.frame.height)
            x += width
        }
    }

    /// While dictating, only the bar and Send take clicks; the field and its buttons are out of sight.
    override func hitTest(_ point: NSPoint) -> NSView? {
        let view = super.hitTest(point)
        guard isDictating else {
            // The placeholder lies over the empty field: a click on it goes to the field.
            return view === placeholder ? textView : view
        }
        guard let view else { return nil }
        return view.isDescendant(of: dictationBar) || view.isDescendant(of: sendButton) ? view : nil
    }

    /// A click in the field's margins puts the keyboard in it too.
    override func mouseDown(with event: NSEvent) {
        guard !isDictating else { return super.mouseDown(with: event) }
        window?.makeFirstResponder(textView)
    }

    override func viewDidHide() {
        super.viewDidHide()
        cancelDictation()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            cancelDictation()
        }
    }

    static func effortTitle(_ level: String) -> String {
        switch level {
        case "off": BrowserStrings.chatEffortOff
        case "minimal": BrowserStrings.chatEffortMinimal
        case "low": BrowserStrings.chatEffortLow
        case "medium": BrowserStrings.chatEffortMedium
        case "high": BrowserStrings.chatEffortHigh
        case "xhigh": BrowserStrings.chatEffortExtraHigh
        case "max": BrowserStrings.chatEffortMax
        default: level.capitalized
        }
    }

    func height(forWidth width: CGFloat) -> CGFloat {
        isDictating ? 48 : textHeight(forWidth: width - 32) + 24 + 30
    }

    /// ⌘⇧D and the microphone button: start dictating, or end it and put its text in the field.
    func toggleDictation() {
        switch dictation {
        case .failed, .idle: startDictation()
        case .recording: finishDictation(send: false)
        case .transcribing: break
        }
    }

    func update(
        state: BrowserChatSession.State,
        model: BrowserChatModelChoice?,
        models: [BrowserChatModelChoice],
        thinkingLevel: String?,
        thinkingLevels: [String],
        isFast: Bool,
    ) {
        modelButton.title = model?.name ?? ""
        modelButton.isHidden = models.isEmpty
        modelButton.menuItems = { [weak self] in
            models.map { choice in
                let item = BrowserNativeMenuItem(choice.name) { self?.onSelectModel(choice) }
                item.state = choice == model ? .on : .off
                return item
            }
        }
        // A model that does not reason has only "off".
        let levels = thinkingLevels.filter { $0 != "off" }.isEmpty ? [] : thinkingLevels
        effortButton.isHidden = levels.isEmpty
        effortButton.title = thinkingLevel.map(Self.effortTitle) ?? ""
        effortButton.menuItems = { [weak self] in
            [NSMenuItem.browserSectionHeader(title: BrowserStrings.chatEffort)] + levels.map { level in
                let item = BrowserNativeMenuItem(Self.effortTitle(level)) { self?.onSelectThinkingLevel(level) }
                item.state = level == thinkingLevel ? .on : .off
                return item
            }
        }
        // Fast is the OpenAI priority tier, which the plan's own models take.
        fastButton.isHidden = model?.provider != BrowserChatAgentFiles.openAIProvider
        fastButton.isOn = isFast
        placeholder.stringValue =
            switch state {
            case .failed(let message): message
            case .starting: BrowserStrings.chatStarting
            default: BrowserStrings.chatPlaceholder
            }
        needsLayout = true
    }

    func textView(_: NSTextView, doCommandBy selector: Selector) -> Bool {
        if isDictating {
            // Escape cancels the dictation, Return ends it and sends; the hidden field takes no other keys.
            if selector == #selector(NSResponder.cancelOperation(_:)) {
                cancelDictation()
            } else if selector == #selector(NSResponder.insertNewline(_:)) {
                if case .recording = dictation {
                    finishDictation(send: true)
                } else if case .failed = dictation {
                    dictation = .idle
                }
            }
            return true
        }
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

    func textView(_: NSTextView, shouldChangeTextIn _: NSRange, replacementString _: String?) -> Bool {
        !isDictating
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

    private func startDictation() {
        let recorder = BrowserDictationRecorder()
        recorder.onLevel = { [weak self] level in self?.dictationBar.add(level: level) }
        self.recorder = recorder
        dictation = .recording(Date())
        window?.makeFirstResponder(textView)
        Task { [weak self] in
            do {
                try await recorder.start()
                // Cancelled while the microphone was starting.
                if self?.recorder !== recorder {
                    recorder.cancel()
                }
            } catch {
                guard let self, self.recorder === recorder else { return }
                self.recorder = nil
                dictation = .failed(error.localizedDescription)
            }
        }
    }

    /// Turns the recording into text and puts it in the field at the cursor, then sends the message when asked.
    private func finishDictation(send sends: Bool) {
        guard case .recording = dictation, let recorder else { return }
        self.recorder = nil
        guard let url = recorder.stop() else {
            dictation = .idle
            return
        }
        dictation = .transcribing
        let configuration = dictationConfiguration()
        transcription = Task { [weak self] in
            defer { try? FileManager.default.removeItem(at: url) }
            do {
                let text = try await configuration.transcriber().transcribe(url)
                guard let self, !Task.isCancelled else { return }
                transcription = nil
                guard !text.isEmpty else {
                    dictation = .failed(BrowserStrings.chatDictationNothingHeard)
                    return
                }
                dictation = .idle
                insertDictation(text)
                if sends {
                    send()
                }
            } catch {
                guard let self, !Task.isCancelled else { return }
                transcription = nil
                dictation = .failed(error.localizedDescription)
            }
        }
    }

    private func cancelDictation() {
        recorder?.cancel()
        recorder = nil
        transcription?.cancel()
        transcription = nil
        if dictation != .idle {
            dictation = .idle
        }
    }

    /// At the cursor, a space apart from the text before it.
    private func insertDictation(_ text: String) {
        let range = textView.selectedRange()
        let before = (textView.string as NSString).substring(to: min(
            range.location,
            (textView.string as NSString).length,
        ))
        let separator = before.isEmpty || before.last?.isWhitespace == true ? "" : " "
        textView.insertText(separator + text, replacementRange: range)
        window?.makeFirstResponder(textView)
    }

    private func refreshDictation(from old: BrowserChatDictationBar.Mode) {
        dictationBar.show(dictation)
        let dictating = isDictating
        dictationBar.isHidden = !dictating
        for view in [textView, placeholder, modelButton, effortButton, fastButton, micButton] as [NSView] {
            view.alphaValue = dictating ? 0 : 1
        }
        sendButton.isEnabled = dictation != .transcribing
        if (old != .idle) != dictating {
            onHeightChange()
        }
        needsLayout = true
    }
}

// MARK: - BrowserChatDictationBar

/// The composer's row while the person dictates: Cancel, a red dot, the time, the voice's levels and Done; then
/// "Transcribing…", or why dictation failed.
final class BrowserChatDictationBar: NSView {
    // MARK: Internal

    enum Mode: Equatable {
        case idle
        case recording(Date)
        case transcribing
        case failed(String)
    }

    override var isFlipped: Bool { true }

    var onCancel: () -> Void = {}
    var onDone: () -> Void = {}

    // MARK: Private

    private lazy var cancelButton = BrowserNativeChromeButton(
        symbol: "xmark",
        title: BrowserStrings.chatDictationCancel,
    ) { [weak self] in self?.onCancel() }

    private lazy var doneButton = BrowserNativeChromeButton(
        symbol: "checkmark.circle.fill",
        title: BrowserStrings.chatDictationDone,
    ) { [weak self] in self?.onDone() }

    private let dot = BrowserNativeSurface()
    private let time = BrowserNativeControls.label("0:00", size: 13, color: BrowserChromeColors.secondaryText)
    private let levels = BrowserChatLevelsView()
    private let message = BrowserNativeControls.label("", size: 13, color: BrowserChromeColors.secondaryText)
    private let spinner = NSProgressIndicator()
    private var mode = Mode.idle
    private var timer: Timer?
    private var recordingStart = Date()

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        dot.fillColor = .systemRed
        dot.cornerRadius = 4
        time.font = .monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        message.lineBreakMode = .byTruncatingTail
        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.isDisplayedWhenStopped = false
        for view in [cancelButton, dot, time, levels, message, spinner, doneButton] as [NSView] {
            addSubview(view)
        }
        cancelButton.setAccessibilityIdentifier("browser.chat.dictation.cancel")
        doneButton.setAccessibilityIdentifier("browser.chat.dictation.done")
        time.setAccessibilityIdentifier("browser.chat.dictation.time")
        message.setAccessibilityIdentifier("browser.chat.dictation.message")
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(BrowserStrings.chatDictate)
        setAccessibilityIdentifier("browser.chat.dictation")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let size: CGFloat = 28
        cancelButton.frame = NSRect(x: 0, y: (bounds.height - size) / 2, width: size, height: size)
        doneButton.frame = NSRect(x: bounds.width - size, y: (bounds.height - size) / 2, width: size, height: size)
        dot.frame = NSRect(x: cancelButton.frame.maxX + 6, y: (bounds.height - 8) / 2, width: 8, height: 8)
        time.sizeToFit()
        time.frame = NSRect(
            x: dot.frame.maxX + 8,
            y: (bounds.height - time.frame.height) / 2,
            width: max(time.frame.width, 34),
            height: time.frame.height,
        )
        levels.frame = NSRect(
            x: time.frame.maxX + 8,
            y: 4,
            width: max(doneButton.frame.minX - time.frame.maxX - 16, 0),
            height: bounds.height - 8,
        )
        spinner.frame = NSRect(x: cancelButton.frame.maxX + 6, y: (bounds.height - 16) / 2, width: 16, height: 16)
        let messageX = mode == .transcribing ? spinner.frame.maxX + 8 : cancelButton.frame.maxX + 6
        message.frame = NSRect(
            x: messageX,
            y: (bounds.height - 17) / 2,
            width: max(doneButton.frame.minX - messageX - 8, 0),
            height: 17,
        )
    }

    func show(_ mode: Mode) {
        let wasRecording =
            if case .recording = self.mode {
                true
            } else {
                false
            }
        self.mode = mode
        timer?.invalidate()
        timer = nil
        var recording = false
        switch mode {
        case .idle:
            spinner.stopAnimation(nil)
        case .recording(let start):
            recording = true
            if !wasRecording {
                levels.reset()
            }
            spinner.stopAnimation(nil)
            recordingStart = start
            tick()
            timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.tick() }
            }
        case .transcribing:
            message.stringValue = BrowserStrings.chatDictationTranscribing
            message.textColor = BrowserChromeColors.secondaryText
            spinner.startAnimation(nil)
        case .failed(let reason):
            message.stringValue = reason
            message.textColor = .systemRed
            message.toolTip = reason
            spinner.stopAnimation(nil)
        }
        for view in [dot, time, levels, doneButton] as [NSView] {
            view.isHidden = !recording
        }
        message.isHidden = recording || mode == .idle
        needsLayout = true
    }

    func add(level: Float) {
        guard case .recording = mode else { return }
        levels.add(level)
    }

    private func tick() {
        let seconds = max(Int(Date().timeIntervalSince(recordingStart)), 0)
        time.stringValue = String(format: "%d:%02d", seconds / 60, seconds % 60)
        needsLayout = true
    }
}

// MARK: - BrowserChatLevelsView

/// The voice's loudness over the last seconds, newest on the right, as thin rounded bars.
final class BrowserChatLevelsView: NSView {
    // MARK: Private

    private static let barWidth: CGFloat = 2
    private static let gap: CGFloat = 2

    // MARK: Internal

    override var isFlipped: Bool { true }

    private var values = [Float]()

    override func draw(_: NSRect) {
        let step = Self.barWidth + Self.gap
        let count = Int(bounds.width / step)
        let shown = values.suffix(count)
        BrowserChromeColors.secondaryText.setFill()
        var x = bounds.width - CGFloat(shown.count) * step
        for value in shown {
            let height = max(2, CGFloat(value) * bounds.height)
            let rect = NSRect(x: x, y: (bounds.height - height) / 2, width: Self.barWidth, height: height)
            NSBezierPath(roundedRect: rect, xRadius: 1, yRadius: 1).fill()
            x += step
        }
    }

    func add(_ value: Float) {
        values.append(value)
        if values.count > 400 {
            values.removeFirst(values.count - 400)
        }
        needsDisplay = true
    }

    func reset() {
        values.removeAll()
        needsDisplay = true
    }
}

// MARK: - BrowserChatBarButton

/// A button in the row under the message field, as tall as Send: an optional leading symbol, its title and an
/// optional trailing symbol, centered, with the chrome's hover and press fill behind them.
class BrowserChatBarButton: NSView {
    // MARK: Private

    private static let padding: CGFloat = 8
    private static let spacing: CGFloat = 4

    // MARK: Internal

    override var isFlipped: Bool { true }

    var tint = BrowserChromeColors.secondaryText {
        didSet {
            label.textColor = tint
            leading.contentTintColor = tint
            trailing.contentTintColor = tint
        }
    }

    private let label = BrowserNativeControls.label("", size: 12, weight: .medium)
    private let leading = NSImageView()
    private let trailing = NSImageView()
    private var tracking: NSTrackingArea?
    private var isHovered = false { didSet { if isHovered != oldValue { needsDisplay = true } } }
    private var isPressed = false { didSet { if isPressed != oldValue { needsDisplay = true } } }

    var title: String {
        get { label.stringValue }
        set {
            label.stringValue = newValue
            setAccessibilityLabel(newValue)
            needsLayout = true
        }
    }

    /// The width its content takes with the padding around it.
    var fittingWidth: CGFloat {
        ceil(contentWidth + Self.padding * 2)
    }

    /// The title's width as drawn, with the 2 pt a label keeps on each side.
    private var textWidth: CGFloat {
        let font = label.font ?? .systemFont(ofSize: 12, weight: .medium)
        return ceil((label.stringValue as NSString).size(withAttributes: [.font: font]).width) + 4
    }

    private var contentWidth: CGFloat {
        let images = [leading.image, trailing.image].compactMap(\.self)
        return textWidth + images.reduce(0) { $0 + ceil($1.size.width) }
            + CGFloat(images.count) * Self.spacing
    }

    init(leadingImage: NSImage? = nil, trailingImage: NSImage? = nil) {
        super.init(frame: .zero)
        label.lineBreakMode = .byTruncatingTail
        label.setAccessibilityElement(false)
        leading.image = leadingImage
        trailing.image = trailingImage
        for view in [leading, label, trailing] {
            view.setAccessibilityElement(false)
            addSubview(view)
        }
        // Observers do not run in the type's own initializer.
        label.textColor = tint
        leading.contentTintColor = tint
        trailing.contentTintColor = tint
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        // Everything centered on the row; the title gives way when the button is narrower than its content.
        let available = max(bounds.width - Self.padding * 2, 0)
        var x = Self.padding + max((available - contentWidth) / 2, 0)
        if let image = leading.image {
            leading.frame = NSRect(
                x: x,
                y: (bounds.height - image.size.height) / 2,
                width: image.size.width,
                height: image.size.height,
            )
            x = leading.frame.maxX + Self.spacing
        }
        let trailingWidth = trailing.image.map { $0.size.width + Self.spacing } ?? 0
        let labelHeight = ceil(label.intrinsicContentSize.height)
        label.frame = NSRect(
            x: x,
            y: (bounds.height - labelHeight) / 2,
            width: max(min(textWidth, bounds.width - Self.padding - trailingWidth - x), 0),
            height: labelHeight,
        )
        if let image = trailing.image {
            trailing.frame = NSRect(
                x: label.frame.maxX + Self.spacing,
                y: (bounds.height - image.size.height) / 2 + 0.5,
                width: image.size.width,
                height: image.size.height,
            )
        }
    }

    override func draw(_: NSRect) {
        guard isHovered || isPressed else { return }
        (isPressed ? BrowserChromeColors.sidebarChromePressed : BrowserChromeColors.sidebarChromeHover).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 7, yRadius: 7).fill()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking {
            removeTrackingArea(tracking)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        tracking = area
    }

    override func mouseEntered(with _: NSEvent) {
        isHovered = true
    }

    override func mouseExited(with _: NSEvent) {
        isHovered = false
    }

    override func mouseDown(with _: NSEvent) {
        isPressed = true
    }

    override func mouseUp(with event: NSEvent) {
        isPressed = false
        if bounds.contains(convert(event.locationInWindow, from: nil)) {
            activate()
        }
    }

    override func accessibilityPerformPress() -> Bool {
        activate()
        return true
    }

    /// What a click does.
    func activate() {}

    func setLeadingImage(_ image: NSImage?) {
        leading.image = image
        needsLayout = true
    }
}

// MARK: - BrowserChatMenuButton

/// A button under the message field with its title and a chevron, showing a menu on click.
final class BrowserChatMenuButton: BrowserChatBarButton {
    // MARK: Internal

    /// The menu's items, made when it opens so they show the current choice.
    var menuItems: () -> [NSMenuItem] = { [] }

    init() {
        super.init(trailingImage: NSImage(systemSymbolName: "chevron.down", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 8, weight: .semibold)))
    }

    override func activate() {
        let menu = NSMenu()
        for item in menuItems() {
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: bounds.height + 4), in: self)
    }
}

// MARK: - BrowserChatToggleButton

/// An on/off button under the message field, with its symbol filled and tinted while on.
final class BrowserChatToggleButton: BrowserChatBarButton {
    // MARK: Internal

    var isOn = false {
        didSet { if isOn != oldValue { refresh() } }
    }

    // MARK: Private

    private let symbol: String
    private let onSymbol: String
    private let onToggle: () -> Void

    init(symbol: String, onSymbol: String, title: String, action: @escaping () -> Void) {
        self.symbol = symbol
        self.onSymbol = onSymbol
        self.onToggle = action
        super.init()
        self.title = title
        refresh()
    }

    override func activate() {
        onToggle()
    }

    private func refresh() {
        setLeadingImage(NSImage(systemSymbolName: isOn ? onSymbol : symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .medium)))
        tint = isOn ? .controlAccentColor : BrowserChromeColors.secondaryText
        setAccessibilityValue(isOn ? "1" : "0")
    }
}

// MARK: - BrowserChatTextView

/// The message field: plain text, pasted as plain text.
final class BrowserChatTextView: NSTextView {
    /// ⌘⇧D, which dictates while this field has the keyboard.
    static let dictationShortcut = BrowserKeyboardShortcut("d", modifiers: [.command, .shift])

    /// Starts or ends dictation.
    var onToggleDictation: (() -> Void)?

    override func paste(_ sender: Any?) {
        pasteAsPlainText(sender)
    }

    /// ⌘⇧D on the D key of any layout, while a chat's message field has the keyboard: dictation takes it before
    /// the menu's Show Toolbar does.
    static func handleDictationShortcut(_ event: NSEvent) -> Bool {
        let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
        // 2 is the D key's code, whatever the layout types there.
        guard event.keyCode == 2, modifiers == [.command, .shift],
              let field = (event.window ?? NSApp.keyWindow)?.firstResponder as? BrowserChatTextView,
              let toggle = field.onToggleDictation
        else { return false }
        toggle()
        return true
    }
}

// MARK: - BrowserChatSignInPanel

/// In place of the conversation while the app has no ChatGPT sign-in.
final class BrowserChatSignInPanel: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onSignIn: () -> Void = {}
    var onCancel: () -> Void = {}
    var onInstall: () -> Void = {}
    var onCancelInstall: () -> Void = {}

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
    /// The panel's first step installs the agent, the second signs in.
    private var installs = false

    private lazy var signInButton = BrowserActionButton(BrowserStrings.chatSignInButton) { [weak self] in
        guard let self else { return }
        installs ? onInstall() : onSignIn()
    }

    private lazy var cancelButton = BrowserActionButton(BrowserStrings.chatSignInCancel) { [weak self] in
        guard let self else { return }
        installs ? onCancelInstall() : onCancel()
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

    /// Before the agent is installed, offers to install it; then Sign in with ChatGPT.
    func update(install: BrowserChatAgentInstaller.State, signingIn: Bool, error: String?) {
        installs = install != .installed
        guard !installs else {
            title.stringValue = BrowserStrings.chatInstallTitle
            message.stringValue = BrowserStrings.chatInstallMessage
            signInButton.title = BrowserStrings.chatInstallButton(
                ByteCountFormatter.string(fromByteCount: BrowserChatAgentRelease.current.size, countStyle: .file),
            )
            signInButton.setAccessibilityIdentifier("browser.chat.install")
            let busy: Bool
            switch install {
            case .downloading(let fraction):
                busy = true
                status.stringValue = BrowserStrings.chatInstallDownloading(Int((fraction * 100).rounded()))
                status.textColor = BrowserChromeColors.secondaryText
            case .installing:
                busy = true
                status.stringValue = BrowserStrings.chatInstallInstalling
                status.textColor = BrowserChromeColors.secondaryText
            case .failed(let reason):
                busy = false
                status.stringValue = reason
                status.textColor = .systemRed
            default:
                busy = false
                status.stringValue = ""
            }
            signInButton.isEnabled = !busy
            cancelButton.isHidden = !busy
            needsLayout = true
            return
        }
        title.stringValue = BrowserStrings.chatSignInTitle
        message.stringValue = BrowserStrings.chatSignInMessage
        signInButton.title = BrowserStrings.chatSignInButton
        signInButton.setAccessibilityIdentifier("browser.chat.sign-in")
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

// MARK: - BrowserChatPanelView

/// The window's chat panel: the chat's title with the earlier chats, the models, New Chat and the panel toggle above
/// the
/// conversation.
final class BrowserChatPanelView: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onNewChat: () -> Void = {}
    var onToggle: () -> Void = {}
    var onSelectChat: (String) -> Void = { _ in }
    var onDeleteChat: (String) -> Void = { _ in }
    var onOpenLink: (URL) -> Void = { _ in }

    /// Keep the header aligned with the page toolbar. The whole panel moves when pinned.
    var verticalPadding = BrowserChromeLayout.browserContentEdgeInset {
        didSet { if verticalPadding != oldValue { needsLayout = true } }
    }

    private(set) var chatView: BrowserChatView?

    // MARK: Private

    private weak var store: BrowserChatStore?
    private var titleCancellable: AnyCancellable?
    private let background = BrowserChromeBackgroundNSView()
    private var windowBackdrop: NSRect?
    private let title = NSTextField(labelWithString: "")
    private let modelsPopover = BrowserNativePopover()
    private lazy var historyButton = BrowserNativeChromeButton(
        symbol: "clock.arrow.circlepath",
        title: BrowserStrings.chatHistory,
        style: .chrome,
    ) { [weak self] in self?.showHistory() }

    private lazy var modelsButton = BrowserNativeChromeButton(
        symbol: "slider.horizontal.3",
        title: BrowserStrings.chatModels,
        style: .chrome,
    ) { [weak self] in self?.showModels() }

    private lazy var newButton = BrowserNativeChromeButton(
        symbol: "square.and.pencil",
        title: BrowserStrings.menuNewChat,
        style: .chrome,
    ) { [weak self] in self?.onNewChat() }

    private lazy var toggleButton = BrowserNativeChromeButton(
        symbol: BrowserSiteControlsNSView.chatSymbol,
        title: BrowserStrings.menuHideChat,
        style: .chrome,
        pressEffect: .compress,
    ) { [weak self] in self?.onToggle() }

    init(store: BrowserChatStore) {
        self.store = store
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerCurve = .continuous
        layer?.cornerRadius = BrowserChromeLayout.leadingContentCornerRadius
        layer?.masksToBounds = true
        background.isHidden = true
        addSubview(background)
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        title.textColor = BrowserChromeColors.primaryText
        title.lineBreakMode = .byTruncatingTail
        addSubview(title)
        for button in [historyButton, modelsButton, newButton, toggleButton] {
            addSubview(button)
        }
        historyButton.setAccessibilityIdentifier("browser.chat-panel.history")
        modelsButton.setAccessibilityIdentifier("browser.chat-panel.models")
        modelsPopover.behavior = .transient
        newButton.setAccessibilityIdentifier("browser.chat-panel.new")
        toggleButton.setAccessibilityIdentifier("browser.chat-panel.toggle")
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(BrowserStrings.chatCallerName)
        setAccessibilityIdentifier("browser.chat-panel")
        // The title follows the chat's first message.
        self.titleCancellable = store.$chats
            .receive(on: RunLoop.main)
            .sink { [weak self] chats in
                guard let self, let id = chatView?.chatID else { return }
                title.stringValue = chats.first { $0.id == id }?.title ?? BrowserStrings.menuNewChat
            }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateBorder()
    }

    override func layout() {
        super.layout()
        background.frame = windowBackdrop ?? bounds
        let height = BrowserChromeLayout.chatPanelHeaderHeight
        let size = BrowserChromeLayout.chromeButtonSize
        let step = size + BrowserChromeLayout.sidebarChromeButtonSpacing
        let inset = BrowserChromeLayout.chatPanelHeaderHorizontalPadding
        let y = verticalPadding + (height - size) / 2
        toggleButton.frame = NSRect(x: bounds.width - inset - size, y: y, width: size, height: size)
        newButton.frame = toggleButton.frame.offsetBy(dx: -step, dy: 0)
        modelsButton.frame = newButton.frame.offsetBy(dx: -step, dy: 0)
        historyButton.frame = modelsButton.frame.offsetBy(dx: -step, dy: 0)
        title.frame = NSRect(
            x: inset + 6,
            y: verticalPadding + (height - 17) / 2,
            width: max(historyButton.frame.minX - inset - 12, 0),
            height: 17,
        )
        chatView?.frame = NSRect(
            x: 0, y: verticalPadding + height, width: bounds.width,
            height: max(bounds.height - height - 2 * verticalPadding, 0),
        )
    }

    func containsToggle(atWindowPoint point: NSPoint) -> Bool {
        toggleButton.frame.contains(convert(point, from: nil))
    }

    /// When pinned, leave the window's gradient uninterrupted. Over a page the panel needs its own material.
    func setChrome(
        theme: BrowserSpaceTheme?,
        mode: BrowserChromeBackgroundMode,
        floating: Bool,
        coveringPage: Bool = false,
        windowBackdrop: NSRect? = nil,
    ) {
        let chrome = BrowserChromeColors.chromeAppearance(incognito: false, palette: theme?.chromePalette)
        if appearance?.name != chrome?.name { appearance = chrome }
        // GPUI cuts a hole for each native view. Paint the same slice of the window inside that hole.
        if self.windowBackdrop != windowBackdrop {
            self.windowBackdrop = windowBackdrop
            needsLayout = true
        }
        background.appearance = windowBackdrop == nil ? nil : NSApp.effectiveAppearance
        // The border leaves on pin. The material stays until the page has cleared the header.
        background.isHidden = !floating && !coveringPage && windowBackdrop == nil
        if !background.isHidden {
            // The native window already supplies the blur below GPUI. A second material
            // here would tint this slice with the panel's appearance.
            background.plainFill = windowBackdrop != nil && mode == .blurred ? .clear : nil
            if background.mode != mode { background.mode = mode }
            background.setTheme(theme, animated: false)
        }
        toggleButton.configureSymbol(
            BrowserSiteControlsNSView.chatSymbol,
            title: floating ? BrowserStrings.menuToggleChat : BrowserStrings.menuHideChat,
        )
        layer?.cornerRadius = floating
            ? BrowserChromeLayout.sidebarOverlayCornerRadius
            : BrowserChromeLayout.leadingContentCornerRadius
        layer?.borderWidth = floating ? BrowserChromeLayout.sidebarOverlayBorderWidth : 0
        if floating { updateBorder() }
    }

    /// Shows `chatID`'s conversation under `title`; the view is kept while the chat stays the same.
    func show(chatID: String, title: String) {
        self.title.stringValue = title
        guard chatView?.chatID != chatID, let store else { return }
        chatView?.removeFromSuperview()
        let view = BrowserChatView(chatID: chatID, store: store)
        view.onOpenLink = { [weak self] url in self?.onOpenLink(url) }
        addSubview(view)
        chatView = view
        needsLayout = true
    }

    @discardableResult func focus() -> Bool {
        chatView?.focus() ?? false
    }

    /// The keys New Chat and the panel toggle answer to, for their tooltips.
    func setShortcuts(newChat: BrowserKeyboardShortcut?, hide: BrowserKeyboardShortcut?) {
        newButton.tooltipShortcut = newChat
        toggleButton.tooltipShortcut = hide
    }

    private func updateBorder() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.borderColor = BrowserChromeColors.sidebarOverlayBorder.cgColor
        }
    }

    /// Every model the plan offers, each with whether the model menu lists it.
    private func showModels() {
        guard let store else { return }
        if modelsPopover.isShown {
            modelsPopover.performClose(nil)
            return
        }
        let session = chatView?.session
        let initialModels = chatView?.availableModels
        Task { [weak self] in
            await session?.refreshCatalog()
            guard let self, modelsPopover.isShown, chatView?.session === session, let store = self.store else { return }
            if initialModels != chatView?.availableModels {
                modelsPopover.contentViewController = BrowserChatModelsViewController(
                    models: BrowserChatModelList.sorted(chatView?.availableModels ?? []), store: store,
                )
            }
        }
        modelsPopover.contentViewController = BrowserChatModelsViewController(
            models: BrowserChatModelList.sorted(chatView?.availableModels ?? []),
            store: store,
        )
        modelsPopover.show(relativeTo: modelsButton.bounds, of: modelsButton, preferredEdge: .maxY)
    }

    /// The earlier chats, newest first, and Delete Chat for the one shown.
    private func showHistory() {
        guard let store else { return }
        let menu = NSMenu()
        let chats = store.chats.sorted { $0.updatedAt > $1.updatedAt }.prefix(30)
        for chat in chats {
            let item = BrowserNativeMenuItem(chat.title) { [weak self] in self?.onSelectChat(chat.id) }
            item.state = chat.id == chatView?.chatID ? .on : .off
            menu.addItem(item)
        }
        if chats.isEmpty {
            let empty = NSMenuItem(title: BrowserStrings.chatHistoryEmpty, action: nil, keyEquivalent: "")
            empty.isEnabled = false
            menu.addItem(empty)
        }
        if let current = chatView?.chatID, store.chat(id: current) != nil {
            menu.addItem(.separator())
            menu
                .addItem(BrowserNativeMenuItem(BrowserStrings.chatDelete) { [weak self] in
                    self?.onDeleteChat(current)
                })
        }
        menu.popUp(
            positioning: nil,
            at: NSPoint(x: historyButton.frame.minX, y: historyButton.frame.maxY + 4),
            in: self,
        )
    }
}

// MARK: - BrowserChatModelsViewController

/// The panel's Models list: a checkbox for each model the plan offers, ticked when the model menu lists it, and
/// Reset for the default few.
final class BrowserChatModelsViewController: NSViewController {
    // MARK: Private

    private let models: [BrowserChatModelChoice]
    private weak var store: BrowserChatStore?
    private var checkboxes = [NSButton]()

    // MARK: Internal

    init(models: [BrowserChatModelChoice], store: BrowserChatStore) {
        self.models = models
        self.store = store
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() {
        let width: CGFloat = 260
        let rowHeight: CGFloat = 22
        let listHeight = min(CGFloat(max(models.count, 1)) * rowHeight + 8, 380)
        let view = NSView(frame: NSRect(x: 0, y: 0, width: width, height: listHeight + 76))
        let heading = BrowserNativeControls.label(BrowserStrings.chatModelsTitle, size: 13, weight: .semibold)
        heading.frame = NSRect(x: 14, y: view.frame.height - 30, width: width - 28, height: 17)
        view.addSubview(heading)
        let list = BrowserChatFlippedView(frame: NSRect(
            x: 0,
            y: 0,
            width: width - 16,
            height: CGFloat(models.count) * rowHeight + 8,
        ))
        for (index, model) in models.enumerated() {
            let checkbox = NSButton(checkboxWithTitle: model.name, target: self, action: #selector(toggle(_:)))
            checkbox.tag = index
            checkbox.lineBreakMode = .byTruncatingTail
            checkbox.frame = NSRect(
                x: 14,
                y: 4 + CGFloat(index) * rowHeight,
                width: list.frame.width - 20,
                height: rowHeight,
            )
            checkbox.setAccessibilityIdentifier("browser.chat-panel.models.\(model.id)")
            list.addSubview(checkbox)
            checkboxes.append(checkbox)
        }
        let scrollView = NSScrollView(frame: NSRect(x: 0, y: 44, width: width, height: listHeight))
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.documentView = list
        view.addSubview(scrollView)
        if models.isEmpty {
            let empty = BrowserNativeControls.label(
                BrowserStrings.chatModelsEmpty,
                size: 12,
                color: .secondaryLabelColor,
                wraps: true,
            )
            empty.frame = NSRect(x: 14, y: 44, width: width - 28, height: listHeight)
            view.addSubview(empty)
        }
        let reset = BrowserActionButton(BrowserStrings.chatModelsReset) { [weak self] in
            self?.store?.shownModels = BrowserChatModelList.defaultShown
            self?.refresh()
        }
        reset.controlSize = .small
        reset.sizeToFit()
        reset.frame.origin = NSPoint(x: width - 14 - reset.frame.width, y: 12)
        reset.isEnabled = !models.isEmpty
        view.addSubview(reset)
        self.view = view
        refresh()
    }

    private func refresh() {
        let shown = store?.shownModels ?? []
        for (checkbox, model) in zip(checkboxes, models) {
            checkbox.state = shown.contains(model.key) ? .on : .off
        }
    }

    @objc private func toggle(_ sender: NSButton) {
        guard let store, models.indices.contains(sender.tag) else { return }
        let key = models[sender.tag].key
        if sender.state == .on {
            store.shownModels.insert(key)
        } else {
            store.shownModels.remove(key)
        }
    }
}

// MARK: - BrowserChatFlippedView

/// Lays out its rows from the top.
private final class BrowserChatFlippedView: NSView {
    override var isFlipped: Bool { true }
}
