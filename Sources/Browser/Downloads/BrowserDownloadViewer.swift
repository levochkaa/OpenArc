// BrowserDownloadViewer.swift

import AppKit
import WebKit

// MARK: - BrowserDownloadViewerPage

/// The page that shows a file in the viewer: the window's engine, keeping no data.
@MainActor protocol BrowserDownloadViewerPage: AnyObject {
    var view: NSView { get }
    func show(_ url: URL)
    func focus()
    func close()
}

// MARK: - BrowserDownloadViewerWebKitContent

/// The viewer's page on WebKit: a web view that keeps no website data, runs no script of
/// the app's, reads only the file it shows and goes nowhere else.
@MainActor final class BrowserDownloadViewerWebKitContent: NSObject, BrowserDownloadViewerPage, WKNavigationDelegate,
    WKUIDelegate
{
    private let webView: WKWebView
    private var shown: URL?
    private let onOpenLink: (URL) -> Void

    var view: NSView { webView }

    init(url: URL, onOpenLink: @escaping (URL) -> Void) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.mediaTypesRequiringUserActionForPlayback = []
        self.webView = WKWebView(frame: .zero, configuration: configuration)
        self.onOpenLink = onOpenLink
        super.init()
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.setValue(false, forKey: "drawsBackground")
        show(url)
    }

    func show(_ url: URL) {
        shown = url
        // Read access to the file alone: nothing else of its folder.
        webView.loadFileURL(url, allowingReadAccessTo: url)
    }

    func focus() {
        webView.window?.makeFirstResponder(webView)
    }

    func close() {
        webView.stopLoading()
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        webView.removeFromSuperview()
    }

    func webView(
        _: WKWebView,
        decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void,
    ) {
        guard let url = action.request.url, action.targetFrame?.isMainFrame != false else {
            decisionHandler(.allow)
            return
        }
        if url == shown || url.scheme == "about" {
            decisionHandler(.allow)
            return
        }
        // A link the file follows opens as a tab.
        if ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
            onOpenLink(url)
        }
        decisionHandler(.cancel)
    }

    func webView(
        _: WKWebView,
        createWebViewWith _: WKWebViewConfiguration,
        for action: WKNavigationAction,
        windowFeatures _: WKWindowFeatures,
    ) -> WKWebView? {
        if let url = action.request.url, ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
            onOpenLink(url)
        }
        return nil
    }
}

// MARK: - BrowserDownloadViewer

/// A finished download shown over the whole window, in a page of the window's engine:
/// the window dims behind a card inset from its edges, with a bar over the file (Close,
/// the previous and next file of the list it came from, its name and age, a menu, and
/// Open in the app the system has for it). Escape, Command-W, Close or a click beside the
/// card close it; Command-[ and Command-] go through the files.
@MainActor final class BrowserDownloadViewer: NSObject {
    static let barHeight: CGFloat = 44
    static let inset: CGFloat = 12
    static let cornerRadius: CGFloat = 12
    static let dimming: CGFloat = 0.35
    static let fadeDuration: TimeInterval = 0.2

    /// The viewer's page on the Chrome engine, which the app sets up at launch: the file, then
    /// Close, a step through the files, and a link the file followed.
    static var chromePage: (
        (
            URL,
            @escaping () -> Void,
            @escaping (Int) -> Void,
            @escaping (URL) -> Void,
        ) -> BrowserDownloadViewerPage?
    )?

    /// The viewer over each window.
    private static var viewers = [ObjectIdentifier: BrowserDownloadViewer]()

    private(set) var files: [URL]
    private(set) var index: Int

    private weak var parent: NSWindow?
    private let panel: BrowserDownloadViewerPanel
    private var page: BrowserDownloadViewerPage?
    private var closing = false
    private var keyMonitor: Any?
    private var observers = [NSObjectProtocol]()
    private var onOpenLink: ((URL) -> Void)?

    /// The file shown now.
    var shownURL: URL? { files.indices.contains(index) ? files[index] : nil }

    private init(files: [URL], index: Int, parent: NSWindow) {
        self.files = files
        self.index = index
        self.parent = parent
        self.panel = BrowserDownloadViewerPanel(frame: parent.frame)
        super.init()
        panel.content.onClose = { [weak self] in self?.close() }
        panel.content.onStep = { [weak self] in self?.step($0) }
        panel.content.onOpenInApplication = { [weak self] in self?.openInApplication() }
        panel.content.menuProvider = { [weak self] in self?.makeMenu() ?? BrowserNativeMenus.menu() }
    }

    /// The viewer over `window`, while one shows.
    static func viewer(over window: NSWindow) -> BrowserDownloadViewer? {
        viewers[ObjectIdentifier(window)]
    }

    /// Shows `files[index]` over `window`; the arrows go through the rest. A link the file
    /// follows goes to `openLink`, a new tab of the window.
    static func show(
        _ files: [URL],
        selecting index: Int,
        over window: NSWindow,
        openLink: ((URL) -> Void)? = nil,
    ) {
        guard files.indices.contains(index) else { return }
        viewers[ObjectIdentifier(window)]?.close(animated: false)
        let viewer = BrowserDownloadViewer(files: files, index: index, parent: window)
        viewer.onOpenLink = openLink
        viewers[ObjectIdentifier(window)] = viewer
        viewer.present()
    }

    /// Shows the file `offset` places along the list.
    func step(_ offset: Int) {
        let target = index + offset
        guard !closing, files.indices.contains(target), target != index else { return }
        index = target
        page?.show(files[target])
        updateBar()
    }

    /// Fades out, then the page closes; Reduce Motion closes at once.
    func close(animated: Bool = true) {
        guard !closing else { return }
        closing = true
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
        }
        keyMonitor = nil
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        guard animated, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            finishClosing()
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Self.fadeDuration
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            panel.animator().alphaValue = 0
        } completionHandler: { [weak self] in
            MainActor.assumeIsolated { self?.finishClosing() }
        }
    }

    /// The page closes and the panel leaves the window, which takes the keyboard back.
    private func finishClosing() {
        page?.close()
        page = nil
        parent?.removeChildWindow(panel)
        panel.orderOut(nil)
        if let parent, Self.viewers[ObjectIdentifier(parent)] === self {
            Self.viewers[ObjectIdentifier(parent)] = nil
            parent.makeKey()
        }
    }

    private func present() {
        guard let parent, let url = shownURL else { return }
        page = makePage(for: url)
        if let page {
            panel.content.setPageView(page.view)
        }
        updateBar()
        panel.setFrame(parent.frame, display: false)
        parent.addChildWindow(panel, ordered: .above)
        let animates = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        panel.alphaValue = animates ? 0 : 1
        panel.makeKey()
        panel.orderFront(nil)
        page?.focus()
        if animates {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = Self.fadeDuration
                context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                panel.animator().alphaValue = 1
            }
        }
        observers.append(NotificationCenter.default.addObserver(
            forName: NSWindow.didResizeNotification,
            object: parent,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.followParent() }
        })
        observers.append(NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification,
            object: parent,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.close(animated: false) }
        })
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let taken = MainActor.assumeIsolated {
                guard let self, event.window === self.panel else { return false }
                return self.handleKey(event)
            }
            return taken ? nil : event
        }
    }

    /// The page in the window's engine: Chrome's when it runs, else WebKit's.
    private func makePage(for url: URL) -> BrowserDownloadViewerPage? {
        let openLink: (URL) -> Void = { [weak self] link in self?.openLink(link) }
        if BrowserDownloadOpening.engine() == .chromium,
           let chrome = Self.chromePage?(
               url,
               { [weak self] in self?.close() },
               { [weak self] in self?.step($0) },
               openLink,
           )
        {
            return chrome
        }
        return BrowserDownloadViewerWebKitContent(url: url, onOpenLink: openLink)
    }

    /// Escape and Command-W close; Command-[ and Command-] go through the files.
    private func handleKey(_ event: NSEvent) -> Bool {
        let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
        let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
        let escape = event.keyCode == 53 && modifiers.isEmpty
        if escape || modifiers == .command && key == "w" {
            close()
            return true
        }
        if modifiers == .command, key == "[" || key == "]" {
            step(key == "[" ? -1 : 1)
            return true
        }
        return false
    }

    private func followParent() {
        guard let parent, !closing else { return }
        panel.setFrame(parent.frame, display: true)
    }

    private func updateBar() {
        guard let url = shownURL else { return }
        let date = (try? url.resourceValues(forKeys: [.creationDateKey, .contentModificationDateKey]))
            .flatMap { $0.creationDate ?? $0.contentModificationDate } ?? Date()
        let application = NSWorkspace.shared
            .urlForApplication(toOpen: url)
            .map { FileManager.default.displayName(atPath: $0.path) }
            .map { ($0 as NSString).deletingPathExtension }
        panel.content.update(
            title: url.lastPathComponent,
            age: RelativeDateTimeFormatter().localizedString(for: date, relativeTo: Date()),
            openTitle: BrowserDownloadFile.openInTitle(applicationName: application),
            canGoBack: index > 0,
            canGoForward: index + 1 < files.count,
        )
    }

    private func openInApplication() {
        guard let url = shownURL else { return }
        BrowserDownloadOpening.openWithSystem(url)
        close()
    }

    /// A link the file followed leaves the viewer for a tab of the window.
    private func openLink(_ url: URL) {
        let open = onOpenLink
        close()
        if let open {
            open(url)
        } else {
            NSApp.delegate?.application?(NSApp, open: [url])
        }
    }

    /// Copy, Show in Finder and Move to Trash for the file shown.
    private func makeMenu() -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        guard let url = shownURL else { return menu }
        let file = BrowserDownloadFile(url: url)
        BrowserNativeMenus.add(file.copyTitle, to: menu) { [weak self] in
            BrowserDownloadFileMenu.copy(file, to: .general) { self?.panel.content.showCopyNote($0) }
        }
        BrowserNativeMenus.add(BrowserStrings.libraryRevealInFinder, to: menu) {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.downloadsMoveToTrash, to: menu) { [weak self] in
            NSWorkspace.shared.recycle([url]) { _, error in
                guard error == nil else { return }
                Task { @MainActor in self?.removeShown(url) }
            }
        }
        return menu
    }

    /// The file went to the Trash: the next one shows, or the viewer closes after the last.
    private func removeShown(_ url: URL) {
        guard let position = files.firstIndex(of: url) else { return }
        files.remove(at: position)
        guard !files.isEmpty else {
            close()
            return
        }
        index = min(index, files.count - 1)
        page?.show(files[index])
        updateBar()
    }
}

// MARK: - BrowserDownloadViewerPanel

/// The viewer's clear window over the browser window, its child.
final class BrowserDownloadViewerPanel: NSPanel {
    override var canBecomeKey: Bool { true }

    let content = BrowserDownloadViewerView()

    init(frame: NSRect) {
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        animationBehavior = .none
        isMovableByWindowBackground = false
        hidesOnDeactivate = false
        content.frame = NSRect(origin: .zero, size: frame.size)
        content.autoresizingMask = [.width, .height]
        contentView = content
    }

    override func cancelOperation(_: Any?) {
        content.onClose()
    }
}

// MARK: - BrowserDownloadViewerView

/// The dimmed window, the card and its bar, with the page under the bar.
final class BrowserDownloadViewerView: NSView {
    override var isFlipped: Bool { true }

    var onClose: () -> Void = {}
    var onStep: (Int) -> Void = { _ in }
    var onOpenInApplication: () -> Void = {}
    var menuProvider: () -> NSMenu = { BrowserNativeMenus.menu() }

    private let card = NSVisualEffectView()
    private let pageHost = NSView()
    private let copyNote = BrowserCaptureToastView(frame: .zero)
    private let closeButton = BrowserNativeChromeButton(
        symbol: "xmark",
        title: BrowserStrings.peekCloseAction,
        style: .currentURL,
        action: {},
    )
    private let previousButton = BrowserNativeChromeButton(
        symbol: "chevron.left",
        title: BrowserStrings.fileViewerPrevious,
        style: .currentURL,
        action: {},
    )
    private let nextButton = BrowserNativeChromeButton(
        symbol: "chevron.right",
        title: BrowserStrings.fileViewerNext,
        style: .currentURL,
        action: {},
    )
    private let menuButton = BrowserNativeChromeButton(
        symbol: "ellipsis",
        title: BrowserStrings.downloadsMoreActions,
        style: .currentURL,
        action: {},
    )
    private let openButton = BrowserDownloadViewerOpenButton()
    private let titleLabel = NSTextField(labelWithString: "")
    private let ageLabel = NSTextField(labelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = NSColor.black.withAlphaComponent(BrowserDownloadViewer.dimming).cgColor
        setAccessibilityIdentifier("browser.file-viewer")
        card.material = .windowBackground
        card.state = .active
        card.wantsLayer = true
        card.layer?.cornerRadius = BrowserDownloadViewer.cornerRadius
        card.layer?.masksToBounds = true
        addSubview(card)
        pageHost.wantsLayer = true
        pageHost.layer?.backgroundColor = BrowserChromeColors.contentBackground.cgColor
        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        titleLabel.textColor = BrowserChromeColors.primaryText
        titleLabel.lineBreakMode = .byTruncatingMiddle
        titleLabel.setAccessibilityIdentifier("browser.file-viewer.title")
        ageLabel.font = .systemFont(ofSize: 12)
        ageLabel.textColor = BrowserChromeColors.secondaryText
        for (button, identifier) in [
            (closeButton, "browser.file-viewer.close"),
            (previousButton, "browser.file-viewer.previous"),
            (nextButton, "browser.file-viewer.next"),
            (menuButton, "browser.file-viewer.menu"),
        ] {
            button.setAccessibilityIdentifier(identifier)
            button.tooltipPlacement = .belowLeading
        }
        closeButton.onAction = { [weak self] in self?.onClose() }
        previousButton.onAction = { [weak self] in self?.onStep(-1) }
        nextButton.onAction = { [weak self] in self?.onStep(1) }
        menuButton.onAction = { [weak self] in self?.showMenu() }
        openButton.onClick = { [weak self] _ in self?.onOpenInApplication() }
        openButton.setAccessibilityIdentifier("browser.file-viewer.open-in")
        for view in [pageHost, closeButton, previousButton, nextButton, titleLabel, ageLabel, menuButton, openButton]
            as [NSView]
        {
            card.addSubview(view)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let inset = BrowserDownloadViewer.inset
        let bar = BrowserDownloadViewer.barHeight
        card.frame = bounds.insetBy(dx: inset, dy: inset)
        let width = card.bounds.width
        // The card's view is not flipped: its bar sits at the top of its bounds.
        let barY = card.bounds.height - bar
        let button = BrowserChromeLayout.sidebarCurrentURLButtonSize
        let buttonY = barY + (bar - button) / 2
        closeButton.frame = NSRect(x: 8, y: buttonY, width: button, height: button)
        previousButton.frame = NSRect(x: closeButton.frame.maxX + 8, y: buttonY, width: button, height: button)
        nextButton.frame = NSRect(x: previousButton.frame.maxX + 2, y: buttonY, width: button, height: button)
        let openWidth = openButton.preferredWidth
        openButton.frame = NSRect(x: width - 8 - openWidth, y: buttonY, width: openWidth, height: button)
        menuButton.frame = NSRect(x: openButton.frame.minX - 8 - button, y: buttonY, width: button, height: button)
        let textX = nextButton.frame.maxX + 10
        let ageWidth = ceil(ageLabel.attributedStringValue.size().width) + 4
        let titleWidth = min(
            ceil(titleLabel.attributedStringValue.size().width) + 4,
            max(menuButton.frame.minX - 16 - ageWidth - 8 - textX, 0),
        )
        titleLabel.frame = NSRect(x: textX, y: barY + (bar - 17) / 2, width: titleWidth, height: 17)
        ageLabel.frame = NSRect(x: titleLabel.frame.maxX + 6, y: barY + (bar - 16) / 2, width: ageWidth, height: 16)
        pageHost.frame = NSRect(x: 0, y: 0, width: width, height: max(barY, 0))
        if copyNote.superview != nil {
            let inset = copyNote.windowCornerInset
            let noteWidth = min(copyNote.preferredWidth, max(bounds.width - 2 * inset, 0))
            copyNote.frame = NSRect(
                x: bounds.width - noteWidth - inset,
                y: inset,
                width: noteWidth,
                height: copyNote.preferredHeight,
            )
        }
    }

    /// A click beside the card closes the viewer.
    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if !card.frame.contains(point) {
            onClose()
        }
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    /// The viewer is a panel above the browser window and its notes.
    func showCopyNote(_ text: String) {
        copyNote.fill = NSColor(white: 0.93, alpha: 1)
        copyNote.showNote(text)
        addSubview(copyNote, positioned: .above, relativeTo: nil)
        needsLayout = true
    }

    func setPageView(_ view: NSView) {
        pageHost.subviews.forEach { $0.removeFromSuperview() }
        view.frame = pageHost.bounds
        view.autoresizingMask = [.width, .height]
        pageHost.addSubview(view)
    }

    func update(title: String, age: String, openTitle: String, canGoBack: Bool, canGoForward: Bool) {
        titleLabel.stringValue = title
        titleLabel.setAccessibilityLabel(title)
        ageLabel.stringValue = age
        openButton.title = openTitle
        previousButton.isEnabled = canGoBack
        nextButton.isEnabled = canGoForward
        needsLayout = true
    }

    private func showMenu() {
        let menu = menuProvider()
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: -4), in: menuButton)
    }
}

// MARK: - BrowserDownloadViewerOpenButton

/// "Open in Preview ↗": the file leaves the viewer for the app the system has for it.
final class BrowserDownloadViewerOpenButton: BrowserNativePressableView {
    override var isFlipped: Bool { true }

    var title = "" {
        didSet {
            label.stringValue = title
            setAccessibilityLabel(title)
            needsLayout = true
            superview?.needsLayout = true
        }
    }

    private let label = NSTextField(labelWithString: "")
    private let arrow = NSImageView()

    var preferredWidth: CGFloat {
        ceil(label.attributedStringValue.size().width) + 4 + 20 + 5 + 11
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        pressedScale = 1
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = BrowserChromeColors.primaryText
        arrow.image = NSImage(systemSymbolName: "arrow.up.right", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .semibold))
        arrow.contentTintColor = BrowserChromeColors.primaryText
        addSubview(label)
        addSubview(arrow)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let textWidth = ceil(label.attributedStringValue.size().width) + 4
        label.frame = NSRect(x: 10 - 2, y: (bounds.height - 16) / 2, width: textWidth, height: 16)
        arrow.frame = NSRect(x: label.frame.maxX + 3, y: (bounds.height - 12) / 2, width: 11, height: 12)
    }

    override func interactionChanged() {
        super.interactionChanged()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        (isHovered ? BrowserChromeColors.currentURLButtonHover : BrowserChromeColors.rowHover).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 9, yRadius: 9).fill()
    }

    override func accessibilityPerformPress() -> Bool {
        onClick(nil)
        return true
    }
}
