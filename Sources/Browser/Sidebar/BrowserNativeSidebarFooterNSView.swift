// BrowserNativeSidebarFooterNSView.swift

import AppKit
import Combine

// MARK: - BrowserNativeSidebarFooterNSView

final class BrowserNativeSidebarFooterNSView: NSView, NSPopoverDelegate, BrowserSidebarLibraryButtonHosting {
    private static let createMenuHoldDuration: CFTimeInterval = 0.3

    private static let toastDockGap: CGFloat = 7.5

    /// Between the card's fill and the toast under it, as between the toast and the dock; over the dock itself the
    /// dock's top inset parts them.
    private static let whatsNewToastGap: CGFloat = 5.5

    // MARK: Internal

    override var isFlipped: Bool { true }

    var onSizeChanged: () -> Void = {}

    /// The pointer came onto the Library button or left it.
    var onLibraryHoverChanged: (Bool) -> Void = { _ in }

    // MARK: Private

    private let state: BrowserNativeSidebarState
    private let updateController: BrowserUpdateController
    private let toast = BrowserNativeUpdateToastView()

    private let toastFade = BrowserNativeAnimation()
    private var isToastShown = false
    private let whatsNew: BrowserWhatsNew
    private let whatsNewCard = BrowserWhatsNewCardView()
    private var isWhatsNewShown = false
    private let whatsNewLeave = BrowserNativeAnimation()
    /// How much of its room the card takes: 1 while it shows, down to 0 as it leaves.
    private var whatsNewPresence: CGFloat = 0
    private let scroll = NSScrollView()
    private let spacesContainer = BrowserSpaceDockNSView()
    private let downloadsButton = BrowserNativeChromeButton(
        symbol: "archivebox",
        title: BrowserStrings.menuViewLibrary,
        style: .sidebarDockAction,
        pressEffect: .compress,
        action: {},
    )
    private let libraryGlyph = BrowserLibraryButtonGlyph()
    private var createMenuOpenedAt: CFTimeInterval = 0
    private let createButton = BrowserNativeChromeButton(
        symbol: "plus",
        title: BrowserStrings.spaceNewAction,
        style: .sidebarDockAction,
        pressEffect: .compress,
        action: {},
    )
    private let createMenu = BrowserFloatingMenu()
    private let createGlyphAnimation = BrowserNativeAnimation()
    private var createGlyphAngle: CGFloat = 0
    private let downloadDot = BrowserNativeDownloadIndicator()
    private let downloadsController: BrowserDownloadsViewController
    private let popover = BrowserNativePopover()
    private var buttons = [String: BrowserNativeChromeButton]()
    private var spaces = [BrowserChromeModel.Space]()
    /// Update and download changes redraw their parts once per run loop pass.
    private lazy var toastRefresh = BrowserCoalescedRefresh { [weak self] in self?.refreshToast() }
    private lazy var downloadsRefresh = BrowserCoalescedRefresh { [weak self] in self?.refreshDownloadsButton() }
    private lazy var whatsNewRefresh = BrowserCoalescedRefresh { [weak self] in self?.refreshWhatsNew() }
    private var isResizing = false

    private var libraryTracking: NSTrackingArea?

    /// The Library button, in this view's coordinates.
    var libraryButtonFrame: NSRect { downloadsButton.frame }

    var isDownloadsPresented: Bool { popover.isShown }

    /// The Space icons, for drops from the sidebar.
    var spaceDock: BrowserSpaceDockNSView { spacesContainer }

    /// The room the toast keeps above the dock, taken at once so the list settles before it rises.
    private var reservedToastHeight: CGFloat {
        reservedWhatsNewHeight + (isToastShown ? toast.displayHeight + Self.toastDockGap : 0)
    }

    /// The "See what's new" card above the toast and the dock, after an update.
    private var reservedWhatsNewHeight: CGFloat {
        (BrowserWhatsNewCardView.height + (isToastShown ? Self.whatsNewToastGap : 0)) * whatsNewPresence
    }

    init(
        state: BrowserNativeSidebarState,
        updateController: BrowserUpdateController,
        whatsNew: BrowserWhatsNew = .shared,
    ) {
        self.state = state
        self.updateController = updateController
        self.whatsNew = whatsNew
        self.downloadsController = BrowserDownloadsViewController(model: state.model.downloadsModel)
        super.init(frame: .zero)
        for view in [whatsNewCard, toast, scroll, downloadsButton, libraryGlyph, createButton, downloadDot] {
            addSubview(view)
        }
        whatsNewCard.isHidden = true
        whatsNewCard.onOpen = { [weak self] in
            // A card that is leaving opens nothing more.
            guard let self, isWhatsNewShown else { return }
            self.whatsNew.open(in: self.state.model)
        }
        whatsNewCard.onClose = { [weak whatsNew] in whatsNew?.dismiss() }
        downloadsButton.onPressScaleChanged = { [weak self] scale in self?.libraryGlyph.pressScale = scale }
        toast.isHidden = true
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = false
        scroll.hasVerticalScroller = false
        scroll.documentView = spacesContainer
        scroll.automaticallyAdjustsContentInsets = false
        downloadsButton.setAccessibilityIdentifier("browser.sidebar.library")
        // Beside the button, so it leaves the downloads tray above it in view.
        downloadsButton.tooltipPlacement = .trailingCapsule
        downloadsButton.onAction = { [weak state] in
            guard let model = state?.model else { return }
            if model.downloadsModel.hasActiveDownloads {
                model.openLibrary(section: .downloads)
            } else {
                model.toggleLibrary()
            }
        }
        createButton.setAccessibilityIdentifier("browser.sidebar.create-space")
        createButton.tooltipPlacement = .aboveCapsule
        createButton.onAction = { [weak self] in
            guard let self else { return }
            // Without Spaces, as in an incognito window, the button opens a tab.
            if state.model.supportsSpaces {
                toggleCreateMenu()
            } else {
                state.model.presentCommandBar()
            }
        }
        // The menu opens on the press; a long press closes it again on release.
        createButton.sendAction(on: .leftMouseDown)
        createButton.onRelease = { [weak self] in self?.closeCreateMenuIfHeld() }
        createMenu.onClose = { [weak self] in self?.setCreateMenuOpen(false) }
        toast.onInstall = { [weak updateController] in updateController?.performToastAction() }
        toast.onAutomaticUpdatesChanged = { [weak updateController] enabled in
            updateController?.automaticUpdatesEnabled = enabled
        }
        toast.onExpansionChanged = { [weak self] in
            guard let self else { return }
            needsLayout = true
            onSizeChanged()
        }
        popover.behavior = .transient
        popover.delegate = self
        popover.contentViewController = downloadsController
        downloadsController.onSizeChanged = { [weak self] size in self?.popover.contentSize = size }
        toastRefresh.observe([updateController.objectWillChange.eraseToAnyPublisher()])
        downloadsRefresh.observe([state.model.downloadsModel.objectWillChange.eraseToAnyPublisher()])
        whatsNewRefresh.observe([whatsNew.objectWillChange.eraseToAnyPublisher()])
        refreshToast()
        refreshWhatsNew()
        refreshDownloadsButton()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        whatsNewCard.frame = NSRect(x: 0, y: 0, width: bounds.width, height: BrowserWhatsNewCardView.height)
        toast.frame = NSRect(x: 0, y: reservedWhatsNewHeight, width: bounds.width, height: toast.displayHeight)
        let y = reservedToastHeight + BrowserChromeLayout.sidebarDockTopInset
        let size = BrowserChromeLayout.sidebarChromeButtonSize
        let spacing = BrowserChromeLayout.sidebarChromeButtonSpacing
        let reserve = size + spacing
        downloadsButton.frame = NSRect(x: 0, y: y, width: size, height: size)
        libraryGlyph.frame = downloadsButton.frame
        createButton.frame = NSRect(x: max(bounds.width - size, 0), y: y, width: size, height: size)
        downloadDot.frame = NSRect(x: size - 11, y: y + 6, width: 5, height: 5)
        scroll.frame = NSRect(x: reserve, y: y, width: max(bounds.width - reserve * 2, 0), height: size)
        let itemWidth = BrowserChromeLayout.sidebarDockItemWidth
        let contentWidth = CGFloat(spaces.count) * itemWidth
        let width = max(contentWidth, scroll.contentSize.width)
        spacesContainer.frame = NSRect(x: 0, y: 0, width: width, height: size)
        spacesContainer.itemSize = itemWidth
        spacesContainer.itemHeight = size
        spacesContainer.itemSpacing = 0
        spacesContainer.needsLayout = true
        if let libraryTracking { removeTrackingArea(libraryTracking) }
        let area = NSTrackingArea(
            rect: downloadsButton.frame,
            options: [.mouseEnteredAndExited, .activeInKeyWindow],
            owner: self,
        )
        addTrackingArea(area)
        libraryTracking = area
    }

    override func mouseEntered(with event: NSEvent) {
        if event.trackingArea === libraryTracking {
            libraryGlyph.isHovered = true
            onLibraryHoverChanged(true)
        }
    }

    override func mouseExited(with event: NSEvent) {
        if event.trackingArea === libraryTracking {
            libraryGlyph.isHovered = false
            onLibraryHoverChanged(false)
        }
    }

    /// The Library button's menu: which folders Media shows pictures from.
    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        guard downloadsButton.frame.contains(point) else { return super.menu(for: event) }
        return Self.mediaSourcesMenu(preferences: state.model.userPreferencesStore)
    }

    override func mouseDown(with event: NSEvent) {
        state.dismissRenamingIfNeeded()
        if !state.isSidebarResizing, !state.isDraggingSidebarItem {
            window?.performDrag(with: event)
        }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            popover.performClose(nil)
        }
    }

    static func mediaSourcesMenu(preferences: BrowserUserPreferencesStore) -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        BrowserNativeMenus.add(BrowserStrings.libraryMediaSourcesTitle, to: menu, enabled: false) {}
        for source in BrowserLibraryMediaSource.allCases {
            let item = BrowserNativeMenus.add(source.title, to: menu) {
                if preferences.hiddenMediaSources.contains(source) {
                    preferences.hiddenMediaSources.remove(source)
                } else {
                    preferences.hiddenMediaSources.insert(source)
                }
            }
            item.state = preferences.hiddenMediaSources.contains(source) ? .off : .on
        }
        return menu
    }

    func update(snapshot: BrowserSidebarSnapshot, isResizing: Bool) {
        spaces = snapshot.spaces
        self.isResizing = isResizing
        if isResizing {
            popover.performClose(nil)
        }
        let ids = Set(spaces.map(\.id))
        for id in Set(buttons.keys).subtracting(ids) {
            buttons.removeValue(forKey: id)?.removeFromSuperview()
        }
        for space in spaces {
            let state = state
            let model = state.model
            let button = buttons[space.id] ?? BrowserNativeChromeButton(
                symbol: space.systemImageName,
                title: space.title,
                style: .sidebarDockSpace,
                pressEffect: .compress,
                action: {},
            )
            if buttons[space.id] == nil {
                buttons[space.id] = button
                spacesContainer.addSubview(button)
            }
            button.configureSymbol(
                space.systemImageName == BrowserChromeModel.defaultSpaceIconName
                    ? BrowserNativeBarGlyph.spaceDot
                    : space.systemImageName,
                title: space.title,
            )
            button.tooltipShortcut = model.shortcutStore.shortcut(forSpaceID: space.id)
            button.tooltipPlacement = .aboveCapsule
            button.isSelected = snapshot.selectedSpaceID == space.id
            button.setAccessibilityIdentifier("browser.sidebar.select-space.\(space.id)")
            button.onAction = { [weak state] in
                state?.dismissRenamingIfNeeded()
                state?.clearSidebarTabSelection()
                model.selectSpace(id: space.id)
            }
            button.menu = BrowserNativeMenus.space(
                space,
                canDelete: spaces.count > 1,
                canResetTabs: model.canResetSpaceTabs(spaceID: space.id),
                onRename: { [weak state] in state?.clearSidebarTabSelection()
                    state?.beginRenamingSpace(id: space.id)
                },
                onChangeIcon: { model.setIcon($0, forSpaceID: space.id) },
                onEditTheme: { model.onEditSpaceTheme?(space.id) },
                showsHeader: model.userPreferencesStore.showsSpaceHeader,
                onToggleHeader: { model.setShowsSpaceHeader(!model.userPreferencesStore.showsSpaceHeader) },
                profiles: model.profileDirectories?.profiles() ?? [],
                selectedProfile: model.profileDirectory(forSpaceID: space.id),
                onSetProfile: { model.requestProfile($0, forSpaceID: space.id) },
                onNewProfile: { model.moveSpaceToNewProfile(spaceID: space.id) },
                onManageSpaces: { model.openSpacesInLibrary() },
                onShare: model.onShareSpace.map { share in { share(space.id) } },
                onResetTabs: { model.resetSpaceTabs(spaceID: space.id) },
                onDelete: { [weak state, weak self] in
                    BrowserContainerDeletion.deleteSpace(id: space.id, model: model, in: self?.window) {
                        state?.dismissRenamingIfNeeded()
                        state?.clearSidebarTabSelection()
                    }
                },
            )
        }
        spacesContainer.items = spaces.compactMap { space in buttons[space.id].map { (space.id, $0) } }
        spacesContainer.isReorderingEnabled = !isResizing
        let model = state.model
        spacesContainer.onMove = { id, index in
            model.moveSpace(id: id, toIndex: index)
        }
        downloadsButton.isHidden = !model.hasLibrary || BrowserChromeTheme.hides("library")
        createButton.isHidden = !model.hasLibrary || BrowserChromeTheme.hides("library")
        if !model.supportsSpaces {
            createButton.tooltipTitle = BrowserStrings.menuNewTab
            createButton.setAccessibilityLabel(BrowserStrings.menuNewTab)
        }
        scroll.isHidden = !model.supportsSpaces || BrowserChromeTheme.hides("spaces")
        refreshDownloadsButton()
        refreshWhatsNew()
        needsLayout = true
    }

    func height(for _: CGFloat) -> CGFloat {
        guard state.model.hasLibrary else {
            return reservedToastHeight + BrowserChromeLayout.sidebarSectionSpacing
        }
        return reservedToastHeight + BrowserChromeLayout.sidebarDockTopInset
            + BrowserChromeLayout.sidebarChromeButtonSize
            + BrowserChromeLayout.sidebarDockBottomInset
    }

    func popoverDidClose(_: Notification) { refreshDownloadsButton() }

    /// Opens the list from the Downloads button, or from `anchor` while the
    /// sidebar is off screen; closes it if it is open.
    func toggleDownloads(anchor: (rect: CGRect, view: NSView, edge: NSRectEdge)? = nil) {
        guard !isResizing else { return }
        if popover.isShown {
            popover.performClose(nil)
        } else {
            _ = downloadsController.view
            downloadsController.refresh()
            popover.contentSize = downloadsController.preferredContentSize
            let anchor = anchor ?? (downloadsButton.bounds, downloadsButton, .maxY)
            popover.show(relativeTo: anchor.rect, of: anchor.view, preferredEdge: anchor.edge)
        }
        refreshDownloadsButton()
    }

    /// New Space, New Folder, New Easel, New Boost, New Note, New Split and New Tab, above the plus button.
    private func closeCreateMenuIfHeld() {
        if CACurrentMediaTime() - createMenuOpenedAt > Self.createMenuHoldDuration {
            createMenu.close()
        }
    }

    private func toggleCreateMenu() {
        guard !createMenu.isShown else {
            createMenu.close()
            return
        }
        let state = state
        let model = state.model
        state.dismissRenamingIfNeeded()
        let shortcuts = model.shortcutStore
        func keys(_ command: BrowserCommandID) -> String? {
            let shortcut = shortcuts.shortcut(for: command)
            return shortcut == .unassigned ? nil : shortcut.displayText
        }
        createMenuOpenedAt = CACurrentMediaTime()
        createMenu.show(items: [
            .action(
                symbol: "rectangle.stack.badge.plus",
                title: BrowserStrings.dockMenuNewSpace,
                shortcut: keys(.newSpace),
                isEnabled: model.isCommandBarActionAvailable(.newSpace),
                identifier: "browser.sidebar.create-menu.space",
            ) { [weak state] in
                state?.clearSidebarTabSelection()
                state?.withSidebarAnimation { state?.model.beginCreatingSpace() }
            },
            .action(
                symbol: "folder",
                title: BrowserStrings.dockMenuNewFolder,
                shortcut: keys(.newFolder),
                isEnabled: model.isCommandBarActionAvailable(.newFolder),
                identifier: "browser.sidebar.create-menu.folder",
            ) { [weak state] in _ = state?.model.createFolderInSelectedSpace() },
            .action(
                symbol: "scribble.variable",
                title: BrowserStrings.menuNewEasel,
                shortcut: keys(.newEasel),
                isEnabled: model.isCommandBarActionAvailable(.newEasel),
                identifier: "browser.sidebar.create-menu.easel",
            ) { [weak state] in _ = state?.model.createEasel() },
            .action(
                symbol: "paintbrush.pointed",
                title: BrowserStrings.boostNewMenu,
                shortcut: keys(.editBoost),
                isEnabled: model.isCommandBarActionAvailable(.editBoost),
                identifier: "browser.sidebar.create-menu.boost",
            ) { [weak state] in _ = state?.model.editCurrentSiteBoost() },
            .action(
                symbol: BrowserNoteURL.symbolName,
                title: BrowserStrings.menuNewNote,
                shortcut: keys(.newNote),
                isEnabled: model.isCommandBarActionAvailable(.newNote),
                identifier: "browser.sidebar.create-menu.note",
            ) { [weak state] in _ = state?.model.createNote() },
            .action(
                symbol: BrowserChatURL.symbolName,
                title: BrowserStrings.menuNewChat,
                shortcut: keys(.newChat),
                isEnabled: model.isCommandBarActionAvailable(.newChat),
                identifier: "browser.sidebar.create-menu.chat",
            ) { [weak state] in _ = state?.model.showChatPanel(startingNewChatWith: nil) },
            .separator,
            .action(
                symbol: "rectangle.split.2x1",
                title: BrowserStrings.dockMenuNewSplit,
                shortcut: keys(.addSplitView),
                isEnabled: model.isCommandBarActionAvailable(.addSplitView),
                identifier: "browser.sidebar.create-menu.split",
            ) { [weak state] in state?.model.presentSplitViewCommandBar() },
            .action(
                symbol: "plus.square",
                title: BrowserStrings.dockMenuNewTab,
                shortcut: keys(.newTab),
                isEnabled: model.isCommandBarActionAvailable(.newTab),
                identifier: "browser.sidebar.create-menu.tab",
            ) { [weak state] in state?.model.presentCommandBar() },
        ], above: createButton)
        setCreateMenuOpen(true)
    }

    /// The plus turns into a cross while its menu is open.
    private func setCreateMenuOpen(_ open: Bool) {
        let from = createGlyphAngle
        let to: CGFloat = open ? 45 : 0
        createGlyphAnimation.start(.spring(response: 0.3, damping: 0.6)) { [weak self] progress in
            guard let self else { return }
            createGlyphAngle = from + (to - from) * progress
            createButton.setBarGlyphRotation(createGlyphAngle)
        }
    }

    private func refreshToast() {
        let visible = updateController.toast != nil
        if let content = updateController.toast {
            toast.update(content)
        }
        toast.isAutomaticUpdatesOn = updateController.automaticUpdatesEnabled
        if isToastShown != visible {
            isToastShown = visible
            toastFade.cancel()
            if visible {
                toast.isHidden = false
                toast.alphaValue = 1
                toast.playAppear()
            } else {
                toast.reset()
                toastFade.start(.caption) { [weak self] progress in
                    self?.toast.alphaValue = 1 - progress
                } completion: { [weak self] in
                    self?.toast.isHidden = true
                }
            }
        }
        needsLayout = true
        onSizeChanged()
    }

    /// Reserve space for the card only where the update can be dismissed.
    private func refreshWhatsNew() {
        let version = state.model.canShowWhatsNewCard ? whatsNew.hintVersion : nil
        if let version {
            whatsNewCard.update(version: version)
        }
        let visible = version != nil
        guard visible != isWhatsNewShown else { return }
        isWhatsNewShown = visible
        whatsNewLeave.cancel()
        if visible || window == nil {
            setWhatsNewPresence(visible ? 1 : 0)
            return
        }
        // Clicked or closed: the card fades as its room closes.
        whatsNewLeave.start(.standard) { [weak self] progress in
            self?.setWhatsNewPresence(1 - progress)
        } completion: { [weak self] in
            self?.setWhatsNewPresence(0)
        }
    }

    private func setWhatsNewPresence(_ presence: Double) {
        whatsNewPresence = min(max(presence, 0), 1)
        whatsNewCard.alphaValue = whatsNewPresence
        whatsNewCard.isHidden = whatsNewPresence == 0
        needsLayout = true
        onSizeChanged()
    }

    private func refreshDownloadsButton() {
        let active = state.model.downloadsModel.hasActiveDownloads
        downloadsButton.configureSymbol(
            active ? "arrow.down.circle.fill" : "archivebox",
            title: active ? BrowserStrings.downloadsTitle : BrowserStrings.menuViewLibrary,
        )
        downloadsButton.tooltipShortcut = state.model
            .shortcutStore
            .shortcut(for: active ? .viewDownloads : .viewLibrary)
        downloadsButton.isSelected = popover.isShown || active
        // While a download runs the button shows its arrow; otherwise the Library's box.
        downloadsButton.drawsSymbol = active
        // A theme that hides the Library takes its box and dot along with the button.
        libraryGlyph.isHidden = active || downloadsButton.isHidden
        libraryGlyph.updateColors()
        downloadDot.isHidden = !active || downloadsButton.isHidden
    }
}

// MARK: - BrowserNativeDownloadIndicator

private final class BrowserNativeDownloadIndicator: NSView {
    override func hitTest(_: NSPoint) -> NSView? { nil }
    override func draw(_: NSRect) {
        BrowserChromeColors.primaryText.setFill()
        NSBezierPath(ovalIn: bounds).fill()
    }
}
