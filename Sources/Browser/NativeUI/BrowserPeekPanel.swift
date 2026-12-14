// BrowserPeekPanel.swift

import AppKit
import Combine

// MARK: - BrowserPeekCardView

private final class BrowserPeekCardView: NSVisualEffectView {
    var onResize: (() -> Void)?

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        onResize?()
    }
}

// MARK: - BrowserPeekPanel

/// Peek: a Shift-clicked link opens in a floating card over the window.
/// The card has the page's host, Open as Tab and Close; Escape, Close or a
/// click on the window behind closes it. Standalone, it is a
/// small window of its own for links from other apps, whose host is an address
/// field (`⌘L`). `⌘O` opens either as a tab. The engine puts its page in
/// `hostView`.
@objc final class BrowserPeekPanel: NSPanel, NSTextFieldDelegate, NSMenuDelegate {
    /// Back, Forward, Reload and Reload Ignoring Cache for the card's page.
    enum NavigationCommand: Int {
        case back
        case forward
        case reload
        case forceReload
    }

    // MARK: Internal

    static let barHeight: CGFloat = 36
    /// The small window's bar: an address pill and the Open in button.
    static let standaloneBarHeight: CGFloat = 48
    static let standaloneWindowControlsLeading: CGFloat = 13
    static let cornerRadius: CGFloat = 12
    /// A small window's share of the screen's visible area: 1185 x 832 pt on a
    /// 1728 x 1084 pt one.
    static let standaloneScreenFraction = CGSize(width: 1185.0 / 1728.0, height: 832.0 / 1084.0)
    static let linkStatusHeight: CGFloat = 24
    static let linkStatusInset: CGFloat = 10.5
    /// The card covers this share of the window and leaves the page
    /// visible around it.
    static let windowFraction: CGFloat = 0.84
    /// The card's width against the page behind it.
    static let pageWidthFraction: CGFloat = 0.804

    // MARK: Private

    private static let stripHeight: CGFloat = 133.5
    private static let cardOpens = (stiffness: CGFloat(657.7), damping: CGFloat(44.37))
    private static let cardCloses = (stiffness: CGFloat(779.82), damping: CGFloat(49.99))
    /// How far the page behind steps back, about its center.
    private static let pageScale: CGFloat = 0.9881
    private static let pageOpacity: Float = 0.3

    private static let searchAddressAction = Selector(("searchSmallWindowAddress:"))

    override var canBecomeKey: Bool { true }

    /// A small window rather than a Peek card.
    @objc let isStandalone: Bool
    @objc let hostView = NSView()
    @objc var onClose: (() -> Void)?
    @objc var onOpenInTab: (() -> Void)?
    /// Opens the page's Developer Tools, or closes them when they are open.
    @objc var onToggleDeveloperTools: (() -> Void)?
    /// Finds text in the page: the text, forward, and whether to select a match.
    @objc var onFind: ((String, Bool, Bool) -> Void)?
    /// Prints the card's page.
    @objc var onPrint: (() -> Void)?
    /// Saves the card's page, asking where.
    @objc var onSavePage: (() -> Void)?
    /// Gets a `NavigationCommand` raw value.
    @objc var onNavigationCommand: ((Int) -> Void)?
    /// Whether the page has somewhere to go back or forward to, from the engine.
    @objc var canGoBack = false
    @objc var canGoForward = false

    /// The engine page's zoom level, Chromium's log base 1.2 of the scale.
    @objc var onReadZoomLevel: (() -> Double)?
    @objc var onSetZoomLevel: ((Double) -> Void)?
    @objc var onStopFinding: (() -> Void)?
    /// Find in the card's page, over its top trailing corner as in a tab.
    let findBar = BrowserFindBarNSView()
    /// A typed address or search, resolved to the URL the page should load.
    @objc var onNavigate: ((String) -> Void)?
    /// The card's page joins the page behind it in a Split View.
    @objc var onOpenInSplitView: (() -> Void)?
    /// Gives the keyboard to the page through the engine.
    @objc var onFocusPage: (() -> Void)?
    /// Selects the page in Chrome without moving keyboard focus.
    @objc var onActivation: (() -> Void)?
    /// The window's Spaces for Open In, in sidebar order.
    @objc var spacesProvider: (() -> [BrowserPeekSpace])?
    /// Open In: the page becomes a tab of the chosen Space.
    @objc var onOpenInSpace: ((String) -> Void)?
    /// The browser that opened the panel can lose focus while the panel is still open.
    weak var searchOwner: BrowserChromeModel?
    /// The profiles a small window's page can move to.
    weak var profilePreferences: BrowserUserPreferencesStore?
    var profilesProvider: (() -> [BrowserPeekProfile])?
    /// The profile the page keeps its data in, by its folder's path.
    @objc var profileCachePath: String? {
        didSet {
            if oldValue != profileCachePath { dismissSearch() }
            refreshProfileButton()
        }
    }

    /// The page moves to another profile, which its site then opens in.
    @objc var onChangeProfile: ((BrowserPeekProfile) -> Void)?
    /// Open as Tab's right-click menu and `⇧⌘O`.
    let openInMenu = NSMenu()
    /// The page's permission request over the top of the page, as in a tab.
    let permissionPrompt = BrowserSitePermissionPromptView()
    /// Allow (true), Block (false) or Close (nil) in the prompt.
    var onSitePermissionAnswer: ((Int, Bool?) -> Void)?

    let closeButton = BrowserNativeChromeButton(
        symbol: "xmark",
        title: BrowserStrings.peekCloseAction,
        style: .currentURL,
        action: {},
    )
    let openButton = BrowserNativeChromeButton(
        symbol: "arrow.up.left.and.arrow.down.right",
        title: BrowserStrings.peekOpenInTabAction,
        style: .currentURL,
        action: {},
    )
    /// Peek can also open beside the page; the small window has no page beside it.
    let splitButton = BrowserNativeChromeButton(
        symbol: "rectangle.split.2x1",
        title: BrowserStrings.peekOpenInSplitViewAction,
        style: .currentURL,
        action: {},
    )
    let hostLabel = BrowserPeekAddressField(string: "")
    /// The small window's address background, with a magnifier and Copy Link.
    let addressPill = BrowserNativeSurface()
    let copyLinkButton = BrowserNativeChromeButton(
        symbol: "link",
        title: BrowserStrings.tabCopyURLAction,
        style: .currentURL,
        action: {},
    )
    /// The profile's extensions, run on this window's page.
    let extensionsButton = BrowserNativeChromeButton(
        symbol: "puzzlepiece.extension",
        title: BrowserStrings.extensionsSectionTitle,
        style: .currentURL,
        action: {},
    )
    /// "Open in <Space> ⌘O" and a chevron for the other Spaces.
    let openInButton = BrowserPeekOpenInButton()
    /// The small window's profile, with more than one: its menu moves the page to another.
    let profileButton = BrowserNativeChromeButton(
        symbol: "person.crop.circle",
        title: BrowserStrings.smallWindowProfileTitle,
        style: .currentURL,
        action: {},
    )
    /// "Copied Current URL" with Share, after Copy Link.
    let copiedToast = BrowserCaptureToastView()
    /// The address of the link under the pointer, at the page's bottom left.
    let linkStatus = BrowserLinkStatusView()
    /// The bar New Tab shows over the small window's page, if any.
    private(set) var searchBar: BrowserCommandBarNSView?

    /// The small window's Space picker, over the top right, as Open in's chevron shows it.
    private(set) var spacePicker: BrowserPeekSpacePicker?

    private var requestedZoomPercent = 100

    /// Where Copy Link writes; tests give the panel a private pasteboard.
    private let pasteboard: NSPasteboard

    private var spacePickerMonitor: Any?

    private let addressSymbol = NSImageView()

    /// The small window's traffic lights: the same buttons as a browser window's sidebar.
    private let windowControls = BrowserWindowControlsHostView()
    private var parentMonitor: Any?
    private var parentActivation: AnyCancellable?
    private var currentURLString = ""
    private let card = BrowserPeekCardView()
    /// Holds the card, and moves and scales it as one.
    private let cardHost = NSView()
    private let cardMask = CALayer()
    private let cardShadow = CALayer()
    private var openingTransform = CATransform3DIdentity
    /// The page behind the card, which dims and steps back.
    private weak var pageBehind: NSView?
    private var isClosingAnimated = false
    private var findQuery = ""
    private var isFindPresented = false
    private var findMatchCount: Int?
    private var findActiveOrdinal: Int?
    private var findFocusRequest = 0
    /// A typed query waits for its first match to be selected.
    private var findSelectsFirstMatch = false
    private var searchObservation: AnyCancellable?
    private var isHandingAddressToSearch = false
    /// The address the field held when it took the keyboard.
    private var untouchedEditingAddress: String?

    /// The page's zoom in percent, one of the browser's steps.
    var zoomPercent: Int {
        guard let level = onReadZoomLevel?() else { return requestedZoomPercent }
        return BrowserChromeModel.zoomPercent(forLevel: level) ?? requestedZoomPercent
    }

    /// The engine keeps a loading page from taking the keys meanwhile.
    @objc var isEditingAddress: Bool { hostLabel.currentEditor() != nil }

    /// The card on screen, without the clear part of the panel.
    var cardScreenFrame: NSRect {
        isStandalone ? frame : convertToScreen(cardHost.convert(cardHost.bounds, to: nil))
    }

    // MARK: Find

    /// Find works once the page can search.
    @objc var canFind: Bool { onFind != nil }

    @objc var canStepThroughFindMatches: Bool {
        isFindPresented && !findQuery.isEmpty && findMatchCount != 0
    }

    /// The page has an address to copy.
    @objc var canCopyLink: Bool { !currentURLString.isEmpty && currentURLString != "about:blank" }

    /// The page's address, for the search to open with.
    var addressForEditing: String {
        currentURLString == "about:blank" ? "" : currentURLString
    }

    var canZoom: Bool { onSetZoomLevel != nil }

    var canViewSource: Bool {
        onNavigate != nil && currentURLString.hasPrefix("http")
    }

    var searchProfile: BrowserProfileSettings? {
        guard let profile = profilesProvider?().first(where: { $0.cachePath == profileCachePath }) else { return nil }
        return profilePreferences?.profileSettings(for: profile.directory)
    }

    /// The app answers with a search over the page; without it the field edits inline.
    private var canSearchAddress: Bool {
        isStandalone && NSApp.target(forAction: Self.searchAddressAction, to: nil, from: self) != nil
    }

    init(contentRect: NSRect, standalone: Bool, pasteboard: NSPasteboard = .general) {
        self.pasteboard = pasteboard
        self.isStandalone = standalone
        super.init(
            contentRect: contentRect,
            styleMask: standalone
                ? [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
                : [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false,
        )
        isReleasedWhenClosed = false
        if standalone {
            titlebarAppearsTransparent = true
            titleVisibility = .hidden
            isFloatingPanel = false
            hidesOnDeactivate = false
            minSize = NSSize(width: 480, height: 360)
            closeButton.isHidden = true
            animationBehavior = .none
        } else {
            isOpaque = false
            backgroundColor = .clear
            hasShadow = false
            animationBehavior = .none
        }
        isMovableByWindowBackground = false
        card.material = .windowBackground
        card.state = .active
        card.wantsLayer = true
        card.layer?.cornerRadius = standalone ? 0 : Self.cornerRadius
        card.layer?.masksToBounds = true
        card.autoresizingMask = [.width, .height]
        if standalone {
            card.frame = NSRect(origin: .zero, size: contentRect.size)
            contentView = card
        } else {
            let content = NSView(frame: NSRect(origin: .zero, size: contentRect.size))
            contentView = content
            cardHost.frame = content.bounds
            cardHost.autoresizingMask = [.width, .height]
            cardHost.wantsLayer = true
            content.addSubview(cardHost)
            card.frame = cardHost.bounds
            cardHost.addSubview(card)
        }
        for view in [closeButton, hostLabel, splitButton, openButton, hostView, linkStatus, findBar, permissionPrompt] {
            card.addSubview(view)
        }
        if standalone {
            addressPill.fillColor = NSColor.labelColor.withAlphaComponent(0.08)
            addressPill.strokeWidth = 0
            addressPill.cornerRadius = 8
            card.addSubview(addressPill, positioned: .below, relativeTo: hostLabel)
            addressSymbol.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: 13, weight: .medium))
            addressSymbol.contentTintColor = BrowserChromeColors.secondaryText
            addressSymbol.setAccessibilityElement(false)
            addressPill.addSubview(addressSymbol)
            addressPill.addSubview(copyLinkButton)
            addressPill.addSubview(extensionsButton)
            // The page joins the browser window's page in a Split View.
            addressPill.addSubview(splitButton)
            extensionsButton.onAction = { [weak self] in
                guard let self else { return }
                NSApp.sendAction(Selector(("showSmallWindowExtensions:")), to: nil, from: self)
            }
            extensionsButton.setAccessibilityIdentifier("browser.peek.extensions")
            copyLinkButton.onAction = { [weak self] in self?.copyLink() }
            copyLinkButton.setAccessibilityIdentifier("browser.peek.copy-link")
            copyLinkButton.tooltipShortcut = BrowserShortcutStore().shortcut(for: .copyLink)
            card.addSubview(openInButton)
            card.addSubview(profileButton)
            profileButton.isHidden = true
            profileButton.onAction = { [weak self] in self?.showProfileMenu() }
            profileButton.setAccessibilityIdentifier("browser.peek.profile")
            card.addSubview(windowControls)
            openInButton.onOpen = { [weak self] in self?.onOpenInTab?() }
            openInButton.onShowMenu = { [weak self] in self?.showOpenInMenu() }
            openInButton.setAccessibilityIdentifier("browser.peek.open-in")
            openButton.isHidden = true
            card.onResize = { [weak self] in self?.layoutStandaloneBar() }
        }
        findBar.queryField.focusPermission = { [weak self] in self?.isFindPresented == true }
        findBar.onQueryChanged = { [weak self] in self?.findQueryDidChange($0) }
        findBar.onNext = { [weak self] in self?.findNext() }
        findBar.onPrevious = { [weak self] in self?.findPrevious() }
        findBar.onDismiss = { [weak self] in self?.dismissFind() }
        permissionPrompt.isHidden = true
        permissionPrompt.autoresizingMask = [.maxXMargin, .minYMargin]
        permissionPrompt.onAnswer = { [weak self] id, allowed in self?.onSitePermissionAnswer?(id, allowed) }
        permissionPrompt.onDismiss = { [weak self] id in self?.onSitePermissionAnswer?(id, nil) }
        hostLabel.alignment = .center
        hostLabel.lineBreakMode = .byTruncatingMiddle
        hostLabel.font = .systemFont(ofSize: 12, weight: .medium)
        hostLabel.textColor = BrowserChromeColors.secondaryText
        hostLabel.isBordered = false
        hostLabel.drawsBackground = false
        hostLabel.focusRingType = .none
        hostLabel.cell?.usesSingleLineMode = true
        hostLabel.cell?.isScrollable = true
        hostLabel.isEditable = standalone
        hostLabel.isSelectable = standalone
        hostLabel.placeholderString = standalone ? BrowserStrings.peekAddressPlaceholder : nil
        hostLabel.delegate = self
        hostLabel.onFocus = { [weak self] in
            guard let self else { return }
            // Only a click hands the address over; the window taking the keyboard
            // focuses the field too.
            guard canSearchAddress, NSApp.currentEvent?.type == .leftMouseDown else {
                beginEditingAddress()
                return
            }
            // The address opens in the search over the page, selected.
            DispatchQueue.main.async {
                // The search takes the keyboard, not the page.
                self.isHandingAddressToSearch = true
                self.makeFirstResponder(nil)
                self.isHandingAddressToSearch = false
                self.update(urlString: self.currentURLString)
                self.searchAddress()
            }
        }
        hostLabel.setAccessibilityIdentifier("browser.peek.address")
        closeButton.onAction = { [weak self] in self?.onClose?() }
        openButton.onAction = { [weak self] in self?.onOpenInTab?() }
        splitButton.onAction = { [weak self] in self?.onOpenInSplitView?() }
        splitButton.setAccessibilityIdentifier("browser.peek.open-in-split")
        closeButton.setAccessibilityIdentifier("browser.peek.close")
        openButton.setAccessibilityIdentifier("browser.peek.open-in-tab")
        openInMenu.delegate = self
        openInMenu.autoenablesItems = false
        openButton.menu = openInMenu
        hostView.setAccessibilityIdentifier("browser.peek.page")
        setAccessibilityIdentifier("browser.peek")
        layoutCard()
    }

    /// The Chrome engine's hidden window rides along with the small window's page too.
    override func addChildWindow(_ childWindow: NSWindow, ordered place: NSWindow.OrderingMode) {
        BrowserEngineHostWindow.hideFromAccessibility(childWindow)
        super.addChildWindow(childWindow, ordered: place)
    }

    override func becomeKey() {
        super.becomeKey()
        onActivation?()
        // The window's Space may have changed while this one was in the back.
        refreshOpenInTitle()
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53, !isStandalone {
            onClose?()
            return
        }
        super.keyDown(with: event)
    }

    override func cancelOperation(_: Any?) {
        if !isStandalone {
            onClose?()
        }
    }

    /// Close Window and Command-W reach the card without a title bar button.
    override func performClose(_: Any?) {
        onClose?()
    }

    /// A small window's close button closes the window itself; its page and
    /// session close with it, as with Close Window.
    override func close() {
        guard let onClose else {
            super.close()
            return
        }
        onClose()
    }

    /// A background app can receive a key event addressed to its panel without having a key window.
    static func zoomTarget(keyWindow: NSWindow?, event: NSEvent?) -> BrowserPeekPanel? {
        if let keyWindow {
            return (keyWindow as? BrowserPeekPanel).flatMap { $0.canZoom ? $0 : nil }
        }
        guard let event, event.type == .keyDown, let panel = event.window as? BrowserPeekPanel,
              panel.canZoom, panel.isVisible, !panel.isClosingAnimated, !panel.isMiniaturized,
              panel.attachedSheet == nil, NSApp.modalWindow == nil else { return nil }
        return panel
    }

    /// The card's frame for a parent window, centered over its content.
    static func frame(over window: NSWindow, page: NSView? = nil) -> NSRect {
        if let page, page.window === window {
            let area = window.convertToScreen(page.convert(page.bounds, to: nil))
            let width = (area.width * pageWidthFraction).rounded()
            let height = area.height - 4
            return NSRect(x: area.midX - width / 2, y: area.midY - height / 2, width: width, height: height).integral
        }
        let parent = window.frame
        let width = (parent.width * windowFraction).rounded()
        let height = (parent.height * windowFraction).rounded()
        return NSRect(x: parent.midX - width / 2, y: parent.midY - height / 2, width: width, height: height).integral
    }

    /// A small window sits in the top right corner of the screen, where its address bar appeared.
    static func standaloneFrame(in screen: NSRect) -> NSRect {
        let margin = BrowserLittleWindowLauncher.screenMargin
        let size = NSSize(
            width: min(max((screen.width * standaloneScreenFraction.width).rounded(), 820), screen.width - 80),
            height: min(max((screen.height * standaloneScreenFraction.height).rounded(), 640), screen.height - 80),
        )
        return NSRect(
            x: screen.maxX - margin - size.width,
            y: screen.maxY - margin - size.height,
            width: size.width,
            height: size.height,
        )
        .integral
    }

    @objc(presentStandalone) static func presentStandalone() -> BrowserPeekPanel {
        let screen = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)
        let panel = BrowserPeekPanel(contentRect: standaloneFrame(in: screen), standalone: true)
        // An empty page paints white before it has anything to show.
        panel.hostView.wantsLayer = true
        panel.hostView.alphaValue = 0
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak panel] in panel?.hostView.alphaValue = 1 }
        // A copy started with --no-activate keeps the small window behind other apps, as its other windows.
        guard BrowserWindowPresentation.current.activatesApplication else {
            panel.orderBack(nil)
            return panel
        }
        panel.makeKeyAndOrderFront(nil)
        // The window would focus the address field; the page takes the keys.
        panel.focusPage()
        NSApp.activate(ignoringOtherApps: true)
        return panel
    }

    /// The panel covers the parent window and its clear part lets clicks through, so
    /// the card can grow beyond its final size without resizing the page in it.
    @objc(presentOverWindow:page:) static func present(over window: NSWindow, page: NSView?) -> BrowserPeekPanel {
        let cardFrame = frame(over: window, page: page)
        let panel = BrowserPeekPanel(contentRect: window.frame, standalone: false)
        window.addChildWindow(panel, ordered: .above)
        panel.setFrame(window.frame, display: false)
        panel.takePageBehind(page, in: window)
        panel.placeCard(screenFrame: cardFrame)
        panel.makeKeyAndOrderFront(nil)
        panel.watchParent(window)
        panel.animateOpening(from: NSEvent.mouseLocation)
        return panel
    }

    static func present(over window: NSWindow) -> BrowserPeekPanel {
        present(over: window, page: nil)
    }

    static func profileChangeAlert(name: String) -> BrowserAlert {
        let alert = BrowserAlert()
        alert.alertStyle = .warning
        alert.messageText = BrowserStrings.smallWindowProfileChangeTitle(name)
        alert.informativeText = BrowserStrings.smallWindowProfileChangeMessage
        alert.addButton(withTitle: BrowserStrings.profileMoveSpaceConfirm)
        alert.addButton(withTitle: BrowserStrings.profileMoveCancel, role: .cancel)
        alert.showsSuppressionButton = true
        alert.suppressionButton?.title = BrowserStrings.profileMoveDontAsk
        return alert
    }

    func makeSearchModel() -> BrowserCommandBarModel {
        let navigate: (String) -> Void = { [weak self] in self?.onNavigate?($0) }
        if let owner = searchOwner, !owner.isIncognito,
           owner.profileDirectories?.cachePath(owner.activeProfileID) == profileCachePath
        {
            return owner.makeLittleWindowSearchModel(profile: searchProfile, navigate: navigate)
        }
        // Private, sign-in and detached pages can navigate without consulting another
        // profile's history, recent tabs, removal handler or search suggestions.
        let engine = searchProfile?.searchEngine ?? BrowserUserPreferencesStore().searchEngine
        return BrowserCommandBarModel(
            suggestionProvider: BrowserGoogleSuggestionService(),
            allowsSharedFavicons: false,
            navigationResolver: BrowserNavigationResolver(searchEngineProvider: { engine }),
            remoteSuggestionsEnabledProvider: { false },
            instantAnswersEnabledProvider: { false },
            aiSearchEnabledProvider: { false },
            submitHandler: navigate,
        )
    }

    /// Typed text becomes a URL or a search with the chosen search engine.
    func resolvedURLString(for input: String) -> String? {
        let engine = searchProfile?.searchEngine ?? BrowserUserPreferencesStore().searchEngine
        let resolver = BrowserNavigationResolver(searchEngineProvider: { engine })
        return resolver.resolve(input).map { resolution in
            BrowserInternalURLNormalizer.canonicalURLString(for: resolution.resolvedURLString)
                ?? resolution.resolvedURLString
        }
    }

    /// Extensions act on the focused window's page, so this window takes the keyboard first.
    @objc func focusPageForExtension() {
        focusPage()
    }

    func navigate(_ command: NavigationCommand) {
        onNavigationCommand?(command.rawValue)
    }

    /// View Source shows the page's source in the card itself.
    @discardableResult func viewSource() -> Bool {
        guard canViewSource else { return false }
        onNavigate?("view-source:" + currentURLString)
        return true
    }

    /// The small window, centered on the main screen.
    /// The page has started to arrive, so its first paint is near.
    @objc func revealPage() {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in self?.hostView.alphaValue = 1 }
    }

    @objc(updateWithURLString:) func update(urlString: String) {
        currentURLString = urlString
        let host = URL(string: urlString)?.host.map(BrowserURLDisplayFormatter.hostDisplayString(forHost:))
        let display = urlString == "about:blank" ? "" : host ?? BrowserURLDisplayFormatter.displayString(for: urlString)
        hostView.setAccessibilityLabel(display)
        // An empty window's field that took the keyboard, still empty, gives way to the page that arrived.
        if let editor = hostLabel.currentEditor(), urlString != "about:blank",
           untouchedEditingAddress == "", editor.string.isEmpty
        {
            untouchedEditingAddress = nil
            focusPage()
        }
        if hostLabel.currentEditor() == nil {
            hostLabel.stringValue = display
        }
    }

    /// The small window's address field takes the keyboard with the address selected.
    @objc func focusAddressField() {
        guard isStandalone else { return }
        if canSearchAddress {
            searchAddress()
        } else {
            makeFirstResponder(hostLabel)
        }
    }

    /// `⌘L` edits the small window's address, `⌘O` opens the page as a tab and
    /// `⇧⌘O` shows Open In. The app asks before its own shortcuts.
    @objc func handleShortcut(_ event: NSEvent) -> Bool {
        let modifiers = event.modifierFlags
            .intersection(.deviceIndependentFlagsMask)
            .subtracting([.capsLock, .numericPad, .function])
        guard event.type == .keyDown, modifiers == .command || modifiers == [.command, .shift] else { return false }
        switch (event.keyCode, modifiers == .command) {
        case (37, true) where isStandalone:
            focusAddressField()
            return true
        case (31, true):
            onOpenInTab?()
            return true
        case (31, false):
            showOpenInMenu()
            return true
        default:
            return false
        }
    }

    func showOpenInMenu() {
        if isStandalone {
            showSpacePicker()
            return
        }
        let anchor: NSView = isStandalone ? openInButton : openButton
        // Below the anchor, whichever way its coordinates run.
        let below = anchor.isFlipped ? anchor.bounds.height + 4 : -4
        openInMenu.popUp(positioning: nil, at: NSPoint(x: 0, y: below), in: anchor)
    }

    func showSpacePicker() {
        spacePicker?.removeFromSuperview()
        let picker = BrowserPeekSpacePicker(spaces: spacesProvider?() ?? [])
        picker.onChoose = { [weak self] id in
            self?.dismissSpacePicker()
            self?.onOpenInSpace?(id)
        }
        picker.onDismiss = { [weak self] in self?.dismissSpacePicker() }
        let size = picker.preferredSize
        let bounds = card.bounds
        picker.frame = NSRect(
            x: bounds.maxX - 4 - size.width,
            y: bounds.maxY - 4 - size.height,
            width: size.width,
            height: size.height,
        )
        picker.autoresizingMask = [.minXMargin, .minYMargin]
        card.addSubview(picker, positioned: .above, relativeTo: nil)
        spacePicker = picker
        makeFirstResponder(picker.searchField)
        // A click anywhere else in the window closes it.
        spacePickerMonitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) {
            [weak self] event in
            guard let self, let picker = spacePicker, event.window === self else { return event }
            if !picker.bounds.contains(picker.convert(event.locationInWindow, from: nil)) {
                dismissSpacePicker()
            }
            return event
        }
    }

    func dismissSpacePicker() {
        spacePicker?.removeFromSuperview()
        spacePicker = nil
        if let spacePickerMonitor {
            NSEvent.removeMonitor(spacePickerMonitor)
            self.spacePickerMonitor = nil
        }
    }

    /// Names the Space a page opens in from the small window.
    @objc func refreshOpenInTitle() {
        guard isStandalone else { return }
        let spaces = spacesProvider?() ?? []
        openInButton.spaceTitle = (spaces.first(where: \.isSelected) ?? spaces.first)?.title
        layoutCard()
    }

    /// Shown with more than one profile; its tooltip names the page's.
    @objc func refreshProfileButton() {
        guard isStandalone else { return }
        let profiles = profilesProvider?() ?? []
        let hidden = profiles.count < 2
        let current = profiles.first { $0.cachePath == profileCachePath }
        profileButton.tooltipTitle = current.map { BrowserStrings.smallWindowProfileTooltip($0.name) }
        profileButton.setAccessibilityValue(current?.name)
        if profileButton.isHidden != hidden {
            profileButton.isHidden = hidden
            layoutCard()
        }
    }

    /// The profiles, the page's checked; another one asks first while Settings say so, then moves the page.
    func showProfileMenu() {
        let profiles = profilesProvider?() ?? []
        guard profiles.count > 1 else { return }
        let menu = BrowserNativeMenus.menu()
        let header = NSMenuItem(title: BrowserStrings.smallWindowProfileMenuTitle, action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for profile in profiles {
            let item = BrowserNativeMenus.add(profile.name, to: menu) { [weak self] in
                self?.confirmProfileChange(to: profile)
            }
            item.state = profile.cachePath == profileCachePath ? .on : .off
        }
        let anchor = profileButton
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: anchor.isFlipped ? anchor.bounds.height + 4 : -4), in: anchor)
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        guard menu === openInMenu else { return }
        menu.removeAllItems()
        let header = NSMenuItem(title: BrowserStrings.peekOpenInMenuTitle, action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for space in spacesProvider?() ?? [] {
            let item = BrowserNativeMenuItem(space.title) { [weak self] in self?.onOpenInSpace?(space.id) }
            item.image = BrowserIconImage.image(named: space.systemImageName, pointSize: 13)
            menu.addItem(item)
        }
    }

    func control(_: NSControl, textView _: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            let input = hostLabel.stringValue
            endEditingAddress()
            if let urlString = resolvedURLString(for: input) {
                update(urlString: urlString)
                onNavigate?(urlString)
            }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            endEditingAddress()
            return true
        default:
            return false
        }
    }

    func controlTextDidEndEditing(_: Notification) {
        update(urlString: currentURLString)
    }

    /// A prompt from the page's sign-in or checkout, over its top right corner.
    func hostPrompt(_ prompt: NSView, height: CGFloat) {
        guard let parent = hostView.superview else { return }
        let page = hostView.frame
        let width = min(BrowserPasswordPromptView.width, max(page.width - 24, 0))
        parent.addSubview(prompt, positioned: .above, relativeTo: nil)
        prompt.frame = NSRect(x: page.maxX - 12 - width, y: page.maxY - 12 - height, width: width, height: height)
        prompt.autoresizingMask = [.minXMargin, .minYMargin]
    }

    /// Shows the page's oldest waiting request, or hides the prompt for nil.
    func showSitePermissionRequest(_ request: BrowserSitePermissionRequest?) {
        guard let request else {
            permissionPrompt.clear()
            return
        }
        permissionPrompt.update(request: request)
        permissionPrompt.isHidden = !isStandalone && parent == nil
        let page = hostView.frame
        let height = permissionPrompt.fittingHeight
        permissionPrompt.frame = NSRect(
            x: page.minX + 12,
            y: page.maxY - 12 - height,
            width: min(BrowserSitePermissionPromptView.width, max(page.width - 24, 0)),
            height: height,
        )
    }

    /// Chrome checks the main browser window before selecting this page for permission prompts.
    /// A standalone panel has no parent, but its tab controller still owns the browser window.
    @objc(chromeActivationWindowForOwner:) func chromeActivationWindow(for owner: NSWindow?) -> NSWindow? {
        guard isVisible, !isMiniaturized, !isClosingAnimated,
              let owner, owner !== self, owner.isVisible, !owner.isMiniaturized,
              isStandalone || parent === owner else { return nil }
        return owner
    }

    /// Puts the card away while another tab is shown, keeping its page.
    @objc func hideForOtherTab() {
        updateLinkStatus(nil)
        permissionPrompt.isHidden = true
        stopWatchingParent()
        restorePageBehind()
        parent?.removeChildWindow(self)
        orderOut(nil)
    }

    /// Brings the card back over its tab, without the opening motion.
    @objc(showAgainOverWindow:page:) func showAgain(over window: NSWindow, page: NSView?) {
        window.addChildWindow(self, ordered: .above)
        setFrame(window.frame, display: false)
        takePageBehind(page, in: window)
        placeCard(screenFrame: Self.frame(over: window, page: page))
        if let request = permissionPrompt.request {
            permissionPrompt.clear()
            showSitePermissionRequest(request)
        }
        setPageBehind(dimmed: true, animated: false)
        makeKeyAndOrderFront(nil)
        watchParent(window)
    }

    @objc func dismiss() {
        permissionPrompt.clear()
        stopWatchingParent()
        restorePageBehind()
        parent?.removeChildWindow(self)
        orderOut(nil)
    }

    /// Closes the card back into its strip, then runs `completion` with the page out
    /// of view. A small window and Reduce Motion close at once.
    @objc func dismiss(completion: @escaping @MainActor @Sendable () -> Void) {
        permissionPrompt.clear()
        guard !isStandalone, isVisible, !isClosingAnimated,
              !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        else {
            dismiss()
            completion()
            return
        }
        isClosingAnimated = true
        stopWatchingParent()
        DispatchQueue.main.asyncAfter(deadline: .now() + BrowserChromeLayout.peekCloseDelay) { [weak self] in
            guard let self else {
                completion()
                return
            }
            let duration = animateClosing()
            DispatchQueue.main.asyncAfter(deadline: .now() + duration) { [weak self] in
                self?.dismiss()
                completion()
            }
        }
    }

    /// Command-F: shows the find bar with its last query selected.
    @objc func presentFind() {
        guard canFind else { return }
        isFindPresented = true
        findFocusRequest += 1
        findSelectsFirstMatch = false
        if !findQuery.isEmpty {
            onFind?(findQuery, true, false)
        }
        refreshFind()
    }

    @objc func findNext() {
        guard canStepThroughFindMatches else { return }
        onFind?(findQuery, true, true)
    }

    @objc func findPrevious() {
        guard canStepThroughFindMatches else { return }
        onFind?(findQuery, false, true)
    }

    @objc func updateFindResult(count: Int, activeOrdinal: Int, finalUpdate: Bool) {
        guard isFindPresented, !findQuery.isEmpty else { return }
        if finalUpdate || count > 0 {
            findMatchCount = max(count, 0)
        }
        if activeOrdinal > 0 {
            findActiveOrdinal = activeOrdinal
            findSelectsFirstMatch = false
        } else if finalUpdate, count > 0, findSelectsFirstMatch {
            // Chromium counts a new query's matches in a page that never had focus but
            // selects none of them; a step selects the first.
            findSelectsFirstMatch = false
            onFind?(findQuery, true, true)
        }
        refreshFind()
    }

    /// New Tab: a command bar over the page, closed by Escape, × or a result.
    func presentSearch(model: BrowserCommandBarModel, initialQuery: String = "") {
        dismissSearch()
        let bar = BrowserCommandBarNSView(model: model)
        bar.configure(blockedLeadingInset: 0, style: .standard, faviconCandidate: nil)
        bar.showsCloseButton = true
        bar.selectsTextOnFocus = !initialQuery.isEmpty
        // As wide as the small window bar, centered on the whole window.
        bar.panelWidthLimit = BrowserLittleWindowLauncher.barWidth
        bar.frame = card.bounds
        bar.autoresizingMask = [.width, .height]
        card.addSubview(bar, positioned: .above, relativeTo: nil)
        searchBar = bar
        searchObservation = model.$isPresented
            .dropFirst()
            .filter { !$0 }
            .sink { [weak self] _ in
                DispatchQueue.main.async { self?.dismissSearch() }
            }
        model.present(initialQuery: initialQuery, pageTitle: initialQuery.isEmpty ? nil : title)
    }

    /// Zoom In, Zoom Out (`step` 1 and -1) and Actual Size (0) for the card's
    /// page, with the same note as in a browser window at the window's top right.
    func zoom(step: Int) {
        guard let onSetZoomLevel else { return }
        let steps = BrowserChromeModel.zoomPercentages
        let current = zoomPercent
        let next: Int? =
            switch step {
            case 0: 100
            case 1...: steps.first { $0 > current }
            default: steps.last { $0 < current }
            }
        guard let next else { return }
        requestedZoomPercent = next
        onSetZoomLevel(log(Double(next) / 100) / log(1.2))
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        copiedToast.isDark = dark
        copiedToast.fill = dark ? NSColor(white: 0.17, alpha: 1) : NSColor(white: 0.93, alpha: 1)
        copiedToast.showZoom(percent: next)
        layoutCopiedToast()
    }

    /// Copy Link and Copy URL: the page's address, with the same note as in a
    /// browser window at the card's top right.
    @discardableResult func copyLink(asMarkdown: Bool = false) -> Bool {
        guard canCopyLink else { return false }
        let address = BrowserTrackingParameters.cleaned(currentURLString)
        let text = asMarkdown ? BrowserMarkdownLink.text(title: title, urlString: address) : address
        pasteboard.clearContents()
        guard pasteboard.setString(text, forType: .string) else { return false }
        if let url = URL(string: address) {
            // In the small window's colors, like its bar.
            let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            copiedToast.isDark = dark
            copiedToast.fill = dark ? NSColor(white: 0.17, alpha: 1) : NSColor(white: 0.93, alpha: 1)
            copiedToast.showCopiedURL(url, cleaned: address != currentURLString)
            layoutCopiedToast()
        }
        return true
    }

    /// The page's status text, usually the address of the link under the pointer;
    /// nil or empty hides it.
    @objc(updateLinkStatus:) func updateLinkStatus(_ status: String?) {
        guard status == nil || isStandalone || parent != nil else { return }
        let status = status?.isEmpty == false ? status : nil
        let page = hostView.frame
        let inset = Self.linkStatusInset
        let width = linkStatus.update(status: status, maximumWidth: max(page.width * 0.6, 1))
        guard status != nil else { return }
        linkStatus.frame = NSRect(
            x: page.minX + inset,
            y: page.minY + inset,
            width: width,
            height: Self.linkStatusHeight,
        )
        linkStatus.cornerRadius = Self.linkStatusHeight / 2
        linkStatus.autoresizingMask = [.maxXMargin, .maxYMargin]
    }

    private func confirmProfileChange(to profile: BrowserPeekProfile) {
        guard let preferences = profilePreferences, profile.cachePath != profileCachePath else { return }
        let address = currentURLString
        guard preferences.confirmsProfileMoves else {
            onChangeProfile?(profile)
            return
        }
        let alert = Self.profileChangeAlert(name: profile.name)
        alert.beginSheetModal(for: self) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self, currentURLString == address,
                  profilesProvider?().contains(where: { $0.cachePath == profile.cachePath }) == true else { return }
            if alert.suppressionButton?.state == .on {
                preferences.confirmsProfileMoves = false
            }
            onChangeProfile?(profile)
        }
    }

    private func searchAddress() {
        NSApp.sendAction(Self.searchAddressAction, to: nil, from: self)
    }

    private func dismissSearch() {
        searchObservation = nil
        guard let bar = searchBar else { return }
        searchBar = nil
        bar.removeFromSuperview()
        focusPage()
    }

    private func layoutCopiedToast() {
        let bounds = card.bounds
        let inset = copiedToast.pageCornerInset ?? CGSize(width: 9, height: 8)
        copiedToast.frame = NSRect(
            x: bounds.width - copiedToast.preferredWidth - inset.width,
            y: bounds.height - inset.height - copiedToast.preferredHeight,
            width: copiedToast.preferredWidth,
            height: copiedToast.preferredHeight,
        )
        copiedToast.autoresizingMask = [.minXMargin, .minYMargin]
        card.addSubview(copiedToast, positioned: .above, relativeTo: nil)
    }

    private func placeCard(screenFrame: NSRect) {
        guard let content = contentView else { return }
        let local = content.convert(convertFromScreen(screenFrame), from: nil)
        cardHost.autoresizingMask = []
        cardHost.frame = local
        card.frame = cardHost.bounds
        layoutCard()
        cardMask.backgroundColor = NSColor.black.cgColor
        cardMask.cornerRadius = Self.cornerRadius
        cardMask.anchorPoint = .zero
        cardMask.frame = cardHost.bounds
        cardHost.layer?.mask = cardMask
        cardHost.layer?.masksToBounds = false
        cardShadow.frame = local
        cardShadow.shadowColor = NSColor.black.cgColor
        cardShadow.shadowOpacity = 0.3
        cardShadow.shadowRadius = 24
        cardShadow.shadowOffset = CGSize(width: 0, height: -8)
        cardShadow.shadowPath = CGPath(
            roundedRect: CGRect(origin: .zero, size: local.size),
            cornerWidth: Self.cornerRadius,
            cornerHeight: Self.cornerRadius,
            transform: nil,
        )
        content.wantsLayer = true
        if cardShadow.superlayer == nil, let hostLayer = cardHost.layer {
            content.layer?.insertSublayer(cardShadow, below: hostLayer)
        }
    }

    /// The strip the card grows from: the card's top, wide as the page, around the pointer.
    private func stripTransform(pointer: NSPoint) -> CATransform3D {
        guard let page = pageBehind, let pageWindow = page.window else { return CATransform3DIdentity }
        let area = pageWindow.convertToScreen(page.convert(page.bounds, to: nil))
        let size = cardHost.bounds.size
        let scale = size.width > 0 ? max(area.width / size.width, 1) : 1
        let onScreen = cardScreenFrame
        let halfStrip = Self.stripHeight * scale / 2
        let target = min(max(pointer.y, area.minY + halfStrip), area.maxY - halfStrip - 4)
        let center = CGPoint(x: size.width / 2, y: size.height / 2)
        // The strip's middle, in the card, before any transform.
        let stripMiddle = size.height - Self.stripHeight / 2
        let dy = (target - onScreen.minY) - (center.y + scale * (stripMiddle - center.y))
        var transform = CATransform3DMakeTranslation(0, dy, 0)
        transform = CATransform3DTranslate(transform, center.x, center.y, 0)
        transform = CATransform3DScale(transform, scale, scale, 1)
        return CATransform3DTranslate(transform, -center.x, -center.y, 0)
    }

    private func pageTransform(_ page: NSView) -> CATransform3D {
        let center = CGPoint(x: page.bounds.midX, y: page.bounds.midY)
        var transform = CATransform3DMakeTranslation(center.x, center.y, 0)
        transform = CATransform3DScale(transform, Self.pageScale, Self.pageScale, 1)
        return CATransform3DTranslate(transform, -center.x, -center.y, 0)
    }

    private func spring(
        _ keyPath: String,
        from: Any?,
        to: Any?,
        _ parameters: (stiffness: CGFloat, damping: CGFloat),
    ) -> CASpringAnimation {
        let animation = CASpringAnimation(keyPath: keyPath)
        animation.mass = 1
        animation.stiffness = parameters.stiffness
        animation.damping = parameters.damping
        animation.fromValue = from
        animation.toValue = to
        animation.duration = animation.settlingDuration
        return animation
    }

    private func animateOpening(from pointer: NSPoint) {
        guard let hostLayer = cardHost.layer,
              !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        else {
            setPageBehind(dimmed: true, animated: false)
            return
        }
        let size = cardHost.bounds.size
        let start = stripTransform(pointer: pointer)
        openingTransform = start
        let strip = CGRect(x: 0, y: size.height - Self.stripHeight, width: size.width, height: Self.stripHeight)
        let identity = NSValue(caTransform3D: CATransform3DIdentity)
        hostLayer.add(
            spring("transform", from: NSValue(caTransform3D: start), to: identity, Self.cardOpens),
            forKey: "open",
        )
        cardMask.add(
            spring(
                "bounds",
                from: NSValue(rect: CGRect(origin: .zero, size: strip.size)),
                to: NSValue(rect: CGRect(origin: .zero, size: size)),
                Self.cardOpens,
            ),
            forKey: "open.bounds",
        )
        cardMask.add(
            spring("position", from: NSValue(point: strip.origin), to: NSValue(point: .zero), Self.cardOpens),
            forKey: "open.position",
        )
        cardMask.add(spring("cornerRadius", from: 0, to: Self.cornerRadius, Self.cardOpens), forKey: "open.corner")
        cardShadow.add(spring("shadowOpacity", from: 0, to: 0.3, Self.cardOpens), forKey: "open.shadow")
        setPageBehind(dimmed: true, animated: true)
    }

    /// Returns how long the closing runs.
    private func animateClosing() -> TimeInterval {
        guard let hostLayer = cardHost.layer else { return 0 }
        let size = cardHost.bounds.size
        let end = openingTransform
        let strip = CGRect(x: 0, y: size.height - Self.stripHeight, width: size.width, height: Self.stripHeight)
        let move = spring(
            "transform",
            from: NSValue(caTransform3D: CATransform3DIdentity),
            to: NSValue(caTransform3D: end),
            Self.cardCloses,
        )
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        hostLayer.transform = end
        hostLayer.opacity = 0
        cardShadow.shadowOpacity = 0
        cardMask.bounds = CGRect(origin: .zero, size: strip.size)
        cardMask.position = strip.origin
        cardMask.cornerRadius = 0
        hostLayer.add(move, forKey: "close")
        hostLayer.add(spring("opacity", from: 1, to: 0, Self.cardCloses), forKey: "close.opacity")
        cardMask.add(
            spring(
                "bounds",
                from: NSValue(rect: CGRect(origin: .zero, size: size)),
                to: NSValue(rect: CGRect(origin: .zero, size: strip.size)),
                Self.cardCloses,
            ),
            forKey: "close.bounds",
        )
        cardMask.add(
            spring("position", from: NSValue(point: .zero), to: NSValue(point: strip.origin), Self.cardCloses),
            forKey: "close.position",
        )
        cardMask.add(spring("cornerRadius", from: Self.cornerRadius, to: 0, Self.cardCloses), forKey: "close.corner")
        cardShadow.add(spring("shadowOpacity", from: 0.3, to: 0, Self.cardCloses), forKey: "close.shadow")
        CATransaction.commit()
        setPageBehind(dimmed: false, animated: true)
        return move.settlingDuration
    }

    /// A card may reopen before its predecessor finishes closing over the same host.
    /// Only the new card may change that page's transform or opacity from now on.
    private func takePageBehind(_ page: NSView?, in window: NSWindow) {
        if let page {
            for case let previous as BrowserPeekPanel in window.childWindows ?? []
                where previous !== self && previous.pageBehind === page
            {
                previous.pageBehind = nil
            }
        }
        pageBehind = page
    }

    private func setPageBehind(dimmed: Bool, animated: Bool) {
        guard let page = pageBehind, let layer = page.layer else { return }
        let transform = dimmed ? pageTransform(page) : CATransform3DIdentity
        let opacity: Float = dimmed ? Self.pageOpacity : 1
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if animated {
            // The page moves on the spring the card does not use.
            let parameters = dimmed ? Self.cardCloses : Self.cardOpens
            let fromTransform = layer.presentation()?.transform ?? layer.transform
            let fromOpacity = layer.presentation()?.opacity ?? layer.opacity
            layer.add(
                spring(
                    "transform",
                    from: NSValue(caTransform3D: fromTransform),
                    to: NSValue(caTransform3D: transform),
                    parameters,
                ),
                forKey: "peek.page",
            )
            layer.add(spring("opacity", from: fromOpacity, to: opacity, parameters), forKey: "peek.page.opacity")
        }
        layer.transform = transform
        layer.opacity = opacity
        CATransaction.commit()
    }

    private func restorePageBehind() {
        guard let layer = pageBehind?.layer else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if !isClosingAnimated {
            layer.removeAnimation(forKey: "peek.page")
            layer.removeAnimation(forKey: "peek.page.opacity")
        }
        layer.transform = CATransform3DIdentity
        layer.opacity = 1
        CATransaction.commit()
        pageBehind = nil
    }

    private func beginEditingAddress() {
        guard isStandalone else { return }
        let address = currentURLString == "about:blank" ? "" : currentURLString
        untouchedEditingAddress = address
        if let editor = hostLabel.currentEditor() {
            editor.string = address
            editor.selectAll(nil)
        } else {
            hostLabel.stringValue = address
        }
    }

    private func endEditingAddress() {
        guard !isHandingAddressToSearch else { return }
        focusPage()
        update(urlString: currentURLString)
    }

    private func findQueryDidChange(_ query: String) {
        findQuery = query
        findMatchCount = nil
        findActiveOrdinal = nil
        findSelectsFirstMatch = !query.isEmpty
        if query.isEmpty {
            onStopFinding?()
        } else {
            // A new query selects its first match.
            onFind?(query, true, true)
        }
        refreshFind()
    }

    private func dismissFind() {
        guard isFindPresented else { return }
        isFindPresented = false
        findMatchCount = nil
        findActiveOrdinal = nil
        onStopFinding?()
        refreshFind()
        focusPage()
    }

    private func refreshFind() {
        findBar.update(
            query: findQuery,
            isPresented: isFindPresented,
            canStep: canStepThroughFindMatches,
            result: BrowserFindBarNSView.result(query: findQuery, count: findMatchCount, active: findActiveOrdinal),
            focusRequestID: findFocusRequest,
            blockedLeadingInset: 0,
        )
    }

    /// The engine focuses its page; until the page attaches, the window keeps the keys.
    private func focusPage() {
        makeFirstResponder(nil)
        onFocusPage?()
    }

    /// The bar keeps its place on resize; the small window leaves room for the
    /// traffic lights instead of a Close button.
    private func layoutCard() {
        if isStandalone {
            layoutStandaloneBar()
            return
        }
        let bounds = card.bounds
        let size = BrowserChromeLayout.sidebarCurrentURLButtonSize
        let y = bounds.height - Self.barHeight + ((Self.barHeight - size) / 2).rounded()
        closeButton.frame = NSRect(x: 6, y: y, width: size, height: size)
        openButton.frame = NSRect(x: bounds.width - 6 - size, y: y, width: size, height: size)
        splitButton.frame = NSRect(x: openButton.frame.minX - 2 - size, y: y, width: size, height: size)
        let labelX = isStandalone ? 78 : closeButton.frame.maxX + 8
        let trailing = isStandalone ? openButton.frame.minX : splitButton.frame.minX
        hostLabel.frame = NSRect(
            x: labelX,
            y: bounds.height - Self.barHeight + (Self.barHeight - 16) / 2,
            width: max(trailing - 8 - labelX, 0),
            height: 16,
        )
        hostView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: max(bounds.height - Self.barHeight, 0))
        findBar.frame = hostView.frame
        findBar.autoresizingMask = [.width, .height]
        closeButton.autoresizingMask = [.maxXMargin, .minYMargin]
        openButton.autoresizingMask = [.minXMargin, .minYMargin]
        splitButton.autoresizingMask = [.minXMargin, .minYMargin]
        hostLabel.autoresizingMask = [.width, .minYMargin]
        hostView.autoresizingMask = [.width, .height]
    }

    /// Traffic lights, the address pill, then Open in at the trailing edge.
    private func layoutStandaloneBar() {
        let bounds = card.bounds
        let bar = Self.standaloneBarHeight
        let top = bounds.height - bar
        let pillX: CGFloat = 83
        let profileSize = BrowserChromeLayout.sidebarCurrentURLButtonSize
        let available = bounds.width - pillX - 9 - (profileButton.isHidden ? 0 : profileSize + 6) - 8
        let trailing = 4 + (profileSize + 2) * 3
        let minimumPill = 32 + 92 + trailing
        let limit = max(0, min(available - minimumPill, floor(available * 0.45), 320))
        openInButton.showsShortcut = limit >= 200
        let buttonWidth = min(openInButton.preferredWidth, limit)
        openInButton.frame = NSRect(x: bounds.width - 8 - buttonWidth, y: top + 10, width: buttonWidth, height: 29)
        openInButton.autoresizingMask = [.minXMargin, .minYMargin]
        profileButton.frame = NSRect(
            x: openInButton.frame.minX - 6 - profileSize,
            y: top + 10 + (29 - profileSize) / 2,
            width: profileSize,
            height: profileSize,
        )
        profileButton.autoresizingMask = [.minXMargin, .minYMargin]
        let pillEnd = profileButton.isHidden ? openInButton.frame.minX : profileButton.frame.minX
        // Level with the address, where a browser window's sidebar has them.
        windowControls.frame = NSRect(
            x: Self.standaloneWindowControlsLeading,
            y: top,
            width: BrowserWindowControlsLayout.totalWidth,
            height: bar,
        )
        windowControls.autoresizingMask = [.minYMargin]
        addressPill.frame = NSRect(
            x: pillX,
            y: top + 9,
            width: max(pillEnd - 9 - pillX, 0),
            height: 31,
        )
        addressPill.autoresizingMask = [.width, .minYMargin]
        addressSymbol.frame = NSRect(x: 9, y: 7.5, width: 16, height: 16)
        let linkSize = BrowserChromeLayout.sidebarCurrentURLButtonSize
        copyLinkButton.frame = NSRect(
            x: addressPill.bounds.width - 4 - linkSize,
            y: (31 - linkSize) / 2,
            width: linkSize,
            height: linkSize,
        )
        copyLinkButton.autoresizingMask = [.minXMargin]
        splitButton.frame = copyLinkButton.frame.offsetBy(dx: -linkSize - 2, dy: 0)
        splitButton.autoresizingMask = [.minXMargin]
        extensionsButton.frame = splitButton.frame.offsetBy(dx: -linkSize - 2, dy: 0)
        extensionsButton.autoresizingMask = [.minXMargin]
        // On a narrow bar use the room next to the magnifier before shortening the host.
        let leading = min(trailing, max(32, addressPill.frame.width - trailing - 92))
        hostLabel.frame = NSRect(
            x: pillX + leading,
            y: top + 9 + 7.5,
            width: max(addressPill.frame.width - leading - trailing, 0),
            height: 16,
        )
        hostLabel.autoresizingMask = [.width, .minYMargin]
        hostView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: max(top, 0))
        hostView.autoresizingMask = [.width, .height]
        for view in [closeButton, openButton] {
            view.frame = .zero
        }
    }

    /// A click on the page behind closes the card. The sidebar stays usable: a
    /// click there may show another tab, which puts the card away with its tab.
    private func watchParent(_ window: NSWindow) {
        // The owner can come back to the front with the keyboard still in its sidebar.
        parentActivation = NotificationCenter.default
            .publisher(for: NSWindow.didBecomeMainNotification, object: window)
            .sink { [weak self] _ in self?.onActivation?() }
        parentMonitor = NSEvent.addLocalMonitorForEvents(matching: [
            .leftMouseDown,
            .rightMouseDown,
        ]) { [weak self, weak window] event in
            guard let self, let window, event.window === window else { return event }
            if let page = pageBehind, page.window === window,
               !page.convert(page.bounds, to: nil).contains(event.locationInWindow)
            {
                return event
            }
            onClose?()
            return event
        }
    }

    private func stopWatchingParent() {
        parentActivation = nil
        if let parentMonitor {
            NSEvent.removeMonitor(parentMonitor)
        }
        parentMonitor = nil
    }
}

// MARK: - BrowserPeekSpace

/// A Space offered by Open In.
@objc final class BrowserPeekSpace: NSObject, Sendable {
    // MARK: Internal

    @objc let id: String
    @objc let title: String
    @objc let systemImageName: String
    /// The Space the window shows, where Open as Tab puts the page.
    @objc let isSelected: Bool
    /// The Space's color, for its icon's tile; nil for a Space without one.
    @objc let tint: NSColor?

    init(id: String, title: String, systemImageName: String, isSelected: Bool = false, tint: NSColor? = nil) {
        self.id = id
        self.title = title
        self.systemImageName = systemImageName
        self.isSelected = isSelected
        self.tint = tint
    }
}

// MARK: - BrowserPeekProfile

/// A profile a small window's page can move to.
@objc final class BrowserPeekProfile: NSObject, Sendable {
    /// The profile's folder name, which identifies it.
    @objc let directory: String
    @objc let name: String
    /// Where the engine keeps the profile's data.
    @objc let cachePath: String

    init(directory: String, name: String, cachePath: String) {
        self.directory = directory
        self.name = name
        self.cachePath = cachePath
    }
}

// MARK: - BrowserPeekAddressField

/// The small window's address: the host until it is clicked, then the full address.
final class BrowserPeekAddressField: NSTextField {
    var onFocus: (() -> Void)?

    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became, isEditable {
            onFocus?()
        }
        return became
    }
}

// MARK: - BrowserPeekSettings

/// Read by the engine when a link asks for a new window.
@objc final class BrowserPeekSettings: NSObject {
    /// Seconds an unused small window stays open; 0 keeps it.
    @objc static var smallWindowLifetime: TimeInterval {
        let stored = UserDefaults.standard.object(forKey: BrowserUserPreferencesStore.smallWindowLifetimeKey)
        return (stored as? Double) ?? BrowserSmallWindowLifetime.twelveHours.rawValue
    }

    /// Peek for Shift-clicked links, on unless turned off in Settings.
    @objc static var isEnabled: Bool {
        UserDefaults.standard.object(forKey: BrowserUserPreferencesStore.peekEnabledKey) as? Bool ?? true
    }

    /// Option-Command-click into the small window, off unless turned on.
    @objc static var opensOptionCommandClicksInLittleWindow: Bool {
        UserDefaults.standard.bool(forKey: BrowserUserPreferencesStore.littleWindowOptionCommandClickKey)
    }
}

// MARK: - BrowserPeekOpenInButton

/// The small window's "Open in <Space> ⌘O", with a chevron that lists the
/// other Spaces.
final class BrowserPeekOpenInButton: NSView {
    override var mouseDownCanMoveWindow: Bool { false }

    // MARK: Internal

    var onOpen: () -> Void = {}
    var onShowMenu: () -> Void = {}

    var showsShortcut = true {
        didSet {
            if showsShortcut != oldValue { needsLayout = true }
        }
    }

    var spaceTitle: String? {
        didSet { updateTitle() }
    }

    // MARK: Private

    private let surface = BrowserNativeSurface()
    private let title = NSTextField(labelWithString: "")
    private let badge = BrowserNativeSurface()
    private let badgeLabel = NSTextField(labelWithString: "⌘O")
    private let divider = BrowserNativeSurface()
    private let chevron = NSImageView()

    /// Fits the title, the key badge and the chevron.
    var preferredWidth: CGFloat {
        // The label's cell draws its text a few points inside its frame.
        ceil(title.attributedStringValue.size().width) + 6 + 12 + (showsShortcut ? 8 + badgeWidth : 0) + 8 + 1 + 28
    }

    private var badgeWidth: CGFloat { ceil(badgeLabel.attributedStringValue.size().width) + 10 }

    override init(frame: NSRect) {
        super.init(frame: frame)
        surface.fillColor = NSColor.black.withAlphaComponent(0.35)
        surface.strokeWidth = 0
        surface.cornerRadius = 8
        addSubview(surface)
        title.lineBreakMode = .byTruncatingTail
        badge.fillColor = NSColor.labelColor.withAlphaComponent(0.1)
        badge.strokeWidth = 0
        badge.cornerRadius = 5
        badgeLabel.font = .systemFont(ofSize: 12, weight: .semibold)
        badgeLabel.textColor = BrowserChromeColors.secondaryText
        badge.addSubview(badgeLabel)
        divider.fillColor = NSColor.labelColor.withAlphaComponent(0.12)
        divider.strokeWidth = 0
        chevron.image = NSImage(
            systemSymbolName: "chevron.down",
            accessibilityDescription: BrowserStrings.peekOpenInMenuTitle,
        )?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .semibold))
        chevron.contentTintColor = BrowserChromeColors.secondaryText
        for view in [title, badge, divider, chevron] as [NSView] {
            surface.addSubview(view)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        updateTitle()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        surface.frame = bounds
        let height = bounds.height
        let chevronWidth: CGFloat = 28
        chevron.frame = NSRect(x: bounds.width - chevronWidth, y: (height - 14) / 2, width: chevronWidth, height: 14)
        divider.frame = NSRect(x: chevron.frame.minX - 1, y: 6, width: 1, height: max(height - 12, 0))
        badge.isHidden = !showsShortcut
        badge.frame = NSRect(
            x: divider.frame.minX - 8 - badgeWidth,
            y: (height - 20) / 2,
            width: badgeWidth,
            height: 20,
        )
        badgeLabel.frame = NSRect(x: 5, y: 2, width: badgeWidth - 10, height: 16)
        let titleEnd = showsShortcut ? badge.frame.minX : divider.frame.minX
        title.frame = NSRect(x: 12, y: (height - 17) / 2, width: max(titleEnd - 8 - 12, 0), height: 17)
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    override func mouseUp(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard bounds.contains(point) else { return }
        if point.x >= divider.frame.minX {
            onShowMenu()
        } else {
            onOpen()
        }
    }

    override func accessibilityPerformPress() -> Bool {
        onOpen()
        return true
    }

    private func updateTitle() {
        let text = NSMutableAttributedString()
        if spaceTitle != nil {
            text.append(NSAttributedString(
                string: BrowserStrings.peekOpenInPrefix,
                attributes: [
                    .font: NSFont.systemFont(ofSize: 13, weight: .medium),
                    .foregroundColor: BrowserChromeColors.secondaryText,
                ],
            ))
        }
        text.append(NSAttributedString(
            string: spaceTitle ?? BrowserStrings.peekOpenInTabAction,
            attributes: [
                .font: NSFont.systemFont(ofSize: 13, weight: .semibold),
                .foregroundColor: BrowserChromeColors.primaryText,
            ],
        ))
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        text.addAttribute(.paragraphStyle, value: paragraph, range: NSRange(location: 0, length: text.length))
        title.attributedStringValue = text
        setAccessibilityLabel(title.stringValue)
        needsLayout = true
        superview?.needsLayout = true
    }
}

// MARK: - BrowserPeekSpacePicker

/// "Search Spaces…" and the Spaces as rows with their icons on colored tiles;
/// typing filters them, Return or a click opens the page in one.
final class BrowserPeekSpacePicker: NSView, NSTextFieldDelegate {
    // MARK: Internal

    static let width: CGFloat = 244
    static let fieldHeight: CGFloat = 48
    static let rowHeight: CGFloat = 46

    override var isFlipped: Bool { true }

    let searchField = NSTextField()
    var onChoose: (String) -> Void = { _ in }
    var onDismiss: () -> Void = {}

    // MARK: Private

    private let spaces: [BrowserPeekSpace]
    private var shown: [BrowserPeekSpace]
    private var rows = [BrowserPeekSpaceRow]()
    private let surface = BrowserNativeSurface()
    private let magnifier = NSImageView()
    private let collapseButton = BrowserNativeChromeButton(
        symbol: "chevron.up",
        title: BrowserStrings.peekOpenInMenuTitle,
        style: .commandBarClose,
        action: {},
    )
    private var highlighted = 0

    var preferredSize: CGSize {
        CGSize(width: Self.width, height: Self.fieldHeight + CGFloat(spaces.count) * Self.rowHeight + 4)
    }

    init(spaces: [BrowserPeekSpace]) {
        self.spaces = spaces
        self.shown = spaces
        super.init(frame: .zero)
        surface.cornerRadius = 12
        surface.fillColor = NSColor(white: 0.06, alpha: 1)
        surface.strokeColor = NSColor.white.withAlphaComponent(0.1)
        surface.strokeWidth = 1
        addSubview(surface)
        magnifier.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 14, weight: .medium))
        magnifier.contentTintColor = NSColor.white.withAlphaComponent(0.5)
        addSubview(magnifier)
        searchField.isBordered = false
        searchField.drawsBackground = false
        searchField.focusRingType = .none
        searchField.font = .systemFont(ofSize: 15, weight: .medium)
        searchField.textColor = .white
        searchField.placeholderAttributedString = NSAttributedString(
            string: BrowserStrings.peekSearchSpacesPlaceholder,
            attributes: [
                .font: NSFont.systemFont(ofSize: 15, weight: .medium),
                .foregroundColor: NSColor.white.withAlphaComponent(0.45),
            ],
        )
        searchField.delegate = self
        addSubview(searchField)
        collapseButton.onAction = { [weak self] in self?.onDismiss() }
        addSubview(collapseButton)
        self.highlighted = spaces.firstIndex(where: \.isSelected) ?? 0
        rebuildRows()
        setAccessibilityIdentifier("browser.peek.space-picker")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        surface.frame = bounds
        magnifier.frame = NSRect(x: 16, y: (Self.fieldHeight - 18) / 2, width: 18, height: 18)
        collapseButton.frame = NSRect(x: bounds.width - 10 - 28, y: (Self.fieldHeight - 28) / 2, width: 28, height: 28)
        searchField.frame = NSRect(
            x: 44,
            y: (Self.fieldHeight - 20) / 2,
            width: max(collapseButton.frame.minX - 8 - 44, 0),
            height: 20,
        )
        for (index, row) in rows.enumerated() {
            row.frame = NSRect(
                x: 0,
                y: Self.fieldHeight + CGFloat(index) * Self.rowHeight,
                width: bounds.width,
                height: Self.rowHeight,
            )
        }
    }

    func controlTextDidChange(_: Notification) {
        let query = searchField.stringValue.trimmingCharacters(in: .whitespaces).lowercased()
        shown = query.isEmpty ? spaces : spaces.filter { $0.title.lowercased().contains(query) }
        highlighted = 0
        rebuildRows()
    }

    func control(_: NSControl, textView _: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            if shown.indices.contains(highlighted) { onChoose(shown[highlighted].id) }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            onDismiss()
            return true
        case #selector(NSResponder.moveDown(_:)):
            highlighted = min(highlighted + 1, max(shown.count - 1, 0))
            refreshHighlight()
            return true
        case #selector(NSResponder.moveUp(_:)):
            highlighted = max(highlighted - 1, 0)
            refreshHighlight()
            return true
        default:
            return false
        }
    }

    private func rebuildRows() {
        for row in rows {
            row.removeFromSuperview()
        }
        rows = shown.map { space in
            let row = BrowserPeekSpaceRow(space: space)
            row.onPress = { [weak self] in self?.onChoose(space.id) }
            addSubview(row)
            return row
        }
        refreshHighlight()
        needsLayout = true
    }

    private func refreshHighlight() {
        for (index, row) in rows.enumerated() {
            row.isHighlighted = index == highlighted
        }
    }
}

// MARK: - BrowserPeekSpaceRow

private final class BrowserPeekSpaceRow: NSView {
    override var isFlipped: Bool { true }

    var onPress: () -> Void = {}
    var isHighlighted = false { didSet { highlight.isHidden = !isHighlighted } }

    private let highlight = BrowserNativeSurface()
    private let tile = BrowserNativeSurface()
    private let symbol = NSImageView()
    private let title = NSTextField(labelWithString: "")

    init(space: BrowserPeekSpace) {
        super.init(frame: .zero)
        highlight.fillColor = NSColor.white.withAlphaComponent(0.07)
        highlight.strokeWidth = 0
        highlight.isHidden = true
        tile.cornerRadius = 6
        tile.strokeWidth = 0
        tile.fillColor = space.tint ?? .black
        symbol.image = BrowserIconImage.image(named: space.systemImageName, pointSize: 13)
        symbol.contentTintColor = .white
        title.stringValue = space.title
        title.font = .systemFont(ofSize: 14, weight: .semibold)
        title.textColor = NSColor.white.withAlphaComponent(0.9)
        title.lineBreakMode = .byTruncatingTail
        for view in [highlight, tile, symbol, title] as [NSView] {
            addSubview(view)
        }
        setAccessibilityRole(.button)
        setAccessibilityLabel(space.title)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        highlight.frame = bounds
        tile.frame = NSRect(x: 10, y: (bounds.height - 26) / 2, width: 26, height: 26)
        symbol.frame = tile.frame.insetBy(dx: 5, dy: 5)
        title.frame = NSRect(x: 46, y: (bounds.height - 18) / 2, width: max(bounds.width - 56, 0), height: 18)
    }

    override func mouseUp(with _: NSEvent) { onPress() }
    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }
}
