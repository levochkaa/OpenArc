// BrowserSiteControlsNSView.swift

import AppKit
import Combine
import QuartzCore

// MARK: - BrowserSiteControlsNSView

final class BrowserSiteControlsNSView: NSView {
    // MARK: Internal

    enum Mode { case sidebar, toolbar }

    /// One bubble, as wide as the site controls' glyph: the chat's two-bubble symbol is wider and crowds it.
    static let chatSymbol = "text.bubble"

    /// "Translate to <the person's language>", named in that language, as the page's context menu names it.
    static var translateTitle: String {
        let identifier = Locale.preferredLanguages.first ?? "en"
        let code = Locale(identifier: identifier).language.languageCode?.identifier ?? "en"
        let name = Locale(identifier: code).localizedString(forLanguageCode: code) ?? code
        return String(format: BrowserStrings.translateTo, name)
    }

    override var isFlipped: Bool { true }
    override var isHidden: Bool {
        didSet {
            if isHidden {
                closePopovers()
                resetCopyFeedback()
                publishURLFrame()
            }
        }
    }

    let model: BrowserChromeModel
    let mode: Mode
    let pageBackground = BrowserNativeSurface()
    let urlButton = BrowserNativeURLButton()
    let copyButton: BrowserNativeChromeButton
    let splitButton: BrowserNativeChromeButton
    let siteButton: BrowserNativeChromeButton
    /// Shows or hides the window's chat, after the site controls, when Settings › Chat turns it on.
    let chatButton: BrowserNativeChromeButton
    /// Offers to translate a page in a language the person does not read, and shows the original of a translated
    /// one. The sidebar uses a caption below the address instead of the toolbar glyph.
    let translateButton: BrowserNativeChromeButton
    var onURLFrameChange: (CGRect?) -> Void = { _ in }
    var isSidebarResizing = false {
        didSet {
            if isSidebarResizing {
                hovered = false
                closePopovers()
                urlButton.resetInteraction()
            }
            refreshHover()
        }
    }

    /// The actions show while the pointer is anywhere in the sidebar.
    var isSidebarHovered = false {
        didSet {
            if oldValue != isSidebarHovered { refreshHover() }
        }
    }

    private var sampledTab: String?
    private var sampledURL: String?
    private var sampledDarkMode = false
    private var sampleGeneration = 0
    private var pageInk: NSColor?

    // MARK: Private

    private let backButton = BrowserNativeChromeButton(
        symbol: "arrow.backward",
        title: BrowserStrings.navigationBack,
        pressEffect: .left,
        action: {},
    )
    private let forwardButton = BrowserNativeChromeButton(
        symbol: "arrow.forward",
        title: BrowserStrings.navigationForward,
        pressEffect: .right,
        action: {},
    )
    private lazy var reloadSymbol = BrowserReloadSymbolState { [weak self] in self?.refresh() }
    private let reloadButton = BrowserNativeChromeButton(
        symbol: "arrow.clockwise",
        title: BrowserStrings.navigationRefresh,
        pressEffect: .rotateClockwise,
        action: {},
    )
    private let extensionPopovers: BrowserNativeExtensionPopoverPresenter
    private let pageLinkDrag = BrowserPageLinkDrag()
    private var extensionButtons = [String: BrowserNativeExtensionButton]()
    private var extensionVisibilities = [String: BrowserNativeVisibilityAnimation]()
    private var pinned = [BrowserExtension]()
    /// Plugins' toolbar buttons, after the pinned extensions, by `plugin/id`.
    private var pluginButtons = [String: BrowserNativeChromeButton]()
    private var pluginOrder = [String]()
    private var pluginVisibilities = [String: BrowserNativeVisibilityAnimation]()
    /// Model changes refresh the view once per run loop pass.
    private lazy var coalescedRefresh = BrowserCoalescedRefresh { [weak self] in self?.refresh() }
    private var copyTask: Task<Void, Never>?
    private let copyVisibility = BrowserNativeVisibilityAnimation()
    private let siteVisibility = BrowserNativeVisibilityAnimation()
    private let splitVisibility = BrowserNativeVisibilityAnimation()
    private let chatVisibility = BrowserNativeVisibilityAnimation()
    private let translationCaption = BrowserNativePressableView()
    private let translationLabel = BrowserNativeControls.label(
        "", size: 12, weight: .medium, color: BrowserChromeColors.currentURLText,
    )
    private var translationState = BrowserTranslationButtonState.hidden
    private let actionAnimation = BrowserNativeAnimation()
    private var actionWidthTarget: CGFloat?
    private var didCopy = false
    private var commandButtons = [BrowserCommandID: BrowserNativeChromeButton]()
    private var toolbarOverlay: BrowserToolbarEditOverlay?
    private var customizePanel: BrowserToolbarCustomizePanel?
    private var hovered = false
    private var tracking: NSTrackingArea?
    private var lastReportedFrame: CGRect?
    private var frameUpdateScheduled = false

    var pageStyle: Bool { mode == .toolbar && !model.userPreferencesStore.openArcToolbar && !model.isCustomizingToolbar
    }

    /// Only the fill extends past the measured title. Copy Link keeps its full hit area.
    var pageAddressHighlight: NSRect? {
        guard pageStyle, urlButton.isHovered, !urlButton.isHidden, !urlButton.frame.isEmpty else { return nil }
        return urlButton.frame.insetBy(dx: -6, dy: 0)
    }

    private var translationControl: NSView { mode == .sidebar ? translationCaption : translateButton }

    /// Pinned extensions and plugin buttons: they share one place.
    private var extraCount: Int { pinned.count + pluginOrder.count }

    private var showsSidebarActions: Bool {
        (hovered || isSidebarHovered || extensionPopovers.isPresented) && !isSidebarResizing && model
            .currentTab != nil
    }

    /// Keep the toolbar in place while the chat floats over the page.
    private var showsChatButton: Bool {
        model.userPreferencesStore.chatButtonShown && model.supportsChats && model.chatPanelPresentation != .pinned
    }

    private var showsTranslation: Bool {
        translationState != .hidden && model.currentTab != nil && !model.isCustomizingToolbar
    }

    private var sidebarActionWidth: CGFloat {
        let count = CGFloat(extraCount + 2 + (showsChatButton ? 1 : 0))
        return count * BrowserChromeLayout.sidebarCurrentURLButtonSize + (count - 1) * BrowserChromeLayout
            .sidebarCurrentURLButtonSpacing
            + BrowserChromeLayout.sidebarCurrentURLButtonTrailingPadding
    }

    private var toolbarItems: [BrowserToolbarItem] { model.userPreferencesStore.toolbarLayout.items }

    init(model: BrowserChromeModel, mode: Mode) {
        self.model = model
        self.mode = mode
        self.copyButton = BrowserNativeChromeButton(
            symbol: "link",
            title: BrowserStrings.tabCopyURLAction,
            style: mode == .sidebar ? .currentURL : .chrome,
            pressEffect: .compress,
            action: {},
        )
        self.siteButton = BrowserNativeChromeButton(
            symbol: BrowserNativeBarGlyph.siteControls,
            title: BrowserStrings.siteControlCenterAction,
            style: mode == .sidebar ? .currentURL : .chrome,
            pressEffect: .compress,
            action: {},
        )
        self.splitButton = BrowserNativeChromeButton(
            symbol: "rectangle.split.2x1",
            title: BrowserStrings.splitViewButtonTitle,
            style: mode == .sidebar ? .currentURL : .chrome,
            pressEffect: .compress,
            action: {},
        )
        self.chatButton = BrowserNativeChromeButton(
            symbol: Self.chatSymbol,
            title: BrowserStrings.menuToggleChat,
            style: mode == .sidebar ? .currentURL : .chrome,
            pressEffect: .compress,
            action: {},
        )
        self.translateButton = BrowserNativeChromeButton(
            symbol: BrowserNativeBarGlyph.translation,
            title: BrowserStrings.menuTranslatePage,
            style: .chrome,
            pressEffect: .compress,
            action: {},
        )
        self.extensionPopovers = BrowserNativeExtensionPopoverPresenter(model: model)
        super.init(frame: .zero)
        splitButton.menuProvider = { [weak self] in self?.splitMenu() }
        for view in [
            urlButton, backButton, forwardButton, reloadButton, copyButton, splitButton, siteButton, chatButton,
            translationControl,
        ] {
            addSubview(view)
        }
        urlButton.isToolbar = mode == .toolbar
        urlButton.setAccessibilityIdentifier(mode == .toolbar ? "browser.site-toolbar.url" : "browser.sidebar.url")
        urlButton.onClick = { [weak self] _ in
            guard let self else { return }
            model.presentCurrentPageCommandBar(centered: pageStyle)
        }
        urlButton.onHoverChanged = { [weak self] _ in
            guard let self else { return }
            if pageStyle { needsDisplay = true }
            refreshHover()
        }
        urlButton.menuProvider = { [weak self] in self?.urlMenu() ?? NSMenu() }
        // Dragging the address hands out the page's link, as to Messages or the desktop.
        urlButton.onBeginDragSession = { [weak self] _ in self?.beginPageLinkDrag() ?? false }
        copyButton.setAccessibilityIdentifier("browser.site.copy-url")
        siteButton.setAccessibilityIdentifier("browser.site.controls")
        splitButton.setAccessibilityIdentifier("browser.site.split-view")
        chatButton.setAccessibilityIdentifier("browser.site.chat")
        translationControl.setAccessibilityIdentifier("browser.site.translate")
        if mode == .sidebar {
            translationLabel.lineBreakMode = .byTruncatingTail
            translationCaption.addSubview(translationLabel)
            translationCaption.onClick = { [weak model] _ in _ = model?.translateCurrentPage() }
            translationCaption.menuProvider = { [weak self] in self?.translationMenu() ?? NSMenu() }
        }
        translateButton.onAction = { [weak model] in _ = model?.translateCurrentPage() }
        translateButton.menuProvider = { [weak self] in self?.translationMenu() ?? NSMenu() }
        chatButton.onAction = { [weak model] in model?.toggleChatPanel() }
        if mode == .toolbar {
            Self.identifyNavigationButtons(back: backButton, forward: forwardButton, reload: reloadButton)
        }
        // With Command, or the middle button, the step opens in a new tab.
        backButton.onAction = { [weak model] in
            if NSApp.currentEvent?.modifierFlags.contains(.command) == true {
                model?.openNavigationEntryInNewTab(goingBack: true)
            } else {
                model?.goBack()
            }
        }
        forwardButton.onAction = { [weak model] in
            if NSApp.currentEvent?.modifierFlags.contains(.command) == true {
                model?.openNavigationEntryInNewTab(goingBack: false)
            } else {
                model?.goForward()
            }
        }
        backButton.onMiddleClick = { [weak model] in model?.openNavigationEntryInNewTab(goingBack: true) }
        forwardButton.onMiddleClick = { [weak model] in model?.openNavigationEntryInNewTab(goingBack: false) }
        backButton.onSecondaryClick = { [weak self] in
            if let self { model.showNavigationList(goingBack: true, below: backButton) }
        }
        forwardButton.onSecondaryClick = { [weak self] in
            if let self { model.showNavigationList(goingBack: false, below: forwardButton) }
        }
        // Holding back or forward lists the pages that way too.
        backButton.onLongPress = backButton.onSecondaryClick
        forwardButton.onLongPress = forwardButton.onSecondaryClick
        reloadButton.onAction = { [weak self] in self?.reloadOrStop() }
        copyButton.onAction = { [weak self] in self?.copyURL() }
        siteButton.onAction = { [weak self] in self?.toggleControlCenter() }
        splitButton.onAction = { [weak self] in self?.splitButtonPressed() }
        extensionPopovers.onPresentationChanged = { [weak self] in self?.refreshHover() }
        coalescedRefresh.observe([
            model.objectWillChange.eraseToAnyPublisher(),
            model.userPreferencesStore.objectWillChange.eraseToAnyPublisher(),
            model.shortcutStore.objectWillChange.eraseToAnyPublisher(),
            model.currentPageCommandBarModel.objectWillChange.eraseToAnyPublisher(),
            BrowserPlugins.shared.changes.eraseToAnyPublisher(),
        ])
        refresh()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }
    isolated deinit { copyTask?.cancel()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        refreshCustomization()
        if window == nil {
            closePopovers()
            resetCopyFeedback()
            hovered = false
        }
        publishURLFrame()
    }

    override func setFrameOrigin(_ newOrigin: NSPoint) { super.setFrameOrigin(newOrigin)
        publishURLFrame()
    }

    override func setFrameSize(_ newSize: NSSize) { super.setFrameSize(newSize)
        publishURLFrame()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking {
            removeTrackingArea(tracking)
        }
        tracking = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(tracking!)
    }

    override func mouseEntered(with _: NSEvent) {
        if !isSidebarResizing {
            hovered = true
            refreshHover()
        }
    }

    override func mouseMoved(with _: NSEvent) { refreshHover() }
    override func mouseExited(with _: NSEvent) { hovered = false
        refreshHover()
    }

    override func mouseDown(with event: NSEvent) {
        if mode == .toolbar {
            window?.performDrag(with: event)
        }
    }

    override func menu(for _: NSEvent) -> NSMenu? { urlMenu() }

    override func layout() {
        super.layout()
        if mode == .sidebar {
            urlButton.frame = bounds
            let size = BrowserChromeLayout.sidebarCurrentURLButtonSize
            let spacing = BrowserChromeLayout.sidebarCurrentURLButtonSpacing
            if showsTranslation {
                let x = urlButton.addressLeading
                let available = max(0, bounds.width - x - urlButton.maskedTrailingWidth)
                // The cell includes the padding needed to draw the last glyph without an ellipsis.
                let width = ceil(translationLabel.cell?.cellSize.width ?? translationLabel.intrinsicContentSize.width)
                translationCaption.frame = NSRect(
                    x: x, y: bounds.midY, width: min(width, available), height: 17,
                )
                translationLabel.frame = translationCaption.bounds
            }
            chatButton.frame = NSRect(
                x: bounds.width - BrowserChromeLayout.sidebarCurrentURLButtonTrailingPadding - size,
                y: (bounds.height - size) / 2,
                width: size,
                height: size,
            )
            siteButton.frame = showsChatButton
                ? chatButton.frame.offsetBy(dx: -(size + spacing), dy: 0)
                : chatButton
                    .frame
            copyButton.frame = siteButton.frame.offsetBy(dx: -(size + spacing), dy: 0)
            for (index, browserExtension) in pinned.enumerated() {
                extensionButtons[browserExtension.id]?.frame = copyButton.frame.offsetBy(
                    dx: -CGFloat(extraCount - index) * (size + spacing),
                    dy: 0,
                )
            }
            for (index, key) in pluginOrder.enumerated() {
                pluginButtons[key]?.frame = copyButton.frame.offsetBy(
                    dx: -CGFloat(pluginOrder.count - index) * (size + spacing),
                    dy: 0,
                )
            }
        } else {
            layoutToolbarItems()
        }
        publishURLFrame()
    }

    override func draw(_: NSRect) {
        guard pageStyle else { return }
        if let rect = pageAddressHighlight {
            (pageInk ?? .black).withAlphaComponent(0.11).setFill()
            NSBezierPath(roundedRect: rect, xRadius: 5, yRadius: 5).fill()
        }
        (pageInk ?? .black).withAlphaComponent(0.16).setFill()
        let pixel = 1 / (window?.backingScaleFactor ?? 1)
        NSRect(x: 0, y: bounds.maxY - pixel, width: bounds.width, height: pixel).fill()
    }

    static func identifyNavigationButtons(
        back: BrowserNativeChromeButton,
        forward: BrowserNativeChromeButton,
        reload: BrowserNativeChromeButton,
    ) {
        back.setAccessibilityIdentifier("browser.site.back")
        forward.setAccessibilityIdentifier("browser.site.forward")
        reload.setAccessibilityIdentifier("browser.site.reload")
    }

    static func addTranslationItems(to menu: NSMenu, model: BrowserChromeModel) {
        let state = model.translationButtonState
        BrowserNativeMenus.add(
            state == .translated ? BrowserStrings.translateShowOriginal : translateTitle,
            to: menu,
            enabled: state != .translating && model.currentTab != nil,
        ) { _ = model.translateCurrentPage() }
        guard let language = model.currentPageLanguage, let choices = model.translationChoices() else { return }
        let name = coreLanguageDisplayName(code: language)
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.translateNeverSite, to: menu) {
            model.setTranslationChoice(.neverSite, on: !choices.neverSite)
        }.state = choices.neverSite ? .on : .off
        BrowserNativeMenus.add(String(format: BrowserStrings.translateNeverLanguage, name), to: menu) {
            model.setTranslationChoice(.neverLanguage, on: !choices.neverLanguage)
        }.state = choices.neverLanguage ? .on : .off
        BrowserNativeMenus.add(String(format: BrowserStrings.translateAlwaysLanguage, name), to: menu) {
            model.setTranslationChoice(.alwaysLanguage, on: !choices.alwaysLanguage)
        }.state = choices.alwaysLanguage ? .on : .off
    }

    static func splitMenu(for model: BrowserChromeModel) -> NSMenu {
        let shortcuts = model.shortcutStore
        let menu = BrowserNativeMenus.menu()
        func add(
            _ title: String,
            _ image: String,
            _ insertion: CoreSplitInsertion,
            _ orientation: BrowserTabSplitOrientation,
        ) {
            let item = BrowserNativeMenus.add(title, to: menu, enabled: model.canAddSplitView) {
                model.presentSplitViewCommandBar(insertion: insertion, orientation: orientation)
            }
            item.image = Bundle(for: BrowserSiteControlsNSView.self).image(forResource: image)
        }
        guard let group = model.selectedSplitGroup else {
            add(BrowserStrings.splitAddRight, "SplitRight", .after, .horizontal)
            add(BrowserStrings.splitAddLeft, "SplitLeft", .before, .horizontal)
            menu.addItem(.separator())
            add(BrowserStrings.splitAddTop, "SplitTop", .before, .vertical)
            add(BrowserStrings.splitAddBottom, "SplitBottom", .after, .vertical)
            return menu
        }
        BrowserNativeMenus.add(
            BrowserStrings.menuAddSplitView,
            to: menu,
            shortcut: shortcuts.shortcut(for: .addSplitView),
            enabled: model.canAddSplitView,
        ) { model.presentSplitViewCommandBar() }
        let vertical = group.orientation == .vertical
        BrowserNativeMenus.add(
            vertical ? BrowserStrings.splitMovePaneUp : BrowserStrings.splitMovePaneLeft,
            to: menu,
            enabled: model.canMoveSelectedSplitPane(by: -1),
        ) { _ = model.moveSelectedSplitPane(by: -1) }
        BrowserNativeMenus.add(
            vertical ? BrowserStrings.splitMovePaneDown : BrowserStrings.splitMovePaneRight,
            to: menu,
            enabled: model.canMoveSelectedSplitPane(by: 1),
        ) { _ = model.moveSelectedSplitPane(by: 1) }
        add(
            vertical ? BrowserStrings.splitAddBottom : BrowserStrings.splitAddRight,
            vertical ? "SplitBottom" : "SplitRight",
            .after,
            group.orientation,
        )
        add(
            vertical ? BrowserStrings.splitAddTop : BrowserStrings.splitAddLeft,
            vertical ? "SplitTop" : "SplitLeft",
            .before,
            group.orientation,
        )
        BrowserNativeMenus.add(
            model.isSelectedSplitPaneExpanded
                ? BrowserStrings.menuShowAllSplitPanes
                : BrowserStrings.menuExpandCurrentSplit,
            to: menu,
            shortcut: shortcuts.shortcut(for: .expandCurrentSplit),
        ) { _ = model.toggleExpandedSplitPane() }
        menu.addItem(.separator())
        BrowserNativeMenus.add(
            BrowserStrings.splitSeparateTabAction,
            to: menu,
            shortcut: shortcuts.shortcut(for: .separateTabFromSplit),
        ) { _ = model.separateSelectedTabFromSplit() }
        BrowserNativeMenus.add(
            model.splitOrientationToggleTitle,
            to: menu,
            shortcut: shortcuts.shortcut(for: .toggleSplitOrientation),
        ) { _ = model.toggleSelectedSplitOrientation() }
        BrowserNativeMenus.add(
            BrowserStrings.splitSeparateAllTabsAction,
            to: menu,
            shortcut: shortcuts.shortcut(for: .separateSplitView),
        ) { _ = model.separateSelectedSplitGroup() }
        menu.addItem(.separator())
        BrowserNativeMenus.add(
            BrowserStrings.menuCloseSplitPane,
            to: menu,
            shortcut: shortcuts.shortcut(for: .closeSplitPane),
        ) { _ = model.closeFocusedSplitPane() }
        return menu
    }

    private static func toolbarPixel(_ png: Data) -> Int? {
        guard let bitmap = NSBitmapImageRep(data: png), bitmap.pixelsWide > 0, bitmap.pixelsHigh > 0,
              bitmap.colorSpace.colorSpaceModel == .rgb, bitmap.bitsPerSample == 8,
              (3...4).contains(bitmap.samplesPerPixel) else { return nil }
        // The compositor already supplies RGB bytes. Interpreting them as calibrated NSColor lifts the shadows.
        var pixel = [0, 0, 0, 255]
        bitmap.getPixel(&pixel, atX: bitmap.pixelsWide / 2, y: bitmap.pixelsHigh / 2)
        guard pixel[3] >= 253 else { return nil }
        let (r, g, b) = (pixel[0], pixel[1], pixel[2])
        let ink = 299 * r + 587 * g + 114 * b < 150_000 ? 0x1000000 : 0
        return ink | (r << 16) | (g << 8) | b
    }

    func refresh() {
        let preferences = model.userPreferencesStore
        // A page another window took leaves the address empty, as a blank window has it.
        let tab = model.showsMovedPage ? nil : model.currentTab
        let display: String =
            if let tab,
            BrowserEaselURL.isEasel(tab.urlString) || BrowserNoteURL.noteID(fromURLString: tab.urlString) != nil {
                // An Easel or a note is named by its title, not by its address's id.
                tab.displayTitle
            } else if let tab {
                mode == .toolbar && preferences.siteToolbarShowsFullURL
                    ? BrowserURLDisplayFormatter.fullDisplayString(for: tab.urlString)
                    : BrowserURLDisplayFormatter.displayString(for: tab.urlString)
            } else {
                mode == .sidebar ? BrowserStrings.commandBarPlaceholder : BrowserStrings.newTabTitle
            }
        urlButton.update(
            title: display,
            isPlaceholder: tab == nil && mode == .sidebar,
            isDangerous: tab?.security == .dangerous,
        )
        urlButton.isInteractionEnabled = tab != nil && !isSidebarResizing
        urlButton.tooltipTitle = mode == .sidebar
            ? tab.map { BrowserURLDisplayFormatter.fullDisplayString(for: $0.urlString) } ?? BrowserStrings.newTabTitle
            : nil
        if mode == .sidebar {
            backButton.isHidden = true
            forwardButton.isHidden = true
            reloadButton.isHidden = true
        }
        backButton.isEnabled = model.canGoBack
        forwardButton.isEnabled = model.canGoForward
        backButton.tooltipShortcut = model.shortcutStore.shortcut(for: .goBack)
        forwardButton.tooltipShortcut = model.shortcutStore.shortcut(for: .goForward)
        reloadSymbol.update(isLoading: model.canStopLoading)
        let showsStop = reloadSymbol.showsStop
        reloadButton.configureSymbol(
            showsStop ? "xmark" : "arrow.clockwise",
            title: showsStop
                ? BrowserStrings.navigationStopLoading
                : BrowserStrings.navigationRefresh,
        )
        reloadButton.tooltipShortcut = showsStop ? nil : model.shortcutStore.shortcut(for: .reload)
        reloadButton.pressEffect = showsStop ? .compress : .rotateClockwise
        reloadButton.isEnabled = model.canStopLoading || model.canReload
        copyButton.configureSymbol(didCopy ? "checkmark" : "link", title: BrowserStrings.tabCopyURLAction)
        copyButton.tooltipShortcut = model.shortcutStore.shortcut(for: .copyLink)
        chatButton.configureSymbol(Self.chatSymbol, title: BrowserStrings.menuToggleChat)
        refreshTranslateButton()
        chatButton.tooltipShortcut = model.shortcutStore.shortcut(for: .toggleChat)
        let inSplit = model.selectedSplitGroup != nil
        splitButton.isSelected = inSplit
        splitButton.tooltipShortcut = nil
        let byID = Dictionary(uniqueKeysWithValues: model.browserExtensions.map { ($0.id, $0) })
        pinned = model.pinnedExtensionIDs.compactMap { id in byID[id].flatMap { $0.isEnabled ? $0 : nil } }
        for id in Set(extensionButtons.keys)
            .subtracting(pinned.map(\.id))
        {
            extensionButtons.removeValue(forKey: id)?.removeFromSuperview()
            extensionVisibilities.removeValue(forKey: id)
        }
        for browserExtension in pinned {
            let button = extensionButtons[browserExtension.id] ?? BrowserNativeExtensionButton(
                tile: false,
                sidebar: mode == .sidebar,
            )
            if extensionButtons[browserExtension.id] == nil {
                extensionButtons[browserExtension.id] = button
                addSubview(button)
            }
            button.update(browserExtension)
            button.onClick = { [weak self] _ in self?.openExtension(browserExtension.id) }
            button.menuProvider = { [weak self] in self?.extensionMenu(browserExtension) ?? NSMenu() }
        }
        refreshPluginButtons()
        extensionPopovers.refresh()
        refreshToolbarItems()
        refreshPageColor()
        refreshHover()
        needsLayout = true
    }

    func publishURLFrame() {
        guard !frameUpdateScheduled else { return }
        frameUpdateScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            frameUpdateScheduled = false
            let frame = window != nil && !isHiddenOrHasHiddenAncestor
                ? urlButton.convert(urlButton.bounds, to: nil)
                : nil
            guard frame != lastReportedFrame else { return }
            lastReportedFrame = frame
            onURLFrameChange(frame)
        }
    }

    func copyURL() {
        guard model.copySelectedTabLink() else { return }
        model.noteToolbarCopy()
        didCopy = true
        copyButton.configureSymbol("checkmark", title: BrowserStrings.tabCopyURLAction)
        copyTask?.cancel()
        copyTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: 1_200_000_000)
            } catch {
                return
            }
            guard let self else { return }
            didCopy = false
            copyButton.configureSymbol("link", title: BrowserStrings.tabCopyURLAction)
        }
    }

    /// The translate button's menu: translate or show the original, then the choices for this site and language.
    func translationMenu() -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        Self.addTranslationItems(to: menu, model: model)
        return menu
    }

    func urlMenu() -> NSMenu {
        let model = model
        let preferences = model.userPreferencesStore
        let menu = BrowserNativeMenus.menu()
        BrowserNativeMenus.add(
            BrowserStrings.tabCopyURLAction,
            to: menu,
            shortcut: model.shortcutStore.shortcut(for: .copyLink),
            enabled: model.currentTab != nil,
        ) { _ = model.copySelectedTabLink() }
        let tab = model.currentTab
        BrowserNativeMenus.share(
            items: tab?.pageURL.map { [$0] } ?? tab.map { [NSString(string: $0.urlString)] } ?? [],
            subject: tab?.displayTitle ?? BrowserStrings.newTabTitle,
            in: menu,
        )
        menu.items.last?.isEnabled = tab != nil
        BrowserNativeMenus.add(
            model.shortcutStore.descriptor(for: .captureArea).menuTitle,
            to: menu,
            enabled: tab != nil,
        ) {
            model.beginAreaCapture()
        }
        BrowserNativeMenus
            .add(BrowserStrings.siteCaptureFullPageAction, to: menu, enabled: tab != nil) {
                _ = model.captureFullPageSelectedTabToPasteboard()
            }
        BrowserNativeMenus.add(
            model.shortcutStore.descriptor(for: .capturePortrait).menuTitle,
            to: menu,
            enabled: tab != nil && model.canCaptureArea,
        ) {
            _ = model.beginPortraitCapture()
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(
            preferences.siteURLToolbarEnabled
                ? BrowserStrings.siteShowInSidebarAction
                : BrowserStrings.siteShowAsToolbarAction,
            to: menu,
        ) { preferences.siteURLToolbarEnabled.toggle() }
        if preferences.siteURLToolbarEnabled {
            BrowserNativeMenus.add(
                preferences.siteToolbarShowsFullURL
                    ? BrowserStrings.siteHideFullURLAction
                    : BrowserStrings.siteShowFullURLAction,
                to: menu,
                enabled: tab != nil,
            ) {
                preferences.siteToolbarShowsFullURL.toggle()
            }
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(
            preferences.bookmarksBarVisible
                ? BrowserStrings.bookmarksHideBarAction
                : BrowserStrings.settingsShowBookmarksBar,
            to: menu,
            shortcut: model.shortcutStore.shortcut(for: .toggleBookmarksBar),
        ) {
            preferences.bookmarksBarVisible.toggle()
        }
        if mode == .toolbar {
            BrowserNativeMenus.add(BrowserStrings.menuCustomizeToolbar, to: menu) { [weak model] in
                model?.beginToolbarCustomization()
            }
        }
        return menu
    }

    func splitMenu() -> NSMenu {
        Self.splitMenu(for: model)
    }

    /// From the menu bar: anchored to the site button, whichever extensions are pinned.
    func openExtensionFromMenu(id: String) {
        extensionPopovers.openExtension(
            id: id,
            relativeTo: extensionButtons[id] ??
                (isHiddenOrHasHiddenAncestor ? window?.contentView ?? self : siteButton),
            preferredEdge: mode == .toolbar ? .minY : .maxX,
        )
    }

    func closePopovers() { extensionPopovers.close() }

    /// Opens the site control center with its extensions, from the site
    /// button or from `anchor` while these controls are off screen.
    /// The site button: the control center under it, or closed when it shows.
    func toggleControlCenter() {
        guard model.currentTab != nil, !isSidebarResizing else { return }
        extensionPopovers.toggleControlCenter(relativeTo: siteButton, preferredEdge: .minY)
    }

    func showControlCenter(anchor: NSView? = nil, preferredEdge: NSRectEdge? = nil) {
        guard model.currentTab != nil, !isSidebarResizing else { return }
        // From the keyboard the button may still be hidden, and a popover needs a shown view.
        if anchor == nil {
            siteButton.isHidden = false
        }
        // It hangs below the button, in the sidebar as in the toolbar.
        extensionPopovers.showControlCenter(
            relativeTo: anchor ?? siteButton,
            preferredEdge: preferredEdge ?? .minY,
        )
    }

    private func applyPageColor(_ packed: Int?) {
        let value = packed ?? 0xFFFFFF
        pageBackground.fillColor = NSColor(
            srgbRed: CGFloat((value >> 16) & 255) / 255,
            green: CGFloat((value >> 8) & 255) / 255,
            blue: CGFloat(value & 255) / 255,
            alpha: 1,
        )
        pageInk = pageStyle ? (value & 0x1000000 != 0 ? NSColor.white : NSColor.black) : nil
        urlButton.pageInk = pageInk
        needsDisplay = true
        refreshButtonColors()
    }

    private func refreshButtonColors() {
        for case let button as BrowserNativeChromeButton in subviews {
            button.pageToolbarTint = pageInk?.withAlphaComponent(button.isSelected ? 0.9 : 0.54)
        }
    }

    private func refreshPageColor() {
        guard mode == .toolbar else { return }
        let tab = pageStyle && model.showsSiteToolbar && !model.showsMovedPage ? model.currentTab : nil
        let url = tab?.isLoading == false ? tab?.urlString : nil
        let dark = tab.map { model.pageTools.darkTabIDs.contains($0.id) } ?? false
        let changedTab = sampledTab != tab?.id
        guard changedTab || sampledURL != url || sampledDarkMode != dark || (pageInk != nil) != pageStyle else {
            refreshButtonColors()
            return
        }
        sampleGeneration += 1
        // Navigation invalidates outstanding samples, but the old document is still on screen.
        if changedTab || (pageInk != nil) != pageStyle {
            applyPageColor(dark ? 0x1121212 : nil)
        } else {
            refreshButtonColors()
        }
        sampledTab = tab?.id
        sampledURL = url
        sampledDarkMode = dark
        guard let tab, let url, !url.isEmpty else { return }
        let tabID = tab.id
        readPageColor(tabID: tabID, url: url, settled: false)
        // A page can apply its theme just after load. Sample once more without polling.
        let generation = sampleGeneration
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            guard let self, generation == sampleGeneration, model.currentTab?.id == tabID,
                  model.currentTab?.urlString == url else { return }
            sampleGeneration += 1
            readPageColor(tabID: tabID, url: url, settled: true)
        }
    }

    private func readPageColor(tabID: String, url: String, settled: Bool) {
        let generation = sampleGeneration
        let receive: @MainActor (Int?) -> Void = { [weak self] value in
            guard let self, generation == sampleGeneration, model.currentTab?.id == tabID,
                  model.currentTab?.urlString == url, model.currentTab?.isLoading == false else { return }
            // Wait for the second sample before switching a dark toolbar to a provisional white canvas.
            if !settled, value == nil || (value == 0xFFFFFF && pageInk == .white) { return }
            applyPageColor(value ?? (sampledDarkMode ? 0x1121212 : nil))
        }
        if sampledDarkMode {
            // Automatic darkening runs after CSS. Read just the top center of the composited page.
            model.captureTabRegion(tabID: tabID, fraction: CGRect(x: 0.49, y: 0, width: 0.02, height: 0.01)) { png in
                receive(png.flatMap(Self.toolbarPixel))
            }
        } else {
            model.evaluateJavaScript(BrowserPageToolsScript.toolbarColor, inTabWithID: tabID) { answer in
                receive(answer.flatMap(Int.init).flatMap { (0...0x1FFFFFF).contains($0) ? $0 : nil })
            }
        }
    }

    private func refreshTranslateButton() {
        let state = model.translationButtonState
        translationState = state
        let title: String =
            switch state {
            case .hidden, .offered: Self.translateTitle
            case .translating: BrowserStrings.translateTranslating
            case .translated: BrowserStrings.translateShowOriginal
            }
        translationControl.isHidden = !showsTranslation
        if mode == .sidebar {
            urlButton.showsTranslation = showsTranslation
            translationLabel.stringValue = state == .translating || state == .translated
                ? title
                : BrowserStrings.translationAvailable
            translationCaption.setAccessibilityLabel(title)
            translationCaption.tooltipTitle = title
        } else {
            translateButton.configureSymbol(BrowserNativeBarGlyph.translation, title: title)
            translateButton.isSelected = state == .translating || state == .translated
        }
    }

    private func beginPageLinkDrag() -> Bool {
        guard let tab = model.currentTab, URL(string: tab.urlString)?.host != nil else { return false }
        return pageLinkDrag.begin(
            urlString: tab.urlString,
            title: tab.title,
            favicon: model.isIncognito ? nil : BrowserFaviconCache.shared.image(for: tab.faviconURL),
            from: urlButton,
        ) { [weak urlButton] in urlButton?.resetInteraction() }
    }

    /// Follows the toolbar, which may still be sliding into place.
    private func positionCustomizePanel() {
        guard let customizePanel, let window else { return }
        let frame = window.convertToScreen(convert(bounds, to: nil))
        customizePanel.setFrameTopLeftPoint(NSPoint(
            x: frame.midX - customizePanel.frame.width / 2,
            y: frame.minY - 8,
        ))
    }

    /// The item's own view, for those that have one.
    private func view(for item: BrowserToolbarItem) -> NSView? {
        switch item {
        case .back: backButton
        case .forward: forwardButton
        case .reload: reloadButton
        case .copyLink: copyButton
        case .address: urlButton
        case .splitView: splitButton
        case .siteControls: siteButton
        case .command(let id): commandButtons[id]
        case .flexibleSpace, .pinnedExtensions: nil
        }
    }

    private func layoutToolbarItems() {
        let pageStyle = pageStyle
        let padding: CGFloat = pageStyle ? 5 : BrowserChromeLayout.bookmarksBarHorizontalPadding
        let size = BrowserChromeLayout.chromeButtonSize
        let spacing = BrowserChromeLayout.chromeButtonSpacing
        let customizing = model.isCustomizingToolbar
        // Plugin buttons sit with the pinned extensions; a toolbar without that place gets it at its end for them.
        let hasExtensionSlot = toolbarItems.contains(.pinnedExtensions)
        var items = toolbarItems.filter { customizing || $0 != .pinnedExtensions || extraCount > 0 }
        if !hasExtensionSlot, !pluginOrder.isEmpty, !customizing {
            items.append(.pinnedExtensions)
        }
        let shownExtensions = hasExtensionSlot ? pinned.count : 0
        let slotCount = shownExtensions + pluginOrder.count
        let extensionsWidth = max(
            CGFloat(slotCount) * size + CGFloat(max(slotCount - 1, 0)) * spacing,
            customizing
                ? size
                : 0,
        )
        let hasFlexible = items.contains(.flexibleSpace)
        let fixedWidth = items.reduce(CGFloat(0)) { total, item in
            switch item {
            case .address, .flexibleSpace: total
            case .pinnedExtensions: total + extensionsWidth
            default: total + size
            }
        }
        // The Chat button stays at the far end, past every item, and is not one of them.
        let chatWidth = showsChatButton && !customizing ? size + spacing : 0
        let length = bounds.width - chatWidth
        // The translation slot is transient and never enters the saved item order.
        let translationIndex = items.firstIndex(of: .siteControls) ?? items.endIndex
        let gaps = spacing * CGFloat(max(items.count - 1, 0))
        let free = max(length - padding * 2 - fixedWidth - gaps - (showsTranslation ? size + spacing : 0), 0)
        // The address stops at its maximum only if a flexible space takes the rest.
        let addressWidth = hasFlexible ? min(free, BrowserChromeLayout.siteToolbarURLButtonMaximumWidth) : free
        var widths: [CGFloat?] = items.map { item in
            switch item {
            case .flexibleSpace: nil
            case .address: addressWidth
            case .pinnedExtensions: extensionsWidth
            default: size
            }
        }
        var names = items.map(\.rawValue)
        if showsTranslation {
            names.insert("translation", at: translationIndex)
            widths.insert(size, at: translationIndex)
        }
        var spans = pageStyle
            ? corePageToolbarSpans(
                items: names,
                length: length,
                titleWidth: urlButton.pageTitleWidth,
                extensionsWidth: extensionsWidth,
            )
            .map { (start: CGFloat($0.start), width: CGFloat($0.width)) }
            : BrowserToolbarConfiguration.spans(
                for: widths,
                spacing: spacing,
                padding: padding,
                length: length,
                flexibleMinimum: customizing ? 28 : 0,
            )
        // The layout already accounts for the order inside paired controls.
        let mirrored = model.userPreferencesStore.sidebarPosition == .right
        if mirrored {
            spans = spans.map { (start: bounds.width - $0.start - $0.width, width: $0.width) }
        }
        if showsTranslation {
            let span = spans.remove(at: translationIndex)
            let height: CGFloat = pageStyle ? 24 : size
            translateButton.frame = NSRect(
                x: span.start,
                y: bounds.midY - height / 2,
                width: span.width,
                height: height,
            )
        }
        let y = (bounds.height - size) / 2
        chatButton.frame = NSRect(
            x: mirrored ? padding : bounds.width - padding - size,
            y: y,
            width: size,
            height: size,
        )
        for (item, span) in zip(items, spans) {
            let height: CGFloat = pageStyle && item != .siteControls ? 24 : size
            let frame = NSRect(x: span.start, y: (bounds.height - height) / 2, width: span.width, height: height)
            if item == .address, pageStyle, urlButton.isHovered, urlButton.frame != frame {
                needsDisplay = true
            }
            view(for: item)?.frame = frame
            if item == .pinnedExtensions {
                for (index, browserExtension) in pinned.enumerated() {
                    extensionButtons[browserExtension.id]?.frame = NSRect(
                        x: span.start + CGFloat(index) * (size + spacing),
                        y: y,
                        width: size,
                        height: size,
                    )
                }
                for (index, key) in pluginOrder.enumerated() {
                    pluginButtons[key]?.frame = NSRect(
                        x: span.start + CGFloat(shownExtensions + index) * (size + spacing),
                        y: y,
                        width: size,
                        height: size,
                    )
                }
            }
        }
        toolbarOverlay?.mirrored = mirrored
        toolbarOverlay?.frame = bounds
        positionCustomizePanel()
        toolbarOverlay?.entries = zip(items, spans).map { item, span in
            (item, NSRect(x: span.start, y: y, width: span.width, height: size))
        }
    }

    /// One button per toolbar item of the plugins that are on; pressing it runs the item's command.
    private func refreshPluginButtons() {
        let items = BrowserPlugins.shared.toolbarItems
        let keys = items.map { "\($0.plugin.name)/\($0.item.id)" }
        for key in Set(pluginButtons.keys).subtracting(keys) {
            pluginButtons.removeValue(forKey: key)?.removeFromSuperview()
            pluginVisibilities.removeValue(forKey: key)
        }
        for (key, entry) in zip(keys, items) {
            let plugin = entry.plugin.name
            let command = entry.item.command
            let button = pluginButtons[key] ?? BrowserNativeChromeButton(
                symbol: entry.item.icon,
                title: entry.item.title,
                style: mode == .sidebar ? .currentURL : .chrome,
                pressEffect: .compress,
                action: {},
            )
            if pluginButtons[key] == nil {
                pluginButtons[key] = button
                addSubview(button)
                button.setAccessibilityIdentifier("browser.plugin.toolbar.\(plugin).\(entry.item.id)")
            }
            button.configureSymbol(entry.item.icon, title: entry.item.title)
            button.onAction = {
                Task { @MainActor in _ = try? await BrowserPlugins.shared.run(plugin: plugin, command: command) }
            }
        }
        pluginOrder = keys
    }

    private func refreshToolbarItems() {
        guard mode == .toolbar else { return }
        let items = toolbarItems
        backButton.isHidden = !items.contains(.back)
        forwardButton.isHidden = !items.contains(.forward)
        reloadButton.isHidden = !items.contains(.reload)
        urlButton.isHidden = !items.contains(.address)
        let commands = items.compactMap { item -> BrowserCommandID? in
            if case .command(let id) = item { return id }
            return nil
        }
        for id in Set(commandButtons.keys).subtracting(commands) {
            commandButtons.removeValue(forKey: id)?.removeFromSuperview()
        }
        for id in commands {
            let descriptor = model.shortcutStore.descriptor(for: id)
            let button = commandButtons[id] ?? BrowserNativeChromeButton(
                symbol: id.commandBarSystemImageName,
                title: descriptor.menuTitle,
                style: .chrome,
                pressEffect: .compress,
                action: { [weak model] in model?.performToolbarCommand(id) },
            )
            if commandButtons[id] == nil {
                commandButtons[id] = button
                addSubview(button)
                button.setAccessibilityIdentifier("browser.toolbar.command.\(id.rawValue)")
            }
            if id == .toggleBookmark {
                let bookmarked = model.currentTab.map { model.isBookmarked(urlString: $0.urlString) } ?? false
                button.configureSymbol(bookmarked ? "star.fill" : "star", title: descriptor.menuTitle)
                button.isSelected = bookmarked
            }
            button.tooltipShortcut = model.shortcutStore.shortcut(for: id)
            button.isEnabled = model.isCommandBarActionAvailable(id)
        }
        refreshCustomization()
    }

    private func refreshCustomization() {
        guard model.isCustomizingToolbar, window != nil else {
            toolbarOverlay?.removeFromSuperview()
            toolbarOverlay = nil
            if let customizePanel {
                customizePanel.parent?.removeChildWindow(customizePanel)
                customizePanel.orderOut(nil)
                self.customizePanel = nil
            }
            return
        }
        let preferences = model.userPreferencesStore
        if toolbarOverlay == nil {
            let overlay = BrowserToolbarEditOverlay(frame: bounds)
            overlay.onMove = { from, to in preferences.toolbarLayout.move(from: from, to: to) }
            overlay.onInsert = { item, index in preferences.toolbarLayout.insert(item, at: index) }
            overlay.onRemove = { index in preferences.toolbarLayout.remove(at: index) }
            addSubview(overlay, positioned: .above, relativeTo: nil)
            toolbarOverlay = overlay
        } else if let toolbarOverlay, subviews.last !== toolbarOverlay {
            addSubview(toolbarOverlay, positioned: .above, relativeTo: nil)
        }
        if customizePanel == nil, let window {
            let panel = BrowserToolbarCustomizePanel(
                shortcutStore: model.shortcutStore,
                onReset: { preferences.toolbarConfiguration = .standard },
                onDone: { [weak model] in model?.endToolbarCustomization() },
                onRemove: { index in preferences.toolbarLayout.remove(at: index) },
            )
            panel.update(available: preferences.toolbarConfiguration.availableItems)
            window.addChildWindow(panel, ordered: .above)
            customizePanel = panel
            positionCustomizePanel()
        } else {
            customizePanel?.update(available: preferences.toolbarConfiguration.availableItems)
        }
    }

    private func refreshHover() {
        let sidebar = mode == .sidebar
        let show = !sidebar || showsSidebarActions
        let items = toolbarItems
        copyVisibility.setVisible(sidebar ? show : items.contains(.copyLink), view: copyButton, curve: .appearance)
        siteVisibility.setVisible(sidebar ? show : items.contains(.siteControls), view: siteButton, curve: .appearance)
        // The sidebar's address row has no Split View button; the toolbar does.
        splitVisibility.setVisible(!sidebar && items.contains(.splitView), view: splitButton, curve: .appearance)
        chatVisibility.setVisible(
            showsChatButton && (sidebar ? show : !model.isCustomizingToolbar),
            view: chatButton,
            curve: .appearance,
        )
        chatButton.isEnabled = showsChatButton && !isSidebarResizing
        translationCaption.isInteractionEnabled = !isSidebarResizing
        translateButton.isEnabled = !isSidebarResizing
        copyButton.isEnabled = model.currentTab != nil && !isSidebarResizing
        siteButton.isEnabled = model.currentTab != nil && !isSidebarResizing
        splitButton.isEnabled = (model.selectedSplitGroup != nil || model.canAddSplitView) && !isSidebarResizing
        for (id, button) in extensionButtons {
            let visibility = extensionVisibilities[id] ?? BrowserNativeVisibilityAnimation()
            extensionVisibilities[id] = visibility
            visibility.setVisible(sidebar ? show : items.contains(.pinnedExtensions), view: button, curve: .appearance)
            button.isInteractionEnabled = !isSidebarResizing
        }
        for (key, button) in pluginButtons {
            let visibility = pluginVisibilities[key] ?? BrowserNativeVisibilityAnimation()
            pluginVisibilities[key] = visibility
            visibility.setVisible(sidebar ? show : !model.isCustomizingToolbar, view: button, curve: .appearance)
            button.isEnabled = !isSidebarResizing
        }
        urlButton.isSearchPresented = sidebar && model.currentPageCommandBarModel.isPresented
        urlButton.externalHover = sidebar && hovered
        var actionHovered = false
        if let window, show {
            let point = convert(window.convertPoint(fromScreen: NSEvent.mouseLocation), from: nil)
            actionHovered =
                ([copyButton, splitButton, siteButton, chatButton, translationControl] as [NSView] +
                    Array(extensionButtons.values)
                    + Array(pluginButtons.values) as [NSView])
                .contains { !$0.isHidden && $0.frame.contains(point) }
        }
        urlButton.permitsTooltip = !actionHovered && !isSidebarResizing && !urlButton.isSearchPresented
        urlButton.refreshTooltip()
        updateAddressFade(sidebar: sidebar, showsActions: show)
        urlButton.interactionChanged()
        needsLayout = true
    }

    /// The address makes room for the actions at once, and takes it back only
    /// when they have faded out. The fade itself never moves on screen.
    private func updateAddressFade(sidebar: Bool, showsActions: Bool) {
        let resting = sidebar ? BrowserChromeLayout.sidebarCurrentURLRestingTrailingWidth : 0
        let target = sidebar && showsActions ? sidebarActionWidth : resting
        guard actionWidthTarget != target else { return }
        let isFirst = actionWidthTarget == nil
        actionWidthTarget = target
        actionAnimation.cancel()
        guard target == resting, !isFirst, window != nil, !isSidebarResizing else {
            urlButton.maskedTrailingWidth = target
            return
        }
        actionAnimation.start(.appearance, updates: { _ in }, completion: { [weak self] in
            self?.urlButton.maskedTrailingWidth = target
            self?.needsLayout = true
        })
    }

    private func resetCopyFeedback() {
        copyTask?.cancel()
        copyTask = nil
        didCopy = false
        copyButton.configureSymbol("link", title: BrowserStrings.tabCopyURLAction)
        hovered = false
        urlButton.resetInteraction()
    }

    private func reloadOrStop() {
        // Command-click duplicates the tab.
        if NSApp.currentEvent?.modifierFlags.contains(.command) == true, !reloadSymbol.showsStop {
            model.duplicateTabFromReload()
            return
        }
        if reloadSymbol.showsStop {
            model.stopLoadingCurrentTab()
        } else {
            model.reloadCurrentTab()
        }
    }

    private func splitButtonPressed() {
        guard !isSidebarResizing else { return }
        splitMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: splitButton.bounds.maxY + 4), in: splitButton)
    }

    /// A pinned extension's popup points at its own button.
    private func openExtension(_ id: String) {
        extensionPopovers.openExtension(
            id: id,
            relativeTo: extensionButtons[id] ?? siteButton,
            preferredEdge: mode == .toolbar
                ? .minY
                : model.userPreferencesStore.sidebarPosition == .right ? .minX : .maxX,
        )
    }

    private func extensionMenu(_ browserExtension: BrowserExtension) -> NSMenu { extensionPopovers
        .menu(for: browserExtension)
    }
}

// MARK: - BrowserNativeURLButton

final class BrowserNativeURLButton: BrowserNativePressableView {
    // MARK: Internal

    var showsTranslation = false { didSet { if oldValue != showsTranslation { needsLayout = true } } }
    var isToolbar = false
    var isSearchPresented = false
    var pageInk: NSColor? {
        didSet {
            guard oldValue != pageInk else { return }
            label.textColor = pageInk?.withAlphaComponent(0.75) ?? BrowserChromeColors.currentURLText
            label.font = .systemFont(ofSize: 13, weight: pageInk == nil ? .regular : .medium)
            interactionChanged()
            needsLayout = true
        }
    }

    var externalHover = false

    var maskedTrailingWidth: CGFloat = 0 { didSet { needsLayout = true } }

    // MARK: Private

    private let textContainer = NSView()
    private let label = BrowserNativeControls.label(
        "",
        size: 13,
        weight: .regular,
        color: BrowserChromeColors.currentURLText,
    )
    private let textMask = CAGradientLayer()
    private let placeholderIcon = NSImageView()
    /// A red crossed lock before the address of a page with a certificate error or another danger.
    private let dangerIcon = NSImageView()
    private var isPlaceholder = false
    private var isDangerous = false

    var addressLeading: CGFloat {
        isPlaceholder || isDangerous
            ? BrowserChromeLayout.sidebarAddressPlaceholderTextLeading
            : BrowserChromeLayout.sidebarCurrentURLTextLeading
    }

    var pageTitleWidth: CGFloat { ceil(label.attributedStringValue.size().width) + (isDangerous ? 44 : 0) }

    override init(frame: NSRect) {
        super.init(frame: frame)
        addSubview(textContainer)
        textContainer.addSubview(label)
        placeholderIcon.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(
                pointSize: BrowserChromeLayout.sidebarAddressPlaceholderIconPointSize,
                weight: .regular,
            ))
        placeholderIcon.imageScaling = .scaleNone
        placeholderIcon.contentTintColor = BrowserChromeColors.sidebarDimText
        placeholderIcon.isHidden = true
        textContainer.addSubview(placeholderIcon)
        dangerIcon.image = NSImage(systemSymbolName: "lock.slash.fill", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .semibold))
        dangerIcon.imageScaling = .scaleNone
        dangerIcon.contentTintColor = .systemRed
        dangerIcon.isHidden = true
        textContainer.addSubview(dangerIcon)
        textContainer.wantsLayer = true
        // The magnifier slides out past the row's leading edge.
        textContainer.layer?.masksToBounds = true
        label.setAccessibilityElement(false)
        cornerRadius = BrowserChromeLayout.currentURLRowCornerRadius
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func interactionChanged() {
        super.interactionChanged()
        if pageInk != nil {
            fillColor = .clear
            return
        }
        fillColor = isHovered || externalHover || isSearchPresented
            ? BrowserChromeColors.currentURLRowHover
            : BrowserChromeColors.currentURLRow
    }

    override func layout() {
        super.layout()
        textContainer.frame = bounds
        // The sidebar's address runs to the fade; the toolbar's is centered and truncated.
        let showsDanger = isDangerous && !isPlaceholder
        // Leave space on both sides of a centered long URL so the lock cannot overlap its first glyph.
        let leading =
            if showsDanger && isToolbar {
                CGFloat(22)
            } else if pageInk != nil {
                CGFloat(0)
            } else {
                addressLeading
            }
        let iconSize = placeholderIcon.image?.size ?? .zero
        placeholderIcon.frame = NSRect(
            x: BrowserChromeLayout.sidebarAddressPlaceholderIconCenterX - iconSize.width / 2,
            y: (bounds.height - iconSize.height) / 2,
            width: iconSize.width,
            height: iconSize.height,
        )
        // A label cell truncates using its padded size. Put its internal padding outside
        // the measured text span so the link can sit next to the actual glyphs.
        let pageLabel = pageInk != nil
        let textHeight: CGFloat = pageLabel ? 16 : 17
        // The text container measures from the bottom. Leave the lower half for the caption.
        let textCenter = bounds.midY + (showsTranslation ? textHeight / 2 : 0)
        let padding = pageLabel
            ? max(0, ((label.cell?.cellSize.width ?? 0) - label.attributedStringValue.size().width) / 2)
            : 0
        label.frame = NSRect(
            x: leading - padding,
            y: textCenter - textHeight / 2,
            width: max(bounds.width - leading - (isToolbar ? leading : 0) - (pageLabel ? maskedTrailingWidth : 0), 0) +
                padding * 2,
            height: textHeight,
        )
        dangerIcon.isHidden = !showsDanger
        if showsDanger {
            let dangerSize = dangerIcon.image?.size ?? .zero
            // The sidebar's lock sits where the search prompt's magnifier does; the toolbar's leads its centered text.
            let centerX = isToolbar
                ? max(
                    (bounds.width - min(ceil(label.attributedStringValue.size().width), label.frame.width)) / 2 - 10,
                    10,
                )
                : BrowserChromeLayout.sidebarAddressPlaceholderIconCenterX
            dangerIcon.frame = NSRect(
                x: centerX - dangerSize.width / 2,
                y: textCenter - dangerSize.height / 2,
                width: dangerSize.width,
                height: dangerSize.height,
            )
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if pageInk == nil, maskedTrailingWidth > 0, bounds.width > 0 {
            let fade = BrowserChromeLayout.sidebarCurrentURLOverlayFadeWidth
            let end = max(bounds.width - maskedTrailingWidth, 0) / bounds.width
            let start = max(bounds.width - maskedTrailingWidth - fade, 0) / bounds.width
            textMask.frame = textContainer.bounds
            textMask.startPoint = CGPoint(x: 0, y: 0.5)
            textMask.endPoint = CGPoint(x: 1, y: 0.5)
            textMask.colors = [
                NSColor.black.cgColor,
                NSColor.black.cgColor,
                NSColor.clear.cgColor,
                NSColor.clear.cgColor,
            ]
            textMask.locations = [0, NSNumber(value: Double(start)), NSNumber(value: Double(end)), 1]
            textContainer.layer?.mask = textMask
        } else {
            textContainer.layer?.mask = nil
        }
    }

    /// A placeholder shows the search prompt after a magnifier in a fainter color.
    func update(title: String, isPlaceholder: Bool = false, isDangerous: Bool = false) {
        if self.isDangerous != isDangerous {
            self.isDangerous = isDangerous
            needsLayout = true
        }
        label.textColor = isPlaceholder
            ? BrowserChromeColors.sidebarPrompt(
                BrowserChromeColors.commandBarPlaceholder,
                hasSpaceTheme: enclosingSpaceThemePalette != nil,
            )
            : pageInk?.withAlphaComponent(0.75) ?? BrowserChromeColors.currentURLText
        if self.isPlaceholder != isPlaceholder {
            let slides = !isToolbar && window != nil && !isHiddenOrHasHiddenAncestor && !label.stringValue.isEmpty
                && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            self.isPlaceholder = isPlaceholder
            if slides {
                slidePlaceholder(in: isPlaceholder)
            } else {
                placeholderIcon.isHidden = !isPlaceholder
            }
            needsLayout = true
        }
        if label.stringValue != title, isToolbar, isDangerous {
            needsLayout = true
        }
        label.stringValue = title
        setAccessibilityLabel(isDangerous && !isPlaceholder
            ? "\(BrowserStrings.siteControlNotSecure), \(title)"
            : title)
        label.alignment = isToolbar ? .center : .left
        label.lineBreakMode = isToolbar ? .byTruncatingMiddle : .byClipping
    }

    /// The search prompt and its magnifier slide in from where the address started, and
    /// the address slides back from where the prompt was, the magnifier leaving past the edge.
    private func slidePlaceholder(in entering: Bool) {
        let shift = BrowserChromeLayout.sidebarAddressPlaceholderTextLeading
            - BrowserChromeLayout.sidebarCurrentURLTextLeading
        let timing = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
        let duration = 0.2
        func slide(_ view: NSView, from: CGFloat, to: CGFloat, fadeFrom: Float? = nil, fadeTo: Float? = nil) {
            guard let layer = view.layer else { return }
            let move = CABasicAnimation(keyPath: "position.x")
            move.isAdditive = true
            move.fromValue = from
            move.toValue = to
            move.duration = duration
            move.timingFunction = timing
            move.fillMode = .both
            move.isRemovedOnCompletion = true
            layer.add(move, forKey: "placeholderSlide")
            if let fadeFrom, let fadeTo {
                let fade = CABasicAnimation(keyPath: "opacity")
                fade.fromValue = fadeFrom
                fade.toValue = fadeTo
                fade.duration = duration
                fade.timingFunction = timing
                fade.fillMode = .both
                layer.add(fade, forKey: "placeholderFade")
            }
        }
        CATransaction.begin()
        if entering {
            placeholderIcon.isHidden = false
            slide(label, from: -shift, to: 0)
            slide(placeholderIcon, from: -shift, to: 0, fadeFrom: 0, fadeTo: 1)
        } else {
            CATransaction.setCompletionBlock { [weak self] in
                guard let self, !isPlaceholder else { return }
                placeholderIcon.isHidden = true
            }
            slide(label, from: shift, to: 0)
            slide(placeholderIcon, from: 0, to: -shift, fadeFrom: 1, fadeTo: 0)
        }
        CATransaction.commit()
    }
}

private extension BrowserUserPreferencesStore {
    var toolbarLayout: BrowserToolbarConfiguration {
        get { sidebarPosition == .right ? toolbarConfiguration.mirroringPairs() : toolbarConfiguration }
        set { toolbarConfiguration = sidebarPosition == .right ? newValue.mirroringPairs() : newValue }
    }
}
